use std::collections::HashSet;
use std::fs::{self, DirEntry};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use chrono::{DateTime, Utc};

use crate::config::{GitProvider, GitRemoteConfig};
use crate::sync::archive::atomic_write_file;
use crate::sync::manifest::{
    parse_manifest, VaultManifest, MANIFEST_FILENAME, OBJECTS_DIR_NAME,
    TREE_FILENAME_ENC, TREE_FILENAME_PLAIN,
};
use crate::sync::SyncError;

pub const LAST_PULL_SHA_FILE: &str = ".mwaune-last-pull-sha";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteHead {
    pub branch: String,
    pub sha: String,
}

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
    pub existing_manifest: Option<VaultManifest>,
}

pub struct PulledRepo {
    pub manifest: VaultManifest,
    pub repo_dir: PathBuf,
    pub commit_sha: String,
}

pub struct CompactOutput {
    pub default_branch: String,
    pub previous_sha: String,
    pub commit_sha: String,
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

pub fn parse_ls_remote_head(output: &str) -> Option<(Option<String>, String)> {
    let mut branch: Option<String> = None;
    let mut sha: Option<String> = None;

    for line in output.lines() {
        let trimmed: &str = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("ref:") {
            let mut parts: std::str::SplitWhitespace<'_> =
                rest.split_whitespace();
            if let (Some(ref_name), Some("HEAD")) = (parts.next(), parts.next())
            {
                if let Some(name) = ref_name.strip_prefix("refs/heads/") {
                    if !name.is_empty() {
                        branch = Some(name.to_string());
                    }
                }
            }
        } else {
            let mut parts: std::str::SplitWhitespace<'_> =
                trimmed.split_whitespace();
            if let (Some(oid), Some("HEAD")) = (parts.next(), parts.next()) {
                if !oid.is_empty() {
                    sha = Some(oid.to_string());
                }
            }
        }
    }

    sha.map(|s: String| -> (Option<String>, String) { (branch, s) })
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

fn resolve_branch_for_sha(
    remote_url: &str,
    target_sha: &str,
) -> Result<String, SyncError> {
    let heads: String = run_git(None, &["ls-remote", "--heads", remote_url])?;
    let mut matches: Vec<String> = Vec::new();

    for line in heads.lines() {
        let mut parts: std::str::SplitWhitespace<'_> = line.split_whitespace();
        if let (Some(oid), Some(ref_name)) = (parts.next(), parts.next()) {
            if oid == target_sha {
                if let Some(branch) = ref_name.strip_prefix("refs/heads/") {
                    matches.push(branch.to_string());
                }
            }
        }
    }

    for preferred in ["main", "master"] {
        if matches.iter().any(|b: &String| -> bool { b == preferred }) {
            return Ok(preferred.to_string());
        }
    }

    Ok(matches
        .into_iter()
        .next()
        .unwrap_or_else(|| -> String { "main".to_string() }))
}

pub fn ls_remote_head(
    remote_url: &str,
) -> Result<Option<RemoteHead>, SyncError> {
    let out: String = run_git(
        None,
        &["ls-remote", "--symref", remote_url, "HEAD"],
    )?;

    let Some((branch_opt, sha)) = parse_ls_remote_head(&out) else {
        return Ok(None);
    };

    let branch: String = match branch_opt {
        | Some(b) => b,
        | None => resolve_branch_for_sha(remote_url, &sha)?,
    };

    Ok(Some(RemoteHead { branch, sha }))
}

fn ensure_working_clone(
    remote_url: &str,
    head: Option<&RemoteHead>,
) -> Result<PathBuf, SyncError> {
    let repo_dir: PathBuf = repo_cache_dir(remote_url);

    if repo_dir.join(".git").is_dir() {
        let _: String = run_git(
            Some(&repo_dir),
            &["remote", "set-url", "origin", remote_url],
        )?;
    } else {
        if repo_dir.exists() {
            let _: Result<(), std::io::Error> = fs::remove_dir_all(&repo_dir);
        }
        fs::create_dir_all(&repo_dir).map_err(
            |e: std::io::Error| -> SyncError {
                SyncError::Git(format!("Failed creating git cache dir: {e}"))
            },
        )?;
        let _: String = run_git(Some(&repo_dir), &["init", "--quiet"])?;
        let _: String = run_git(
            Some(&repo_dir),
            &["remote", "add", "origin", remote_url],
        )?;
    }

    if let Some(remote_head) = head {
        let tracking_ref: String =
            format!("refs/remotes/origin/{}", remote_head.branch);
        let local_sha: Option<String> = run_git(
            Some(&repo_dir),
            &["rev-parse", "--verify", "--quiet", &tracking_ref],
        )
        .ok();

        if local_sha.as_deref() != Some(remote_head.sha.as_str()) {
            let refspec: String = format!(
                "+refs/heads/{}:{tracking_ref}",
                remote_head.branch
            );
            let _: String = run_git(
                Some(&repo_dir),
                &["fetch", "--depth", "1", "origin", &refspec],
            )?;
        }
    }

    Ok(repo_dir)
}

fn is_stale_root_vault_file(name: &str, keep_tree_filename: &str) -> bool {
    let other_tree: &str = if keep_tree_filename == TREE_FILENAME_ENC {
        TREE_FILENAME_PLAIN
    } else {
        TREE_FILENAME_ENC
    };

    name == other_tree
        || name == "state.enc"
        || name == "state.zst"
        || name == "vault.mwaune"
        || name.starts_with("vault.part")
}

fn collect_object_rel_keys(
    objects_dir: &Path,
    cur_dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), SyncError> {
    let entries: Vec<DirEntry> = fs::read_dir(cur_dir)
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Failed reading objects dir: {e}"))
        })?
        .collect::<Result<Vec<DirEntry>, std::io::Error>>()
        .map_err(|e: std::io::Error| -> SyncError {
            SyncError::Git(format!("Objects dir entry error: {e}"))
        })?;

