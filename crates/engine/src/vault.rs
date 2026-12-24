//! The vault: every `.vellarium` document is a Word document sealed with the vault's key
//! (`vellarium-crypt`: Argon2id unwraps a random master key; each file gets its own key under it,
//! XChaCha20-Poly1305). The key lives only in this process while the vault is unlocked; saving a
//! `.vellarium` file encrypts in memory before anything is written, and opening one decrypts in
//! memory. Exporting to `.docx` or PDF is the deliberate way to share a readable copy.
//!
//! The vault folder is `$XDG_DATA_HOME/vellarium/vault` (else `~/.local/share/vellarium/vault`), created
//! owner-only. It holds `vault.meta` (salt, Argon2 parameters, the wrapped master key: never the
//! passphrase) and is where Open and Save start.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

/// One unlock for both Vellarium programs: the key hand-off between them.
pub use vellarium_crypt::handoff;
use vellarium_crypt::{CryptError, DEFAULT_PARAMS, KeyPolicy, Vault, storage};
use zeroize::Zeroizing;

/// The extension of a vault document.
pub const EXT: &str = "vellarium";
/// The extension vault documents had before the rename; they still open, and save as [`EXT`].
pub const OLD_EXT: &str = "vellum";
/// Shortest passphrase a new vault takes, in characters.
pub const MIN_PASSPHRASE_CHARS: usize = 10;

static VAULT: Mutex<Option<Vault>> = Mutex::new(None);

fn held() -> std::sync::MutexGuard<'static, Option<Vault>> {
    VAULT.lock().unwrap_or_else(PoisonError::into_inner)
}

static SEAL_NEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The desktop app turns this on once the vault is open: new documents are then saved sealed.
pub fn seal_new_documents(on: bool) {
    SEAL_NEW.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The format a new document is saved in: sealed in the app (once [`seal_new_documents`] is on,
/// and the vault is open), else a Word document (tests and tools without the vault screen).
pub fn new_document_ext() -> &'static str {
    if SEAL_NEW.load(std::sync::atomic::Ordering::Relaxed) && is_unlocked() { EXT } else { "docx" }
}

/// Where Open and Save start when no default folder is set: the vault folder, in the app (once
/// [`seal_new_documents`] is on) and when it exists.
pub fn default_folder() -> Option<PathBuf> {
    if !SEAL_NEW.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    dir().filter(|d| d.is_dir())
}

/// Whether `path` names a vault document (`.vellarium`).
pub fn is_vault_document(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT) || e.eq_ignore_ascii_case(OLD_EXT))
}

/// The vault folder, whether or not it exists yet.
pub fn dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(d) = TEST_DIR.lock().unwrap_or_else(PoisonError::into_inner).clone() {
        return Some(d);
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))?;
    Some(data.join("vellarium").join("vault"))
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

/// Change the passphrase. `current` is checked against the vault file first, so someone at an
/// unlocked window can't change it without knowing it. Only the wrapped master key is rewritten:
/// every document stays as it is, and opens with the new passphrase.
pub fn change_passphrase(current: &str, new: &str) -> Result<(), String> {
    if new.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(format!("Use at least {MIN_PASSPHRASE_CHARS} characters."));
    }
    let dir = dir().ok_or("There is no home folder for the vault.")?;
    let mut check = storage::open_vault(&dir, current.as_bytes(), KeyPolicy::PerSession).map_err(|e| match e {
        CryptError::WrongPassphrase | CryptError::DecryptFailed => "The current passphrase isn't right.".to_string(),
        other => message(other),
    })?;
    check.lock();
    let mut guard = held();
    let vault = guard.as_mut().ok_or_else(|| message(CryptError::Locked))?;
    storage::change_passphrase(&dir, vault, new.as_bytes()).map_err(message)
}

/// Start the other Vellarium program (`program`, with `args`) already unlocked: the key goes down a
/// pipe to it, never to disk ([`vellarium_crypt::handoff`]). Fails while locked.
pub fn launch_unlocked(program: &std::path::Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let (key, wrapped) = {
        let guard = held();
        let vault = guard.as_ref().ok_or_else(|| message(CryptError::Locked))?;
        (vault.handoff_key().map_err(message)?, vault.wrapped_master().to_vec())
    };
    vellarium_crypt::handoff::launch(program, args, &key, &wrapped).map_err(|e| format!("Couldn't start it: {e}"))
}

