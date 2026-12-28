use anyhow::{Context, Result};
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QlipConfig {
    pub output_dir: PathBuf,
    pub default_quality: String,
    pub default_cookies_browser: Option<String>,
    pub yt_dlp_path: Option<String>,
    pub ffmpeg_path: Option<String>,
}

impl Default for QlipConfig {
    fn default() -> Self {
        Self {
            output_dir: default_output_dir(),
            default_quality: "best".to_string(),
            default_cookies_browser: None,
            yt_dlp_path: None,
            ffmpeg_path: None,
        }
    }
}

pub fn default_output_dir() -> PathBuf {
    if let Some(user_dirs) = UserDirs::new() {
        if let Some(dl) = user_dirs.download_dir() {
            return dl.join("Qlip");
        }
        return user_dirs.home_dir().join("Downloads").join("Qlip");
    }
    PathBuf::from("downloads")
}

pub fn config_file_path() -> Result<PathBuf> {
    let proj = ProjectDirs::from("com", "qlip", "qlip")
        .context("Could not determine config directory")?;
    Ok(proj.config_dir().join("config.toml"))
}

pub fn load_config() -> Result<QlipConfig> {
    let path = config_file_path()?;
    if !path.exists() {
        return Ok(QlipConfig::default());
    }
    let raw = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read config file at {}", path.display()))?;
    let cfg: QlipConfig = toml::from_str(&raw)
        .with_context(|| format!("Failed to parse config file at {}", path.display()))?;
    Ok(cfg)
}

pub fn save_config(cfg: &QlipConfig) -> Result<PathBuf> {
    let path = config_file_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let toml_str = toml::to_string_pretty(cfg)?;
    fs::write(&path, toml_str)?;
    Ok(path)
}
