pub mod archive;
pub mod crypto;
pub mod git_backend;
pub mod manifest;
pub mod secrets;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroizing;

use crate::config::{
    Config, GitProvider, GitRemoteConfig, SecondaryLibraryConfig,
};
use crate::sync::archive::{
    collect_object_files, commit_v2_staging, compute_state_fingerprint,
    copy_plain_library_dir, is_safe_object_rel_path,
    materialize_object_from_chunks, pack_state_tar_zstd,
    read_state_index_from_tar_zstd, unpack_library_tar_zstd,
    unpack_state_tar_zstd, write_object_chunks,
};
use crate::sync::crypto::{
    decrypt_payload, derive_vault_keys, generate_dek, generate_nonce,
    generate_salt, hash_file_object_id, open_blob, seal_blob, unwrap_dek,
    wrap_dek, KdfParams, VaultKeys, KEY_LEN, NONCE_LEN, SALT_LEN, STATE_AAD,
};
use crate::sync::git_backend::{
    cleanup_repo_for_v2, commit_and_push_workspace, compact_remote_branch,
    prepare_push_workspace, pull_repo_content, pull_repo_content_if_updated,
    repo_has_only_expected_vault_files, write_last_pull_sha, CompactOutput,
    GitPushOutput, PulledRepoContent, PushWorkspace,
};
use crate::sync::manifest::{
    build_encryption_v2, decode_encryption_params, decode_encryption_v2,
    is_safe_chunk_filename, reassemble_and_verify, verify_blob_checksum,
    AnyVaultManifest, ChunkEntry, EncryptionMeta, IndexedObject, StateEntry,
    VaultEncryptionV2, VaultManifestV2, VaultStateIndex, MANIFEST_FILENAME,
    OBJECTS_DIR_NAME, STATE_FILENAME_ENC, STATE_FILENAME_PLAIN,
    VAULT_FORMAT_VERSION_V2,
};
use crate::sync::secrets::{has_configured_secret, resolve_vault_password};

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("No git remote configured for library '{0}'")]
    NoRemoteConfigured(String),

    #[error("Unknown library id: '{0}'")]
    UnknownLibrary(String),

    #[error("Missing vault secret: {0}")]
    MissingSecret(String),

    #[error("Keyring error: {0}")]
    Keyring(String),

    #[error("Crypto error: {0}")]
    Crypto(String),

    #[error("Decryption failed: {0}")]
    DecryptionFailed(String),

    #[error("Archive error: {0}")]
    Archive(String),

    #[error("Invalid vault manifest: {0}")]
    InvalidManifest(String),

    #[error("Vault integrity check failed: {0}")]
    IntegrityFailure(String),

    #[error("Git error: {0}")]
    Git(String),
}

