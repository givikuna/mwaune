pub mod archive;
pub mod crypto;
pub mod git_backend;
pub mod manifest;
pub mod secrets;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroizing;

use crate::config::{
    Config, GitProvider, GitRemoteConfig, SecondaryLibraryConfig,
};
use crate::sync::archive::{
    copy_plain_library_dir, pack_library_tar_zstd, split_payload_evenly,
    unpack_library_tar_zstd, MAX_CHUNK_BYTES,
};
use crate::sync::crypto::{
    decrypt_payload, encrypt_payload, generate_nonce, generate_salt, KdfParams,
    NONCE_LEN, SALT_LEN,
};
use crate::sync::git_backend::{
    pull_repo_content, pull_repo_content_if_updated, push_vault_branch,
    write_last_pull_sha, GitPushOutput, PulledRepoContent,
};
use crate::sync::manifest::{
    build_encryption_meta, build_manifest, decode_encryption_params,
    reassemble_and_verify, EncryptionMeta, VaultManifest,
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

/// Pure: resolves either the primary library (`None`) or a declared secondary library (`Some(id)`).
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

/// Impure: summarizes sync readiness for the primary or secondary library.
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

/// Impure: packs, optionally encrypts, evenly splits (<90MB), and pushes to a fresh Git branch.
pub fn push_library(
    target: &ResolvedSyncTarget,
    now_unix: i64,
) -> Result<PushResult, SyncError> {
    let archive_bytes: Vec<u8> = pack_library_tar_zstd(&target.local_path)?;

    let (payload, encryption_meta): (Vec<u8>, Option<EncryptionMeta>) =
        if target.remote.encrypted {
            let password: Zeroizing<String> =
                resolve_vault_password(&target.remote)?;
            let salt: [u8; SALT_LEN] = generate_salt()?;
            let nonce: [u8; NONCE_LEN] = generate_nonce()?;
            let kdf: KdfParams = KdfParams::default();

            let ciphertext: Vec<u8> = encrypt_payload(
                &archive_bytes,
                password.as_str(),
                &salt,
                &nonce,
                kdf,
            )?;
            let enc_meta: EncryptionMeta =
                build_encryption_meta(&salt, &nonce, kdf);
            (ciphertext, Some(enc_meta))
        } else {
            (archive_bytes, None)
        };

    let chunks: Vec<(String, Vec<u8>)> =
        split_payload_evenly(&payload, MAX_CHUNK_BYTES);
    let manifest: VaultManifest =
        build_manifest(now_unix, encryption_meta, &payload, &chunks);

    let push_out: GitPushOutput =
        push_vault_branch(&target.remote, &manifest, &chunks, now_unix)?;

    Ok(PushResult {
        library_id: target.library_id.clone(),
        branch: push_out.branch,
        default_branch: push_out.default_branch,
        commit_sha: push_out.commit_sha,
        pr_url: push_out.pr_url,
        total_bytes: manifest.total_bytes,
        chunk_count: chunks.len(),
        encrypted: manifest.encrypted,
    })
}

fn apply_pulled_content(
    target: &ResolvedSyncTarget,
    content: PulledRepoContent,
) -> Result<PullResult, SyncError> {
    let dest: &Path = target.local_path.as_path();

    let result: PullResult = match content {
        | PulledRepoContent::Vault {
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

/// Impure: pulls default branch, verifies BLAKE3 checksums, decrypts if needed, and unpacks.
pub fn pull_library(
    target: &ResolvedSyncTarget,
) -> Result<PullResult, SyncError> {
    let content: PulledRepoContent = pull_repo_content(&target.remote)?;
    apply_pulled_content(target, content)
}

/// Impure: fetches remote and unpacks only if remote HEAD differs from last pulled SHA.
pub fn pull_library_if_updated(
    target: &ResolvedSyncTarget,
) -> Result<Option<PullResult>, SyncError> {
    match pull_repo_content_if_updated(&target.remote, &target.local_path)? {
        | Some(content) => apply_pulled_content(target, content).map(Some),
        | None => Ok(None),
    }
}

/// Impure: checks all libraries configured for auto-pull (or uninitialized local dirs) and updates any with newer commits.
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
    use crate::sync::archive::compute_chunk_ranges;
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
