//! Per-file envelope encryption for Scriptorium.
//!
//! Every saved document is a standalone ciphertext blob. The scheme is deliberately boring —
//! audited RustCrypto primitives composed in a standard envelope pattern, no home-made crypto:
//!
//! * **KDF:** Argon2id derives a 32-byte *master key* (MK) from the passphrase and a salt. Cost
//!   parameters are stored in the header and are **bounded on both sides**: below the OWASP floor
//!   is refused, and so is anything above [`MAX_M_COST_KIB`] / [`MAX_T_COST`] — a tampered file
//!   cannot make the app freeze or exhaust memory trying to derive a key.
//! * **AEAD:** XChaCha20-Poly1305 (192-bit nonce, so random nonces are safe) everywhere.
//! * **Envelope:** each file gets a fresh random 32-byte *file key* (FK). The body is encrypted
//!   under FK; FK is wrapped under MK. Every file has an independent content key.
//! * **Binding:** the full header is AEAD associated data for the key-wrap, and header + wrapped
//!   key for the body. Changing any header byte makes decryption fail.
//! * **Key hierarchy:** a [`Vault`] derives a key-encryption key (KEK) from the passphrase and uses
//!   it to wrap a random master key (MK) that actually seals documents. Unwrapping MK is the
//!   passphrase check, so a typo is rejected *at unlock*; and [`Vault::change_passphrase`] re-wraps
//!   the same MK under a new passphrase without re-encrypting a single document.
//! * **Locking is real:** a locked vault holds no key at all; encrypting or decrypting returns
//!   [`CryptError::Locked`]. (An earlier draft zeroed the key in place and kept going, which made
//!   post-lock saves decryptable with an all-zero key. Regression-tested below.)
//!
//! Keys live in [`Zeroizing`] buffers and are wiped on drop.
//!
//! Scope: this is confidentiality **at rest**. Decryption necessarily produces plaintext in memory
//! for the editor to parse — it is not a defence against a malicious document (the sandbox is).

#![forbid(unsafe_code)]

pub mod handoff;
pub mod storage;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand_core::{OsRng, RngCore};
use zeroize::Zeroizing;

const MAGIC: &[u8; 6] = b"SCRIPT";
const FORMAT_VERSION: u8 = 1;
pub(crate) const SALT_LEN: usize = 16;
/// Length of the vault's master key, as [`Vault::handoff_key`] hands it over.
pub const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

/// OWASP's minimum Argon2id memory (19 MiB). Files declaring less are refused.
pub const MIN_M_COST_KIB: u32 = 19 * 1024;
/// Upper bound on memory a file may demand (1 GiB). Prevents memory-exhaustion by a crafted file.
pub const MAX_M_COST_KIB: u32 = 1024 * 1024;
/// Upper bound on passes. Prevents a crafted file from freezing the app for hours.
pub const MAX_T_COST: u32 = 10;
/// Upper bound on lanes.
pub const MAX_P_COST: u32 = 16;

/// Strong defaults: 64 MiB, 3 passes. Stored per file, so raising them later is safe.
pub const DEFAULT_PARAMS: KdfParams = KdfParams { m_cost_kib: 64 * 1024, t_cost: 3, p_cost: 1 };

/// Length of the wrapped-master-key blob stored in `vault.meta`: nonce ‖ wrapped MK ‖ tag.
pub const WRAPPED_MK_LEN: usize = NONCE_LEN + KEY_LEN + TAG_LEN;

/// Argon2id cost parameters, persisted in each file's header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KdfParams {
    /// Memory in KiB.
    pub m_cost_kib: u32,
    /// Iterations (time cost).
    pub t_cost: u32,
    /// Parallelism (lanes).
    pub p_cost: u32,
}