#[derive(Debug, Clone)]
pub struct ResolvedSyncTarget {
    pub library_id: String,
    pub local_path: PathBuf,
    pub remote: GitRemoteConfig,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SyncTargetStatus {
    pub library_id: String,
    pub local_path: PathBuf,
    pub provider: Option<GitProvider>,
    pub remote_url: Option<String>,
    pub encrypted: bool,
    pub auto_pull: bool,
    pub has_secret: bool,
    pub secret_source: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AutoPullError {
    pub library_id: String,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AutoPullSummary {
    pub updated: Vec<PullResult>,
    pub up_to_date: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<AutoPullError>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PushResult {
    pub library_id: String,
    pub branch: String,
    pub default_branch: String,
    pub commit_sha: String,
    pub pr_url: Option<String>,
    pub total_bytes: usize,
    pub chunk_count: usize,
    pub encrypted: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PullResult {
    pub library_id: String,
    pub local_path: PathBuf,
    pub commit_sha: String,
    pub total_bytes: usize,
    pub chunk_count: usize,
    pub encrypted: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CompactResult {
    pub library_id: String,
    pub default_branch: String,
    pub previous_sha: String,
    pub commit_sha: String,
}

fn should_auto_pull_target(
    remote: &GitRemoteConfig,
    is_primary: bool,
    local_path: &Path,
) -> bool {
    match remote.auto_pull {
        | Some(explicit) => explicit,
        | None => {
            let is_uninitialized: bool =
                !local_path.join("metadata.json").is_file();
            is_uninitialized
                || crate::config::should_auto_pull(remote, is_primary)
        },
    }
}

pub fn resolve_sync_target(
    cfg: &Config,
    library_id: Option<&str>,
) -> Result<ResolvedSyncTarget, SyncError> {
    match library_id {
        | None | Some("primary") => {
            let remote: GitRemoteConfig =
                cfg.git_remote.clone().ok_or_else(|| -> SyncError {
                    SyncError::NoRemoteConfigured("primary".to_string())
                })?;

            Ok(ResolvedSyncTarget {
                library_id: "primary".to_string(),
                local_path: cfg.data_dir.clone(),
                remote,
            })
        },
        | Some(target_id) => {
            let lib_cfg: &SecondaryLibraryConfig = cfg
                .libraries
                .iter()
                .find(|l: &&SecondaryLibraryConfig| -> bool {
                    l.id == target_id
                })
                .ok_or_else(|| -> SyncError {
                    SyncError::UnknownLibrary(target_id.to_string())
                })?;

            let remote: GitRemoteConfig =
                lib_cfg.git_remote.clone().ok_or_else(|| -> SyncError {
                    SyncError::NoRemoteConfigured(target_id.to_string())
                })?;

            let resolved_path: PathBuf =
                crate::config::resolve_library_path(cfg, &lib_cfg.id).map_err(
                    |_: String| -> SyncError {
                        SyncError::UnknownLibrary(target_id.to_string())
                    },
                )?;

            Ok(ResolvedSyncTarget {
                library_id: lib_cfg.id.clone(),
                local_path: resolved_path,
                remote,
            })
        },
    }
}

pub fn inspect_sync_status(
    cfg: &Config,
    library_id: Option<&str>,
) -> Result<SyncTargetStatus, SyncError> {
    let (resolved_id, local_path, remote_opt): (
        String,
        PathBuf,
        Option<GitRemoteConfig>,
    ) = match library_id {
        | None | Some("primary") => (
            "primary".to_string(),
            cfg.data_dir.clone(),
            cfg.git_remote.clone(),
        ),
        | Some(target_id) => {
            let lib_cfg: &SecondaryLibraryConfig = cfg
                .libraries
                .iter()
                .find(|l: &&SecondaryLibraryConfig| -> bool {
                    l.id == target_id
                })
                .ok_or_else(|| -> SyncError {
                    SyncError::UnknownLibrary(target_id.to_string())
                })?;

            let resolved_path: PathBuf =
                crate::config::resolve_library_path(cfg, &lib_cfg.id).map_err(
                    |_: String| -> SyncError {
                        SyncError::UnknownLibrary(target_id.to_string())
                    },
                )?;

            (
                lib_cfg.id.clone(),
                resolved_path,
                lib_cfg.git_remote.clone(),
            )
        },
    };

    match remote_opt {
        | Some(remote) => {
            let secret_source: String = if !remote.encrypted {
                "none (unencrypted)".to_string()
            } else if remote.password_file.is_some() {
                "nix-password-file".to_string()
            } else {
                "os-keyring".to_string()
            };

            let has_secret: bool =
                !remote.encrypted || has_configured_secret(&remote);

            let is_primary: bool =
                resolved_id == crate::config::PRIMARY_LIBRARY_ID;
            let auto_pull: bool =
                crate::config::should_auto_pull(&remote, is_primary);

            Ok(SyncTargetStatus {
                library_id: resolved_id,
                local_path,
                provider: Some(remote.provider),
                remote_url: Some(remote.url),
                encrypted: remote.encrypted,
                auto_pull,
                has_secret,
                secret_source,
            })
        },
        | None => Ok(SyncTargetStatus {
            library_id: resolved_id,
            local_path,
            provider: None,
            remote_url: None,
            encrypted: false,
            auto_pull: false,
            has_secret: false,
            secret_source: "unconfigured".to_string(),
        }),
    }
}

fn unwrap_v2_keys(
    manifest: &VaultManifestV2,
    remote: &GitRemoteConfig,
) -> Result<Option<VaultKeys>, SyncError> {
    if !manifest.encrypted {
        return Ok(None);
    }

    let enc_meta: &VaultEncryptionV2 =
        manifest.encryption.as_ref().ok_or_else(|| -> SyncError {
            SyncError::InvalidManifest(
                "Manifest marked encrypted=true without encryption metadata"
                    .to_string(),
            )
        })?;

    let (salt, wrap_nonce, wrapped_dek, kdf): (
        [u8; SALT_LEN],
        [u8; NONCE_LEN],
        Vec<u8>,
        KdfParams,
    ) = decode_encryption_v2(enc_meta)?;
    let password: Zeroizing<String> = resolve_vault_password(remote)?;
    let dek: Zeroizing<[u8; KEY_LEN]> = unwrap_dek(
        &wrapped_dek,
        password.as_str(),
        &salt,
        &wrap_nonce,
        kdf,
    )?;

    Ok(Some(derive_vault_keys(&dek)))
}

fn read_existing_v2_state_index(
    repo_dir: &Path,
    manifest: &VaultManifestV2,
    keys: Option<&VaultKeys>,
) -> Result<VaultStateIndex, SyncError> {
    if !is_safe_chunk_filename(&manifest.state.filename) {
        return Err(SyncError::InvalidManifest(format!(
            "Unsafe state filename: {}",
            manifest.state.filename
        )));
    }

    let state_raw: Vec<u8> = fs::read(repo_dir.join(&manifest.state.filename))
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!(
                "Missing state file {}: {e}",
                manifest.state.filename
            ))
        })?;

    verify_blob_checksum(
        &state_raw,
        manifest.state.size_bytes,
        &manifest.state.blake3,
        "Vault state",
    )?;

    let state_tar_zstd: Vec<u8> = match keys {
        | Some(k) => open_blob(&state_raw, &k.state_enc_key, STATE_AAD)?,
        | None => state_raw,
    };

    read_state_index_from_tar_zstd(&state_tar_zstd)
}

fn chunks_present_in_repo(
    repo_objects_dir: &Path,
    chunks: &[ChunkEntry],
) -> bool {
    if chunks.is_empty() {
        return false;
    }

    chunks.iter().all(|c: &ChunkEntry| -> bool {
        if !is_safe_chunk_filename(&c.filename) {
            return false;
        }
        fs::metadata(repo_objects_dir.join(&c.filename))
            .map(|m: fs::Metadata| -> bool {
                m.is_file() && m.len() == c.size_bytes as u64
            })
            .unwrap_or(false)
    })
}

pub fn push_library(
    target: &ResolvedSyncTarget,
    now_unix: i64,
) -> Result<PushResult, SyncError> {
    let ws: PushWorkspace = prepare_push_workspace(&target.remote, now_unix)?;
    let repo_objects_dir: PathBuf = ws.repo_dir.join(OBJECTS_DIR_NAME);

    let matching_prev_v2: Option<&VaultManifestV2> = match &ws.existing_manifest
    {
        | Some(AnyVaultManifest::V2(prev))
            if prev.encrypted == target.remote.encrypted =>
        {
            Some(prev)
        },
        | _ => None,
    };

    let (keys, encryption_meta): (
        Option<VaultKeys>,
        Option<VaultEncryptionV2>,
    ) = if target.remote.encrypted {
        if let Some(prev) = matching_prev_v2 {
            let unwrapped: Option<VaultKeys> =
                unwrap_v2_keys(prev, &target.remote)?;
            (unwrapped, prev.encryption.clone())
        } else {
            let password: Zeroizing<String> =
                resolve_vault_password(&target.remote)?;
            let dek: Zeroizing<[u8; KEY_LEN]> = generate_dek()?;
            let salt: [u8; SALT_LEN] = generate_salt()?;
            let wrap_nonce: [u8; NONCE_LEN] = generate_nonce()?;
            let kdf: KdfParams = KdfParams::default();
            let wrapped_dek: Vec<u8> =
                wrap_dek(&dek, password.as_str(), &salt, &wrap_nonce, kdf)?;
            let enc_meta: VaultEncryptionV2 =
                build_encryption_v2(&salt, &wrap_nonce, &wrapped_dek, kdf);
            (Some(derive_vault_keys(&dek)), Some(enc_meta))
        }
    } else {
        (None, None)
    };

    let existing_index: Option<VaultStateIndex> = match matching_prev_v2 {
        | Some(prev) => {
            match read_existing_v2_state_index(
                &ws.repo_dir,
                prev,
                keys.as_ref(),
            ) {
                | Ok(idx) => Some(idx),
                | Err(SyncError::DecryptionFailed(msg)) => {
                    return Err(SyncError::DecryptionFailed(msg));
                },
                | Err(_) => None,
            }
        },
        | None => None,
    };

    let mut reusable_objects: HashMap<String, Vec<ChunkEntry>> = HashMap::new();
    if let Some(ref prev_idx) = existing_index {
        for obj in &prev_idx.objects {
            if chunks_present_in_repo(&repo_objects_dir, &obj.chunks) {
                let _: Option<Vec<ChunkEntry>> = reusable_objects
                    .insert(obj.object_id.clone(), obj.chunks.clone());
            }
        }
    }

    let obj_id_key: Option<&[u8; KEY_LEN]> = keys
        .as_ref()
        .map(|k: &VaultKeys| -> &[u8; KEY_LEN] { &k.obj_id_key });
    let obj_enc_key: Option<&[u8; KEY_LEN]> = keys
        .as_ref()
        .map(|k: &VaultKeys| -> &[u8; KEY_LEN] { &k.obj_enc_key });

    let local_objects: Vec<(String, PathBuf, u64)> =
        collect_object_files(&target.local_path)?;

    let mut new_objects: Vec<IndexedObject> =
        Vec::with_capacity(local_objects.len());
    let mut written_objects: HashMap<String, Vec<ChunkEntry>> = HashMap::new();
    let mut uploaded_chunks: usize = 0;
    let mut uploaded_bytes: usize = 0;

    for (rel_path, abs_path, plain_size) in local_objects {
        let object_id: String = hash_file_object_id(&abs_path, obj_id_key)?;

        let chunks: Vec<ChunkEntry> = if let Some(existing_chunks) =
            reusable_objects.get(&object_id)
        {
            existing_chunks.clone()
        } else if let Some(already_written) = written_objects.get(&object_id) {
            already_written.clone()
        } else {
            let fresh: Vec<ChunkEntry> = write_object_chunks(
                &abs_path,
                &object_id,
                plain_size,
                &repo_objects_dir,
                obj_enc_key,
            )?;
            uploaded_chunks += fresh.len();
            uploaded_bytes += fresh
                .iter()
                .map(|c: &ChunkEntry| -> usize { c.size_bytes })
                .sum::<usize>();
            let _: Option<Vec<ChunkEntry>> =
                written_objects.insert(object_id.clone(), fresh.clone());
            fresh
        };

        new_objects.push(IndexedObject {
            rel_path,
            object_id,
            plain_size,
            chunks,
        });
    }

    let state_fingerprint: String =
        compute_state_fingerprint(&target.local_path, &new_objects)?;

    let state_filename: &str = if target.remote.encrypted {
        STATE_FILENAME_ENC
    } else {
        STATE_FILENAME_PLAIN
    };

    let mut keep_object_filenames: HashSet<String> = HashSet::new();
    let mut unique_chunk_sizes: HashMap<String, usize> = HashMap::new();
    for obj in &new_objects {
        for chunk in &obj.chunks {
            let _: bool = keep_object_filenames.insert(chunk.filename.clone());
            let _: Option<usize> = unique_chunk_sizes
                .insert(chunk.filename.clone(), chunk.size_bytes);
        }
    }

    if let (Some(ref prev_idx), Some(ref base_sha)) =
        (&existing_index, &ws.base_commit_sha)
    {
        if prev_idx.state_fingerprint == state_fingerprint
            && uploaded_chunks == 0
            && repo_has_only_expected_vault_files(
                &ws.repo_dir,
                state_filename,
                &keep_object_filenames,
            )?
        {
            return Ok(PushResult {
                library_id: target.library_id.clone(),
                branch: ws.default_branch.clone(),
                default_branch: ws.default_branch,
                commit_sha: base_sha.clone(),
                pr_url: None,
                total_bytes: 0,
                chunk_count: 0,
                encrypted: target.remote.encrypted,
            });
        }
    }

    cleanup_repo_for_v2(
        &ws.repo_dir,
        state_filename,
        &keep_object_filenames,
    )?;

    let state_index: VaultStateIndex = VaultStateIndex {
        version: VAULT_FORMAT_VERSION_V2,
        state_fingerprint,
        objects: new_objects,
    };

    let state_tar_zstd: Vec<u8> =
        pack_state_tar_zstd(&target.local_path, &state_index)?;
    let state_stored: Vec<u8> = match &keys {
        | Some(k) => seal_blob(&state_tar_zstd, &k.state_enc_key, STATE_AAD)?,
        | None => state_tar_zstd,
    };

    let state_entry: StateEntry = StateEntry {
        filename: state_filename.to_string(),
        size_bytes: state_stored.len(),
        blake3: blake3::hash(&state_stored).to_hex().to_string(),
    };

    fs::write(
        ws.repo_dir.join(&state_entry.filename),
        &state_stored,
    )
    .map_err(|e: std::io::Error| -> SyncError {
        SyncError::Git(format!(
            "Failed writing {}: {e}",
            state_entry.filename
        ))
    })?;

    uploaded_chunks += 1;
    uploaded_bytes += state_entry.size_bytes;

    let total_vault_bytes: usize = state_entry.size_bytes
        + unique_chunk_sizes.values().copied().sum::<usize>();

    let manifest: VaultManifestV2 = VaultManifestV2 {
        version: VAULT_FORMAT_VERSION_V2,
        created_at_unix: now_unix,
        encrypted: target.remote.encrypted,
        encryption: encryption_meta,
        state: state_entry,
        object_count: state_index.objects.len(),
        total_bytes: total_vault_bytes,
    };

    let manifest_json: String = serde_json::to_string_pretty(&manifest)
        .map_err(|e: serde_json::Error| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Failed serializing v2 manifest: {e}"
            ))
        })?;

