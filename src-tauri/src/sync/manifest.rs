use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

use crate::sync::crypto::{KdfParams, NONCE_LEN, SALT_LEN};
use crate::sync::SyncError;

pub const MANIFEST_FILENAME: &str = "vault.manifest.json";
pub const VAULT_FORMAT_VERSION: u32 = 3;

pub const TREE_FILENAME_ENC: &str = "tree.enc";
pub const TREE_FILENAME_PLAIN: &str = "tree.json";
pub const OBJECTS_DIR_NAME: &str = "objects";

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ChunkEntry {
    pub filename: String,
    pub size_bytes: usize,
    pub blake3: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct VaultEncryption {
    pub cipher: String,
    pub kdf: String,
    pub kdf_params: KdfParams,
    pub salt_b64: String,
    pub wrap_nonce_b64: String,
    pub wrapped_dek_b64: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct TreeRef {
    pub filename: String,
    pub size_bytes: usize,
    pub blake3: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct VaultManifest {
    pub version: u32,
    pub created_at_unix: i64,
    pub encrypted: bool,
    pub encryption: Option<VaultEncryption>,
    pub tree: TreeRef,
    pub entry_count: usize,
    pub total_bytes: usize,
}

#[derive(
    Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "kebab-case")]
pub enum EntryKind {
    Meta,
    Note,
    Book,
    Cover,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct VaultEntry {
    pub kind: EntryKind,
    pub rel_path: String,
    pub object_id: String,
    pub plain_size: u64,
    pub compressed: bool,
    pub chunks: Vec<ChunkEntry>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct VaultTree {
    pub version: u32,
    pub fingerprint: String,
    pub entries: Vec<VaultEntry>,
}

pub fn parse_manifest(raw: &str) -> Result<VaultManifest, SyncError> {
    let manifest: VaultManifest = serde_json::from_str(raw).map_err(
        |e: serde_json::Error| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Malformed {MANIFEST_FILENAME}: {e}"
            ))
        },
    )?;

    if manifest.version != VAULT_FORMAT_VERSION {
        return Err(SyncError::InvalidManifest(format!(
            "Unsupported vault format version: {} (expected {VAULT_FORMAT_VERSION})",
            manifest.version
        )));
    }

    Ok(manifest)
}

pub fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
}

pub fn is_valid_object_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b: u8| -> bool { b.is_ascii_hexdigit() })
}

pub fn object_chunk_rel_key(
    object_id: &str,
    filename: &str,
) -> Result<String, SyncError> {
    if !is_valid_object_id(object_id) {
        return Err(SyncError::InvalidManifest(format!(
            "Invalid object_id: {object_id}"
        )));
    }
    if !is_safe_filename(filename) {
        return Err(SyncError::InvalidManifest(format!(
            "Unsafe chunk filename: {filename}"
        )));
    }
    Ok(format!("{}/{filename}", &object_id[..2]))
}

pub fn object_chunk_path(
    repo_dir: &Path,
    object_id: &str,
    filename: &str,
) -> Result<PathBuf, SyncError> {
    let rel_key: String = object_chunk_rel_key(object_id, filename)?;
    Ok(repo_dir.join(OBJECTS_DIR_NAME).join(rel_key))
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

pub fn build_encryption(
    salt: &[u8; SALT_LEN],
    wrap_nonce: &[u8; NONCE_LEN],
    wrapped_dek: &[u8],
    kdf_params: KdfParams,
) -> VaultEncryption {
    VaultEncryption {
        cipher: "aes-256-gcm".to_string(),
        kdf: "argon2id".to_string(),
        kdf_params,
        salt_b64: STANDARD.encode(salt),
        wrap_nonce_b64: STANDARD.encode(wrap_nonce),
        wrapped_dek_b64: STANDARD.encode(wrapped_dek),
    }
}

pub fn decode_encryption(
    meta: &VaultEncryption,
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
