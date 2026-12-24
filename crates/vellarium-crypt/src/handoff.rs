//! One unlock for both Vellarium programs.
//!
//! The word processor and the spreadsheet are separate programs (they are built on different
//! versions of the same interface toolkit), but they share one vault and one passphrase. When one of
//! them starts the other from its start screen (Blank spreadsheet, Blank document), it hands the
//! vault's master key down a pipe on the new program's standard input, so the user isn't asked for
//! the passphrase again:
//!
//! * The key never touches the disk, the command line or the environment: only the pipe, which
//!   nothing but the two processes can read. Every buffer it passes through is wiped.
//! * The new program checks the key belongs to *its* vault folder (the wrapped key it was sent must
//!   match `vault.meta`), and otherwise shows its own unlock screen.
//! * The pipe stays open: when the starting program locks (File › Lock Vellarium, the idle lock),
//!   it sends [`LOCK`] and every program it started locks too, and passes it on to the ones they
//!   started. A program that quits just closes its end; the others keep working.
//!
//! The receiving side is turned on by [`FLAG`] on the command line. Started from a terminal with
//! that flag and no key on standard input, the program waits for the key: there is nothing there
//! to read, so it can't get one without the passphrase.

use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Mutex, PoisonError};

use zeroize::Zeroizing;

use crate::{KEY_LEN, WRAPPED_MK_LEN};

/// The command-line flag that tells a Vellarium program to read the vault key from its standard input.
pub const FLAG: &str = "--vault-from-parent";

/// The byte the starting program sends when it locks.
pub const LOCK: u8 = b'L';

const MAGIC: &[u8; 8] = b"VLRMKEY1";
const MESSAGE_LEN: usize = MAGIC.len() + KEY_LEN + WRAPPED_MK_LEN;

/// What a started program receives: the master key, and the wrapped key that names its vault.
pub struct Handed {
    pub key: Zeroizing<[u8; KEY_LEN]>,
    pub wrapped_mk: Vec<u8>,
}

/// Write the key message.
pub fn write_key(w: &mut impl Write, key: &[u8; KEY_LEN], wrapped_mk: &[u8]) -> io::Result<()> {
    if wrapped_mk.len() != WRAPPED_MK_LEN {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a wrapped vault key"));
    }
    let mut message = Zeroizing::new(Vec::with_capacity(MESSAGE_LEN));
    message.extend_from_slice(MAGIC);
    message.extend_from_slice(key);
    message.extend_from_slice(wrapped_mk);
    w.write_all(&message)?;
    w.flush()
}

/// Read the key message, as [`write_key`] wrote it.
pub fn read_key(r: &mut impl Read) -> io::Result<Handed> {
    let mut message = Zeroizing::new([0u8; MESSAGE_LEN]);
    r.read_exact(&mut message[..])?;
    if &message[..MAGIC.len()] != MAGIC {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a Vellarium key hand-off"));
    }
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&message[MAGIC.len()..MAGIC.len() + KEY_LEN]);
    Ok(Handed { key, wrapped_mk: message[MAGIC.len() + KEY_LEN..].to_vec() })
}

/// After [`read_key`]: wait on the pipe and call `on_lock` each time the starting program locks.
/// Returns when it quits (the pipe closes). Run it on its own thread.
pub fn watch(r: &mut impl Read, mut on_lock: impl FnMut()) {
    let mut byte = [0u8; 1];
    loop {
        match r.read(&mut byte) {
            Ok(0) => return,
            Ok(_) if byte[0] == LOCK => on_lock(),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// The pipes to the programs this one started, for [`lock_children`].
static CHILDREN: Mutex<Vec<ChildStdin>> = Mutex::new(Vec::new());

/// Start `program` with `args`, handing it the vault's key. The new program runs on its own; this
/// one doesn't wait for it (a thread collects it when it quits).
pub fn launch(program: &Path, args: &[&OsStr], key: &[u8; KEY_LEN], wrapped_mk: &[u8]) -> io::Result<()> {
    let mut child = Command::new(program).arg(FLAG).args(args).stdin(Stdio::piped()).spawn()?;
    let Some(mut pipe) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("no pipe to the new program"));
    };
    if let Err(e) = write_key(&mut pipe, key, wrapped_mk) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    CHILDREN.lock().unwrap_or_else(PoisonError::into_inner).push(pipe);
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Tell every program [`launch`] started to lock. The ones that have quit are forgotten.
pub fn lock_children() {
    let mut children = CHILDREN.lock().unwrap_or_else(PoisonError::into_inner);
    children.retain_mut(|pipe| pipe.write_all(&[LOCK]).and_then(|()| pipe.flush()).is_ok());
}

/// The other Vellarium program: `env` if it names one, else the first of `names` beside this
/// program (in the sandbox both sit in `/run/vellarium`; installed, both in `bin/`).
pub fn sibling(env: &str, names: &[&str]) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(env).map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let here = std::env::current_exe().ok()?;
    let dir = here.parent()?;
    names.iter().map(|n| dir.join(n)).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_and_lock_messages_round_trip() {
        let key = [7u8; KEY_LEN];
        let wrapped = vec![9u8; WRAPPED_MK_LEN];
        let mut wire = Vec::new();
        write_key(&mut wire, &key, &wrapped).unwrap();
        wire.extend_from_slice(&[LOCK, b'x', LOCK]);
        let mut r = &wire[..];
        let handed = read_key(&mut r).unwrap();
        assert_eq!(*handed.key, key);
        assert_eq!(handed.wrapped_mk, wrapped);
        let mut locks = 0;
        watch(&mut r, || locks += 1);
        assert_eq!(locks, 2);
    }

    #[test]
    fn anything_else_on_standard_input_is_refused() {
        let junk = [0u8; MESSAGE_LEN];
        assert!(read_key(&mut &junk[..]).is_err());
        assert!(read_key(&mut &b"VLRMKEY1short"[..]).is_err());
        assert!(write_key(&mut Vec::new(), &[0; KEY_LEN], &[0; 3]).is_err());
    }
}