    fs::write(ws.repo_dir.join(MANIFEST_FILENAME), manifest_json).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Failed writing {MANIFEST_FILENAME}: {e}"))
        },
    )?;

    let commit_msg: String = format!(
        "mwaune sync v2: {} updated blob(s), {} bytes ({}, {} objects total)",
        uploaded_chunks,
        uploaded_bytes,
        if manifest.encrypted {
            "encrypted"
        } else {
            "plain"
        },
        manifest.object_count
    );

    let push_out: GitPushOutput =
        commit_and_push_workspace(&target.remote, &ws, &commit_msg)?;

    Ok(PushResult {
        library_id: target.library_id.clone(),
        branch: push_out.branch,
        default_branch: push_out.default_branch,
        commit_sha: push_out.commit_sha,
        pr_url: push_out.pr_url,
        total_bytes: uploaded_bytes,
        chunk_count: uploaded_chunks,
        encrypted: manifest.encrypted,
    })
}

fn local_object_matches(
    local_file: &Path,
    expected_size: u64,
    expected_id: &str,
    obj_id_key: Option<&[u8; KEY_LEN]>,
) -> bool {
    let Ok(meta) = fs::symlink_metadata(local_file) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return false;
    }
    if meta.len() != expected_size {
        return false;
    }
    hash_file_object_id(local_file, obj_id_key)
        .map(|actual: String| -> bool { actual == expected_id })
        .unwrap_or(false)
}

