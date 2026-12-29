use crate::config::QlipConfig;
use crate::platform::Platform;
use crate::time_util::format_seconds;
use anyhow::{bail, Context, Result};
use console::style;
use indicatif::{ProgressBar, ProgressStyle};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct MediaInfo {
    pub title: String,
    pub uploader: String,
    pub duration_sec: Option<u64>,
    pub is_live: bool,
    pub live_status: Option<String>,
    pub qualities: Vec<String>,
    pub platform: Platform,
}

#[derive(Debug, Clone)]
pub struct DownloadOptions {
    pub url: String,
    pub quality: String,
    pub clip_range: Option<(u64, u64)>,
    pub output_dir: PathBuf,
    pub filename: Option<String>,
    pub cookies_browser: Option<String>,
    pub cookies_file: Option<PathBuf>,
    pub live_from_start: bool,
    pub duration: Option<Duration>,
    pub thumbnail: bool,
    pub thumb_only: bool,
    pub thumb_format: Option<String>,
    pub fast_cut: bool,
}

#[derive(Deserialize)]
struct RawYtDlpInfo {
    title: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    duration: Option<f64>,
    is_live: Option<bool>,
    live_status: Option<String>,
    formats: Option<Vec<RawFormat>>,
}

#[derive(Deserialize)]
struct RawFormat {
    width: Option<u64>,
    height: Option<u64>,
}

