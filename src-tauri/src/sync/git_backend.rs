use std::collections::HashSet;
use std::fs::{self, DirEntry};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use chrono::{DateTime, Utc};

use crate::config::{GitProvider, GitRemoteConfig};
use crate::sync::manifest::{
    parse_any_manifest, AnyVaultManifest, VaultManifest, VaultManifestV2,
    MANIFEST_FILENAME, OBJECTS_DIR_NAME, STATE_FILENAME_ENC,
    STATE_FILENAME_PLAIN,
};
use crate::sync::SyncError;

pub const LAST_PULL_SHA_FILE: &str = ".mwaune-last-pull-sha";

pub struct GitPushOutput {
    pub branch: String,
    pub default_branch: String,
    pub commit_sha: String,
    pub pr_url: Option<String>,
}

pub struct PushWorkspace {
    pub repo_dir: PathBuf,
    pub default_branch: String,
    pub sync_branch: String,
    pub base_commit_sha: Option<String>,
    pub existing_manifest: Option<AnyVaultManifest>,
}

pub struct CompactOutput {
    pub default_branch: String,
    pub previous_sha: String,
    pub commit_sha: String,
}

pub enum PulledRepoContent {
    VaultV1 {
        manifest: VaultManifest,
        chunk_blobs: Vec<Vec<u8>>,
        commit_sha: String,
    },
    VaultV2 {
        manifest: VaultManifestV2,
        repo_dir: PathBuf,
        commit_sha: String,
    },
    PlainDir {
        repo_dir: PathBuf,
        commit_sha: String,
    },
}

pub fn make_sync_branch_name(now_unix: i64) -> String {
    let stamp: String = DateTime::<Utc>::from_timestamp(now_unix, 0)
        .map(|dt: DateTime<Utc>| -> String {
            dt.format("%Y%m%d-%H%M%S").to_string()
        })
        .unwrap_or_else(|| -> String { now_unix.to_string() });

    format!("mwaune/sync-{stamp}")
}

pub fn normalize_web_base_url(remote_url: &str) -> Option<String> {
    let trimmed: &str = remote_url.trim().trim_end_matches('/');
    let without_git: &str = trimmed.strip_suffix(".git").unwrap_or(trimmed);

    if without_git.starts_with("https://") || without_git.starts_with("http://")
    {
        return Some(without_git.to_string());
    }

    if let Some(rest) = without_git.strip_prefix("ssh://") {
        let host_and_path: &str = rest
            .split_once('@')
            .map(|(_, rhs): (&str, &str)| -> &str { rhs })
            .unwrap_or(rest);
        return Some(format!("https://{host_and_path}"));
    }

    if let Some((user_host, repo_path)) = without_git.split_once(':') {
        let host: &str = user_host
            .split_once('@')
            .map(|(_, h): (&str, &str)| -> &str { h })
            .unwrap_or(user_host);
        if !host.is_empty() && !repo_path.is_empty() {
            return Some(format!("https://{host}/{repo_path}"));
        }
    }

    None
}

pub fn build_pr_url(
    provider: GitProvider,
    remote_url: &str,
    default_branch: &str,
    sync_branch: &str,
) -> Option<String> {
    let base: String = normalize_web_base_url(remote_url)?;
    let url: String = match provider {
        | GitProvider::Github => {
            format!("{base}/compare/{default_branch}...{sync_branch}?expand=1")
        },
        | GitProvider::Gitlab => {
            format!(
                "{base}/-/merge_requests/new?merge_request[source_branch]={sync_branch}"
            )
        },
        | GitProvider::Codeberg => {
            format!("{base}/compare/{default_branch}...{sync_branch}")
        },
    };
    Some(url)
}

pub fn repo_cache_dir(remote_url: &str) -> PathBuf {
    let cache_root: PathBuf = dirs::cache_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| -> PathBuf { PathBuf::from(".") })
        .join("mwaune")
        .join("git-repos");

    let key: String =
        blake3::hash(remote_url.trim().as_bytes()).to_hex()[..16].to_string();
    cache_root.join(key)
}