fn apply_v2_pull(
    target: &ResolvedSyncTarget,
    manifest: &VaultManifestV2,
    repo_dir: &Path,
    commit_sha: String,
) -> Result<PullResult, SyncError> {
    let dest: &Path = target.local_path.as_path();
    fs::create_dir_all(dest).map_err(|e: std::io::Error| -> SyncError {
        SyncError::Archive(format!(
            "Failed creating library dir {}: {e}",
            dest.display()
        ))
    })?;

    if !is_safe_chunk_filename(&manifest.state.filename) {
        return Err(SyncError::InvalidManifest(format!(
            "Unsafe state filename: {}",
            manifest.state.filename
        )));
    }

    let keys: Option<VaultKeys> = unwrap_v2_keys(manifest, &target.remote)?;

    let state_raw: Vec<u8> = fs::read(repo_dir.join(&manifest.state.filename))
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!(
                "Missing state file {}: {e}",
                manifest.state.filename
            ))
        })?;

    verify_blob_checksum(
        &state_raw,
        manifest.state.size_bytes,
        &manifest.state.blake3,
        "Vault state",
    )?;

    let state_tar_zstd: Vec<u8> = match &keys {
        | Some(k) => open_blob(&state_raw, &k.state_enc_key, STATE_AAD)?,
        | None => state_raw,
    };

    let staging_dir: PathBuf =
        dest.join(format!(".mwaune-unpack-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&staging_dir).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed creating staging dir: {e}"))
        },
    )?;

    let work_result: Result<(usize, usize), SyncError> = (|| {
        let state_index: VaultStateIndex =
            unpack_state_tar_zstd(&state_tar_zstd, &staging_dir)?;

        let obj_id_key: Option<&[u8; KEY_LEN]> = keys
            .as_ref()
            .map(|k: &VaultKeys| -> &[u8; KEY_LEN] { &k.obj_id_key });
        let obj_enc_key: Option<&[u8; KEY_LEN]> = keys
            .as_ref()
            .map(|k: &VaultKeys| -> &[u8; KEY_LEN] { &k.obj_enc_key });

        let repo_objects_dir: PathBuf = repo_dir.join(OBJECTS_DIR_NAME);
        let objects_out_dir: PathBuf = staging_dir.join("objects-out");

        let mut desired_paths: HashSet<String> =
            HashSet::with_capacity(state_index.objects.len());
        let mut materialized_rel_paths: Vec<String> = Vec::new();
        let mut pulled_bytes: usize = manifest.state.size_bytes;
        let mut pulled_chunks: usize = 1;

        for obj in &state_index.objects {
            if !is_safe_object_rel_path(Path::new(&obj.rel_path)) {
                return Err(SyncError::Archive(format!(
                    "Refusing disallowed object path: {}",
                    obj.rel_path
                )));
            }
            let _: bool = desired_paths.insert(obj.rel_path.clone());

            let local_file: PathBuf = dest.join(&obj.rel_path);
            if local_object_matches(
                &local_file,
                obj.plain_size,
                &obj.object_id,
                obj_id_key,
            ) {
                continue;
            }

            let staged_file: PathBuf = objects_out_dir.join(&obj.rel_path);
            let bytes_read: usize = materialize_object_from_chunks(
                obj,
                &repo_objects_dir,
                &staged_file,
                obj_enc_key,
                obj_id_key,
            )?;
            pulled_bytes += bytes_read;
            pulled_chunks += obj.chunks.len();
            materialized_rel_paths.push(obj.rel_path.clone());
        }

        commit_v2_staging(
            &staging_dir,
            dest,
            &desired_paths,
            &materialized_rel_paths,
        )?;
        Ok((pulled_bytes, pulled_chunks))
    })();

    let (pulled_bytes, pulled_chunks): (usize, usize) = match work_result {
        | Ok(stats) => stats,
        | Err(err) => {
            let _: Result<(), std::io::Error> =
                fs::remove_dir_all(&staging_dir);
            return Err(err);
        },
    };

    Ok(PullResult {
        library_id: target.library_id.clone(),
        local_path: target.local_path.clone(),
        commit_sha,
        total_bytes: pulled_bytes,
        chunk_count: pulled_chunks,
        encrypted: manifest.encrypted,
    })
}