    for entry in entries {
        let path: PathBuf = entry.path();
        if path.is_dir() {
            collect_object_rel_keys(objects_dir, &path, out)?;
        } else if path.is_file() {
            let rel: &Path = path.strip_prefix(objects_dir).map_err(
                |e: std::path::StripPrefixError| -> SyncError {
                    SyncError::Git(format!("Objects strip prefix error: {e}"))
                },
            )?;
            let key: String = rel.to_string_lossy().replace('\\', "/");
            out.push((key, path));
        }
    }

    Ok(())
}

pub fn repo_has_only_expected_vault_files(
    repo_dir: &Path,
    expected_tree_filename: &str,
    expected_object_rel_keys: &HashSet<String>,
) -> Result<bool, SyncError> {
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
        if is_stale_root_vault_file(&name, expected_tree_filename) {
            return Ok(false);
        }
    }

    let objects_dir: PathBuf = repo_dir.join(OBJECTS_DIR_NAME);
    if !objects_dir.exists() {
        return Ok(expected_object_rel_keys.is_empty());
    }

    let mut actual: Vec<(String, PathBuf)> = Vec::new();
    collect_object_rel_keys(&objects_dir, &objects_dir, &mut actual)?;

    if actual.len() != expected_object_rel_keys.len() {
        return Ok(false);
    }

    Ok(
        actual.iter().all(|(k, _): &(String, PathBuf)| -> bool {
            expected_object_rel_keys.contains(k)
        }),
    )
}

pub fn cleanup_repo_for_v3(
    repo_dir: &Path,
    keep_tree_filename: &str,
    keep_object_rel_keys: &HashSet<String>,
) -> Result<(), SyncError> {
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
        if is_stale_root_vault_file(&name, keep_tree_filename) {
            fs::remove_file(entry.path()).map_err(
                |e: std::io::Error| -> SyncError {
                    SyncError::Git(format!("Failed removing stale {name}: {e}"))
                },
            )?;
        }
    }

    let objects_dir: PathBuf = repo_dir.join(OBJECTS_DIR_NAME);
    if objects_dir.is_dir() {
        let mut actual: Vec<(String, PathBuf)> = Vec::new();
        collect_object_rel_keys(&objects_dir, &objects_dir, &mut actual)?;

        for (key, path) in actual {
            if !keep_object_rel_keys.contains(&key) {
                fs::remove_file(&path).map_err(
                    |e: std::io::Error| -> SyncError {
                        SyncError::Git(format!(
                            "Failed removing stale object {key}: {e}"
                        ))
                    },
                )?;
            }
        }

        let bucket_entries: Vec<DirEntry> = fs::read_dir(&objects_dir)
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Git(format!("Failed reading objects dir: {e}"))
            })?
            .collect::<Result<Vec<DirEntry>, std::io::Error>>()
            .map_err(|e: std::io::Error| -> SyncError {
                SyncError::Git(format!("Objects dir entry error: {e}"))
            })?;

        for entry in bucket_entries {
            let path: PathBuf = entry.path();
            if path.is_dir() {
                let _: Result<(), std::io::Error> = fs::remove_dir(&path);
            }
        }
    }

    Ok(())
}