fn run_git(
    repo_dir: Option<&Path>,
    args: &[&str],
) -> Result<String, SyncError> {
    let mut cmd: Command = Command::new("git");
    if let Some(dir) = repo_dir {
        let _: &mut Command = cmd.current_dir(dir);
    }

    let output: Output = cmd
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Failed spawning git: {e}"))
        })?;

    if !output.status.success() {
        let stderr: String =
            String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout: String =
            String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail: String = if !stderr.is_empty() { stderr } else { stdout };
        return Err(SyncError::Git(format!(
            "git {} failed: {detail}",
            args.join(" ")
        )));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn ensure_working_clone(remote_url: &str) -> Result<PathBuf, SyncError> {
    let repo_dir: PathBuf = repo_cache_dir(remote_url);

    if repo_dir.join(".git").is_dir() {
        let _: String = run_git(
            Some(&repo_dir),
            &["remote", "set-url", "origin", remote_url],
        )?;
        let _: String = run_git(
            Some(&repo_dir),
            &["fetch", "origin", "--prune", "--depth", "1"],
        )?;
        let _: Result<String, SyncError> = run_git(
            Some(&repo_dir),
            &["remote", "set-head", "origin", "--auto"],
        );
        return Ok(repo_dir);
    }

    if repo_dir.exists() {
        let _: Result<(), std::io::Error> = fs::remove_dir_all(&repo_dir);
    }

    if let Some(parent) = repo_dir.parent() {
        fs::create_dir_all(parent).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Git(format!("Failed creating git cache dir: {e}"))
            },
        )?;
    }

    let repo_str: &str = repo_dir.to_str().ok_or_else(|| -> SyncError {
        SyncError::Git("Invalid UTF-8 cache path".to_string())
    })?;

    let _: String = run_git(
        None,
        &["clone", "--depth", "1", remote_url, repo_str],
    )?;
    Ok(repo_dir)
}

fn detect_default_branch(repo_dir: &Path) -> String {
    if let Ok(symref) = run_git(
        Some(repo_dir),
        &["symbolic-ref", "refs/remotes/origin/HEAD"],
    ) {
        if let Some(branch) = symref.strip_prefix("refs/remotes/origin/") {
            if !branch.is_empty() {
                return branch.to_string();
            }
        }
    }

    for candidate in ["main", "master"] {
        let ref_name: String = format!("refs/remotes/origin/{candidate}");
        if run_git(
            Some(repo_dir),
            &["show-ref", "--verify", "--quiet", &ref_name],
        )
        .is_ok()
        {
            return candidate.to_string();
        }
    }

    "main".to_string()
}

fn remote_branch_exists(repo_dir: &Path, branch: &str) -> bool {
    let ref_name: String = format!("refs/remotes/origin/{branch}");
    run_git(
        Some(repo_dir),
        &["show-ref", "--verify", "--quiet", &ref_name],
    )
    .is_ok()
}

fn has_any_remote_branch(repo_dir: &Path) -> bool {
    run_git(
        Some(repo_dir),
        &["for-each-ref", "refs/remotes/origin"],
    )
    .map(|out: String| -> bool { !out.trim().is_empty() })
    .unwrap_or(false)
}

fn is_legacy_root_vault_file(name: &str) -> bool {
    name == "vault.mwaune" || name.starts_with("vault.part")
}

pub fn repo_has_only_expected_vault_files(
    repo_dir: &Path,
    expected_state_filename: &str,
    expected_object_filenames: &HashSet<String>,
) -> Result<bool, SyncError> {
    let other_state: &str = if expected_state_filename == STATE_FILENAME_ENC {
        STATE_FILENAME_PLAIN
    } else {
        STATE_FILENAME_ENC
    };

    let root_entries: Vec<DirEntry> = fs::read_dir(repo_dir)
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Failed reading repo dir: {e}"))
        })?
        .collect::<Result<Vec<DirEntry>, std::io::Error>>()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Repo dir entry error: {e}"))
        })?;

    for entry in root_entries {
        let name: String = entry.file_name().to_string_lossy().to_string();
        if is_legacy_root_vault_file(&name) || name == other_state {
            return Ok(false);
        }
    }

    let objects_dir: PathBuf = repo_dir.join(OBJECTS_DIR_NAME);
    if !objects_dir.exists() {
        return Ok(expected_object_filenames.is_empty());
    }

    let obj_entries: Vec<DirEntry> = fs::read_dir(&objects_dir)
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Failed reading objects dir: {e}"))
        })?
        .collect::<Result<Vec<DirEntry>, std::io::Error>>()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Objects dir entry error: {e}"))
        })?;

    let mut actual_count: usize = 0;
    for entry in obj_entries {
        let name: String = entry.file_name().to_string_lossy().to_string();
        if !expected_object_filenames.contains(&name) {
            return Ok(false);
        }
        actual_count += 1;
    }

    Ok(actual_count == expected_object_filenames.len())
}

