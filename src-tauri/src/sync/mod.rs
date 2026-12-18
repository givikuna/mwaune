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

use crate::book::Book;
use crate::config::{
    Config, GitProvider, GitRemoteConfig, SecondaryLibraryConfig,
};
use crate::metadata::MetadataStore;
use crate::sync::archive::{
    atomic_write_file, collect_dir_files, commit_pull_staging, compress_bytes,
    compute_tree_fingerprint, decompress_bytes, is_safe_entry_rel_path,
    materialize_entry_to_file, read_entry_bytes, write_bytes_chunks,
    write_file_chunks,
};
use crate::sync::crypto::{
    derive_vault_keys, generate_dek, generate_nonce, generate_salt,
    hash_bytes_object_id, hash_file_object_id, open_blob, seal_blob,
    unwrap_dek, wrap_dek, KdfParams, VaultKeys, KEY_LEN, NONCE_LEN, SALT_LEN,
    TREE_AAD,
};
use crate::sync::git_backend::{
    cleanup_repo_for_v3, commit_and_push_workspace, compact_remote_branch,
    prepare_push_workspace, pull_repo_content, pull_repo_content_if_updated,
    repo_has_only_expected_vault_files, write_last_pull_sha, CompactOutput,
    GitPushOutput, PulledRepo, PushWorkspace,
};
use crate::sync::manifest::{
    build_encryption, decode_encryption, is_safe_filename, object_chunk_path,
    object_chunk_rel_key, verify_blob_checksum, ChunkEntry, EntryKind, TreeRef,
    VaultEncryption, VaultEntry, VaultManifest, VaultTree, MANIFEST_FILENAME,
    TREE_FILENAME_ENC, TREE_FILENAME_PLAIN, VAULT_FORMAT_VERSION,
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

fn unwrap_vault_keys(
    manifest: &VaultManifest,
    remote: &GitRemoteConfig,
) -> Result<Option<VaultKeys>, SyncError> {
    if !manifest.encrypted {
        return Ok(None);
    }

    let enc_meta: &VaultEncryption =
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
    ) = decode_encryption(enc_meta)?;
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

fn read_vault_tree(
    repo_dir: &Path,
    manifest: &VaultManifest,
    keys: Option<&VaultKeys>,
) -> Result<VaultTree, SyncError> {
    if !is_safe_filename(&manifest.tree.filename) {
        return Err(SyncError::InvalidManifest(format!(
            "Unsafe tree filename: {}",
            manifest.tree.filename
        )));
    }

    let raw: Vec<u8> = fs::read(repo_dir.join(&manifest.tree.filename))
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!(
                "Missing tree file {}: {e}",
                manifest.tree.filename
            ))
        })?;

    verify_blob_checksum(
        &raw,
        manifest.tree.size_bytes,
        &manifest.tree.blake3,
        "Vault tree",
    )?;

    let json_bytes: Vec<u8> = match keys {
        | Some(k) => {
            let compressed: Vec<u8> =
                open_blob(&raw, &k.tree_enc_key, TREE_AAD)?;
            decompress_bytes(&compressed)?
        },
        | None => raw,
    };

    let tree: VaultTree = serde_json::from_slice(&json_bytes).map_err(
        |e: serde_json::Error| -> SyncError {
            SyncError::InvalidManifest(format!("Malformed vault tree: {e}"))
        },
    )?;

    if tree.version != VAULT_FORMAT_VERSION {
        return Err(SyncError::InvalidManifest(format!(
            "Unsupported tree version: {}",
            tree.version
        )));
    }

    Ok(tree)
}

fn chunks_present_in_repo(
    repo_dir: &Path,
    object_id: &str,
    chunks: &[ChunkEntry],
) -> bool {
    if chunks.is_empty() {
        return false;
    }

    chunks.iter().all(|c: &ChunkEntry| -> bool {
        let Ok(path) = object_chunk_path(repo_dir, object_id, &c.filename)
        else {
            return false;
        };
        fs::metadata(&path)
            .map(|m: fs::Metadata| -> bool {
                m.is_file() && m.len() == c.size_bytes as u64
            })
            .unwrap_or(false)
    })
}

