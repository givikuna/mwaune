use crate::{
    commands::{unix_now, AppState},
    metadata::MetadataStore,
    sync::{
        self, PullResult, PushResult, ResolvedSyncTarget, SyncError,
        SyncTargetStatus,
    },
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs::Metadata,
    path::{Path, PathBuf},
    sync::{MutexGuard, PoisonError},
};
use tauri::State;

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum GitProvider {
    Github,
    Gitlab,
    Codeberg,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    Gruvbox,
    Adwaita,
    CatppuccinLatte,
    CatppuccinFrappe,
    CatppuccinMacchiato,
    CatppuccinMocha,
    Nordic,
    TokyoNight,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct GitRemoteConfig {
    pub provider: GitProvider,
    pub url: String,
    #[serde(default = "default_true")]
    pub encrypted: bool,
    #[serde(default)]
    pub password_file: Option<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct SecondaryLibraryConfig {
    pub id: String,
    pub name: String,
    pub local_path: PathBuf,
    #[serde(default)]
    pub git_remote: Option<GitRemoteConfig>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Config {
    #[serde(default = "default_theme")]
    pub theme: Theme,
    #[serde(default)]
    pub custom_genres: Vec<String>,
    #[serde(default)]
    pub custom_types: Vec<String>,
    #[serde(default)]
    pub calm_mode_default: bool,
    #[serde(default)]
    pub auto_extract_metadata: bool,
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,
    #[serde(default)]
    pub git_remote: Option<GitRemoteConfig>,
    #[serde(default)]
    pub libraries: Vec<SecondaryLibraryConfig>,
}

fn default_theme() -> Theme {
    Theme::Gruvbox
}

fn default_data_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".mwaune")
}

pub fn resolve_data_dir_pure<I: IntoIterator<Item = String>>(
    args: I,
    env_dir: Option<String>,
    fallback: PathBuf,
) -> PathBuf {
    let mut iter: std::iter::Peekable<I::IntoIter> =
        args.into_iter().peekable();

    while let Some(arg) = iter.next() {
        if arg == "--dir" {
            if let Some(next_val) = iter.next() {
                if !next_val.trim().is_empty() {
                    return PathBuf::from(next_val);
                }
            }
        } else if let Some(rest) = arg.strip_prefix("--dir=") {
            if !rest.trim().is_empty() {
                return PathBuf::from(rest);
            }
        }
    }

    match env_dir {
        | Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
        | _ => fallback,
    }
}

pub fn resolve_startup_data_dir() -> PathBuf {
    let env_dir: Option<String> = std::env::var("MWAUNE_DATA_DIR").ok();
    resolve_data_dir_pure(std::env::args(), env_dir, default_data_dir())
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: Theme::Gruvbox,
            custom_genres: Vec::new(),
            custom_types: Vec::new(),
            calm_mode_default: false,
            auto_extract_metadata: false,
            data_dir: default_data_dir(),
            git_remote: None,
            libraries: Vec::new(),
        }
    }
}

pub fn parse_config(raw: &str) -> Result<Config> {
    Ok(serde_json::from_str(raw)?)
}

pub fn library_config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("config.json")
}

pub fn load_config(data_dir: &Path) -> Result<Config> {
    (|path: PathBuf| -> Result<Config> {
        if path.exists() {
            let mut cfg = parse_config(&std::fs::read_to_string(&path)?)?;

            cfg.data_dir = data_dir.to_path_buf();

            Ok(cfg)
        } else {
            Ok(Config {
                data_dir: data_dir.to_path_buf(),
                ..Config::default()
            })
        }
    })(library_config_path(data_dir))
}

pub fn is_nix_managed(data_dir: &Path) -> bool {
    std::fs::symlink_metadata(&library_config_path(data_dir))
        .map(|m: Metadata| -> bool { m.file_type().is_symlink() })
        .unwrap_or(false)
}

pub fn save_config(cfg: &Config) -> Result<()> {
    if is_nix_managed(&cfg.data_dir) {
        anyhow::bail!("config.json is managed via symlink (Nix). Edit your Nix configuration instead.");
    }

    std::fs::create_dir_all(&cfg.data_dir)?;

    let path = library_config_path(&cfg.data_dir);

    std::fs::write(path, serde_json::to_string_pretty(cfg)?)?;

    Ok(())
}

#[tauri::command]
pub async fn get_sync_status(
    state: State<'_, AppState>,
    library_id: Option<String>,
) -> Result<SyncTargetStatus, String> {
    let cfg: Config = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .clone();

    tokio::task::spawn_blocking(
        move || -> Result<SyncTargetStatus, SyncError> {
            sync::inspect_sync_status(&cfg, library_id.as_deref())
        },
    )
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: SyncError| -> String { e.to_string() })
}

#[tauri::command]
pub async fn push_library_sync(
    state: State<'_, AppState>,
    library_id: Option<String>,
) -> Result<PushResult, String> {
    let cfg: Config = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .clone();

    let target: ResolvedSyncTarget =
        sync::resolve_sync_target(&cfg, library_id.as_deref())
            .map_err(|e: SyncError| -> String { e.to_string() })?;
    let now: i64 = unix_now();

    tokio::task::spawn_blocking(move || -> Result<PushResult, SyncError> {
        sync::push_library(&target, now)
    })
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: SyncError| -> String { e.to_string() })
}

#[tauri::command]
pub async fn pull_library_sync(
    state: State<'_, AppState>,
    library_id: Option<String>,
) -> Result<PullResult, String> {
    let cfg: Config = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .clone();

    let target: ResolvedSyncTarget =
        sync::resolve_sync_target(&cfg, library_id.as_deref())
            .map_err(|e: SyncError| -> String { e.to_string() })?;
    let active_data_dir: PathBuf = cfg.data_dir.clone();

    let pull_result: PullResult = tokio::task::spawn_blocking(
        move || -> Result<PullResult, SyncError> {
            sync::pull_library(&target)
        },
    )
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: SyncError| -> String { e.to_string() })?;

    // Refresh in-memory metadata if the currently open library was updated
    if pull_result.local_path == active_data_dir {
        let reloaded: MetadataStore = MetadataStore::load(&active_data_dir)
            .map_err(|e: anyhow::Error| -> String { e.to_string() })?;
        *state.metadata.lock().map_err(
            |_: PoisonError<MutexGuard<'_, MetadataStore>>| -> String {
                "Metadata lock poisoned".to_string()
            },
        )? = reloaded;
    }

    Ok(pull_result)
}

#[tauri::command]
pub async fn set_sync_password(
    remote_url: String,
    password: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || -> Result<(), SyncError> {
        sync::secrets::store_keyring_password(&remote_url, &password)
    })
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: SyncError| -> String { e.to_string() })
}

#[tauri::command]
pub async fn clear_sync_password(remote_url: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || -> Result<(), SyncError> {
        sync::secrets::delete_keyring_password(&remote_url)
    })
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: SyncError| -> String { e.to_string() })
}