impl KdfParams {
    fn to_le(self) -> [u8; 12] {
        let mut b = [0u8; 12];
        b[..4].copy_from_slice(&self.m_cost_kib.to_le_bytes());
        b[4..8].copy_from_slice(&self.t_cost.to_le_bytes());
        b[8..].copy_from_slice(&self.p_cost.to_le_bytes());
        b
    }
    pub(crate) fn from_le(b: &[u8]) -> KdfParams {
        let rd = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
        KdfParams { m_cost_kib: rd(&b[0..]), t_cost: rd(&b[4..]), p_cost: rd(&b[8..]) }
    }
    /// Within the allowed window on both sides?
    pub fn check(self) -> Result<(), CryptError> {
        let ok = (MIN_M_COST_KIB..=MAX_M_COST_KIB).contains(&self.m_cost_kib)
            && (1..=MAX_T_COST).contains(&self.t_cost)
            && (1..=MAX_P_COST).contains(&self.p_cost);
        if ok {
            Ok(())
        } else {
            Err(CryptError::BadParams)
        }
    }
}

/// Whether the session holds the derived key, or the passphrase is required for every open.
///
/// This is advisory metadata for the caller: `PerOpen` means "drop the `Vault` after each use".
/// The crate does not run timers or prompt for anything itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPolicy {
    PerSession,
    PerOpen,
}

/// Decrypt failures are deliberately coarse: wrong passphrase, corruption and tampering all read
/// the same. Other variants describe states of the vault, not secrets.
#[derive(Debug, PartialEq, Eq)]
pub enum CryptError {
    /// Not a Scriptorium file, or a newer format version than this build understands.
    BadFormat,
    /// Wrong key, corrupted file, or tampering. One message for all three, on purpose.
    DecryptFailed,
    /// Argon2 parameters outside the allowed window (too weak, or a resource-exhaustion attempt).
    BadParams,
    /// The vault is locked; unlock it before encrypting or decrypting.
    Locked,
    /// The passphrase does not match this vault.
    WrongPassphrase,
    /// `create_vault` was called on a directory that already holds a vault.
    VaultExists,
    /// A filesystem operation failed.
    Io,
}

impl core::fmt::Display for CryptError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            CryptError::BadFormat => "not a Scriptorium document, or an unsupported version",
            CryptError::DecryptFailed => "could not decrypt (wrong key, or the file was changed)",
            CryptError::BadParams => "the file's key-derivation settings are out of range",
            CryptError::Locked => "the vault is locked",
            CryptError::WrongPassphrase => "that passphrase doesn't match this vault",
            CryptError::VaultExists => "a vault already exists here; refusing to overwrite it",
            CryptError::Io => "a file could not be read or written",
        })
    }
}
impl std::error::Error for CryptError {}

type SecretKey = Zeroizing<[u8; KEY_LEN]>;

fn derive_master_key(passphrase: &[u8], salt: &[u8], p: KdfParams) -> Result<SecretKey, CryptError> {
    p.check()?; // bounds BEFORE doing any work
    let params = Params::new(p.m_cost_kib, p.t_cost, p.p_cost, Some(KEY_LEN)).map_err(|_| CryptError::BadParams)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon.hash_password_into(passphrase, salt, key.as_mut_slice()).map_err(|_| CryptError::BadParams)?;
    Ok(key)
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

fn aead(key: &[u8; KEY_LEN]) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(key.into())
}

fn header_bytes(salt: &[u8; SALT_LEN], p: KdfParams) -> Vec<u8> {
    let mut h = Vec::with_capacity(6 + 1 + SALT_LEN + 12);
    h.extend_from_slice(MAGIC);
    h.push(FORMAT_VERSION);
    h.extend_from_slice(salt);
    h.extend_from_slice(&p.to_le());
    h
}