fn canonical_book_bytes(book: &Book) -> Result<Vec<u8>, SyncError> {
    serde_json::to_vec(book).map_err(|e: serde_json::Error| -> SyncError {
        SyncError::Archive(format!(
            "Failed serializing book {}: {e}",
            book.id
        ))
    })
}

pub fn push_library(
    target: &ResolvedSyncTarget,
    now_unix: i64,
) -> Result<PushResult, SyncError> {
    let ws: PushWorkspace = prepare_push_workspace(&target.remote, now_unix)?;

    let matching_prev: Option<&VaultManifest> = match &ws.existing_manifest {
        | Some(prev) if prev.encrypted == target.remote.encrypted => Some(prev),
        | _ => None,
    };

    let (keys, encryption_meta): (Option<VaultKeys>, Option<VaultEncryption>) =
        if target.remote.encrypted {
            if let Some(prev) = matching_prev {
                let unwrapped: Option<VaultKeys> =
                    unwrap_vault_keys(prev, &target.remote)?;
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
                let enc_meta: VaultEncryption =
                    build_encryption(&salt, &wrap_nonce, &wrapped_dek, kdf);
                (Some(derive_vault_keys(&dek)), Some(enc_meta))
            }
        } else {
            (None, None)
        };

    let existing_tree: Option<VaultTree> = match matching_prev {
        | Some(prev) => {
            match read_vault_tree(&ws.repo_dir, prev, keys.as_ref()) {
                | Ok(tree) => Some(tree),
                | Err(SyncError::DecryptionFailed(msg)) => {
                    return Err(SyncError::DecryptionFailed(msg));
                },
                | Err(_) => None,
            }
        },
        | None => None,
    };

    let mut reusable: HashMap<(String, bool), Vec<ChunkEntry>> = HashMap::new();
    if let Some(ref prev_tree) = existing_tree {
        for entry in &prev_tree.entries {
            if chunks_present_in_repo(
                &ws.repo_dir,
                &entry.object_id,
                &entry.chunks,
            ) {
                let _: Option<Vec<ChunkEntry>> = reusable.insert(
                    (entry.object_id.clone(), entry.compressed),
                    entry.chunks.clone(),
                );
            }
        }
    }

    let obj_id_key: Option<&[u8; KEY_LEN]> = keys
        .as_ref()
        .map(|k: &VaultKeys| -> &[u8; KEY_LEN] { &k.obj_id_key });
    let obj_enc_key: Option<&[u8; KEY_LEN]> = keys
        .as_ref()
        .map(|k: &VaultKeys| -> &[u8; KEY_LEN] { &k.obj_enc_key });
    let compress_json: bool = target.remote.encrypted;

    let mut entries: Vec<VaultEntry> = Vec::new();
    let mut written: HashMap<(String, bool), Vec<ChunkEntry>> = HashMap::new();
    let mut uploaded_chunks: usize = 0;
    let mut uploaded_bytes: usize = 0;

    // 1. Atomic per-book metadata records
    let store: MetadataStore =
        MetadataStore::load(&target.local_path).unwrap_or_default();
    let mut sorted_books: Vec<&Book> = store.books.iter().collect();
    sorted_books.sort_by(|a: &&Book, b: &&Book| a.id.cmp(&b.id));

    for book in sorted_books {
        if !is_safe_filename(&book.id) {
            return Err(SyncError::Archive(format!(
                "Unsafe book id: {}",
                book.id
            )));
        }
        let plain: Vec<u8> = canonical_book_bytes(book)?;
        let object_id: String = hash_bytes_object_id(&plain, obj_id_key);
        let cache_key: (String, bool) = (object_id.clone(), compress_json);

        let chunks: Vec<ChunkEntry> = if let Some(c) = reusable.get(&cache_key)
        {
            c.clone()
        } else if let Some(c) = written.get(&cache_key) {
            c.clone()
        } else {
            let fresh: Vec<ChunkEntry> = write_bytes_chunks(
                &plain,
                &object_id,
                compress_json,
                &ws.repo_dir,
                obj_enc_key,
            )?;
            uploaded_chunks += fresh.len();
            uploaded_bytes += fresh
                .iter()
                .map(|c: &ChunkEntry| -> usize { c.size_bytes })
                .sum::<usize>();
            let _: Option<Vec<ChunkEntry>> =
                written.insert(cache_key, fresh.clone());
            fresh
        };

        entries.push(VaultEntry {
            kind: EntryKind::Meta,
            rel_path: format!("meta/{}.json", book.id),
            object_id,
            plain_size: plain.len() as u64,
            compressed: compress_json,
            chunks,
        });
    }

    // 2. Atomic per-book note files
    for (rel_path, abs_path, _) in
        collect_dir_files(&target.local_path, EntryKind::Note)?
    {
        let plain: Vec<u8> =
            fs::read(&abs_path).map_err(|e: std::io::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed reading {}: {e}",
                    abs_path.display()
                ))
            })?;
        let object_id: String = hash_bytes_object_id(&plain, obj_id_key);
        let cache_key: (String, bool) = (object_id.clone(), compress_json);

        let chunks: Vec<ChunkEntry> = if let Some(c) = reusable.get(&cache_key)
        {
            c.clone()
        } else if let Some(c) = written.get(&cache_key) {
            c.clone()
        } else {
            let fresh: Vec<ChunkEntry> = write_bytes_chunks(
                &plain,
                &object_id,
                compress_json,
                &ws.repo_dir,
                obj_enc_key,
            )?;
            uploaded_chunks += fresh.len();
            uploaded_bytes += fresh
                .iter()
                .map(|c: &ChunkEntry| -> usize { c.size_bytes })
                .sum::<usize>();
            let _: Option<Vec<ChunkEntry>> =
                written.insert(cache_key, fresh.clone());
            fresh
        };

        entries.push(VaultEntry {
            kind: EntryKind::Note,
            rel_path,
            object_id,
            plain_size: plain.len() as u64,
            compressed: compress_json,
            chunks,
        });
    }

    // 3. Atomic books and covers (streamed, uncompressed)
    for kind in [EntryKind::Book, EntryKind::Cover] {
        for (rel_path, abs_path, plain_size) in
            collect_dir_files(&target.local_path, kind)?
        {
            let object_id: String = hash_file_object_id(&abs_path, obj_id_key)?;
            let cache_key: (String, bool) = (object_id.clone(), false);

            let chunks: Vec<ChunkEntry> =
                if let Some(c) = reusable.get(&cache_key) {
                    c.clone()
                } else if let Some(c) = written.get(&cache_key) {
                    c.clone()
                } else {
                    let fresh: Vec<ChunkEntry> = write_file_chunks(
                        &abs_path,
                        &object_id,
                        plain_size,
                        &ws.repo_dir,
                        obj_enc_key,
                    )?;
                    uploaded_chunks += fresh.len();
                    uploaded_bytes += fresh
                        .iter()
                        .map(|c: &ChunkEntry| -> usize { c.size_bytes })
                        .sum::<usize>();
                    let _: Option<Vec<ChunkEntry>> =
                        written.insert(cache_key, fresh.clone());
                    fresh
                };

            entries.push(VaultEntry {
                kind,
                rel_path,
                object_id,
                plain_size,
                compressed: false,
                chunks,
            });
        }
    }

    entries.sort_by(|a: &VaultEntry, b: &VaultEntry| {
        (a.kind, &a.rel_path).cmp(&(b.kind, &b.rel_path))
    });

    let fingerprint: String = compute_tree_fingerprint(&entries);
    let tree_filename: &str = if target.remote.encrypted {
        TREE_FILENAME_ENC
    } else {
        TREE_FILENAME_PLAIN
    };

    let mut keep_object_keys: HashSet<String> = HashSet::new();
    let mut unique_chunk_sizes: HashMap<String, usize> = HashMap::new();
    for entry in &entries {
        for chunk in &entry.chunks {
            let rel_key: String =
                object_chunk_rel_key(&entry.object_id, &chunk.filename)?;
            let _: bool = keep_object_keys.insert(rel_key.clone());
            let _: Option<usize> =
                unique_chunk_sizes.insert(rel_key, chunk.size_bytes);
        }
    }

    if let (Some(ref prev_tree), Some(ref base_sha)) =
        (&existing_tree, &ws.base_commit_sha)
    {
        if prev_tree.fingerprint == fingerprint
            && uploaded_chunks == 0
            && repo_has_only_expected_vault_files(
                &ws.repo_dir,
                tree_filename,
                &keep_object_keys,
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

    cleanup_repo_for_v3(&ws.repo_dir, tree_filename, &keep_object_keys)?;

    let vault_tree: VaultTree = VaultTree {
        version: VAULT_FORMAT_VERSION,
        fingerprint,
        entries,
    };

    let tree_stored: Vec<u8> = match &keys {
        | Some(k) => {
            let compact_json: Vec<u8> = serde_json::to_vec(&vault_tree)
                .map_err(|e: serde_json::Error| -> SyncError {
                    SyncError::InvalidManifest(format!(
                        "Failed serializing vault tree: {e}"
                    ))
                })?;
            let compressed: Vec<u8> = compress_bytes(&compact_json)?;
            seal_blob(&compressed, &k.tree_enc_key, TREE_AAD)?
        },
        | None => serde_json::to_vec_pretty(&vault_tree).map_err(
            |e: serde_json::Error| -> SyncError {
                SyncError::InvalidManifest(format!(
                    "Failed serializing vault tree: {e}"
                ))
            },
        )?,
    };

    let tree_ref: TreeRef = TreeRef {
        filename: tree_filename.to_string(),
        size_bytes: tree_stored.len(),
        blake3: blake3::hash(&tree_stored).to_hex().to_string(),
    };

    atomic_write_file(
        &ws.repo_dir.join(&tree_ref.filename),
        &tree_stored,
    )?;
    uploaded_chunks += 1;
    uploaded_bytes += tree_ref.size_bytes;

    let total_vault_bytes: usize = tree_ref.size_bytes
        + unique_chunk_sizes.values().copied().sum::<usize>();

    let manifest: VaultManifest = VaultManifest {
        version: VAULT_FORMAT_VERSION,
        created_at_unix: now_unix,
        encrypted: target.remote.encrypted,
        encryption: encryption_meta,
        tree: tree_ref,
        entry_count: vault_tree.entries.len(),
        total_bytes: total_vault_bytes,
    };

    let manifest_bytes: Vec<u8> = serde_json::to_vec_pretty(&manifest)
        .map_err(|e: serde_json::Error| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Failed serializing manifest: {e}"
            ))
        })?;
    atomic_write_file(
        &ws.repo_dir.join(MANIFEST_FILENAME),
        &manifest_bytes,
    )?;

    let commit_msg: String = format!(
        "mwaune sync v3: {} updated blob(s), {} bytes ({}, {} entries total)",
        uploaded_chunks,
        uploaded_bytes,
        if manifest.encrypted {
            "encrypted"
        } else {
            "plain"
        },
        manifest.entry_count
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

fn local_file_matches(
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

fn apply_pulled_repo(
    target: &ResolvedSyncTarget,
    pulled: PulledRepo,
) -> Result<PullResult, SyncError> {
    let dest: &Path = target.local_path.as_path();
    fs::create_dir_all(dest).map_err(|e: std::io::Error| -> SyncError {
        SyncError::Archive(format!(
            "Failed creating library dir {}: {e}",
            dest.display()
        ))
    })?;

    let keys: Option<VaultKeys> =
        unwrap_vault_keys(&pulled.manifest, &target.remote)?;
    let tree: VaultTree =
        read_vault_tree(&pulled.repo_dir, &pulled.manifest, keys.as_ref())?;

    let obj_id_key: Option<&[u8; KEY_LEN]> = keys
        .as_ref()
        .map(|k: &VaultKeys| -> &[u8; KEY_LEN] { &k.obj_id_key });
    let obj_enc_key: Option<&[u8; KEY_LEN]> = keys
        .as_ref()
        .map(|k: &VaultKeys| -> &[u8; KEY_LEN] { &k.obj_enc_key });

    let existing_store: MetadataStore =
        MetadataStore::load(dest).unwrap_or_default();
    let local_books_by_hash: HashMap<(String, String), Book> = existing_store
        .books
        .into_iter()
        .filter_map(|book: Book| -> Option<((String, String), Book)> {
            let bytes: Vec<u8> = canonical_book_bytes(&book).ok()?;
            let oid: String = hash_bytes_object_id(&bytes, obj_id_key);
            Some(((format!("meta/{}.json", book.id), oid), book))
        })
        .collect();

    let staging_dir: PathBuf =
        dest.join(format!(".mwaune-stage-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&staging_dir).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Archive(format!("Failed creating staging dir: {e}"))
        },
    )?;

    let work_result: Result<(usize, usize), SyncError> = (|| {
        let files_stage: PathBuf = staging_dir.join("files");
        let mut desired_files: HashSet<String> = HashSet::new();
        let mut materialized_files: Vec<String> = Vec::new();
        let mut books: Vec<Book> = Vec::new();
        let mut pulled_bytes: usize = pulled.manifest.tree.size_bytes;
        let mut pulled_chunks: usize = 1;

        for entry in &tree.entries {
            if !is_safe_entry_rel_path(entry.kind, Path::new(&entry.rel_path)) {
                return Err(SyncError::Archive(format!(
                    "Refusing disallowed entry path: {}",
                    entry.rel_path
                )));
            }

            if entry.kind == EntryKind::Meta {
                let lookup_key: (String, String) =
                    (entry.rel_path.clone(), entry.object_id.clone());
                if let Some(cached) = local_books_by_hash.get(&lookup_key) {
                    books.push(cached.clone());
                    continue;
                }

                let (plain, bytes_read): (Vec<u8>, usize) = read_entry_bytes(
                    entry,
                    &pulled.repo_dir,
                    obj_enc_key,
                    obj_id_key,
                )?;
                let book: Book = serde_json::from_slice(&plain).map_err(
                    |e: serde_json::Error| -> SyncError {
                        SyncError::InvalidManifest(format!(
                            "Malformed book record {}: {e}",
                            entry.rel_path
                        ))
                    },
                )?;
                books.push(book);
                pulled_bytes += bytes_read;
                pulled_chunks += entry.chunks.len();
            } else {
                let _: bool = desired_files.insert(entry.rel_path.clone());
                let local_file: PathBuf = dest.join(&entry.rel_path);

                if local_file_matches(
                    &local_file,
                    entry.plain_size,
                    &entry.object_id,
                    obj_id_key,
                ) {
                    continue;
                }

                let staged_file: PathBuf = files_stage.join(&entry.rel_path);
                let bytes_read: usize = materialize_entry_to_file(
                    entry,
                    &pulled.repo_dir,
                    &staged_file,
                    obj_enc_key,
                    obj_id_key,
                )?;
                pulled_bytes += bytes_read;
                pulled_chunks += entry.chunks.len();
                materialized_files.push(entry.rel_path.clone());
            }
        }

        books.sort_by(|a: &Book, b: &Book| a.id.cmp(&b.id));
        let meta_store: MetadataStore = MetadataStore { books };
        let meta_json: Vec<u8> = serde_json::to_vec_pretty(&meta_store)
            .map_err(|e: serde_json::Error| -> SyncError {
                SyncError::Archive(format!(
                    "Failed serializing metadata.json: {e}"
                ))
            })?;
        atomic_write_file(&staging_dir.join("metadata.json"), &meta_json)?;

        commit_pull_staging(
            &staging_dir,
            dest,
            &desired_files,
            &materialized_files,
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

    write_last_pull_sha(dest, &pulled.commit_sha)?;

    Ok(PullResult {
        library_id: target.library_id.clone(),
        local_path: target.local_path.clone(),
        commit_sha: pulled.commit_sha,
        total_bytes: pulled_bytes,
        chunk_count: pulled_chunks,
        encrypted: pulled.manifest.encrypted,
    })
}

pub fn pull_library(
    target: &ResolvedSyncTarget,
) -> Result<PullResult, SyncError> {
    let pulled: PulledRepo = pull_repo_content(&target.remote)?;
    apply_pulled_repo(target, pulled)
}

pub fn pull_library_if_updated(
    target: &ResolvedSyncTarget,
) -> Result<Option<PullResult>, SyncError> {
    match pull_repo_content_if_updated(&target.remote, &target.local_path)? {
        | Some(pulled) => apply_pulled_repo(target, pulled).map(Some),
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
    use crate::sync::archive::{compute_chunk_ranges_u64, MAX_CHUNK_BYTES};
    use crate::sync::crypto::object_chunk_aad;
    use crate::sync::git_backend::{build_pr_url, parse_ls_remote_head};

    #[test]
    fn even_splitting_stays_under_limit() {
        let total: u64 = 200 * 1024 * 1024;
        let ranges: Vec<(u64, u64)> =
            compute_chunk_ranges_u64(total, MAX_CHUNK_BYTES as u64);
        assert_eq!(ranges.len(), 3);

        let sizes: Vec<u64> = ranges
            .iter()
            .map(|(s, e): &(u64, u64)| -> u64 { e - s })
            .collect();
        let min_sz: u64 = *sizes.iter().min().unwrap();
        let max_sz: u64 = *sizes.iter().max().unwrap();

        assert!(max_sz <= MAX_CHUNK_BYTES as u64);
        assert!(max_sz - min_sz <= 1);
        assert_eq!(sizes.iter().sum::<u64>(), total);
    }

    #[test]
    fn v3_dek_wrap_and_object_chunk_aad_binding() {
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
    fn parse_ls_remote_head_extracts_branch_and_sha() {
        let sample: &str = "ref: refs/heads/main\tHEAD\n0123456789abcdef0123456789abcdef01234567\tHEAD\n";
        let parsed: Option<(Option<String>, String)> =
            parse_ls_remote_head(sample);
        assert_eq!(
            parsed,
            Some((
                Some("main".to_string()),
                "0123456789abcdef0123456789abcdef01234567".to_string()
            ))
        );
        assert_eq!(parse_ls_remote_head(""), None);
    }

    #[test]
    fn atomic_object_roundtrip_encrypted_and_compressed() {
        let tmp_repo: PathBuf = std::env::temp_dir().join(format!(
            "mwaune-sync-test-{}",
            uuid::Uuid::new_v4()
        ));
        let keys: VaultKeys = derive_vault_keys(&[7u8; KEY_LEN]);
        let plain: &[u8] = br#"{"id":"abc","title":"Atomic Record"}"#;
        let oid: String = hash_bytes_object_id(plain, Some(&keys.obj_id_key));

        let chunks: Vec<ChunkEntry> = write_bytes_chunks(
            plain,
            &oid,
            true,
            &tmp_repo,
            Some(&keys.obj_enc_key),
        )
        .unwrap();

        let entry: VaultEntry = VaultEntry {
            kind: EntryKind::Meta,
            rel_path: "meta/abc.json".to_string(),
            object_id: oid,
            plain_size: plain.len() as u64,
            compressed: true,
            chunks,
        };

        let (restored, _): (Vec<u8>, usize) = read_entry_bytes(
            &entry,
            &tmp_repo,
            Some(&keys.obj_enc_key),
            Some(&keys.obj_id_key),
        )
        .unwrap();
        assert_eq!(restored, plain);

        let _: Result<(), std::io::Error> = fs::remove_dir_all(&tmp_repo);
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
