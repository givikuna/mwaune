use crate::{
    book::Book,
    commands::{unix_now, AppState},
    metadata::MetadataStore,
    sync::{
        self, AutoPullSummary, PullResult, PushResult, ResolvedSyncTarget,
        SyncError, SyncTargetStatus,
    },
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::Metadata,
    path::{Path, PathBuf},
    sync::{MutexGuard, PoisonError},
};
use tauri::State;

pub const PRIMARY_LIBRARY_ID: &str = "primary";

#[derive(Debug, Serialize, Clone)]
pub struct LoadedLibrary {
    pub id: String,
    pub name: String,
    pub local_path: PathBuf,
    pub is_primary: bool,
    pub books: Vec<Book>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct GitRemoteConfig {
    pub provider: GitProvider,
    pub url: String,
    #[serde(default = "default_true")]
    pub encrypted: bool,
    #[serde(default)]
    pub password_file: Option<PathBuf>,
    #[serde(default)]
    pub auto_pull: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct SecondaryLibraryConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub local_path: Option<PathBuf>,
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

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum GitProvider {
    Github,
    Gitlab,
    Codeberg,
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

fn default_true() -> bool {
    true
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

fn expand_home_prefix(raw: &str, home_dir: Option<&Path>) -> PathBuf {
    let trimmed: &str = raw.trim();
    if trimmed == "~" {
        if let Some(home) = home_dir {
            return home.to_path_buf();
        }
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = home_dir {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

pub fn resolve_startup_data_dir() -> PathBuf {
    let env_dir: Option<String> = std::env::var("MWAUNE_DATA_DIR").ok();
    let home: Option<PathBuf> = dirs::home_dir();
    let resolved: PathBuf =
        resolve_data_dir_pure(std::env::args(), env_dir, default_data_dir());
    resolved
        .to_str()
        .map(|s: &str| -> PathBuf { expand_home_prefix(s, home.as_deref()) })
        .unwrap_or(resolved)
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

pub fn normalize_library_id(library_id: Option<&str>) -> &str {
    match library_id {
        | Some(raw) => {
            let trimmed: &str = raw.trim();
            if trimmed.is_empty() {
                PRIMARY_LIBRARY_ID
            } else {
                trimmed
            }
        },
        | None => PRIMARY_LIBRARY_ID,
    }
}

pub fn expand_library_path(
    raw_path: &Path,
    base_dir: &Path,
    home_dir: Option<&Path>,
) -> PathBuf {
    let raw_str: &str = raw_path.to_str().unwrap_or("");
    if raw_str == "~" {
        if let Some(home) = home_dir {
            return home.to_path_buf();
        }
    } else if let Some(rest) = raw_str.strip_prefix("~/") {
        if let Some(home) = home_dir {
            return home.join(rest);
        }
    }

    if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        base_dir.join(raw_path)
    }
}

pub fn should_auto_pull(remote: &GitRemoteConfig, is_primary: bool) -> bool {
    match remote.auto_pull {
        | Some(explicit) => explicit,
        | None => !is_primary && !remote.encrypted,
    }
}

pub fn default_secondary_library_path(
    library_id: &str,
    data_local_dir: Option<&Path>,
    home_dir: Option<&Path>,
    fallback_data_dir: &Path,
) -> PathBuf {
    let base: PathBuf = data_local_dir
        .map(Path::to_path_buf)
        .or_else(|| -> Option<PathBuf> {
            home_dir
                .map(|h: &Path| -> PathBuf { h.join(".local").join("share") })
        })
        .unwrap_or_else(|| -> PathBuf { fallback_data_dir.to_path_buf() });

    base.join("mwaune").join("libraries").join(library_id)
}

pub fn resolve_library_path(
    cfg: &Config,
    library_id: &str,
) -> Result<PathBuf, String> {
    if library_id == PRIMARY_LIBRARY_ID {
        return Ok(cfg.data_dir.clone());
    }

    let sec: &SecondaryLibraryConfig = cfg
        .libraries
        .iter()
        .find(|l: &&SecondaryLibraryConfig| -> bool { l.id == library_id })
        .ok_or_else(|| -> String {
            format!("Unknown library id: '{library_id}'")
        })?;

    let home: Option<PathBuf> = dirs::home_dir();
    let local_data: Option<PathBuf> = dirs::data_local_dir();

    Ok(match &sec.local_path {
        | Some(raw) if !raw.as_os_str().is_empty() => {
            expand_library_path(raw, &cfg.data_dir, home.as_deref())
        },
        | _ => default_secondary_library_path(
            &sec.id,
            local_data.as_deref(),
            home.as_deref(),
            &cfg.data_dir,
        ),
    })
}

pub fn validate_config(cfg: &Config) -> Result<(), String> {
    if let Some(ref remote) = cfg.git_remote {
        if remote.url.trim().is_empty() {
            return Err("Primary Git remote URL cannot be empty".to_string());
        }
    }

    let mut seen_ids: HashSet<&str> = HashSet::new();
    for lib in &cfg.libraries {
        let id: &str = lib.id.trim();
        if id.is_empty() {
            return Err("Secondary library id cannot be empty".to_string());
        }
        if id == PRIMARY_LIBRARY_ID {
            return Err("Secondary library id cannot be 'primary'".to_string());
        }
        if !seen_ids.insert(id) {
            return Err(format!("Duplicate secondary library id: '{id}'"));
        }
        if lib.name.trim().is_empty() {
            return Err(format!("Library '{id}' name cannot be empty"));
        }
        let has_local_path: bool = lib
            .local_path
            .as_ref()
            .map(|p: &PathBuf| -> bool { !p.as_os_str().is_empty() })
            .unwrap_or(false);
        if !has_local_path && lib.git_remote.is_none() {
            return Err(format!(
                "Library '{id}' requires a local_path or a git_remote"
            ));
        }
        if let Some(ref remote) = lib.git_remote {
            if remote.url.trim().is_empty() {
                return Err(format!(
                    "Library '{id}' Git remote URL cannot be empty"
                ));
            }
        }
    }

    Ok(())
}

pub fn load_all_stores(cfg: &Config) -> HashMap<String, MetadataStore> {
    let mut stores: HashMap<String, MetadataStore> = HashMap::new();

    let primary_store: MetadataStore =
        MetadataStore::load(&cfg.data_dir).unwrap_or_default();
    let _: Option<MetadataStore> =
        stores.insert(PRIMARY_LIBRARY_ID.to_string(), primary_store);

    for lib in &cfg.libraries {
        if let Ok(resolved) = resolve_library_path(cfg, &lib.id) {
            let store: MetadataStore =
                MetadataStore::load(&resolved).unwrap_or_default();
            let _: Option<MetadataStore> = stores.insert(lib.id.clone(), store);
        }
    }

    stores
}

pub fn build_loaded_libraries(
    cfg: &Config,
    stores: &HashMap<String, MetadataStore>,
) -> Vec<LoadedLibrary> {
    let mut out: Vec<LoadedLibrary> =
        Vec::with_capacity(1 + cfg.libraries.len());

    let primary_name: String = cfg
        .data_dir
        .file_name()
        .and_then(|n: &std::ffi::OsStr| -> Option<&str> { n.to_str() })
        .filter(|s: &&str| -> bool { !s.is_empty() && *s != ".mwaune" })
        .map(String::from)
        .unwrap_or_else(|| -> String { "Primary".to_string() });

    let primary_books: Vec<Book> = stores
        .get(PRIMARY_LIBRARY_ID)
        .map(|s: &MetadataStore| -> Vec<Book> { s.books.clone() })
        .unwrap_or_default();

    out.push(LoadedLibrary {
        id: PRIMARY_LIBRARY_ID.to_string(),
        name: primary_name,
        local_path: cfg.data_dir.clone(),
        is_primary: true,
        books: primary_books,
    });

    for lib in &cfg.libraries {
        let resolved: PathBuf = resolve_library_path(cfg, &lib.id)
            .unwrap_or_else(|_| -> PathBuf { cfg.data_dir.clone() });
        let books: Vec<Book> = stores
            .get(&lib.id)
            .map(|s: &MetadataStore| -> Vec<Book> { s.books.clone() })
            .unwrap_or_default();

        out.push(LoadedLibrary {
            id: lib.id.clone(),
            name: lib.name.clone(),
            local_path: resolved,
            is_primary: false,
            books,
        });
    }

    out
}

#[tauri::command]
pub async fn get_all_sync_statuses(
    state: State<'_, AppState>,
) -> Result<Vec<SyncTargetStatus>, String> {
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
        move || -> Result<Vec<SyncTargetStatus>, SyncError> {
            let mut results: Vec<SyncTargetStatus> =
                Vec::with_capacity(1 + cfg.libraries.len());
            results.push(sync::inspect_sync_status(&cfg, None)?);
            for lib in &cfg.libraries {
                results.push(sync::inspect_sync_status(
                    &cfg,
                    Some(lib.id.as_str()),
                )?);
            }
            Ok(results)
        },
    )
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: SyncError| -> String { e.to_string() })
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

    let pull_result: PullResult = tokio::task::spawn_blocking(
        move || -> Result<PullResult, SyncError> {
            sync::pull_library(&target)
        },
    )
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: SyncError| -> String { e.to_string() })?;

    let reloaded: MetadataStore = MetadataStore::load(&pull_result.local_path)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> = state
        .libraries
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, HashMap<String, MetadataStore>>>| -> String {
                "Libraries lock poisoned".to_string()
            },
        )?;
    let _: Option<MetadataStore> =
        stores.insert(pull_result.library_id.clone(), reloaded);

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

#[tauri::command]
pub async fn sync_auto_pull_libraries(
    state: State<'_, AppState>,
) -> Result<AutoPullSummary, String> {
    let cfg: Config = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .clone();

    let summary: AutoPullSummary =
        tokio::task::spawn_blocking(move || -> AutoPullSummary {
            sync::auto_pull_libraries(&cfg)
        })
        .await
        .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?;

    if !summary.updated.is_empty() {
        let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
            state.libraries.lock().map_err(
                |_: PoisonError<
                    MutexGuard<'_, HashMap<String, MetadataStore>>,
                >|
                 -> String {
                    "Libraries lock poisoned".to_string()
                },
            )?;

        for pull_res in &summary.updated {
            if let Ok(reloaded) = MetadataStore::load(&pull_res.local_path) {
                let _: Option<MetadataStore> =
                    stores.insert(pull_res.library_id.clone(), reloaded);
            }
        }
    }

    Ok(summary)
}