/// Encrypt `plaintext` under an already-derived master key. The single sealing path used by both
/// [`encrypt`] and [`Vault::encrypt_for`].
fn seal(mk: &[u8; KEY_LEN], salt: &[u8; SALT_LEN], params: KdfParams, plaintext: &[u8]) -> Result<Vec<u8>, CryptError> {
    let fk: SecretKey = Zeroizing::new(random_bytes::<KEY_LEN>());
    let header = header_bytes(salt, params);

    let wrap_nonce: [u8; NONCE_LEN] = random_bytes();
    let wrapped_fk =
        aead(mk).encrypt(XNonce::from_slice(&wrap_nonce), Payload { msg: fk.as_slice(), aad: &header }).map_err(|_| CryptError::DecryptFailed)?;

    let body_nonce: [u8; NONCE_LEN] = random_bytes();
    let mut body_aad = header.clone();
    body_aad.extend_from_slice(&wrap_nonce);
    body_aad.extend_from_slice(&wrapped_fk);
    let ciphertext =
        aead(&fk).encrypt(XNonce::from_slice(&body_nonce), Payload { msg: plaintext, aad: &body_aad }).map_err(|_| CryptError::DecryptFailed)?;

    let mut out = header;
    out.extend_from_slice(&wrap_nonce);
    out.extend_from_slice(&wrapped_fk);
    out.extend_from_slice(&body_nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Encrypt `plaintext` into a self-contained blob under `passphrase` (fresh salt). The `PerOpen`
/// path, independent of any vault.
pub fn encrypt(passphrase: &[u8], plaintext: &[u8], params: KdfParams) -> Result<Vec<u8>, CryptError> {
    let salt: [u8; SALT_LEN] = random_bytes();
    let mk = derive_master_key(passphrase, &salt, params)?;
    seal(&mk, &salt, params, plaintext)
}

struct Parsed<'a> {
    salt: [u8; SALT_LEN],
    params: KdfParams,
    header: Vec<u8>,
    wrap_nonce: &'a [u8],
    wrapped_fk: &'a [u8],
    body_nonce: &'a [u8],
    ciphertext: &'a [u8],
}

fn parse(blob: &[u8]) -> Result<Parsed<'_>, CryptError> {
    let min = 6 + 1 + SALT_LEN + 12 + NONCE_LEN + (KEY_LEN + TAG_LEN) + NONCE_LEN + TAG_LEN;
    if blob.len() < min || &blob[..6] != MAGIC {
        return Err(CryptError::BadFormat);
    }
    let mut o = 6;
    if blob[o] != FORMAT_VERSION {
        return Err(CryptError::BadFormat);
    }
    o += 1;
    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&blob[o..o + SALT_LEN]);
    o += SALT_LEN;
    let params = KdfParams::from_le(&blob[o..o + 12]);
    o += 12;
    let header = header_bytes(&salt, params);
    let wrap_nonce = &blob[o..o + NONCE_LEN];
    o += NONCE_LEN;
    let wrapped_fk = &blob[o..o + KEY_LEN + TAG_LEN];
    o += KEY_LEN + TAG_LEN;
    let body_nonce = &blob[o..o + NONCE_LEN];
    o += NONCE_LEN;
    Ok(Parsed { salt, params, header, wrap_nonce, wrapped_fk, body_nonce, ciphertext: &blob[o..] })
}

fn open_with_master(mk: &[u8; KEY_LEN], p: &Parsed<'_>) -> Result<Zeroizing<Vec<u8>>, CryptError> {
    // Unwrap FK. The decrypted Vec is wrapped immediately so it is wiped on drop.
    let fk_vec = Zeroizing::new(
        aead(mk).decrypt(XNonce::from_slice(p.wrap_nonce), Payload { msg: p.wrapped_fk, aad: &p.header }).map_err(|_| CryptError::DecryptFailed)?,
    );
    if fk_vec.len() != KEY_LEN {
        return Err(CryptError::DecryptFailed);
    }
    let mut fk: SecretKey = Zeroizing::new([0u8; KEY_LEN]);
    fk.copy_from_slice(&fk_vec);

    let mut body_aad = p.header.clone();
    body_aad.extend_from_slice(p.wrap_nonce);
    body_aad.extend_from_slice(p.wrapped_fk);
    let pt =
        aead(&fk).decrypt(XNonce::from_slice(p.body_nonce), Payload { msg: p.ciphertext, aad: &body_aad }).map_err(|_| CryptError::DecryptFailed)?;
    Ok(Zeroizing::new(pt))
}