fn apply_pulled_content(
    target: &ResolvedSyncTarget,
    content: PulledRepoContent,
) -> Result<PullResult, SyncError> {
    let dest: &Path = target.local_path.as_path();

    let result: PullResult = match content {
        | PulledRepoContent::VaultV2 {
            manifest,
            repo_dir,
            commit_sha,
        } => apply_v2_pull(target, &manifest, &repo_dir, commit_sha)?,
        | PulledRepoContent::VaultV1 {
            manifest,
            chunk_blobs,
            commit_sha,
        } => {
            let payload: Vec<u8> =
                reassemble_and_verify(&manifest, &chunk_blobs)?;

            let archive_bytes: Vec<u8> = if manifest.encrypted {
                let enc_meta: &EncryptionMeta =
                    manifest.encryption.as_ref().ok_or_else(
                        || -> SyncError {
                            SyncError::InvalidManifest(
                                "Manifest marked encrypted=true without encryption metadata"
                                    .to_string(),
                            )
                        },
                    )?;

                let (salt, nonce, kdf): (
                    [u8; SALT_LEN],
                    [u8; NONCE_LEN],
                    KdfParams,
                ) = decode_encryption_params(enc_meta)?;
                let password: Zeroizing<String> =
                    resolve_vault_password(&target.remote)?;

                decrypt_payload(
                    &payload,
                    password.as_str(),
                    &salt,
                    &nonce,
                    kdf,
                )?
            } else {
                payload
            };

            unpack_library_tar_zstd(&archive_bytes, dest)?;

            PullResult {
                library_id: target.library_id.clone(),
                local_path: target.local_path.clone(),
                commit_sha,
                total_bytes: manifest.total_bytes,
                chunk_count: manifest.chunks.len(),
                encrypted: manifest.encrypted,
            }
        },
        | PulledRepoContent::PlainDir {
            repo_dir,
            commit_sha,
        } => {
            let total_bytes: usize = copy_plain_library_dir(&repo_dir, dest)?;

            PullResult {
                library_id: target.library_id.clone(),
                local_path: target.local_path.clone(),
                commit_sha,
                total_bytes,
                chunk_count: 1,
                encrypted: false,
            }
        },
    };

    write_last_pull_sha(dest, &result.commit_sha)?;
    Ok(result)
}

