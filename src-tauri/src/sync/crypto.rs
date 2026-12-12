use aes_gcm::aead::{Aead, KeyInit, Nonce, Payload};
use aes_gcm::{Aes256Gcm, Key};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::sync::SyncError;

pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;
pub const VAULT_AAD: &[u8] = b"mwaune-vault-v1";

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_cost_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            m_cost_kib: 65_536, // 64 MiB
            t_cost: 3,
            p_cost: 1,
        }
    }
}

pub fn generate_salt() -> Result<[u8; SALT_LEN], SyncError> {
    let mut salt: [u8; SALT_LEN] = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|e: getrandom::Error| -> SyncError {
        SyncError::Crypto(format!("OS RNG failed for salt: {e}"))
    })?;
    Ok(salt)
}

pub fn generate_nonce() -> Result<[u8; NONCE_LEN], SyncError> {
    let mut nonce: [u8; NONCE_LEN] = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(
        |e: getrandom::Error| -> SyncError {
            SyncError::Crypto(format!("OS RNG failed for nonce: {e}"))
        },
    )?;
    Ok(nonce)
}

pub fn derive_key(
    password: &str,
    salt: &[u8; SALT_LEN],
    kdf: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>, SyncError> {
    if password.is_empty() {
        return Err(SyncError::MissingSecret(
            "Encryption password cannot be empty".to_string(),
        ));
    }

    let params: Params = Params::new(
        kdf.m_cost_kib,
        kdf.t_cost,
        kdf.p_cost,
        Some(KEY_LEN),
    )
    .map_err(|e: argon2::Error| -> SyncError {
        SyncError::Crypto(format!("Invalid Argon2id parameters: {e}"))
    })?;

    let argon2: Argon2<'_> =
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params);

    let mut key: Zeroizing<[u8; KEY_LEN]> = Zeroizing::new([0u8; KEY_LEN]);
    argon2
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e: argon2::Error| -> SyncError {
            SyncError::Crypto(format!("Argon2id derivation failed: {e}"))
        })?;

    Ok(key)
}

pub fn encrypt_payload(
    plaintext: &[u8],
    password: &str,
    salt: &[u8; SALT_LEN],
    nonce_bytes: &[u8; NONCE_LEN],
    kdf: KdfParams,
) -> Result<Vec<u8>, SyncError> {
    let key_bytes: Zeroizing<[u8; KEY_LEN]> = derive_key(password, salt, kdf)?;
    let key: Key<Aes256Gcm> = Key::<Aes256Gcm>::from(*key_bytes);
    let cipher: Aes256Gcm = Aes256Gcm::new(&key);
    let nonce: Nonce<Aes256Gcm> = (*nonce_bytes).into();

    let payload: Payload<'_, '_> = Payload {
        msg: plaintext,
        aad: VAULT_AAD,
    };

    cipher
        .encrypt(&nonce, payload)
        .map_err(|_: aes_gcm::Error| -> SyncError {
            SyncError::Crypto("AES-256-GCM encryption failed".to_string())
        })
}

pub fn decrypt_payload(
    ciphertext: &[u8],
    password: &str,
    salt: &[u8; SALT_LEN],
    nonce_bytes: &[u8; NONCE_LEN],
    kdf: KdfParams,
) -> Result<Vec<u8>, SyncError> {
    let key_bytes: Zeroizing<[u8; KEY_LEN]> = derive_key(password, salt, kdf)?;
    let key: Key<Aes256Gcm> = Key::<Aes256Gcm>::from(*key_bytes);
    let cipher: Aes256Gcm = Aes256Gcm::new(&key);
    let nonce: Nonce<Aes256Gcm> = (*nonce_bytes).into();

    let payload: Payload<'_, '_> = Payload {
        msg: ciphertext,
        aad: VAULT_AAD,
    };

    cipher
        .decrypt(&nonce, payload)
        .map_err(|_: aes_gcm::Error| -> SyncError {
            SyncError::DecryptionFailed(
                "Wrong password or corrupted vault archive".to_string(),
            )
        })
}