pub fn cleanup_repo_for_v2(
    repo_dir: &Path,
    keep_state_filename: &str,
    keep_object_filenames: &HashSet<String>,
) -> Result<(), SyncError> {
    let other_state: &str = if keep_state_filename == STATE_FILENAME_ENC {
        STATE_FILENAME_PLAIN
    } else {
        STATE_FILENAME_ENC
    };

    let root_entries: Vec<DirEntry> = fs::read_dir(repo_dir)
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Failed reading repo dir: {e}"))
        })?
        .collect::<Result<Vec<DirEntry>, std::io::Error>>()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Repo dir entry error: {e}"))
        })?;

    for entry in root_entries {
        let name: String = entry.file_name().to_string_lossy().to_string();
        if is_legacy_root_vault_file(&name) || name == other_state {
            fs::remove_file(entry.path()).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Git(format!("Failed removing stale {name}: {e}"))
                },
            )?;
        }
    }

    let objects_dir: PathBuf = repo_dir.join(OBJECTS_DIR_NAME);
    if objects_dir.is_dir() {
        let obj_entries: Vec<DirEntry> = fs::read_dir(&objects_dir)
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Git(format!("Failed reading objects dir: {e}"))
            })?
            .collect::<Result<Vec<DirEntry>, std::io::Error>>()
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Git(format!("Objects dir entry error: {e}"))
            })?;

        for entry in obj_entries {
            let name: String = entry.file_name().to_string_lossy().to_string();
            if !keep_object_filenames.contains(&name) {
                let path: PathBuf = entry.path();
                if path.is_dir() {
                    fs::remove_dir_all(&path).map_err(
                        |e: std::io::Error| -> SyncError {
                            SyncError::Git(format!(
                                "Failed removing stale dir {name}: {e}"
                            ))
                        },
                    )?;
                } else {
                    fs::remove_file(&path).map_err(
                        |e: std::io::Error| -> SyncError {
                            SyncError::Git(format!(
                                "Failed removing stale object {name}: {e}"
                            ))
                        },
                    )?;
                }
            }
        }
    }

    Ok(())
}

pub fn prepare_push_workspace(
    remote: &GitRemoteConfig,
    now_unix: i64,
) -> Result<PushWorkspace, SyncError> {
    let repo_dir: PathBuf = ensure_working_clone(&remote.url)?;
    let default_branch: String = detect_default_branch(&repo_dir);
    let sync_branch: String = make_sync_branch_name(now_unix);

    let base_commit_sha: Option<String> =
        if remote_branch_exists(&repo_dir, &default_branch) {
            let base_ref: String = format!("origin/{default_branch}");
            let _: String = run_git(
                Some(&repo_dir),
                &["checkout", "-B", &sync_branch, &base_ref],
            )?;
            let _: String = run_git(Some(&repo_dir), &["clean", "-fd"])?;
            let sha: String = run_git(Some(&repo_dir), &["rev-parse", "HEAD"])?;
            Some(sha)
        } else {
            let _: String = run_git(
                Some(&repo_dir),
                &["checkout", "--orphan", &sync_branch],
            )?;
            let _: Result<String, SyncError> = run_git(
                Some(&repo_dir),
                &["rm", "-rf", "--ignore-unmatch", "."],
            );
            let _: String = run_git(Some(&repo_dir), &["clean", "-fd"])?;
            None
        };

    let manifest_path: PathBuf = repo_dir.join(MANIFEST_FILENAME);
    let existing_manifest: Option<AnyVaultManifest> = if manifest_path.is_file()
    {
        let raw: String = fs::read_to_string(&manifest_path).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::InvalidManifest(format!(
                    "Unreadable {MANIFEST_FILENAME}: {e}"
                ))
            },
        )?;
        Some(parse_any_manifest(&raw)?)
    } else {
        None
    };

    Ok(PushWorkspace {
        repo_dir,
        default_branch,
        sync_branch,
        base_commit_sha,
        existing_manifest,
    })
}