pub fn pull_library(
    target: &ResolvedSyncTarget,
) -> Result<PullResult, SyncError> {
    let content: PulledRepoContent = pull_repo_content(&target.remote)?;
    apply_pulled_content(target, content)
}

pub fn pull_library_if_updated(
    target: &ResolvedSyncTarget,
) -> Result<Option<PullResult>, SyncError> {
    match pull_repo_content_if_updated(&target.remote, &target.local_path)? {
        | Some(content) => apply_pulled_content(target, content).map(Some),
        | None => Ok(None),
    }
}

pub fn compact_library_history(
    target: &ResolvedSyncTarget,
) -> Result<CompactResult, SyncError> {
    let out: CompactOutput = compact_remote_branch(
        &target.remote,
        "mwaune sync: compacted snapshot history",
    )?;

    Ok(CompactResult {
        library_id: target.library_id.clone(),
        default_branch: out.default_branch,
        previous_sha: out.previous_sha,
        commit_sha: out.commit_sha,
    })
}

pub fn auto_pull_libraries(cfg: &Config) -> AutoPullSummary {
    let mut targets: Vec<ResolvedSyncTarget> = Vec::new();

    if let Some(ref remote) = cfg.git_remote {
        if should_auto_pull_target(remote, true, &cfg.data_dir) {
            targets.push(ResolvedSyncTarget {
                library_id: crate::config::PRIMARY_LIBRARY_ID.to_string(),
                local_path: cfg.data_dir.clone(),
                remote: remote.clone(),
            });
        }
    }

    for lib in &cfg.libraries {
        if let Some(ref remote) = lib.git_remote {
            if let Ok(resolved_path) =
                crate::config::resolve_library_path(cfg, &lib.id)
            {
                if should_auto_pull_target(remote, false, &resolved_path) {
                    targets.push(ResolvedSyncTarget {
                        library_id: lib.id.clone(),
                        local_path: resolved_path,
                        remote: remote.clone(),
                    });
                }
            }
        }
    }

    let mut summary: AutoPullSummary = AutoPullSummary {
        updated: Vec::new(),
        up_to_date: Vec::new(),
        skipped: Vec::new(),
        errors: Vec::new(),
    };

    for target in targets {
        if target.remote.encrypted && !has_configured_secret(&target.remote) {
            summary.skipped.push(target.library_id);
            continue;
        }

        match pull_library_if_updated(&target) {
            | Ok(Some(pull_res)) => summary.updated.push(pull_res),
            | Ok(None) => summary.up_to_date.push(target.library_id),
            | Err(err) => summary.errors.push(AutoPullError {
                library_id: target.library_id,
                message: err.to_string(),
            }),
        }
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::archive::{compute_chunk_ranges, MAX_CHUNK_BYTES};
    use crate::sync::crypto::{encrypt_payload, object_chunk_aad};
    use crate::sync::git_backend::build_pr_url;

    #[test]
    fn even_splitting_stays_under_limit() {
        let total: usize = 200 * 1024 * 1024;
        let ranges: Vec<(usize, usize)> =
            compute_chunk_ranges(total, MAX_CHUNK_BYTES);
        assert_eq!(ranges.len(), 3);

        let sizes: Vec<usize> = ranges
            .iter()
            .map(|(s, e): &(usize, usize)| -> usize { e - s })
            .collect();
        let min_sz: usize = *sizes.iter().min().unwrap();
        let max_sz: usize = *sizes.iter().max().unwrap();

        assert!(max_sz <= MAX_CHUNK_BYTES);
        assert!(max_sz - min_sz <= 1);
        assert_eq!(sizes.iter().sum::<usize>(), total);
    }

    #[test]
    fn aes_argon2_roundtrip_and_tamper_rejection() {
        let salt: [u8; SALT_LEN] = [7u8; SALT_LEN];
        let nonce: [u8; NONCE_LEN] = [9u8; NONCE_LEN];
        let kdf: KdfParams = KdfParams {
            m_cost_kib: 8_192,
            t_cost: 1,
            p_cost: 1,
        };
        let plain: &[u8] = b"mwaune test archive bytes";

        let ct: Vec<u8> =
            encrypt_payload(plain, "hunter2", &salt, &nonce, kdf).unwrap();
        let pt: Vec<u8> =
            decrypt_payload(&ct, "hunter2", &salt, &nonce, kdf).unwrap();
        assert_eq!(pt, plain);

        let wrong: Result<Vec<u8>, SyncError> =
            decrypt_payload(&ct, "wrong", &salt, &nonce, kdf);
        assert!(matches!(
            wrong,
            Err(SyncError::DecryptionFailed(_))
        ));
    }

    #[test]
    fn v2_dek_wrap_and_object_chunk_aad_binding() {
        let dek: Zeroizing<[u8; KEY_LEN]> = Zeroizing::new([42u8; KEY_LEN]);
        let salt: [u8; SALT_LEN] = [3u8; SALT_LEN];
        let wrap_nonce: [u8; NONCE_LEN] = [5u8; NONCE_LEN];
        let kdf: KdfParams = KdfParams {
            m_cost_kib: 8_192,
            t_cost: 1,
            p_cost: 1,
        };

        let wrapped: Vec<u8> =
            wrap_dek(&dek, "vault-pass", &salt, &wrap_nonce, kdf).unwrap();
        let unwrapped: Zeroizing<[u8; KEY_LEN]> =
            unwrap_dek(&wrapped, "vault-pass", &salt, &wrap_nonce, kdf)
                .unwrap();
        assert_eq!(*unwrapped, *dek);

        let keys: VaultKeys = derive_vault_keys(&unwrapped);
        let aad_0: Vec<u8> = object_chunk_aad("abc123", 0, 2);
        let aad_1: Vec<u8> = object_chunk_aad("abc123", 1, 2);

        let blob: Vec<u8> =
            seal_blob(b"chunk-zero-payload", &keys.obj_enc_key, &aad_0)
                .unwrap();
        let opened: Vec<u8> =
            open_blob(&blob, &keys.obj_enc_key, &aad_0).unwrap();
        assert_eq!(opened, b"chunk-zero-payload");

        let wrong_aad: Result<Vec<u8>, SyncError> =
            open_blob(&blob, &keys.obj_enc_key, &aad_1);
        assert!(matches!(
            wrong_aad,
            Err(SyncError::DecryptionFailed(_))
        ));
    }

    #[test]
    fn provider_pr_urls_match_conventions() {
        let gh: Option<String> = build_pr_url(
            GitProvider::Github,
            "git@github.com:user/vault.git",
            "main",
            "mwaune/sync-20261212-015700",
        );
        assert_eq!(
            gh.as_deref(),
            Some("https://github.com/user/vault/compare/main...mwaune/sync-20261212-015700?expand=1")
        );

        let gl: Option<String> = build_pr_url(
            GitProvider::Gitlab,
            "https://gitlab.com/user/vault.git",
            "main",
            "mwaune/sync-20261212-015700",
        );
        assert_eq!(
            gl.as_deref(),
            Some("https://gitlab.com/user/vault/-/merge_requests/new?merge_request[source_branch]=mwaune/sync-20261212-015700")
        );

        let cb: Option<String> = build_pr_url(
            GitProvider::Codeberg,
            "https://codeberg.org/user/vault.git",
            "main",
            "mwaune/sync-20261212-015700",
        );
        assert_eq!(
            cb.as_deref(),
            Some("https://codeberg.org/user/vault/compare/main...mwaune/sync-20261212-015700")
        );
    }
}
