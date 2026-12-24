//! Crash-safe, encrypted document storage.
//!
//! * [`write_atomic`] — temp file in the *same directory* (created `O_EXCL`, mode `0600`, never
//!   follows a symlink) → fsync → `rename` over the target → fsync the directory. A crash leaves
//!   either the old file intact or the new one complete, never a half-written document.
//! * The on-disk vault: a directory created owner-only (`0700`) holding `vault.meta` (Argon2 salt,
//!   parameters and the wrapped master key — never the passphrase) plus the encrypted documents.
//!   [`create_vault`] refuses to run over an existing vault, because a second "create" would mint a
//!   new master key and silently orphan every document already saved.
//! * [`change_passphrase`] re-wraps the master key and rewrites `vault.meta` atomically — one
//!   small write, no documents touched.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use rand_core::{OsRng, RngCore};
use zeroize::Zeroizing;

use crate::{CryptError, KdfParams, KeyPolicy, Vault, SALT_LEN, WRAPPED_MK_LEN};

const META_MAGIC: &[u8; 8] = b"SCRVAULT";
/// v3 stores the wrapped master key (key hierarchy). Earlier drafts (v1 no verifier, v2 a separate
/// verifier) are refused rather than opened under a format this build no longer produces.
const META_VERSION: u8 = 3;
const META_LEN: usize = 8 + 1 + SALT_LEN + 12 + WRAPPED_MK_LEN;

/// Atomically write `bytes` to `path`. `path`'s parent directory must exist.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent directory"))?;
    let tmp = temp_path(path);

    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true); // O_EXCL: fails if present, never follows a symlink
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let written = (|| -> io::Result<()> {
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.flush()?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(unix)]
    {
        if let Ok(d) = fs::File::open(dir) {
            let _ = d.sync_all(); // make the rename itself durable
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn temp_path(path: &Path) -> PathBuf {
    let mut suffix = [0u8; 8];
    OsRng.fill_bytes(&mut suffix);
    let hex: String = suffix.iter().map(|b| format!("{b:02x}")).collect();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{hex}.tmp"))
}

/// Everything needed to re-derive the key-encryption key and unwrap the master key, minus the
/// passphrase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultMeta {
    pub salt: [u8; SALT_LEN],
    pub params: KdfParams,
    pub wrapped_mk: Vec<u8>,
}

impl VaultMeta {
    fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(META_LEN);
        b.extend_from_slice(META_MAGIC);
        b.push(META_VERSION);
        b.extend_from_slice(&self.salt);
        b.extend_from_slice(&self.params.m_cost_kib.to_le_bytes());
        b.extend_from_slice(&self.params.t_cost.to_le_bytes());
        b.extend_from_slice(&self.params.p_cost.to_le_bytes());
        b.extend_from_slice(&self.wrapped_mk);
        b
    }

    fn from_bytes(b: &[u8]) -> Result<VaultMeta, CryptError> {
        if b.len() != META_LEN || &b[..8] != META_MAGIC || b[8] != META_VERSION {
            return Err(CryptError::BadFormat);
        }
        let mut salt = [0u8; SALT_LEN];
        salt.copy_from_slice(&b[9..9 + SALT_LEN]);
        let o = 9 + SALT_LEN;
        let params = KdfParams::from_le(&b[o..o + 12]);
        let wrapped_mk = b[o + 12..].to_vec();
        Ok(VaultMeta { salt, params, wrapped_mk })
    }
}

/// Path of the metadata file inside a vault directory.
pub fn meta_path(vault_dir: &Path) -> PathBuf {
    vault_dir.join("vault.meta")
}

fn make_private_dir(dir: &Path) -> Result<(), CryptError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|_| CryptError::Io)?;
        // An already-existing directory keeps its old mode under create(); tighten it.
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|_| CryptError::Io)?;
    }
    #[cfg(not(unix))]
    fs::create_dir_all(dir).map_err(|_| CryptError::Io)?;
    Ok(())
}

/// Create a new vault in `vault_dir`. Refuses if a vault already exists there.
pub fn create_vault(vault_dir: &Path, passphrase: &[u8], params: KdfParams, policy: KeyPolicy) -> Result<Vault, CryptError> {
    if meta_path(vault_dir).exists() {
        return Err(CryptError::VaultExists);
    }
    make_private_dir(vault_dir)?;
    let vault = Vault::create(passphrase, params, policy)?;
    let meta = VaultMeta { salt: vault.salt(), params: vault.params(), wrapped_mk: vault.wrapped_master().to_vec() };
    write_atomic(&meta_path(vault_dir), &meta.to_bytes()).map_err(|_| CryptError::Io)?;
    Ok(vault)
}