pub fn commit_and_push_workspace(
    remote: &GitRemoteConfig,
    ws: &PushWorkspace,
    commit_msg: &str,
) -> Result<GitPushOutput, SyncError> {
    let _: String = run_git(Some(&ws.repo_dir), &["add", "--all"])?;

    let status_porcelain: String =
        run_git(Some(&ws.repo_dir), &["status", "--porcelain"])?;
    if status_porcelain.is_empty() {
        let head_sha: String = ws
            .base_commit_sha
            .clone()
            .unwrap_or_else(|| -> String { "HEAD".to_string() });
        return Ok(GitPushOutput {
            branch: ws.default_branch.clone(),
            default_branch: ws.default_branch.clone(),
            commit_sha: head_sha,
            pr_url: None,
        });
    }

    let _: String = run_git(
        Some(&ws.repo_dir),
        &[
            "-c",
            "user.name=mwaune",
            "-c",
            "user.email=mwaune@localhost",
            "commit",
            "-m",
            commit_msg,
        ],
    )?;

    let commit_sha: String =
        run_git(Some(&ws.repo_dir), &["rev-parse", "HEAD"])?;
    let _: String = run_git(
        Some(&ws.repo_dir),
        &[
            "push",
            "--set-upstream",
            "origin",
            &ws.sync_branch,
        ],
    )?;

    let pr_url: Option<String> = build_pr_url(
        remote.provider,
        &remote.url,
        &ws.default_branch,
        &ws.sync_branch,
    );

    Ok(GitPushOutput {
        branch: ws.sync_branch.clone(),
        default_branch: ws.default_branch.clone(),
        commit_sha,
        pr_url,
    })
}

pub fn compact_remote_branch(
    remote: &GitRemoteConfig,
    commit_msg: &str,
) -> Result<CompactOutput, SyncError> {
    let repo_dir: PathBuf = ensure_working_clone(&remote.url)?;
    let default_branch: String = detect_default_branch(&repo_dir);

    if !remote_branch_exists(&repo_dir, &default_branch) {
        return Err(SyncError::Git(format!(
            "Remote repository has no '{default_branch}' branch to compact"
        )));
    }

    let base_ref: String = format!("origin/{default_branch}");
    let previous_sha: String =
        run_git(Some(&repo_dir), &["rev-parse", &base_ref])?;

    let _: String = run_git(
        Some(&repo_dir),
        &["checkout", "--force", &base_ref],
    )?;
    let _: String = run_git(Some(&repo_dir), &["clean", "-fd"])?;

    let temp_branch: String =
        format!("mwaune-compact-{}", uuid::Uuid::new_v4());
    let _: String = run_git(
        Some(&repo_dir),
        &["checkout", "--orphan", &temp_branch],
    )?;
    let _: String = run_git(Some(&repo_dir), &["add", "--all"])?;
    let _: String = run_git(
        Some(&repo_dir),
        &[
            "-c",
            "user.name=mwaune",
            "-c",
            "user.email=mwaune@localhost",
            "commit",
            "-m",
            commit_msg,
        ],
    )?;

    let commit_sha: String = run_git(Some(&repo_dir), &["rev-parse", "HEAD"])?;
    let lease_arg: String = format!(
        "--force-with-lease=refs/heads/{default_branch}:{previous_sha}"
    );
    let refspec: String = format!("HEAD:refs/heads/{default_branch}");

    let _: String = run_git(
        Some(&repo_dir),
        &["push", &lease_arg, "origin", &refspec],
    )?;

    let _: Result<String, SyncError> = run_git(
        Some(&repo_dir),
        &["fetch", "origin", "--prune", "--depth", "1"],
    );
    let _: Result<String, SyncError> = run_git(
        Some(&repo_dir),
        &["checkout", "--force", &base_ref],
    );
    let _: Result<String, SyncError> =
        run_git(Some(&repo_dir), &["branch", "-D", &temp_branch]);
    let _: Result<String, SyncError> =
        run_git(Some(&repo_dir), &["gc", "--prune=now"]);

    Ok(CompactOutput {
        default_branch,
        previous_sha,
        commit_sha,
    })
}

pub fn read_last_pull_sha(local_path: &Path) -> Option<String> {
    fs::read_to_string(local_path.join(LAST_PULL_SHA_FILE))
        .ok()
        .map(|s: String| -> String { s.trim().to_string() })
        .filter(|s: &String| -> bool { !s.is_empty() })
}

