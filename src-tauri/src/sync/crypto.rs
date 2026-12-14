use std::fs::File;
use std::io::Read;
use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit, Nonce, Payload};
use aes_gcm::{Aes256Gcm, Key};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::sync::SyncError;

pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;
pub const GCM_TAG_LEN: usize = 16;

pub const VAULT_AAD: &[u8] = b"mwaune-vault-v1";
pub const DEK_WRAP_AAD: &[u8] = b"mwaune-dek-wrap-v2";
pub const STATE_AAD: &[u8] = b"mwaune-state-v2";

const CTX_OBJ_ID: &str = "mwaune-v2-object-id";
const CTX_OBJ_ENC: &str = "mwaune-v2-object-enc";
const CTX_STATE_ENC: &str = "mwaune-v2-state-enc";
const HASH_READ_BUF_BYTES: usize = 64 * 1024;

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

pub struct VaultKeys {
    pub obj_id_key: Zeroizing<[u8; KEY_LEN]>,
    pub obj_enc_key: Zeroizing<[u8; KEY_LEN]>,
    pub state_enc_key: Zeroizing<[u8; KEY_LEN]>,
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

pub fn generate_dek() -> Result<Zeroizing<[u8; KEY_LEN]>, SyncError> {
    let mut dek: Zeroizing<[u8; KEY_LEN]> = Zeroizing::new([0u8; KEY_LEN]);
    getrandom::fill(dek.as_mut()).map_err(
        |e: getrandom::Error| -> SyncError {
            SyncError::Crypto(format!("OS RNG failed for DEK: {e}"))
        },
    )?;
    Ok(dek)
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

pub fn derive_vault_keys(dek: &[u8; KEY_LEN]) -> VaultKeys {
    VaultKeys {
        obj_id_key: Zeroizing::new(blake3::derive_key(CTX_OBJ_ID, dek)),
        obj_enc_key: Zeroizing::new(blake3::derive_key(CTX_OBJ_ENC, dek)),
        state_enc_key: Zeroizing::new(blake3::derive_key(CTX_STATE_ENC, dek)),
    }
}

pub fn encrypt_with_key(
    plaintext: &[u8],
    key_bytes: &[u8; KEY_LEN],
    nonce_bytes: &[u8; NONCE_LEN],
    aad: &[u8],
) -> Result<Vec<u8>, SyncError> {
    let key: Key<Aes256Gcm> = Key::<Aes256Gcm>::from(*key_bytes);
    let cipher: Aes256Gcm = Aes256Gcm::new(&key);
    let nonce: Nonce<Aes256Gcm> = (*nonce_bytes).into();

    let payload: Payload<'_, '_> = Payload {
        msg: plaintext,
        aad,
    };

    cipher
        .encrypt(&nonce, payload)
        .map_err(|_: aes_gcm::Error| -> SyncError {
            SyncError::Crypto("AES-256-GCM encryption failed".to_string())
        })
}

pub fn decrypt_with_key(
    ciphertext: &[u8],
    key_bytes: &[u8; KEY_LEN],
    nonce_bytes: &[u8; NONCE_LEN],
    aad: &[u8],
) -> Result<Vec<u8>, SyncError> {
    let key: Key<Aes256Gcm> = Key::<Aes256Gcm>::from(*key_bytes);
    let cipher: Aes256Gcm = Aes256Gcm::new(&key);
    let nonce: Nonce<Aes256Gcm> = (*nonce_bytes).into();

    let payload: Payload<'_, '_> = Payload {
        msg: ciphertext,
        aad,
    };

    cipher
        .decrypt(&nonce, payload)
        .map_err(|_: aes_gcm::Error| -> SyncError {
            SyncError::DecryptionFailed(
                "Wrong password or corrupted vault data".to_string(),
            )
        })
}

pub fn seal_blob(
    plaintext: &[u8],
    key_bytes: &[u8; KEY_LEN],
    aad: &[u8],
) -> Result<Vec<u8>, SyncError> {
    let nonce: [u8; NONCE_LEN] = generate_nonce()?;
    let ciphertext: Vec<u8> =
        encrypt_with_key(plaintext, key_bytes, &nonce, aad)?;

    let mut out: Vec<u8> = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn open_blob(
    blob: &[u8],
    key_bytes: &[u8; KEY_LEN],
    aad: &[u8],
) -> Result<Vec<u8>, SyncError> {
    if blob.len() < NONCE_LEN + GCM_TAG_LEN {
        return Err(SyncError::DecryptionFailed(
            "Truncated encrypted vault blob".to_string(),
        ));
    }

    let nonce: [u8; NONCE_LEN] = blob[..NONCE_LEN].try_into().map_err(
        |_: std::array::TryFromSliceError| -> SyncError {
            SyncError::DecryptionFailed("Invalid blob nonce".to_string())
        },
    )?;

    decrypt_with_key(&blob[NONCE_LEN..], key_bytes, &nonce, aad)
}

pub fn wrap_dek(
    dek: &[u8; KEY_LEN],
    password: &str,
    salt: &[u8; SALT_LEN],
    wrap_nonce: &[u8; NONCE_LEN],
    kdf: KdfParams,
) -> Result<Vec<u8>, SyncError> {
    let kek: Zeroizing<[u8; KEY_LEN]> = derive_key(password, salt, kdf)?;
    encrypt_with_key(dek, &kek, wrap_nonce, DEK_WRAP_AAD)
}

pub fn unwrap_dek(
    wrapped_dek: &[u8],
    password: &str,
    salt: &[u8; SALT_LEN],
    wrap_nonce: &[u8; NONCE_LEN],
    kdf: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>, SyncError> {
    let kek: Zeroizing<[u8; KEY_LEN]> = derive_key(password, salt, kdf)?;
    let raw: Vec<u8> =
        decrypt_with_key(wrapped_dek, &kek, wrap_nonce, DEK_WRAP_AAD)?;
    let arr: [u8; KEY_LEN] =
        raw.try_into().map_err(|_: Vec<u8>| -> SyncError {
            SyncError::DecryptionFailed(
                "Unwrapped DEK has invalid length".to_string(),
            )
        })?;
    Ok(Zeroizing::new(arr))
}

pub fn object_chunk_aad(
    object_id: &str,
    chunk_idx: usize,
    chunk_count: usize,
) -> Vec<u8> {
    format!("mwaune-obj-v2:{object_id}:{chunk_idx}/{chunk_count}").into_bytes()
}

pub fn hash_file_object_id(
    path: &Path,
    obj_id_key: Option<&[u8; KEY_LEN]>,
) -> Result<String, SyncError> {
    let mut file: File =
        File::open(path).map_err(|e: std::io::Error| -> SyncError {
            SyncError::Archive(format!(
                "Failed opening {}: {e}",
                path.display()
            ))
        })?;

    let mut hasher: blake3::Hasher = match obj_id_key {
        | Some(key) => blake3::Hasher::new_keyed(key),
        | None => blake3::Hasher::new(),
    };

    let mut buf: Vec<u8> = vec![0u8; HASH_READ_BUF_BYTES];
    loop {
        let read_len: usize =
            file.read(&mut buf)
                .map_err(|e: std::io::Error| -> SyncError {
                    SyncError::Archive(format!(
                        "Failed reading {}: {e}",
                        path.display()
                    ))
                })?;
        if read_len == 0 {
            break;
        }
        let _: &mut blake3::Hasher = hasher.update(&buf[..read_len]);
    }

    Ok(hasher.finalize().to_hex().to_string())
}

// ---------- V1 helpers ----------

pub fn encrypt_payload(
    plaintext: &[u8],
    password: &str,
    salt: &[u8; SALT_LEN],
    nonce_bytes: &[u8; NONCE_LEN],
    kdf: KdfParams,
) -> Result<Vec<u8>, SyncError> {
    let key_bytes: Zeroizing<[u8; KEY_LEN]> = derive_key(password, salt, kdf)?;
    encrypt_with_key(plaintext, &key_bytes, nonce_bytes, VAULT_AAD)
}

pub fn decrypt_payload(
    ciphertext: &[u8],
    password: &str,
    salt: &[u8; SALT_LEN],
    nonce_bytes: &[u8; NONCE_LEN],
    kdf: KdfParams,
) -> Result<Vec<u8>, SyncError> {
    let key_bytes: Zeroizing<[u8; KEY_LEN]> = derive_key(password, salt, kdf)?;
    decrypt_with_key(ciphertext, &key_bytes, nonce_bytes, VAULT_AAD)
}