/// Decrypt a blob with the passphrase directly (the `PerOpen` path).
pub fn decrypt(passphrase: &[u8], blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptError> {
    let p = parse(blob)?;
    let mk = derive_master_key(passphrase, &p.salt, p.params)?;
    open_with_master(&mk, &p)
}

/// AAD binding the wrapped master key to the vault salt and parameters it was wrapped under, so an
/// attacker cannot splice a wrapped MK from one `vault.meta` onto a different salt/params.
fn wrap_aad(salt: &[u8; SALT_LEN], params: KdfParams) -> Vec<u8> {
    let mut a = b"SCRVAULTKEY".to_vec();
    a.extend_from_slice(salt);
    a.extend_from_slice(&params.to_le());
    a
}

/// Wrap a master key under a passphrase-derived key-encryption key (KEK).
fn wrap_master(kek: &[u8; KEY_LEN], mk: &[u8; KEY_LEN], salt: &[u8; SALT_LEN], params: KdfParams) -> Result<Vec<u8>, CryptError> {
    let nonce: [u8; NONCE_LEN] = random_bytes();
    let ct =
        aead(kek).encrypt(XNonce::from_slice(&nonce), Payload { msg: mk, aad: &wrap_aad(salt, params) }).map_err(|_| CryptError::DecryptFailed)?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&ct);
    Ok(out)
}

/// A session key store for one vault.
///
/// Key hierarchy: the passphrase derives a **key-encryption key** (KEK) via Argon2id; the KEK wraps
/// a random **master key** (MK) that is generated once and never changes; MK is what seals every
/// document. `vault.meta` stores only the wrapped MK (plus salt and params). Two consequences:
///
/// * Unwrapping MK *is* the passphrase check — a wrong passphrase derives a wrong KEK and the AEAD
///   unwrap fails. No separate verifier is needed.
/// * [`change_passphrase`](Vault::change_passphrase) re-wraps the same MK under a new KEK and
///   rewrites `vault.meta` alone. Documents are never touched, so it is instant and crash-safe: a
///   failed rewrite leaves the old `vault.meta`, and the old passphrase still works.
pub struct Vault {
    /// Random master key, held while unlocked. `None` when locked (dropping it wipes it).
    master_key: Option<SecretKey>,
    /// MK wrapped under the current passphrase's KEK — what `vault.meta` persists.
    wrapped_mk: Vec<u8>,
    salt: [u8; SALT_LEN],
    params: KdfParams,
    policy: KeyPolicy,
}

impl Vault {
    /// Create a new vault: generate a random master key and wrap it under the passphrase.
    pub fn create(passphrase: &[u8], params: KdfParams, policy: KeyPolicy) -> Result<Vault, CryptError> {
        let salt: [u8; SALT_LEN] = random_bytes();
        let kek = derive_master_key(passphrase, &salt, params)?;
        let master_key: SecretKey = Zeroizing::new(random_bytes::<KEY_LEN>());
        let wrapped_mk = wrap_master(&kek, &master_key, &salt, params)?;
        Ok(Vault { master_key: Some(master_key), wrapped_mk, salt, params, policy })
    }

