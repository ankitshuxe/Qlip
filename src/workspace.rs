use crate::config::QlipConfig;
use anyhow::Result;
use serde::Serialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Workspace {
    pub root: PathBuf,
    pub downloads: PathBuf,
    pub transcripts: PathBuf,
    pub segments: PathBuf,
    pub output: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirStats {
    pub path: String,
    pub files: usize,
    pub size_mb: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetEntry {
    pub category: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
}

impl Workspace {
    /// Resolve workspace root precedence:
    /// 1. `QLIP_WORKSPACE_DIR` env var
    /// 2. `cfg.workspace_dir` in config.toml
    /// 3. `./.qlip` if it already exists in the current directory
    /// 4. `~/.qlip`
    pub fn resolve(cfg: &QlipConfig) -> Self {
        let root = if let Ok(env_dir) = env::var("QLIP_WORKSPACE_DIR") {
            let trimmed = env_dir.trim();
            if !trimmed.is_empty() {
                PathBuf::from(trimmed)
            } else {
                default_workspace_root(cfg)
            }
        } else {
            default_workspace_root(cfg)
        };

        Self {
            downloads: root.join("downloads"),
            transcripts: root.join("transcripts"),
            segments: root.join("segments"),
            output: root.join("output"),
            root,
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.root,
            &self.downloads,
            &self.transcripts,
            &self.segments,
            &self.output,
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn dir_for(&self, category: &str) -> Option<&Path> {
        match category.to_lowercase().as_str() {
            "downloads" | "download" | "dl" => Some(&self.downloads),
            "transcripts" | "transcript" | "subs" => Some(&self.transcripts),
            "segments" | "segment" | "seg" => Some(&self.segments),
            "output" | "out" | "outputs" => Some(&self.output),
            _ => None,
        }
    }

    pub fn list_assets(&self, category: &str) -> Vec<AssetEntry> {
        let cats: Vec<(&str, &Path)> = if category.eq_ignore_ascii_case("all") {
            vec![
                ("downloads", &self.downloads),
                ("transcripts", &self.transcripts),
                ("segments", &self.segments),
                ("output", &self.output),
            ]
        } else if let Some(dir) = self.dir_for(category) {
            vec![(category, dir)]
        } else {
            return vec![];
        };

        let mut entries = Vec::new();
        for (label, dir) in cats {
            if let Ok(rd) = fs::read_dir(dir) {
                for item in rd.flatten() {
                    let path = item.path();
                    if path.is_file() {
                        let size_bytes = item.metadata().map(|m| m.len()).unwrap_or(0);
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        entries.push(AssetEntry {
                            category: label.to_string(),
                            name,
                            path: path.to_string_lossy().to_string(),
                            size_bytes,
                        });
                    }
                }
            }
        }
        entries.sort_by(|a, b| a.category.cmp(&b.category).then(a.name.cmp(&b.name)));
        entries
    }
}

fn default_workspace_root(cfg: &QlipConfig) -> PathBuf {
    if let Some(ref custom) = cfg.workspace_dir {
        return custom.clone();
    }
    let local = PathBuf::from(".qlip");
    if local.is_dir() {
        return local;
    }
    if let Some(home) = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")) {
        return PathBuf::from(home).join(".qlip");
    }
    PathBuf::from(".qlip")
}

pub fn dir_stats(dir: &Path) -> DirStats {
    let mut files = 0usize;
    let mut bytes = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for item in rd.flatten() {
            let p = item.path();
            if p.is_file() {
                files += 1;
                bytes += item.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    let size_mb = ((bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0;
    DirStats {
        path: dir.to_string_lossy().to_string(),
        files,
        size_mb,
    }
}

/// Check if a downloaded MP4 for `video_id` (and optional section) already exists in `dir`.
#[allow(dead_code)]
pub fn find_cached_download(
    dir: &Path,
    video_id: &str,
    section: Option<(u64, u64)>,
) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let id_tag = format!("[{}]", video_id);
    let target = match section {
        Some((s, e)) => format!("{} _{}s-{}s", id_tag, s, e).replace(' ', ""),
        None => id_tag.clone(),
    };
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let name = match p.file_name().and_then(|n| n.to_str()) {
                Some(n) => n,
                None => continue,
            };
            if !name.ends_with(".mp4") || !name.contains(&target) {
                continue;
            }
            if section.is_none() && name.contains(&format!("{}_", id_tag)) {
                continue;
            }
            if entry.metadata().map(|m| m.len()).unwrap_or(0) > 1024 {
                return Some(p);
            }
        }
    }
    None
}
