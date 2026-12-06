use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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
}

fn default_theme() -> Theme {
    Theme::Gruvbox
}

fn default_data_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".mwaune")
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
    let path = library_config_path(data_dir);

    if path.exists() {
        let raw = std::fs::read_to_string(&path)?;
        let mut cfg = parse_config(&raw)?;
        cfg.data_dir = data_dir.to_path_buf();
        Ok(cfg)
    } else {
        Ok(Config {
            data_dir: data_dir.to_path_buf(),
            ..Config::default()
        })
    }
}

pub fn is_nix_managed(data_dir: &Path) -> bool {
    std::fs::symlink_metadata(&library_config_path(data_dir))
        .map(|m| m.file_type().is_symlink())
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