/// Locate a binary (`yt-dlp` or `ffmpeg`) using config override, PATH, or common Windows install dirs.
pub fn find_binary(name: &str, override_path: Option<&str>) -> Option<PathBuf> {
    if let Some(custom) = override_path {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }

    let exe_name = if cfg!(windows) && !name.ends_with(".exe") {
        format!("{}.exe", name)
    } else {
        name.to_string()
    };

    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join(&exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if cfg!(windows) && name == "yt-dlp" {
        if let Ok(appdata) = env::var("APPDATA") {
            let py_base = PathBuf::from(appdata).join("Python");
            if let Ok(entries) = fs::read_dir(py_base) {
                for entry in entries.flatten() {
                    let candidate = entry.path().join("Scripts").join("yt-dlp.exe");
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
        if let Ok(local_appdata) = env::var("LOCALAPPDATA") {
            let winget_links = PathBuf::from(local_appdata)
                .join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join("yt-dlp.exe");
            if winget_links.is_file() {
                return Some(winget_links);
            }
        }
    }

    #[cfg(unix)]
    {
        let mut extra_dirs = vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ];
        if let Some(home) = env::var_os("HOME") {
            extra_dirs.push(PathBuf::from(home).join(".local").join("bin"));
        }
        for dir in extra_dirs {
            let candidate = dir.join(&exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Cross-platform curl binary name (ships built-in on Windows 10/11, macOS, and Linux).
pub fn curl_bin() -> &'static str {
    if cfg!(windows) {
        "curl.exe"
    } else {
        "curl"
    }
}

pub fn install_hint_yt_dlp() -> &'static str {
    if cfg!(target_os = "macos") {
        "brew install yt-dlp"
    } else if cfg!(target_os = "windows") {
        "winget install yt-dlp.yt-dlp"
    } else {
        "pipx install yt-dlp  (or pip install -U yt-dlp)"
    }
}

pub fn install_hint_ffmpeg() -> &'static str {
    if cfg!(target_os = "macos") {
        "brew install ffmpeg"
    } else if cfg!(target_os = "windows") {
        "winget install Gyan.FFmpeg"
    } else {
        "sudo apt install ffmpeg  (or dnf/pacman equivalent)"
    }
}

pub fn require_yt_dlp(cfg: &QlipConfig) -> Result<PathBuf> {
    find_binary("yt-dlp", cfg.yt_dlp_path.as_deref()).with_context(|| {
        format!(
            "Could not find `yt-dlp`. Install it via `{}`, or set `yt_dlp_path` in `qlip settings`.",
            install_hint_yt_dlp()
        )
    })
}

pub fn check_ffmpeg(cfg: &QlipConfig) -> Option<PathBuf> {
    find_binary("ffmpeg", cfg.ffmpeg_path.as_deref())
}

pub fn check_ffprobe(cfg: &QlipConfig) -> Option<PathBuf> {
    if let Some(ff) = check_ffmpeg(cfg) {
        if let Some(parent) = ff.parent() {
            let name = if cfg!(windows) {
                "ffprobe.exe"
            } else {
                "ffprobe"
            };
            let candidate = parent.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_binary("ffprobe", None)
}

fn apply_platform_flags(
    args: &mut Vec<String>,
    _platform: Platform,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
) {
    if let Some(file) = cookies_file {
        args.push("--cookies".into());
        args.push(file.to_string_lossy().to_string());
    } else if let Some(browser) = cookies_browser {
        args.push("--cookies-from-browser".into());
        args.push(browser.to_string());
    }
}

/// Returns true when yt-dlp failed due to Windows Chrome/Edge App-Bound Encryption (DPAPI).
pub fn is_dpapi_cookie_error(err: &str) -> bool {
    let lower = err.to_lowercase();
    lower.contains("failed to decrypt with dpapi") || lower.contains("app-bound encryption")
}

/// Returns true when yt-dlp failed due to YouTube's "Sign in to confirm you're not a bot" check.
pub fn is_youtube_bot_check(err: &str) -> bool {
    let lower = err.to_lowercase();
    lower.contains("sign in to confirm")
        || lower.contains("not a bot")
        || lower.contains("use --cookies-from-browser")
}

fn platform_error_hint(
    platform: Platform,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
    err: &str,
) -> &'static str {
    if cfg!(windows) && is_dpapi_cookie_error(err) {
        "\n\n╭─ Chrome/Edge Cookie Lock (Windows DPAPI) ──────────────────╮\n\
         │ Windows blocks external apps from reading Chrome/Edge      │\n\
         │ cookies directly. Two easy fixes that work 100%:           │\n\
         │   1. Export cookies.txt from Chrome/Edge (\"Get cookies.txt│\n\
         │      LOCALLY\" extension) and use `--cookies-file <path>`  │\n\
         │      or save it in `qlip settings`.                        │\n\
         │   2. Or sign into YouTube in Firefox & use `--cookies      │\n\
         │      firefox` (Firefox has no DPAPI lock).                 │\n\
         ╰────────────────────────────────────────────────────────────╯"
    } else if is_youtube_bot_check(err) && cookies_browser.is_none() && cookies_file.is_none() {
        "\n\n╭─ YouTube Verification Needed ──────────────────────────────╮\n\
         │ YouTube asked to verify your session. Try one of these:    │\n\
         │   1. `--cookies-file cookies.txt` (works on all OSes)      │\n\
         │   2. `--cookies firefox` (if signed in on Firefox)         │\n\
         │   Or save it permanently in `qlip settings`.               │\n\
         ╰────────────────────────────────────────────────────────────╯"
    } else if platform == Platform::Instagram && cookies_browser.is_none() && cookies_file.is_none()
    {
        "\n\n╭─ Instagram Login Needed ───────────────────────────────────╮\n\
         │ Try `--cookies-file cookies.txt` or `--cookies firefox`.   │\n\
         ╰────────────────────────────────────────────────────────────╯"
    } else {
        ""
    }
}

pub fn fetch_info(
    url: &str,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
    cfg: &QlipConfig,
) -> Result<MediaInfo> {
    let yt_dlp = require_yt_dlp(cfg)?;
    let platform = Platform::from_url(url);

    let mut args = vec![
        "--dump-single-json".to_string(),
        "--no-playlist".to_string(),
        "--no-warnings".to_string(),
        "--no-update".to_string(),
    ];
    apply_platform_flags(&mut args, platform, cookies_browser, cookies_file);
    args.push(url.to_string());

    let output = Command::new(&yt_dlp)
        .args(&args)
        .output()
        .with_context(|| format!("Failed to execute {}", yt_dlp.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let hint = platform_error_hint(platform, cookies_browser, cookies_file, &stderr);
        bail!("yt-dlp failed:\n{}{}", stderr.trim(), hint);
    }

    let raw: RawYtDlpInfo = serde_json::from_slice(&output.stdout)
        .context("Failed to parse media metadata JSON from yt-dlp")?;

    let mut heights = BTreeSet::new();
    if let Some(formats) = raw.formats {
        for f in formats {
            let tier = match (f.width, f.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => Some(w.min(h)),
                (_, Some(h)) => Some(h),
                _ => None,
            };
            if let Some(t) = tier {
                if t >= 240 {
                    heights.insert(t);
                }
            }
        }
    }

    let mut qualities = vec!["best".to_string()];
    for h in heights.into_iter().rev() {
        qualities.push(format!("{}p", h));
    }
    qualities.push("mp3".to_string());

    let is_live =
        raw.is_live.unwrap_or(false) || matches!(raw.live_status.as_deref(), Some("is_live"));

    Ok(MediaInfo {
        title: raw.title.unwrap_or_else(|| "Unknown Title".to_string()),
        uploader: raw
            .uploader
            .or(raw.channel)
            .unwrap_or_else(|| "Unknown".to_string()),
        duration_sec: raw.duration.map(|d| d.max(0.0) as u64),
        is_live,
        live_status: raw.live_status,
        qualities,
        platform,
    })
}

pub fn build_download_args(opts: &DownloadOptions, ffmpeg_path: Option<&Path>) -> Vec<String> {
    let platform = Platform::from_url(&opts.url);
    let mut args = vec![
        "--no-playlist".to_string(),
        "--newline".to_string(),
        "--no-warnings".to_string(),
        "--no-update".to_string(),
        "--progress-template".to_string(),
        "download:QLIP_PROG|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s".to_string(),
    ];

    if let Some(ff) = ffmpeg_path {
        if let Some(parent) = ff.parent() {
            args.push("--ffmpeg-location".into());
            args.push(parent.to_string_lossy().to_string());
        }
    }

    apply_platform_flags(
        &mut args,
        platform,
        opts.cookies_browser.as_deref(),
        opts.cookies_file.as_deref(),
    );

    let q_lower = opts.quality.trim().to_lowercase();
    let is_thumb_only = opts.thumb_only || q_lower == "thumb" || q_lower == "thumbnail";
    let write_thumb = opts.thumbnail || is_thumb_only;

    if is_thumb_only {
        args.push("--skip-download".into());
    } else if q_lower == "mp3" || q_lower == "audio" || q_lower == "audio (mp3)" {
        args.extend([
            "-f".into(),
            "bestaudio/best".into(),
            "-x".into(),
            "--audio-format".into(),
            "mp3".into(),
            "--audio-quality".into(),
            "192K".into(),
        ]);
    } else if q_lower == "best" {
        // Keep full 4K/1440p VP9/AV1 on precise `-q best` clips; only prefer H.264/AAC on `--fast-cut`.
        let fmt = if opts.clip_range.is_some() && opts.fast_cut {
            "bestvideo[vcodec^=avc1]+bestaudio[acodec^=mp4a]/bestvideo+bestaudio/best"
        } else {
            "bestvideo+bestaudio/best"
        };
        args.extend([
            "-f".into(),
            fmt.into(),
            "--merge-output-format".into(),
            "mp4".into(),
        ]);
    } else {
        let h = q_lower.trim_end_matches('p');
        let h_num = h.parse::<u64>().unwrap_or(0);
        // Orientation-aware selector: for landscape/square cap height, for vertical (Shorts/Reels) cap width.
        // Only prefer H.264/AAC on clips <= 1080p so 1440p/4K clips stay true 1440p/4K.
        let fmt = if opts.clip_range.is_some() && h_num > 0 && h_num <= 1080 {
            format!(
                "bestvideo[vcodec^=avc1][aspect_ratio>=1][height<={h}]+bestaudio[acodec^=mp4a]/bestvideo[vcodec^=avc1][aspect_ratio<1][width<={h}]+bestaudio[acodec^=mp4a]/bestvideo[aspect_ratio>=1][height<={h}]+bestaudio/bestvideo[aspect_ratio<1][width<={h}]+bestaudio/bestvideo[height<={h}]+bestaudio/best[height<={h}]/best"
            )
        } else {
            format!(
                "bestvideo[aspect_ratio>=1][height<={h}]+bestaudio/bestvideo[aspect_ratio<1][width<={h}]+bestaudio/bestvideo[height<={h}]+bestaudio/best[height<={h}]/best"
            )
        };
        args.extend([
            "-f".into(),
            fmt,
            "--merge-output-format".into(),
            "mp4".into(),
        ]);
    }

    if write_thumb {
        args.push("--write-thumbnail".into());
        let f_lower = opts
            .thumb_format
            .as_deref()
            .unwrap_or("png")
            .trim()
            .to_lowercase();
        if matches!(f_lower.as_str(), "png" | "jpg" | "webp") {
            args.push("--convert-thumbnails".into());
            args.push(f_lower);
        }
    }

    // Skip redundant HLS m3u8 manifest fetch on non-live YouTube clips (~500-1000ms faster).
    if platform == Platform::YouTube
        && opts.clip_range.is_some()
        && opts.duration.is_none()
        && !opts.live_from_start
        && !opts.url.to_lowercase().contains("/live")
    {
        args.push("--extractor-args".into());
        args.push("youtube:skip=hls".into());
    }

    if !is_thumb_only {
        if let Some((start, end)) = opts.clip_range {
            let section = format!("*{}-{}", format_seconds(start), format_seconds(end));
            args.push("--download-sections".into());
            args.push(section);
            if !opts.fast_cut {
                args.push("--force-keyframes-at-cuts".into());
                // Use veryfast preset when ffmpeg re-encodes keyframes for much lower CPU time.
                args.push("--downloader-args".into());
                args.push("ffmpeg_o:-preset veryfast -crf 22".into());
            }
        }

        if opts.live_from_start {
            args.push("--live-from-start".into());
        }
    }

    let template = match &opts.filename {
        Some(name) => {
            let clean = name
                .trim_end_matches(".mp4")
                .trim_end_matches(".mp3")
                .trim_end_matches(".png")
                .trim_end_matches(".jpg")
                .trim_end_matches(".webp");
            opts.output_dir.join(format!("{}.%(ext)s", clean))
        }
        None => opts.output_dir.join("%(title).120B [%(id)s].%(ext)s"),
    };
    args.push("-o".into());
    args.push(template.to_string_lossy().to_string());
    args.push(opts.url.clone());
    args
}

/// Terminate a child process and all of its descendants (e.g. ffmpeg spawned by yt-dlp).
fn kill_process_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        let pid = child.id() as libc::pid_t;
        unsafe {
            libc::killpg(pid, libc::SIGTERM);
        }
        std::thread::sleep(Duration::from_millis(150));
        unsafe {
            libc::killpg(pid, libc::SIGKILL);
        }
    }
    let _ = child.kill();
}

/// Snapshot filenames in `dir` with their last modified time so we can detect new/updated outputs.
fn snapshot_dir(dir: &Path) -> std::collections::HashMap<PathBuf, Option<std::time::SystemTime>> {
    let mut map = std::collections::HashMap::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let mtime = entry.metadata().ok().and_then(|m| m.modified().ok());
                map.insert(path, mtime);
            }
        }
    }
    map
}

/// Finalize any newly written `.part` files (e.g. `live.mp4.part` -> `live.mp4`) and remove `.ytdl` state files.
fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

fn print_saved_files(files: &[PathBuf]) {
    if files.is_empty() {
        return;
    }
    println!(
        "{}",
        style("╭─ Saved ────────────────────────────────────────────────────╮").green()
    );
    for f in files {
        let size = fs::metadata(f)
            .map(|m| format!(" ({})", format_bytes(m.len())))
            .unwrap_or_default();
        println!(
            "  {} {}{}",
            style("✓").green().bold(),
            f.display(),
            style(size).dim()
        );
    }
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").green()
    );
}