pub fn prepare_push_workspace(
    remote: &GitRemoteConfig,
    now_unix: i64,
) -> Result<PushWorkspace, SyncError> {
    let remote_head: Option<RemoteHead> = ls_remote_head(&remote.url)?;
    let repo_dir: PathBuf =
        ensure_working_clone(&remote.url, remote_head.as_ref())?;
    let sync_branch: String = make_sync_branch_name(now_unix);

    let (default_branch, base_commit_sha): (String, Option<String>) =
        match remote_head {
            | Some(head) => {
                let base_ref: String =
                    format!("refs/remotes/origin/{}", head.branch);
                let _: String = run_git(
                    Some(&repo_dir),
                    &["checkout", "-B", &sync_branch, &base_ref],
                )?;
                let _: String = run_git(Some(&repo_dir), &["clean", "-fd"])?;
                (head.branch, Some(head.sha))
            },
            | None => {
                let _: String = run_git(
                    Some(&repo_dir),
                    &["checkout", "--orphan", &sync_branch],
                )?;
                let _: Result<String, SyncError> = run_git(
                    Some(&repo_dir),
                    &["rm", "-rf", "--ignore-unmatch", "."],
                );
                let _: String = run_git(Some(&repo_dir), &["clean", "-fd"])?;
                ("main".to_string(), None)
            },
        };

    let manifest_path: PathBuf = repo_dir.join(MANIFEST_FILENAME);
    let existing_manifest: Option<VaultManifest> = if manifest_path.is_file() {
        fs::read_to_string(&manifest_path).ok().and_then(
            |raw: String| -> Option<VaultManifest> {
                parse_manifest(&raw).ok()
            },
        )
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

    let _: Result<String, SyncError> = run_git(
        Some(&ws.repo_dir),
        &["checkout", "--detach", "HEAD"],
    );
    let _: Result<String, SyncError> = run_git(
        Some(&ws.repo_dir),
        &["branch", "-D", &ws.sync_branch],
    );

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
    let remote_head: RemoteHead =
        ls_remote_head(&remote.url)?.ok_or_else(|| -> SyncError {
            SyncError::Git(
                "Remote repository has no branch to compact".to_string(),
            )
        })?;

    let repo_dir: PathBuf =
        ensure_working_clone(&remote.url, Some(&remote_head))?;
    let default_branch: String = remote_head.branch;
    let previous_sha: String = remote_head.sha;
    let base_ref: String = format!("refs/remotes/origin/{default_branch}");

    let _: String = run_git(
        Some(&repo_dir),
        &["checkout", "--force", "--detach", &base_ref],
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

    let fetch_spec: String = format!("+refs/heads/{default_branch}:{base_ref}");
    let _: Result<String, SyncError> = run_git(
        Some(&repo_dir),
        &["fetch", "--depth", "1", "origin", &fetch_spec],
    );
    let _: Result<String, SyncError> = run_git(
        Some(&repo_dir),
        &["checkout", "--force", "--detach", &base_ref],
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
    atomic_write_file(
        &local_path.join(LAST_PULL_SHA_FILE),
        sha.as_bytes(),
    )
}

fn checkout_and_read_repo(
    repo_dir: PathBuf,
    remote_head: &RemoteHead,
) -> Result<PulledRepo, SyncError> {
    let base_ref: String =
        format!("refs/remotes/origin/{}", remote_head.branch);
    let _: String = run_git(
        Some(&repo_dir),
        &["checkout", "--force", "--detach", &base_ref],
    )?;
    let _: String = run_git(Some(&repo_dir), &["clean", "-fd"])?;

    let manifest_path: PathBuf = repo_dir.join(MANIFEST_FILENAME);
    let manifest_raw: String = fs::read_to_string(&manifest_path).map_err(
        |e: std::io::Error| -> SyncError {
            SyncError::InvalidManifest(format!(
                "Unreadable {MANIFEST_FILENAME}: {e}"
            ))
        },
    )?;

    let manifest: VaultManifest = parse_manifest(&manifest_raw)?;

    Ok(PulledRepo {
        manifest,
        repo_dir,
        commit_sha: remote_head.sha.clone(),
    })
}

pub fn pull_repo_content(
    remote: &GitRemoteConfig,
) -> Result<PulledRepo, SyncError> {
    let remote_head: RemoteHead =
        ls_remote_head(&remote.url)?.ok_or_else(|| -> SyncError {
            SyncError::Git("Remote repository has no commits yet".to_string())
        })?;

    let repo_dir: PathBuf =
        ensure_working_clone(&remote.url, Some(&remote_head))?;
    checkout_and_read_repo(repo_dir, &remote_head)
}

pub fn pull_repo_content_if_updated(
    remote: &GitRemoteConfig,
    local_path: &Path,
) -> Result<Option<PulledRepo>, SyncError> {
    let Some(remote_head) = ls_remote_head(&remote.url)? else {
        return Ok(None);
    };

    let local_meta_exists: bool = local_path.join("metadata.json").is_file();
    let last_sha: Option<String> = read_last_pull_sha(local_path);
    if local_meta_exists
        && last_sha.as_deref() == Some(remote_head.sha.as_str())
    {
        return Ok(None);
    }

    let repo_dir: PathBuf =
        ensure_working_clone(&remote.url, Some(&remote_head))?;
    checkout_and_read_repo(repo_dir, &remote_head).map(Some)
}
