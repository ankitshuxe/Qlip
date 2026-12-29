use anyhow::{Context, Result};
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QlipConfig {
    pub output_dir: PathBuf,
    #[serde(default)]
    pub clips_dir: Option<PathBuf>,
    #[serde(default)]
    pub workspace_dir: Option<PathBuf>,
    pub default_quality: String,
    pub default_cookies_browser: Option<String>,
    #[serde(default)]
    pub default_cookies_file: Option<PathBuf>,
    #[serde(default)]
    pub default_thumb_format: Option<String>,
    #[serde(default)]
    pub ai_provider: Option<String>,
    #[serde(default)]
    pub ai_api_key: Option<String>,
    #[serde(default)]
    pub ai_base_url: Option<String>,
    #[serde(default)]
    pub ai_model: Option<String>,
    #[serde(default)]
    pub stt_url: Option<String>,
    #[serde(default)]
    pub stt_api_key: Option<String>,
    #[serde(default)]
    pub stt_model: Option<String>,
    pub yt_dlp_path: Option<String>,
    pub ffmpeg_path: Option<String>,
}

impl QlipConfig {
    /// Folder where clipped videos are saved (falls back to `output_dir` if not set separately).
    pub fn effective_clips_dir(&self) -> PathBuf {
        self.clips_dir
            .clone()
            .unwrap_or_else(|| self.output_dir.clone())
    }
}

impl Default for QlipConfig {
    fn default() -> Self {
        Self {
            output_dir: default_output_dir(),
            clips_dir: None,
            workspace_dir: None,
            default_quality: "best".to_string(),
            default_cookies_browser: None,
            default_cookies_file: None,
            default_thumb_format: Some("png".to_string()),
            ai_provider: Some("auto".to_string()),
            ai_api_key: None,
            ai_base_url: None,
            ai_model: None,
            stt_url: None,
            stt_api_key: None,
            stt_model: None,
            yt_dlp_path: None,
            ffmpeg_path: None,
        }
    }
}

/// Open a native file picker for selecting a `cookies.txt` file (Windows, macOS, Linux).
pub fn pick_cookies_file_dialog() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let script = "Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.OpenFileDialog; \
             $d.Title = 'Select cookies.txt file'; \
             $d.Filter = 'Cookie files (*.txt)|*.txt|All files (*.*)|*.*'; \
             if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $d.FileName }";
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            None
        } else {
            Some(PathBuf::from(selected))
        }
    }

    #[cfg(target_os = "macos")]
    {
        let script = "POSIX path of (choose file with prompt \"Select cookies.txt file\")";
        let output = std::process::Command::new("osascript")
            .args(["-e", script])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            None
        } else {
            Some(PathBuf::from(selected))
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(output) = std::process::Command::new("zenity")
            .args(["--file-selection", "--title=Select cookies.txt file"])
            .output()
        {
            if output.status.success() {
                let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !selected.is_empty() {
                    return Some(PathBuf::from(selected));
                }
            }
            return None;
        }
        if let Ok(output) = std::process::Command::new("kdialog")
            .args(["--getopenfilename", ".", "*.txt|Cookie files"])
            .output()
        {
            if output.status.success() {
                let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !selected.is_empty() {
                    return Some(PathBuf::from(selected));
                }
            }
        }
        None
    }
}

/// Open a native folder picker dialog (Windows, macOS, Linux). Returns `None` if cancelled or headless.
pub fn pick_folder_dialog(
    description: &str,
    initial_dir: Option<&std::path::Path>,
) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let desc_escaped = description.replace('\'', "''");
        let init_line = match initial_dir {
            Some(p) if p.exists() => format!(
                "$d.SelectedPath = '{}';",
                p.display().to_string().replace('\'', "''")
            ),
            _ => String::new(),
        };
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
             $d.Description = '{desc_escaped}'; \
             $d.ShowNewFolderButton = $true; \
             {init_line} \
             if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.SelectedPath }}"
        );
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", &script])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            None
        } else {
            Some(PathBuf::from(selected))
        }
    }

    #[cfg(target_os = "macos")]
    {
        let desc_escaped = description.replace('"', "\\\"");
        let default_loc = match initial_dir {
            Some(p) if p.exists() => {
                format!(
                    " default location POSIX file \"{}\"",
                    p.display().to_string().replace('"', "\\\"")
                )
            }
            _ => String::new(),
        };
        let script =
            format!("POSIX path of (choose folder with prompt \"{desc_escaped}\"{default_loc})");
        let output = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            None
        } else {
            Some(PathBuf::from(selected))
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut zargs = vec![
            "--file-selection".to_string(),
            "--directory".to_string(),
            format!("--title={description}"),
        ];
        if let Some(p) = initial_dir.filter(|p| p.exists()) {
            zargs.push(format!("--filename={}/", p.display()));
        }
        if let Ok(output) = std::process::Command::new("zenity").args(&zargs).output() {
            if output.status.success() {
                let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !selected.is_empty() {
                    return Some(PathBuf::from(selected));
                }
            }
            return None;
        }
        let init = initial_dir
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| ".".to_string());
        if let Ok(output) = std::process::Command::new("kdialog")
            .args(["--getexistingdirectory", &init, "--title", description])
            .output()
        {
            if output.status.success() {
                let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !selected.is_empty() {
                    return Some(PathBuf::from(selected));
                }
            }
        }
        None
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
    let proj =
        ProjectDirs::from("com", "qlip", "qlip").context("Could not determine config directory")?;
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