    /// Re-open a vault from its stored `salt`, `params` and `wrapped_mk`. A wrong passphrase fails
    /// here (the MK unwrap fails) before any document is touched.
    pub fn unlock(passphrase: &[u8], salt: [u8; SALT_LEN], params: KdfParams, wrapped_mk: &[u8], policy: KeyPolicy) -> Result<Vault, CryptError> {
        if wrapped_mk.len() != WRAPPED_MK_LEN {
            return Err(CryptError::BadFormat);
        }
        let kek = derive_master_key(passphrase, &salt, params)?;
        let (nonce, ct) = wrapped_mk.split_at(NONCE_LEN);
        let mk_vec = Zeroizing::new(
            aead(&kek)
                .decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad: &wrap_aad(&salt, params) })
                .map_err(|_| CryptError::WrongPassphrase)?,
        );
        if mk_vec.len() != KEY_LEN {
            return Err(CryptError::WrongPassphrase);
        }
        let mut mk: SecretKey = Zeroizing::new([0u8; KEY_LEN]);
        mk.copy_from_slice(&mk_vec);
        Ok(Vault { master_key: Some(mk), wrapped_mk: wrapped_mk.to_vec(), salt, params, policy })
    }

    /// The wrapped master key to persist in `vault.meta`. Changes after `change_passphrase`.
    pub fn wrapped_master(&self) -> &[u8] {
        &self.wrapped_mk
    }

    /// Change the passphrase: re-wrap the (unchanged) master key under a new passphrase and a fresh
    /// salt. Must be unlocked. The caller then rewrites `vault.meta` with the new [`salt`](Vault::salt)
    /// and [`wrapped_master`](Vault::wrapped_master); documents are not re-encrypted. Argon2
    /// parameters are kept.
    pub fn change_passphrase(&mut self, new_passphrase: &[u8]) -> Result<(), CryptError> {
        let mk = self.master_key.as_ref().ok_or(CryptError::Locked)?;
        let new_salt: [u8; SALT_LEN] = random_bytes();
        let new_kek = derive_master_key(new_passphrase, &new_salt, self.params)?;
        let new_wrapped = wrap_master(&new_kek, mk, &new_salt, self.params)?;
        self.salt = new_salt;
        self.wrapped_mk = new_wrapped;
        Ok(())
    }

    pub fn salt(&self) -> [u8; SALT_LEN] {
        self.salt
    }
    pub fn params(&self) -> KdfParams {
        self.params
    }
    pub fn policy(&self) -> KeyPolicy {
        self.policy
    }
    pub fn is_locked(&self) -> bool {
        self.master_key.is_none()
    }

    /// Encrypt a document under the vault's master key. Refuses when locked.
    pub fn encrypt_for(&self, plaintext: &[u8]) -> Result<Vec<u8>, CryptError> {
        let mk = self.master_key.as_ref().ok_or(CryptError::Locked)?;
        seal(mk, &self.salt, self.params, plaintext)
    }

    /// Decrypt a document with the held master key. Refuses when locked.
    pub fn decrypt_held(&self, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptError> {
        let mk = self.master_key.as_ref().ok_or(CryptError::Locked)?;
        open_with_master(mk, &parse(blob)?)
    }

    /// A copy of the held master key, to hand to another Vellarium program this one starts (the
    /// word processor and the spreadsheet share one vault and one unlock; see [`handoff`]). The copy
    /// is wiped when dropped. Fails when locked.
    pub fn handoff_key(&self) -> Result<Zeroizing<[u8; KEY_LEN]>, CryptError> {
        let mk = self.master_key.as_ref().ok_or(CryptError::Locked)?;
        Ok(Zeroizing::new(**mk))
    }

    /// An unlocked vault from a master key handed over by the Vellarium program that started this
    /// one, and the vault's stored `salt`, `params` and `wrapped_mk`. No passphrase is involved:
    /// the caller vouches for the key (it came down a pipe from the parent process).
    pub fn from_handoff(
        key: &[u8; KEY_LEN],
        salt: [u8; SALT_LEN],
        params: KdfParams,
        wrapped_mk: &[u8],
        policy: KeyPolicy,
    ) -> Result<Vault, CryptError> {
        if wrapped_mk.len() != WRAPPED_MK_LEN {
            return Err(CryptError::BadFormat);
        }
        params.check()?;
        Ok(Vault { master_key: Some(Zeroizing::new(*key)), wrapped_mk: wrapped_mk.to_vec(), salt, params, policy })
    }

    /// Drop (and thereby wipe) the held key. The vault must be unlocked again to be used.
    pub fn lock(&mut self) {
        self.master_key = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The floor is the OWASP minimum; tests use it with one pass to stay fast.
    const TEST: KdfParams = KdfParams { m_cost_kib: MIN_M_COST_KIB, t_cost: 1, p_cost: 1 };

    #[test]
    fn round_trip() {
        let msg = b"The quick brown fox. \x00\x01\x02 end.";
        let blob = encrypt(b"correct horse battery staple", msg, TEST).unwrap();
        assert_eq!(&decrypt(b"correct horse battery staple", &blob).unwrap()[..], msg);
    }

    #[test]
    fn wrong_passphrase_fails() {
        let blob = encrypt(b"right", b"secret notes", TEST).unwrap();
        assert_eq!(decrypt(b"wrong", &blob), Err(CryptError::DecryptFailed));
    }

    #[test]
    fn tamper_body_fails() {
        let mut blob = encrypt(b"pw", b"integrity matters", TEST).unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 0x01;
        assert_eq!(decrypt(b"pw", &blob), Err(CryptError::DecryptFailed));
    }

    #[test]
    fn tamper_header_fails() {
        let mut blob = encrypt(b"pw", b"bind the header", TEST).unwrap();
        blob[6 + 1 + 3] ^= 0x55; // a salt byte: derives a different key → AEAD fails
        assert_eq!(decrypt(b"pw", &blob), Err(CryptError::DecryptFailed));
    }

    #[test]
    fn not_our_format() {
        assert_eq!(decrypt(b"pw", b"PK\x03\x04 this is a zip"), Err(CryptError::BadFormat));
    }

    #[test]
    fn nonces_and_keys_differ_each_encrypt() {
        assert_ne!(encrypt(b"pw", b"same", TEST).unwrap(), encrypt(b"pw", b"same", TEST).unwrap());
    }

    #[test]
    fn vault_session_round_trip() {
        let v = Vault::create(b"vault-pass", TEST, KeyPolicy::PerSession).unwrap();
        let wrapped = v.wrapped_master().to_vec();
        let a = v.encrypt_for(b"document one").unwrap();
        let b = v.encrypt_for(b"document two").unwrap();
        assert_eq!(&v.decrypt_held(&a).unwrap()[..], b"document one");
        assert_eq!(&v.decrypt_held(&b).unwrap()[..], b"document two");
        let v2 = Vault::unlock(b"vault-pass", v.salt(), v.params(), &wrapped, KeyPolicy::PerSession).unwrap();
        assert_eq!(&v2.decrypt_held(&a).unwrap()[..], b"document one");
    }

    #[test]
    fn change_passphrase_keeps_documents_and_swaps_the_key() {
        let mut v = Vault::create(b"old-pass", TEST, KeyPolicy::PerSession).unwrap();
        let doc = v.encrypt_for(b"written under the old passphrase").unwrap();

        v.change_passphrase(b"new-pass").unwrap();
        let (salt, wrapped) = (v.salt(), v.wrapped_master().to_vec());

        // The document — never re-encrypted — still opens on the same live vault.
        assert_eq!(&v.decrypt_held(&doc).unwrap()[..], b"written under the old passphrase");
        // The new passphrase opens a fresh unlock; the old one no longer does.
        let reopened = Vault::unlock(b"new-pass", salt, v.params(), &wrapped, KeyPolicy::PerSession).unwrap();
        assert_eq!(&reopened.decrypt_held(&doc).unwrap()[..], b"written under the old passphrase");
        assert!(matches!(Vault::unlock(b"old-pass", salt, v.params(), &wrapped, KeyPolicy::PerSession), Err(CryptError::WrongPassphrase)));
    }

    #[test]
    fn change_passphrase_requires_unlocked() {
        let mut v = Vault::create(b"pw", TEST, KeyPolicy::PerSession).unwrap();
        v.lock();
        assert_eq!(v.change_passphrase(b"new"), Err(CryptError::Locked));
    }

    // ---- regression tests for bugs found in the self-audit ----

    #[test]
    fn locked_vault_refuses_to_encrypt() {
        // Was: encrypt_for kept working after lock() with an all-zero key.
        let mut v = Vault::create(b"pw", TEST, KeyPolicy::PerSession).unwrap();
        v.lock();
        assert!(v.is_locked());
        assert_eq!(v.encrypt_for(b"after lock"), Err(CryptError::Locked));
    }

    #[test]
    fn locked_vault_refuses_to_decrypt() {
        let mut v = Vault::create(b"pw", TEST, KeyPolicy::PerSession).unwrap();
        let blob = v.encrypt_for(b"x").unwrap();
        v.lock();
        assert_eq!(v.decrypt_held(&blob), Err(CryptError::Locked));
    }

    #[test]
    fn mistyped_passphrase_rejected_at_unlock() {
        // Was: a typo "unlocked" fine and new saves went under the typo key.
        let v = Vault::create(b"right", TEST, KeyPolicy::PerSession).unwrap();
        let w = v.wrapped_master().to_vec();
        let r = Vault::unlock(b"rigth", v.salt(), v.params(), &w, KeyPolicy::PerSession);
        assert!(matches!(r, Err(CryptError::WrongPassphrase)));
    }

    #[test]
    fn wrapped_key_binds_params() {
        let v = Vault::create(b"pw", TEST, KeyPolicy::PerSession).unwrap();
        let w = v.wrapped_master().to_vec();
        let tweaked = KdfParams { t_cost: 2, ..TEST }; // attacker edits the stored params
        let r = Vault::unlock(b"pw", v.salt(), tweaked, &w, KeyPolicy::PerSession);
        assert!(matches!(r, Err(CryptError::WrongPassphrase)));
    }

    #[test]
    fn params_bounded_on_both_sides() {
        // Was: no upper bound — a crafted header could demand 1,000,000 passes or 4 GiB.
        let cases = [
            KdfParams { m_cost_kib: 64, t_cost: 1, p_cost: 1 },                     // too weak
            KdfParams { m_cost_kib: 4 * 1024 * 1024, t_cost: 1, p_cost: 1 },        // 4 GiB
            KdfParams { m_cost_kib: MIN_M_COST_KIB, t_cost: 1_000_000, p_cost: 1 }, // hours
            KdfParams { m_cost_kib: MIN_M_COST_KIB, t_cost: 1, p_cost: 0 },
        ];
        for p in cases {
            assert_eq!(p.check(), Err(CryptError::BadParams), "{p:?} must be refused");
            assert_eq!(encrypt(b"pw", b"x", p), Err(CryptError::BadParams));
        }
        assert!(DEFAULT_PARAMS.check().is_ok());
    }

    #[test]
    fn crafted_file_with_huge_cost_is_refused_fast() {
        // A real blob whose header is edited to demand 1,000,000 passes must fail immediately,
        // not freeze. (If the guard regresses, this test hangs — which is the bug.)
        let mut blob = encrypt(b"pw", b"x", TEST).unwrap();
        let t_off = 6 + 1 + SALT_LEN + 4;
        blob[t_off..t_off + 4].copy_from_slice(&1_000_000u32.to_le_bytes());
        let started = std::time::Instant::now();
        assert_eq!(decrypt(b"pw", &blob), Err(CryptError::BadParams));
        assert!(started.elapsed().as_millis() < 500);
    }
}