/// Open an existing vault. A wrong passphrase fails here with [`CryptError::WrongPassphrase`].
pub fn open_vault(vault_dir: &Path, passphrase: &[u8], policy: KeyPolicy) -> Result<Vault, CryptError> {
    let raw = fs::read(meta_path(vault_dir)).map_err(|_| CryptError::Io)?;
    let meta = VaultMeta::from_bytes(&raw)?;
    Vault::unlock(passphrase, meta.salt, meta.params, &meta.wrapped_mk, policy)
}

/// Open the vault in `vault_dir` with a master key another Vellarium program handed over
/// ([`crate::handoff`]). `wrapped_mk` is the handing program's copy of the wrapped key: it must
/// match this folder's `vault.meta`, so a key for some other vault (another home folder, a vault
/// made again since) is refused rather than used to seal files nothing else could open.
pub fn open_vault_with_key(vault_dir: &Path, key: &[u8; crate::KEY_LEN], wrapped_mk: &[u8], policy: KeyPolicy) -> Result<Vault, CryptError> {
    let raw = fs::read(meta_path(vault_dir)).map_err(|_| CryptError::Io)?;
    let meta = VaultMeta::from_bytes(&raw)?;
    if meta.wrapped_mk != wrapped_mk {
        return Err(CryptError::WrongPassphrase);
    }
    Vault::from_handoff(key, meta.salt, meta.params, &meta.wrapped_mk, policy)
}

/// Change a vault's passphrase: re-wrap the master key under `new_passphrase` and rewrite
/// `vault.meta` atomically. `vault` must be unlocked; it is updated in place. No document is
/// re-encrypted, so this is a single small write — if it fails, the old `vault.meta` stands and the
/// old passphrase still works.
pub fn change_passphrase(vault_dir: &Path, vault: &mut Vault, new_passphrase: &[u8]) -> Result<(), CryptError> {
    vault.change_passphrase(new_passphrase)?;
    let meta = VaultMeta { salt: vault.salt(), params: vault.params(), wrapped_mk: vault.wrapped_master().to_vec() };
    write_atomic(&meta_path(vault_dir), &meta.to_bytes()).map_err(|_| CryptError::Io)
}

/// Encrypt and atomically save a document in the vault's lineage.
pub fn save_document(vault: &Vault, path: &Path, plaintext: &[u8]) -> Result<(), CryptError> {
    let blob = vault.encrypt_for(plaintext)?;
    write_atomic(path, &blob).map_err(|_| CryptError::Io)
}

