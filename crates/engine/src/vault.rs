//! The vault: every `.vellum` document is a Word document sealed with the vault's key
//! (`vellum-crypt`: Argon2id unwraps a random master key; each file gets its own key under it,
//! XChaCha20-Poly1305). The key lives only in this process while the vault is unlocked; saving a
//! `.vellum` file encrypts in memory before anything is written, and opening one decrypts in
//! memory. Exporting to `.docx` or PDF is the deliberate way to share a readable copy.
//!
//! The vault folder is `$XDG_DATA_HOME/vellum/vault` (else `~/.local/share/vellum/vault`), created
//! owner-only. It holds `vault.meta` (salt, Argon2 parameters, the wrapped master key: never the
//! passphrase) and is where Open and Save start.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use vellum_crypt::{CryptError, DEFAULT_PARAMS, KeyPolicy, Vault, storage};
use zeroize::Zeroizing;

/// The extension of a vault document.
pub const EXT: &str = "vellum";
/// Shortest passphrase a new vault takes, in characters.
pub const MIN_PASSPHRASE_CHARS: usize = 10;

static VAULT: Mutex<Option<Vault>> = Mutex::new(None);

fn held() -> std::sync::MutexGuard<'static, Option<Vault>> {
    VAULT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The format a new document is saved in: sealed while the vault is open (always, in the app once
/// it is unlocked), else a Word document (tests and tools without a vault).
pub fn new_document_ext() -> &'static str {
    if is_unlocked() { EXT } else { "docx" }
}

/// The vault folder, whether or not it exists yet.
pub fn dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(d) = TEST_DIR.lock().unwrap_or_else(PoisonError::into_inner).clone() {
        return Some(d);
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))?;
    Some(data.join("vellum").join("vault"))
}

/// Whether a vault has been created.
pub fn exists() -> bool {
    dir().is_some_and(|d| storage::meta_path(&d).is_file())
}

/// Whether the vault is open (its key is held).
pub fn is_unlocked() -> bool {
    held().as_ref().is_some_and(|v| !v.is_locked())
}

fn message(e: CryptError) -> String {
    match e {
        CryptError::WrongPassphrase | CryptError::DecryptFailed => "That passphrase doesn't open this vault.".into(),
        CryptError::Locked => "The vault is locked.".into(),
        CryptError::VaultExists => "A vault already exists here.".into(),
        other => other.to_string(),
    }
}

/// Make a new vault with `passphrase` and keep it open.
pub fn create(passphrase: &str) -> Result<(), String> {
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(format!("Use at least {MIN_PASSPHRASE_CHARS} characters."));
    }
    let dir = dir().ok_or("There is no home folder for the vault.")?;
    // `create_vault` makes the folder and any missing parent owner-only (0700).
    let vault = storage::create_vault(&dir, passphrase.as_bytes(), DEFAULT_PARAMS, KeyPolicy::PerSession).map_err(message)?;
    *held() = Some(vault);
    Ok(())
}

/// Open the existing vault with `passphrase`.
pub fn unlock(passphrase: &str) -> Result<(), String> {
    let dir = dir().ok_or("There is no home folder for the vault.")?;
    let vault = storage::open_vault(&dir, passphrase.as_bytes(), KeyPolicy::PerSession).map_err(message)?;
    *held() = Some(vault);
    Ok(())
}

/// Forget the key (it is wiped from memory). Call when the app quits.
pub fn lock() {
    if let Some(mut v) = held().take() {
        v.lock();
    }
}

/// Encrypt `plain` for a `.vellum` file.
pub fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
    held().as_ref().ok_or_else(|| message(CryptError::Locked))?.encrypt_for(plain).map_err(message)
}

/// Decrypt a `.vellum` file's bytes, in memory; the copy is wiped when dropped.
pub fn unseal(blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    held().as_ref().ok_or_else(|| message(CryptError::Locked))?.decrypt_held(blob).map_err(|e| match e {
        CryptError::DecryptFailed => "This file wasn't sealed by this vault, or it has been damaged or changed.".to_string(),
        other => message(other),
    })
}

/// `name` with its `.vellum` extension as `.docx`: the format inside the seal.
pub(crate) fn inner_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}.docx"),
        None => format!("{name}.docx"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test, because the vault is process-wide: create, seal, lock, refuse, unlock, open.
    #[test]
    fn a_document_round_trips_only_through_its_own_vault() {
        let home = std::env::temp_dir().join(format!("vellum-vault-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        use_test_dir(&home);
        assert!(!exists());
        assert!(create("short").is_err(), "too short");
        create("correct horse battery").unwrap();
        assert!(exists() && is_unlocked());
        let sealed = seal(b"PK secret words").unwrap();
        assert!(!sealed.windows(12).any(|w| w == b"secret words"), "nothing readable in the file");
        lock();
        assert!(!is_unlocked() && seal(b"x").is_err() && unseal(&sealed).is_err());
        assert!(unlock("wrong horse battery").is_err());
        unlock("correct horse battery").unwrap();
        assert_eq!(&*unseal(&sealed).unwrap(), b"PK secret words");
        let mut tampered = sealed.clone();
        if let Some(last) = tampered.last_mut() {
            *last ^= 1;
        }
        assert!(unseal(&tampered).is_err(), "a changed file is refused");
        assert!(create("another long passphrase").is_err(), "a second vault never replaces the first");
        // A real document through the engine's own save and open, as File › Save writes it.
        let doc = crate::sample::sample_document();
        let first = doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).find(|t| t.len() > 8).unwrap();
        let file = crate::io::save_bytes("Handbook.vellum", &doc).unwrap();
        assert!(!file.windows(first.len()).any(|w| w == first.as_bytes()), "no document text in the file");
        assert!(!file.starts_with(b"PK"), "not a readable Word package");
        let back = crate::io::open_bytes("Handbook.vellum", &file).unwrap();
        let again = back.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).find(|t| t.len() > 8).unwrap();
        assert_eq!(again, first);
        lock();
        assert!(crate::io::open_bytes("Handbook.vellum", &file).is_err(), "locked: it can't be opened");
        assert!(crate::io::save_bytes("Handbook.vellum", &doc).is_err(), "locked: nothing is written");
        unlock("correct horse battery").unwrap();
        lock();
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Points the vault at a scratch folder (changing `XDG_DATA_HOME` would need `unsafe`).
    fn use_test_dir(home: &std::path::Path) {
        *TEST_DIR.lock().unwrap_or_else(PoisonError::into_inner) = Some(home.join("vellum").join("vault"));
    }
}

#[cfg(test)]
pub(crate) static TEST_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