/// Finalize any newly written `.part` files.
/// On forced live-stream stops, yt-dlp leaves raw MPEG-TS bytes inside `.mp4.part`;
/// remuxing with `ffmpeg -c copy -movflags +faststart` turns it into a real, playable MP4.
fn finalize_live_part_files(
    dir: &Path,
    before: &std::collections::HashMap<PathBuf, Option<std::time::SystemTime>>,
    ffmpeg: Option<&Path>,
    remux_part_files: bool,
) -> Vec<PathBuf> {
    let mut finalized = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let mtime = entry.metadata().ok().and_then(|m| m.modified().ok());
            let changed = match before.get(&path) {
                None => true,
                Some(old) => old != &mtime,
            };
            if !changed {
                continue;
            }

            let file_name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };

            if file_name.ends_with(".ytdl") {
                let _ = fs::remove_file(&path);
                continue;
            }

            if let Some(target_name) = file_name.strip_suffix(".part") {
                let target_path = dir.join(target_name);
                if target_path.exists() {
                    let _ = fs::remove_file(&target_path);
                }
                let is_mp4 = target_name.to_lowercase().ends_with(".mp4");
                let mut remuxed = false;
                if remux_part_files && is_mp4 {
                    if let Some(ff) = ffmpeg {
                        // Brief retry loop in case Windows is still releasing the killed ffmpeg lock.
                        for attempt in 0..5 {
                            let status = Command::new(ff)
                                .args([
                                    "-y",
                                    "-loglevel",
                                    "error",
                                    "-fflags",
                                    "+genpts+discardcorrupt",
                                    "-i",
                                    &path.to_string_lossy(),
                                    "-c",
                                    "copy",
                                    "-movflags",
                                    "+faststart",
                                    &target_path.to_string_lossy(),
                                ])
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .status();
                            if matches!(status, Ok(st) if st.success())
                                && fs::metadata(&target_path).map(|m| m.len()).unwrap_or(0) > 0
                            {
                                let _ = fs::remove_file(&path);
                                finalized.push(target_path.clone());
                                remuxed = true;
                                break;
                            }
                            if attempt < 4 {
                                std::thread::sleep(Duration::from_millis(50));
                            }
                        }
                    }
                }
                if !remuxed {
                    let mut renamed = false;
                    for attempt in 0..5 {
                        if fs::rename(&path, &target_path).is_ok() {
                            finalized.push(target_path.clone());
                            renamed = true;
                            break;
                        }
                        if attempt < 4 {
                            std::thread::sleep(Duration::from_millis(30));
                        }
                    }
                    if !renamed {
                        finalized.push(path);
                    }
                }
            } else {
                finalized.push(path);
            }
        }
    }
    finalized
}