/// Read and decrypt a document with the held session key.
pub fn open_document(vault: &Vault, path: &Path) -> Result<Zeroizing<Vec<u8>>, CryptError> {
    let blob = fs::read(path).map_err(|_| CryptError::Io)?;
    vault.decrypt_held(&blob)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MIN_M_COST_KIB;

    const TEST: KdfParams = KdfParams { m_cost_kib: MIN_M_COST_KIB, t_cost: 1, p_cost: 1 };

    fn tmpdir() -> PathBuf {
        let mut r = [0u8; 8];
        OsRng.fill_bytes(&mut r);
        let p = std::env::temp_dir().join(format!("scrvault-test-{}", r.iter().map(|b| format!("{b:02x}")).collect::<String>()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn atomic_write_replaces_and_cleans_up() {
        let d = tmpdir();
        let f = d.join("doc.script");
        write_atomic(&f, b"version one").unwrap();
        write_atomic(&f, b"version two is longer").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"version two is longer");
        let leftovers = fs::read_dir(&d).unwrap().filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).count();
        assert_eq!(leftovers, 0);
        fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn saved_files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmpdir();
        let f = d.join("secret.script");
        write_atomic(&f, b"sensitive").unwrap();
        assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_stale_temp_does_not_block_saving() {
        let d = tmpdir();
        let f = d.join("doc.script");
        fs::write(d.join(".doc.script.deadbeefdeadbeef.tmp"), b"orphan").unwrap();
        write_atomic(&f, b"fresh save").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"fresh save");
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn vault_dir_round_trip() {
        let d = tmpdir();
        let vdir = d.join("vault");
        let doc = vdir.join("thesis.script");
        {
            let v = create_vault(&vdir, b"pass phrase", TEST, KeyPolicy::PerSession).unwrap();
            save_document(&v, &doc, b"my secret thesis").unwrap();
        }
        let v2 = open_vault(&vdir, b"pass phrase", KeyPolicy::PerSession).unwrap();
        assert_eq!(&open_document(&v2, &doc).unwrap()[..], b"my secret thesis");
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn meta_round_trips_and_rejects_garbage() {
        let m = VaultMeta { salt: [7u8; SALT_LEN], params: TEST, wrapped_mk: vec![9u8; WRAPPED_MK_LEN] };
        assert_eq!(VaultMeta::from_bytes(&m.to_bytes()).unwrap(), m);
        assert_eq!(VaultMeta::from_bytes(b"garbage"), Err(CryptError::BadFormat));
    }

    #[test]
    fn change_passphrase_through_disk() {
        let d = tmpdir();
        let vdir = d.join("vault");
        let doc = vdir.join("a.script");
        {
            let v = create_vault(&vdir, b"old", TEST, KeyPolicy::PerSession).unwrap();
            save_document(&v, &doc, b"keep me").unwrap();
        }
        let mut v = open_vault(&vdir, b"old", KeyPolicy::PerSession).unwrap();
        change_passphrase(&vdir, &mut v, b"brand new").unwrap();
        // old passphrase no longer opens the vault; new one does, and the document survives
        assert!(matches!(open_vault(&vdir, b"old", KeyPolicy::PerSession), Err(CryptError::WrongPassphrase)));
        let v2 = open_vault(&vdir, b"brand new", KeyPolicy::PerSession).unwrap();
        assert_eq!(&open_document(&v2, &doc).unwrap()[..], b"keep me");
        fs::remove_dir_all(&d).ok();
    }

    // ---- regression tests for bugs found in the self-audit ----

    #[test]
    fn create_refuses_to_overwrite_an_existing_vault() {
        // Was: a second create minted a new salt and orphaned every saved document.
        let d = tmpdir();
        let vdir = d.join("vault");
        let v = create_vault(&vdir, b"pw", TEST, KeyPolicy::PerSession).unwrap();
        save_document(&v, &vdir.join("a.script"), b"precious").unwrap();
        assert!(matches!(create_vault(&vdir, b"pw", TEST, KeyPolicy::PerSession), Err(CryptError::VaultExists)));
        let reopened = open_vault(&vdir, b"pw", KeyPolicy::PerSession).unwrap();
        assert_eq!(&open_document(&reopened, &vdir.join("a.script")).unwrap()[..], b"precious");
        fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn vault_dir_is_owner_only() {
        // Was: created 0755 (listable by other local users).
        use std::os::unix::fs::PermissionsExt;
        let d = tmpdir();
        let vdir = d.join("vault");
        create_vault(&vdir, b"pw", TEST, KeyPolicy::PerSession).unwrap();
        assert_eq!(fs::metadata(&vdir).unwrap().permissions().mode() & 0o777, 0o700);
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_handed_over_key_opens_only_its_own_vault() {
        let (d, other) = (tmpdir().join("v"), tmpdir().join("v"));
        let parent = create_vault(&d, b"correct horse battery", TEST, KeyPolicy::PerSession).unwrap();
        let sealed = parent.encrypt_for(b"Salary forecast").unwrap();
        let key = parent.handoff_key().unwrap();
        let child = open_vault_with_key(&d, &key, parent.wrapped_master(), KeyPolicy::PerSession).unwrap();
        assert_eq!(&child.decrypt_held(&sealed).unwrap()[..], b"Salary forecast");
        // Another vault (a different folder, or one made again) refuses the key.
        let _ = create_vault(&other, b"correct horse battery", TEST, KeyPolicy::PerSession).unwrap();
        assert!(open_vault_with_key(&other, &key, parent.wrapped_master(), KeyPolicy::PerSession).is_err());
        let mut locked = parent;
        locked.lock();
        assert!(locked.handoff_key().is_err());
    }

    #[test]
    fn wrong_passphrase_fails_at_open_vault() {
        let d = tmpdir();
        let vdir = d.join("vault");
        create_vault(&vdir, b"right", TEST, KeyPolicy::PerSession).unwrap();
        assert!(matches!(open_vault(&vdir, b"wrong", KeyPolicy::PerSession), Err(CryptError::WrongPassphrase)));
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn tampered_meta_params_are_detected() {
        let d = tmpdir();
        let vdir = d.join("vault");
        create_vault(&vdir, b"pw", TEST, KeyPolicy::PerSession).unwrap();
        let mut raw = fs::read(meta_path(&vdir)).unwrap();
        let t_off = 9 + SALT_LEN + 4;
        raw[t_off..t_off + 4].copy_from_slice(&2u32.to_le_bytes()); // in-range but different
        fs::write(meta_path(&vdir), &raw).unwrap();
        assert!(matches!(open_vault(&vdir, b"pw", KeyPolicy::PerSession), Err(CryptError::WrongPassphrase)));
        raw[t_off..t_off + 4].copy_from_slice(&1_000_000u32.to_le_bytes()); // out of range
        fs::write(meta_path(&vdir), &raw).unwrap();
        assert!(matches!(open_vault(&vdir, b"pw", KeyPolicy::PerSession), Err(CryptError::BadParams)));
        fs::remove_dir_all(&d).ok();
    }
}
