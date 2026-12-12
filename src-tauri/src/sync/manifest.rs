use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

use crate::sync::crypto::{KdfParams, NONCE_LEN, SALT_LEN};
use crate::sync::SyncError;

pub const MANIFEST_FILENAME: &str = "vault.manifest.json";
pub const VAULT_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct EncryptionMeta {
    pub cipher: String,
    pub kdf: String,
    pub kdf_params: KdfParams,
    pub salt_b64: String,
    pub nonce_b64: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ChunkEntry {
    pub filename: String,
    pub size_bytes: usize,
    pub blake3: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct VaultManifest {
    pub version: u32,
    pub created_at_unix: i64,
    pub encrypted: bool,
    pub encryption: Option<EncryptionMeta>,
    pub total_bytes: usize,
    pub payload_blake3: String,
    pub chunks: Vec<ChunkEntry>,
}

pub fn build_encryption_meta(
    salt: &[u8; SALT_LEN],
    nonce: &[u8; NONCE_LEN],
    kdf_params: KdfParams,
) -> EncryptionMeta {
    EncryptionMeta {
        cipher: "aes-256-gcm".to_string(),
        kdf: "argon2id".to_string(),
        kdf_params,
        salt_b64: STANDARD.encode(salt),
        nonce_b64: STANDARD.encode(nonce),
    }
}

pub fn decode_encryption_params(
    meta: &EncryptionMeta,
) -> Result<([u8; SALT_LEN], [u8; NONCE_LEN], KdfParams), SyncError> {
    if meta.cipher != "aes-256-gcm" || meta.kdf != "argon2id" {
        return Err(SyncError::InvalidManifest(format!(
            "Unsupported encryption scheme: {}/{}",
            meta.cipher, meta.kdf
        )));
    }

    let salt_vec: Vec<u8> = STANDARD.decode(&meta.salt_b64).map_err(
        |e: base64::DecodeError| -> SyncError {
            SyncError::InvalidManifest(format!("Invalid salt base64: {e}"))
        },
    )?;
    let nonce_vec: Vec<u8> = STANDARD.decode(&meta.nonce_b64).map_err(
        |e: base64::DecodeError| -> SyncError {
            SyncError::InvalidManifest(format!("Invalid nonce base64: {e}"))
        },
    )?;

    let salt: [u8; SALT_LEN] =
        salt_vec.try_into().map_err(|_: Vec<u8>| -> SyncError {
            SyncError::InvalidManifest(format!("Expected {SALT_LEN}-byte salt"))
        })?;
    let nonce: [u8; NONCE_LEN] =
        nonce_vec.try_into().map_err(|_: Vec<u8>| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Expected {NONCE_LEN}-byte nonce"
            ))
        })?;

    Ok((salt, nonce, meta.kdf_params))
}

pub fn build_manifest(
    created_at_unix: i64,
    encryption: Option<EncryptionMeta>,
    payload: &[u8],
    chunks: &[(String, Vec<u8>)],
) -> VaultManifest {
    let payload_blake3: String = blake3::hash(payload).to_hex().to_string();
    let entries: Vec<ChunkEntry> = chunks
        .iter()
        .map(
            |(filename, data): &(String, Vec<u8>)| -> ChunkEntry {
                ChunkEntry {
                    filename: filename.clone(),
                    size_bytes: data.len(),
                    blake3: blake3::hash(data).to_hex().to_string(),
                }
            },
        )
        .collect();

    VaultManifest {
        version: VAULT_FORMAT_VERSION,
        created_at_unix,
        encrypted: encryption.is_some(),
        encryption,
        total_bytes: payload.len(),
        payload_blake3,
        chunks: entries,
    }
}

pub fn reassemble_and_verify(
    manifest: &VaultManifest,
    chunk_blobs: &[Vec<u8>],
) -> Result<Vec<u8>, SyncError> {
    if manifest.version != VAULT_FORMAT_VERSION {
        return Err(SyncError::InvalidManifest(format!(
            "Unsupported vault format version: {}",
            manifest.version
        )));
    }

    if manifest.chunks.len() != chunk_blobs.len() {
        return Err(SyncError::IntegrityFailure(format!(
            "Expected {} chunks, found {}",
            manifest.chunks.len(),
            chunk_blobs.len()
        )));
    }

    let mut payload: Vec<u8> = Vec::with_capacity(manifest.total_bytes);

    for (entry, bytes) in manifest.chunks.iter().zip(chunk_blobs.iter()) {
        if bytes.len() != entry.size_bytes {
            return Err(SyncError::IntegrityFailure(format!(
                "Chunk {} size mismatch: expected {}, got {}",
                entry.filename,
                entry.size_bytes,
                bytes.len()
            )));
        }

        let actual_hash: String = blake3::hash(bytes).to_hex().to_string();
        if actual_hash != entry.blake3 {
            return Err(SyncError::IntegrityFailure(format!(
                "Chunk {} checksum mismatch",
                entry.filename
            )));
        }

        payload.extend_from_slice(bytes);
    }

    if payload.len() != manifest.total_bytes {
        return Err(SyncError::IntegrityFailure(format!(
            "Total payload size mismatch: expected {}, got {}",
            manifest.total_bytes,
            payload.len()
        )));
    }

    let actual_payload_hash: String =
        blake3::hash(&payload).to_hex().to_string();
    if actual_payload_hash != manifest.payload_blake3 {
        return Err(SyncError::IntegrityFailure(
            "Reassembled vault payload checksum mismatch".to_string(),
        ));
    }

    Ok(payload)
}
