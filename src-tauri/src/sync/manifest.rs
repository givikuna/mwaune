use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

use crate::sync::crypto::{KdfParams, NONCE_LEN, SALT_LEN};
use crate::sync::SyncError;

pub const MANIFEST_FILENAME: &str = "vault.manifest.json";
pub const VAULT_FORMAT_VERSION_V1: u32 = 1;
pub const VAULT_FORMAT_VERSION_V2: u32 = 2;

pub const STATE_FILENAME_ENC: &str = "state.enc";
pub const STATE_FILENAME_PLAIN: &str = "state.zst";
pub const OBJECTS_DIR_NAME: &str = "objects";
pub const STATE_INDEX_FILENAME: &str = "index.json";

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ChunkEntry {
    pub filename: String,
    pub size_bytes: usize,
    pub blake3: String,
}

// ---------- V1 ----------

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct EncryptionMeta {
    pub cipher: String,
    pub kdf: String,
    pub kdf_params: KdfParams,
    pub salt_b64: String,
    pub nonce_b64: String,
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

// ---------- V2 ----------

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct VaultEncryptionV2 {
    pub cipher: String,
    pub kdf: String,
    pub kdf_params: KdfParams,
    pub salt_b64: String,
    pub wrap_nonce_b64: String,
    pub wrapped_dek_b64: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct StateEntry {
    pub filename: String,
    pub size_bytes: usize,
    pub blake3: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct VaultManifestV2 {
    pub version: u32,
    pub created_at_unix: i64,
    pub encrypted: bool,
    pub encryption: Option<VaultEncryptionV2>,
    pub state: StateEntry,
    pub object_count: usize,
    pub total_bytes: usize,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct IndexedObject {
    pub rel_path: String,
    pub object_id: String,
    pub plain_size: u64,
    pub chunks: Vec<ChunkEntry>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct VaultStateIndex {
    pub version: u32,
    pub state_fingerprint: String,
    pub objects: Vec<IndexedObject>,
}

#[derive(Debug, Clone)]
pub enum AnyVaultManifest {
    V1(VaultManifest),
    V2(VaultManifestV2),
}

pub fn parse_any_manifest(raw: &str) -> Result<AnyVaultManifest, SyncError> {
    let val: serde_json::Value = serde_json::from_str(raw).map_err(
        |e: serde_json::Error| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Malformed {MANIFEST_FILENAME}: {e}"
            ))
        },
    )?;

    let version: u64 = val
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| -> SyncError {
        SyncError::InvalidManifest(
            "Missing or invalid vault format version".to_string(),
        )
    })?;

    match version {
        | 1 => {
            let m: VaultManifest = serde_json::from_str(raw).map_err(
                |e: serde_json::Error| -> SyncError {
                    SyncError::InvalidManifest(format!(
                        "Invalid v1 manifest: {e}"
                    ))
                },
            )?;
            Ok(AnyVaultManifest::V1(m))
        },
        | 2 => {
            let m: VaultManifestV2 = serde_json::from_str(raw).map_err(
                |e: serde_json::Error| -> SyncError {
                    SyncError::InvalidManifest(format!(
                        "Invalid v2 manifest: {e}"
                    ))
                },
            )?;
            Ok(AnyVaultManifest::V2(m))
        },
        | other => Err(SyncError::InvalidManifest(format!(
            "Unsupported vault format version: {other}"
        ))),
    }
}

pub fn is_safe_chunk_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
}

pub fn verify_blob_checksum(
    bytes: &[u8],
    expected_size: usize,
    expected_blake3: &str,
    label: &str,
) -> Result<(), SyncError> {
    if bytes.len() != expected_size {
        return Err(SyncError::IntegrityFailure(format!(
            "{label} size mismatch: expected {expected_size}, got {}",
            bytes.len()
        )));
    }

    let actual_hash: String = blake3::hash(bytes).to_hex().to_string();
    if actual_hash != expected_blake3 {
        return Err(SyncError::IntegrityFailure(format!(
            "{label} checksum mismatch"
        )));
    }

    Ok(())
}

pub fn build_encryption_v2(
    salt: &[u8; SALT_LEN],
    wrap_nonce: &[u8; NONCE_LEN],
    wrapped_dek: &[u8],
    kdf_params: KdfParams,
) -> VaultEncryptionV2 {
    VaultEncryptionV2 {
        cipher: "aes-256-gcm".to_string(),
        kdf: "argon2id".to_string(),
        kdf_params,
        salt_b64: STANDARD.encode(salt),
        wrap_nonce_b64: STANDARD.encode(wrap_nonce),
        wrapped_dek_b64: STANDARD.encode(wrapped_dek),
    }
}

pub fn decode_encryption_v2(
    meta: &VaultEncryptionV2,
) -> Result<
    (
        [u8; SALT_LEN],
        [u8; NONCE_LEN],
        Vec<u8>,
        KdfParams,
    ),
    SyncError,
> {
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
    let nonce_vec: Vec<u8> = STANDARD.decode(&meta.wrap_nonce_b64).map_err(
        |e: base64::DecodeError| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Invalid wrap_nonce base64: {e}"
            ))
        },
    )?;
    let wrapped_dek: Vec<u8> = STANDARD.decode(&meta.wrapped_dek_b64).map_err(
        |e: base64::DecodeError| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Invalid wrapped_dek base64: {e}"
            ))
        },
    )?;

    let salt: [u8; SALT_LEN] =
        salt_vec.try_into().map_err(|_: Vec<u8>| -> SyncError {
            SyncError::InvalidManifest(format!("Expected {SALT_LEN}-byte salt"))
        })?;
    let nonce: [u8; NONCE_LEN] =
        nonce_vec.try_into().map_err(|_: Vec<u8>| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Expected {NONCE_LEN}-byte wrap nonce"
            ))
        })?;

    Ok((salt, nonce, wrapped_dek, meta.kdf_params))
}

// ---------- V1 decoders ----------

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

pub fn reassemble_and_verify(
    manifest: &VaultManifest,
    chunk_blobs: &[Vec<u8>],
) -> Result<Vec<u8>, SyncError> {
    if manifest.version != VAULT_FORMAT_VERSION_V1 {
        return Err(SyncError::InvalidManifest(format!(
            "Unsupported v1 vault format version: {}",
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
        verify_blob_checksum(
            bytes,
            entry.size_bytes,
            &entry.blake3,
            &format!("Chunk {}", entry.filename),
        )?;
        payload.extend_from_slice(bytes);
    }

    verify_blob_checksum(
        &payload,
        manifest.total_bytes,
        &manifest.payload_blake3,
        "Reassembled vault payload",
    )?;

    Ok(payload)
}