pub fn write_last_pull_sha(
    local_path: &Path,
    sha: &str,
) -> Result<(), SyncError> {
    fs::create_dir_all(local_path).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Git(format!(
                "Failed creating {}: {e}",
                local_path.display()
            ))
        },
    )?;
    fs::write(local_path.join(LAST_PULL_SHA_FILE), sha).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::Git(format!(
                "Failed writing {LAST_PULL_SHA_FILE}: {e}"
            ))
        },
    )
}

fn read_checked_out_repo(
    repo_dir: &Path,
    default_branch: &str,
) -> Result<PulledRepoContent, SyncError> {
    let base_ref: String = format!("origin/{default_branch}");
    let _: String = run_git(
        Some(repo_dir),
        &["checkout", "--force", &base_ref],
    )?;
    let _: String = run_git(Some(repo_dir), &["clean", "-fd"])?;

    let commit_sha: String = run_git(Some(repo_dir), &["rev-parse", "HEAD"])?;
    let manifest_path: PathBuf = repo_dir.join(MANIFEST_FILENAME);

    if manifest_path.is_file() {
        let manifest_raw: String = fs::read_to_string(&manifest_path).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::InvalidManifest(format!(
                    "Unreadable {MANIFEST_FILENAME}: {e}"
                ))
            },
        )?;

        return match parse_any_manifest(&manifest_raw)? {
            | AnyVaultManifest::V2(manifest) => {
                Ok(PulledRepoContent::VaultV2 {
                    manifest,
                    repo_dir: repo_dir.to_path_buf(),
                    commit_sha,
                })
            },
            | AnyVaultManifest::V1(manifest) => {
                let mut chunk_blobs: Vec<Vec<u8>> =
                    Vec::with_capacity(manifest.chunks.len());
                for entry in &manifest.chunks {
                    let chunk_path: PathBuf = repo_dir.join(&entry.filename);
                    let bytes: Vec<u8> = fs::read(&chunk_path).map_err(
                        |e: std::io::Error| -> SyncError {
                            SyncError::Git(format!(
                                "Missing chunk file {}: {e}",
                                entry.filename
                            ))
                        },
                    )?;
                    chunk_blobs.push(bytes);
                }

                Ok(PulledRepoContent::VaultV1 {
                    manifest,
                    chunk_blobs,
                    commit_sha,
                })
            },
        };
    }

    if repo_dir.join("metadata.json").is_file() {
        return Ok(PulledRepoContent::PlainDir {
            repo_dir: repo_dir.to_path_buf(),
            commit_sha,
        });
    }

    Err(SyncError::InvalidManifest(format!(
        "Repository contains neither {MANIFEST_FILENAME} nor metadata.json"
    )))
}

pub fn pull_repo_content(
    remote: &GitRemoteConfig,
) -> Result<PulledRepoContent, SyncError> {
    let repo_dir: PathBuf = ensure_working_clone(&remote.url)?;
    let default_branch: String = detect_default_branch(&repo_dir);

    if !remote_branch_exists(&repo_dir, &default_branch) {
        return Err(SyncError::Git(format!(
            "Remote repository has no '{default_branch}' branch yet"
        )));
    }

    read_checked_out_repo(&repo_dir, &default_branch)
}

pub fn pull_repo_content_if_updated(
    remote: &GitRemoteConfig,
    local_path: &Path,
) -> Result<Option<PulledRepoContent>, SyncError> {
    let repo_dir: PathBuf = ensure_working_clone(&remote.url)?;
    let default_branch: String = detect_default_branch(&repo_dir);

    if !remote_branch_exists(&repo_dir, &default_branch) {
        if !has_any_remote_branch(&repo_dir) {
            return Ok(None);
        }
        return Err(SyncError::Git(format!(
            "Remote repository has no '{default_branch}' branch yet"
        )));
    }

    let base_ref: String = format!("origin/{default_branch}");
    let remote_sha: String =
        run_git(Some(&repo_dir), &["rev-parse", &base_ref])?;
    let local_meta_exists: bool = local_path.join("metadata.json").is_file();
    let last_sha: Option<String> = read_last_pull_sha(local_path);

    if local_meta_exists && last_sha.as_deref() == Some(remote_sha.as_str()) {
        return Ok(None);
    }

    read_checked_out_repo(&repo_dir, &default_branch).map(Some)
}