/// Open the vault with a key the starting Vellarium program handed over (see [`launch_unlocked`]).
/// A key for some other vault is refused; the unlock screen then asks for the passphrase.
pub fn unlock_handed(handed: &vellarium_crypt::handoff::Handed) -> Result<(), String> {
    let dir = dir().ok_or("There is no home folder for the vault.")?;
    let vault = storage::open_vault_with_key(&dir, &handed.key, &handed.wrapped_mk, KeyPolicy::PerSession).map_err(message)?;
    *held() = Some(vault);
    Ok(())
}

/// Forget the key (it is wiped from memory). Call when the app quits.
pub fn lock() {
    if let Some(mut v) = held().take() {
        v.lock();
    }
}

/// Lock this program and every Vellarium program it started (File › Lock Vellarium, the idle lock).
pub fn lock_everywhere() {
    lock();
    vellarium_crypt::handoff::lock_children();
}

/// Encrypt `plain` for a `.vellarium` file.
pub fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
    held().as_ref().ok_or_else(|| message(CryptError::Locked))?.encrypt_for(plain).map_err(message)
}

/// Decrypt a `.vellarium` file's bytes, in memory; the copy is wiped when dropped.
pub fn unseal(blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    held().as_ref().ok_or_else(|| message(CryptError::Locked))?.decrypt_held(blob).map_err(|e| match e {
        CryptError::DecryptFailed => "This file wasn't sealed by this vault, or it has been damaged or changed.".to_string(),
        other => message(other),
    })
}

/// `name` with its `.vellarium` extension as `.docx`: the format inside the seal.
pub(crate) fn inner_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}.docx"),
        None => format!("{name}.docx"),
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) static TEST_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// For the interface's tests (the `test-support` feature, never in a build of the app): one
/// throwaway vault in a scratch folder, created and opened once for the whole test process, so
/// what seals (recovery copies, `.vellarium` saves) works there as it does after unlocking.
#[cfg(feature = "test-support")]
pub fn open_test_vault() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // A new folder every run, so a stale vault from an earlier process is never reused.
        let run = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("vellarium-ui-test-vault-{}-{run}", std::process::id())).join("vault");
        *TEST_DIR.lock().unwrap_or_else(PoisonError::into_inner) = Some(dir);
        // A failure shows up in the tests that need the vault; say why here.
        if let Err(e) = create("interface test passphrase") {
            eprintln!("open_test_vault: couldn't create the test vault: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test, because the vault is process-wide: create, seal, lock, refuse, unlock, open.
    #[test]
    fn a_document_round_trips_only_through_its_own_vault() {
        let home = std::env::temp_dir().join(format!("vellarium-vault-test-{}", std::process::id()));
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
        let file = crate::io::save_bytes("Handbook.vellarium", &doc).unwrap();
        assert!(!file.windows(first.len()).any(|w| w == first.as_bytes()), "no document text in the file");
        assert!(!file.starts_with(b"PK"), "not a readable Word package");
        let back = crate::io::open_bytes("Handbook.vellarium", &file).unwrap();
        let again = back.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).find(|t| t.len() > 8).unwrap();
        assert_eq!(again, first);
        lock();
        assert!(crate::io::open_bytes("Handbook.vellarium", &file).is_err(), "locked: it can't be opened");
        assert!(crate::io::save_bytes("Handbook.vellarium", &doc).is_err(), "locked: nothing is written");
        unlock("correct horse battery").unwrap();
        // A new passphrase: the old one stops working, every document still opens.
        assert!(change_passphrase("not the passphrase", "a brand new passphrase").is_err(), "the current one is checked");
        assert!(change_passphrase("correct horse battery", "short").is_err());
        change_passphrase("correct horse battery", "a brand new passphrase").unwrap();
        lock();
        assert!(unlock("correct horse battery").is_err(), "the old passphrase no longer opens it");
        unlock("a brand new passphrase").unwrap();
        assert!(crate::io::open_bytes("Handbook.vellarium", &file).is_ok(), "documents open with the new one");
        assert!(crate::io::open_bytes("Handbook.vellum", &file).is_ok(), "documents saved before the rename still open");
        lock();
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Points the vault at a scratch folder (changing `XDG_DATA_HOME` would need `unsafe`).
    fn use_test_dir(home: &std::path::Path) {
        *TEST_DIR.lock().unwrap_or_else(PoisonError::into_inner) = Some(home.join("vellarium").join("vault"));
    }
}