/// Extract an 11-character YouTube video ID from common watch/shorts/youtu.be/live URLs.
pub fn extract_youtube_id(url: &str) -> Option<String> {
    let candidates = ["v=", "/shorts/", "youtu.be/", "/live/", "/embed/"];
    for marker in candidates {
        if let Some(pos) = url.find(marker) {
            let rest = &url[pos + marker.len()..];
            let id: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if id.len() == 11 {
                return Some(id);
            }
        }
    }
    None
}

/// Fast-path for standalone YouTube thumbnails: fetches `maxresdefault.jpg` (or fallback)
/// directly from `i.ytimg.com` without starting Python/yt-dlp (~300ms vs ~7,700ms).
fn try_fast_youtube_thumb(opts: &DownloadOptions, ffmpeg: Option<&Path>) -> Option<PathBuf> {
    if opts.cookies_browser.is_some()
        || opts.cookies_file.is_some()
        || Platform::from_url(&opts.url) != Platform::YouTube
    {
        return None;
    }
    let id = extract_youtube_id(&opts.url)?;
    let base_name = opts
        .filename
        .as_deref()
        .map(|n| {
            n.trim_end_matches(".jpg")
                .trim_end_matches(".png")
                .trim_end_matches(".webp")
                .to_string()
        })
        .unwrap_or_else(|| format!("youtube_{}", id));

    let variants = ["maxresdefault.jpg", "sddefault.jpg", "hqdefault.jpg"];
    // Probe all three resolutions in parallel so even older videos without maxres finish in <1s.
    let results: Vec<(usize, Option<PathBuf>)> = std::thread::scope(|s| {
        let handles: Vec<_> = variants
            .iter()
            .enumerate()
            .map(|(idx, variant)| {
                let id_ref = id.as_str();
                let out_dir = &opts.output_dir;
                let base_ref = base_name.as_str();
                s.spawn(move || {
                    let probe_path = out_dir.join(format!("{}.__qlip_tmp_{}.jpg", base_ref, idx));
                    let thumb_url = format!("https://i.ytimg.com/vi/{}/{}", id_ref, variant);
                    let ok = Command::new(curl_bin())
                        .args([
                            "-fsSL",
                            "--max-time",
                            "8",
                            "-o",
                            &probe_path.to_string_lossy(),
                            &thumb_url,
                        ])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .map(|st| st.success())
                        .unwrap_or(false);
                    if ok && fs::metadata(&probe_path).map(|m| m.len()).unwrap_or(0) > 2048 {
                        (idx, Some(probe_path))
                    } else {
                        let _ = fs::remove_file(&probe_path);
                        (idx, None)
                    }
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });

    let mut chosen: Option<PathBuf> = None;
    let mut sorted = results;
    sorted.sort_by_key(|(idx, _)| *idx);
    for (_, maybe_path) in sorted {
        if let Some(p) = maybe_path {
            if chosen.is_none() {
                chosen = Some(p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }

    let temp_jpg = chosen?;

    let req_fmt = opts.thumb_format.as_deref().unwrap_or("png").to_lowercase();

    let final_path = if req_fmt == "png" || req_fmt == "webp" {
        let ff = ffmpeg?;
        let out_path = opts.output_dir.join(format!("{}.{}", base_name, req_fmt));
        let status = Command::new(ff)
            .args([
                "-y",
                "-loglevel",
                "error",
                "-i",
                &temp_jpg.to_string_lossy(),
                &out_path.to_string_lossy(),
            ])
            .status()
            .ok()?;
        let _ = fs::remove_file(&temp_jpg);
        if status.success() && out_path.is_file() {
            out_path
        } else {
            return None;
        }
    } else {
        let out_path = opts.output_dir.join(format!("{}.jpg", base_name));
        if out_path.exists() {
            let _ = fs::remove_file(&out_path);
        }
        fs::rename(&temp_jpg, &out_path).ok()?;
        out_path
    };

    Some(final_path)
}

pub fn run_download(opts: &DownloadOptions, cfg: &QlipConfig) -> Result<()> {
    let yt_dlp = require_yt_dlp(cfg)?;
    let ffmpeg = check_ffmpeg(cfg);
    if ffmpeg.is_none() {
        eprintln!(
            "{} `ffmpeg` not found on PATH; merging 1080p+, clipping, or MP3 extraction may fail.",
            style("Warning:").yellow().bold()
        );
    }

    fs::create_dir_all(&opts.output_dir).with_context(|| {
        format!(
            "Could not create output directory {}",
            opts.output_dir.display()
        )
    })?;

    let q_lower = opts.quality.trim().to_lowercase();
    let is_thumb_only = opts.thumb_only || q_lower == "thumb" || q_lower == "thumbnail";
    if is_thumb_only {
        if let Some(saved_path) = try_fast_youtube_thumb(opts, ffmpeg.as_deref()) {
            println!("{} Download complete.", style("✓").green().bold());
            print_saved_files(&[saved_path]);
            return Ok(());
        }
    }

    let before_snapshot = snapshot_dir(&opts.output_dir);
    let args = build_download_args(opts, ffmpeg.as_deref());

    println!(
        "{} Saving to {}",
        style("==>").cyan().bold(),
        style(opts.output_dir.display()).underlined()
    );
    if let Some((s, e)) = opts.clip_range {
        println!(
            "{} Clipping range: {} -> {}",
            style("==>").cyan().bold(),
            format_seconds(s),
            format_seconds(e)
        );
    }
    if let Some(dur) = opts.duration {
        println!(
            "{} Live recording timer: {:?} (press Ctrl+C anytime to stop)",
            style("==>").cyan().bold(),
            dur
        );
    }

    let mut cmd = Command::new(&yt_dlp);
    cmd.args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child: Child = cmd
        .spawn()
        .with_context(|| format!("Failed to start {}", yt_dlp.display()))?;

    let interrupted = Arc::new(AtomicBool::new(false));
    let int_flag = Arc::clone(&interrupted);
    let _ = ctrlc::set_handler(move || {
        int_flag.store(true, Ordering::SeqCst);
    });

    let pb = ProgressBar::new(1000);
    pb.set_style(
        ProgressStyle::with_template("{spinner:.cyan} [{bar:32.cyan/blue}] {pos:>5}% | {msg}")
            .unwrap()
            .progress_chars("=>-"),
    );
    pb.set_message("Starting...");

    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");

    let stderr_handle = std::thread::spawn(move || {
        let reader = BufReader::new(stderr);
        let mut lines = std::collections::VecDeque::with_capacity(200);
        for line in reader.lines().map_while(Result::ok) {
            if lines.len() >= 200 {
                lines.pop_front();
            }
            lines.push_back(line);
        }
        lines.into_iter().collect::<Vec<_>>()
    });

    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });

    let start_time = Instant::now();
    let mut timed_out = false;

    loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => {
                let mut batch = vec![line];
                while let Ok(next) = rx.try_recv() {
                    batch.push(next);
                }
                for l in batch {
                    if let Some(rest) = l.strip_prefix("QLIP_PROG|") {
                        let parts: Vec<&str> = rest.split('|').collect();
                        if parts.len() >= 3 {
                            let pct_str = parts[0].trim().trim_end_matches('%');
                            let speed = parts[1].trim();
                            let eta = parts[2].trim();
                            if let Ok(pct) = pct_str.parse::<f64>() {
                                pb.set_position((pct * 10.0).clamp(0.0, 1000.0) as u64);
                                pb.set_message(format!("{:.1}% | {} | ETA {}", pct, speed, eta));
                            } else {
                                pb.set_message(format!("{} | ETA {}", speed, eta));
                            }
                        }
                    } else if l.contains("[Merger]")
                        || l.contains("[ExtractAudio]")
                        || l.contains("[ThumbnailsConvertor]")
                    {
                        pb.set_message("Post-processing with ffmpeg...");
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {}
        }

        if interrupted.load(Ordering::SeqCst) {
            pb.finish_with_message("Stopping (Ctrl+C)...");
            kill_process_tree(&mut child);
            break;
        }

        if let Some(max_dur) = opts.duration {
            if start_time.elapsed() >= max_dur {
                timed_out = true;
                pb.finish_with_message("Recording duration reached, finalizing...");
                kill_process_tree(&mut child);
                break;
            }
        }

        if let Some(status) = child.try_wait()? {
            let stderr_lines = stderr_handle.join().unwrap_or_default();
            if status.success() {
                pb.finish_with_message("Done!");
                println!("{} Download complete.", style("✓").green().bold());
                let saved = finalize_live_part_files(
                    &opts.output_dir,
                    &before_snapshot,
                    ffmpeg.as_deref(),
                    false,
                );
                print_saved_files(&saved);
                return Ok(());
            } else {
                pb.abandon_with_message("Failed");
                let err_text = stderr_lines.join("\n");
                let hint = platform_error_hint(
                    Platform::from_url(&opts.url),
                    opts.cookies_browser.as_deref(),
                    opts.cookies_file.as_deref(),
                    &err_text,
                );
                bail!("yt-dlp exited with error:\n{}{}", err_text.trim(), hint);
            }
        }
    }

    let _ = child.wait();
    let _ = stderr_handle.join();
    let saved =
        finalize_live_part_files(&opts.output_dir, &before_snapshot, ffmpeg.as_deref(), true);
    if timed_out {
        println!(
            "{} Live recording stopped after {:?}.",
            style("✓").green().bold(),
            opts.duration.unwrap(),
        );
    } else if interrupted.load(Ordering::SeqCst) {
        println!("{} Stopped by user.", style("!").yellow().bold(),);
    }
    print_saved_files(&saved);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_opts() -> DownloadOptions {
        DownloadOptions {
            url: "https://www.youtube.com/watch?v=jNQXAC9IVRw".into(),
            quality: "best".into(),
            clip_range: None,
            output_dir: PathBuf::from("out"),
            filename: Some("test".into()),
            cookies_browser: None,
            cookies_file: None,
            live_from_start: false,
            duration: None,
            thumbnail: false,
            thumb_only: false,
            thumb_format: None,
            fast_cut: false,
        }
    }

    #[test]
    fn test_build_args_fast_cut() {
        let mut opts = sample_opts();
        opts.clip_range = Some((0, 5));
        opts.fast_cut = true;
        let args = build_download_args(&opts, None);
        assert!(args.contains(&"--download-sections".to_string()));
        assert!(!args.contains(&"--force-keyframes-at-cuts".to_string()));
    }

    #[test]
    fn test_extract_youtube_id() {
        assert_eq!(
            extract_youtube_id("https://www.youtube.com/watch?v=jNQXAC9IVRw"),
            Some("jNQXAC9IVRw".into())
        );
        assert_eq!(
            extract_youtube_id("https://www.youtube.com/shorts/0HAETg7L15o"),
            Some("0HAETg7L15o".into())
        );
        assert_eq!(
            extract_youtube_id("https://youtu.be/dQw4w9WgXcQ?t=10"),
            Some("dQw4w9WgXcQ".into())
        );
    }

    #[test]
    fn test_best_clip_preserves_4k_unless_fast_cut() {
        let mut opts = sample_opts();
        opts.clip_range = Some((0, 5));
        opts.fast_cut = false;
        let args = build_download_args(&opts, None);
        let fmt_idx = args.iter().position(|a| a == "-f").unwrap() + 1;
        assert_eq!(args[fmt_idx], "bestvideo+bestaudio/best");

        opts.fast_cut = true;
        let fast_args = build_download_args(&opts, None);
        let fast_idx = fast_args.iter().position(|a| a == "-f").unwrap() + 1;
        assert!(fast_args[fast_idx].contains("vcodec^=avc1"));
    }

    #[test]
    fn test_default_thumb_is_png() {
        let mut opts = sample_opts();
        opts.thumb_only = true;
        opts.thumb_format = None;
        let args = build_download_args(&opts, None);
        assert!(args.contains(&"--convert-thumbnails".to_string()));
        assert!(args.contains(&"png".to_string()));
    }

    #[test]
    fn test_is_youtube_bot_check() {
        assert!(is_youtube_bot_check(
            "ERROR: [youtube] 0KWKoEOGEdA: Sign in to confirm you're not a bot."
        ));
        assert!(!is_youtube_bot_check("ERROR: Video unavailable"));
    }

    #[test]
    fn test_build_args_thumbnail_only() {
        let mut opts = sample_opts();
        opts.thumb_only = true;
        opts.thumb_format = Some("png".into());
        let args = build_download_args(&opts, None);
        assert!(args.contains(&"--skip-download".to_string()));
        assert!(args.contains(&"--write-thumbnail".to_string()));
        assert!(args.contains(&"--convert-thumbnails".to_string()));
        assert!(args.contains(&"png".to_string()));
    }

    #[test]
    fn test_build_args_video_with_original_thumbnail() {
        let mut opts = sample_opts();
        opts.thumbnail = true;
        opts.thumb_format = Some("best".into());
        let args = build_download_args(&opts, None);
        assert!(!args.contains(&"--skip-download".to_string()));
        assert!(args.contains(&"--write-thumbnail".to_string()));
        assert!(!args.contains(&"--convert-thumbnails".to_string()));
    }
}
