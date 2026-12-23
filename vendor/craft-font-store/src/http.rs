//! The offline build's stand-in for the HTTP client. It keeps the upstream types, so the font
//! store and the font manager compile unchanged, but there is no networking code behind them:
//! every request fails at once with [`OFFLINE`]. Files already on this computer still work.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Why every request fails.
pub const OFFLINE: &str = "this build never connects to the network";

/// Cancels a download from another thread. Clones share the flag.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// A flag that isn't set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the download to stop. It stops within a few tens of milliseconds, even while a
    /// server sends nothing.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether [`Cancel::cancel`] was called.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// How long a request may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeouts {
    /// Connecting: DNS, TCP and TLS.
    pub connect: Duration,
    /// From sending the request to the response's headers.
    pub response: Duration,
    /// The whole request, body included.
    pub overall: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        // Ten minutes moves the largest Google Fonts file (about 60 MB) over a 1 Mbit/s line.
        Self { connect: Duration::from_secs(15), response: Duration::from_secs(30), overall: Duration::from_secs(600) }
    }
}

impl FetchError {
    /// Whether the server couldn't be reached or didn't answer in time, as opposed to answering
    /// with an HTTP status or too much data.
    pub fn is_network(&self) -> bool {
        matches!(self, FetchError::Failed(m) if !m.starts_with("HTTP "))
    }
}

/// Why a request failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// [`Cancel::cancel`] was called.
    #[error("cancelled")]
    Cancelled,
    /// The body is larger than allowed.
    #[error("the response is larger than {max} bytes")]
    TooLarge {
        /// The limit.
        max: u64,
    },
    /// Anything else: connection, TLS, timeout, an HTTP status other than 2xx.
    #[error("{0}")]
    Failed(String),
}

/// How long a preview service that failed on the network is skipped.
pub const SERVICE_BACKOFF: Duration = Duration::from_secs(60);

/// Kept for upstream's public interface; nothing is ever sent.
pub const USER_AGENT: &str = concat!("craft-font-store/", env!("CARGO_PKG_VERSION"));

/// A client that can't connect to anything.
#[derive(Clone, Debug, Default)]
pub struct Client;

impl Client {
    /// The timeouts don't matter: no request is made.
    pub fn new(_: Timeouts) -> Self {
        Self
    }

    pub(crate) fn allowing_http(_: Timeouts) -> Self {
        Self
    }

    /// The same client.
    pub fn with_timeouts(&self, _: Timeouts) -> Client {
        Self
    }

    /// Always fails with [`OFFLINE`].
    pub fn get(&self, _url: &str, _max: u64, cancel: &Cancel, _on_bytes: &mut dyn FnMut(u64)) -> Result<Vec<u8>, FetchError> {
        if cancel.is_cancelled() {
            return Err(FetchError::Cancelled);
        }
        Err(FetchError::Failed(OFFLINE.into()))
    }

    /// Always fails with [`OFFLINE`].
    pub fn get_from_service(&self, url: &str, max: u64, cancel: &Cancel, on_bytes: &mut dyn FnMut(u64)) -> Result<Vec<u8>, FetchError> {
        self.get(url, max, cancel, on_bytes)
    }

    /// Every service is down.
    pub fn service_is_down(&self, _service: &str) -> bool {
        true
    }

    /// Does nothing: every service is already down.
    pub fn mark_service_down(&self, _service: &str) {}
}
