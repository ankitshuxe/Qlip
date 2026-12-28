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
    pub live_from_start: bool,
    pub duration: Option<Duration>,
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

    None
}

pub fn require_yt_dlp(cfg: &QlipConfig) -> Result<PathBuf> {
    find_binary("yt-dlp", cfg.yt_dlp_path.as_deref()).context(
        "Could not find `yt-dlp.exe`. Install it via `winget install yt-dlp.yt-dlp` or `pip install yt-dlp`, or set `yt_dlp_path` in `qlip config`.",
    )
}

pub fn check_ffmpeg(cfg: &QlipConfig) -> Option<PathBuf> {
    find_binary("ffmpeg", cfg.ffmpeg_path.as_deref())
}

fn apply_platform_flags(args: &mut Vec<String>, platform: Platform, cookies: Option<&str>) {
    match platform {
        Platform::Kick => {
            args.push("--impersonate".into());
            args.push("chrome".into());
        }
        Platform::YouTube => {
            if cookies.is_none() {
                args.push("--extractor-args".into());
                args.push("youtube:player_client=android".into());
            }
        }
        _ => {}
    }
    if let Some(browser) = cookies {
        args.push("--cookies-from-browser".into());
        args.push(browser.to_string());
    }
}

pub fn fetch_info(url: &str, cookies: Option<&str>, cfg: &QlipConfig) -> Result<MediaInfo> {
    let yt_dlp = require_yt_dlp(cfg)?;
    let platform = Platform::from_url(url);

    let mut args = vec![
        "--dump-single-json".to_string(),
        "--no-playlist".to_string(),
        "--no-warnings".to_string(),
    ];
    apply_platform_flags(&mut args, platform, cookies);
    args.push(url.to_string());

    let output = Command::new(&yt_dlp)
        .args(&args)
        .output()
        .with_context(|| format!("Failed to execute {}", yt_dlp.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let hint = if platform == Platform::Instagram && cookies.is_none() {
            "\nTip: Instagram often requires login cookies. Try adding `--cookies chrome` (or edge/firefox)."
        } else {
            ""
        };
        bail!("yt-dlp failed:\n{}{}", stderr.trim(), hint);
    }

    let raw: RawYtDlpInfo = serde_json::from_slice(&output.stdout)
        .context("Failed to parse media metadata JSON from yt-dlp")?;

    let mut heights = BTreeSet::new();
    if let Some(formats) = raw.formats {
        for f in formats {
            if let Some(h) = f.height {
                if h >= 240 {
                    heights.insert(h);
                }
            }
        }
    }

    let mut qualities = vec!["best".to_string()];
    for h in heights.into_iter().rev() {
        qualities.push(format!("{}p", h));
    }
    qualities.push("mp3".to_string());

    let is_live = raw.is_live.unwrap_or(false)
        || matches!(raw.live_status.as_deref(), Some("is_live"));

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
        "--progress-template".to_string(),
        "download:QLIP_PROG|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s".to_string(),
    ];

    if let Some(ff) = ffmpeg_path {
        if let Some(parent) = ff.parent() {
            args.push("--ffmpeg-location".into());
            args.push(parent.to_string_lossy().to_string());
        }
    }

    apply_platform_flags(&mut args, platform, opts.cookies_browser.as_deref());

    let q_lower = opts.quality.trim().to_lowercase();
    if q_lower == "mp3" || q_lower == "audio" || q_lower == "audio (mp3)" {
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
        args.extend([
            "-f".into(),
            "bestvideo+bestaudio/best".into(),
            "--merge-output-format".into(),
            "mp4".into(),
        ]);
    } else {
        let h = q_lower.trim_end_matches('p');
        let fmt = format!("bestvideo[height<={h}]+bestaudio/best[height<={h}]/best");
        args.extend([
            "-f".into(),
            fmt,
            "--merge-output-format".into(),
            "mp4".into(),
        ]);
    }

    if let Some((start, end)) = opts.clip_range {
        let section = format!("*{}-{}", format_seconds(start), format_seconds(end));
        args.push("--download-sections".into());
        args.push(section);
        args.push("--force-keyframes-at-cuts".into());
    }

    if opts.live_from_start {
        args.push("--live-from-start".into());
    }

    let template = match &opts.filename {
        Some(name) => {
            let clean = name.trim_end_matches(".mp4").trim_end_matches(".mp3");
            opts.output_dir.join(format!("{}.%(ext)s", clean))
        }
        None => opts.output_dir.join("%(title).120B [%(id)s].%(ext)s"),
    };
    args.push("-o".into());
    args.push(template.to_string_lossy().to_string());
    args.push(opts.url.clone());
    args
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

    let mut child: Child = Command::new(&yt_dlp)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to start {}", yt_dlp.display()))?;

    let interrupted = Arc::new(AtomicBool::new(false));
    let int_flag = Arc::clone(&interrupted);
    let _ = ctrlc::set_handler(move || {
        int_flag.store(true, Ordering::SeqCst);
    });

    let pb = ProgressBar::new(1000);
    pb.set_style(
        ProgressStyle::with_template(
            "{spinner:.cyan} [{bar:32.cyan/blue}] {pos:>5}% | {msg}",
        )
        .unwrap()
        .progress_chars("=>-"),
    );
    pb.set_message("Starting...");

    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");

    let stderr_handle = std::thread::spawn(move || {
        let reader = BufReader::new(stderr);
        let mut lines = Vec::new();
        for line in reader.lines().map_while(Result::ok) {
            lines.push(line);
        }
        lines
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
        while let Ok(line) = rx.try_recv() {
            if let Some(rest) = line.strip_prefix("QLIP_PROG|") {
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
            } else if line.contains("[Merger]") || line.contains("[ExtractAudio]") {
                pb.set_message("Post-processing with ffmpeg...");
            }
        }

        if interrupted.load(Ordering::SeqCst) {
            pb.finish_with_message("Stopping (Ctrl+C)...");
            let _ = child.kill();
            break;
        }

        if let Some(max_dur) = opts.duration {
            if start_time.elapsed() >= max_dur {
                timed_out = true;
                pb.finish_with_message("Recording duration reached, finalizing...");
                let _ = child.kill();
                break;
            }
        }

        if let Some(status) = child.try_wait()? {
            let stderr_lines = stderr_handle.join().unwrap_or_default();
            if status.success() {
                pb.finish_with_message("Done!");
                println!("{} Download complete.", style("✓").green().bold());
                return Ok(());
            } else {
                pb.abandon_with_message("Failed");
                let err_text = stderr_lines.join("\n");
                let hint = if Platform::from_url(&opts.url) == Platform::Instagram
                    && opts.cookies_browser.is_none()
                {
                    "\nTip: For Instagram, try `--cookies chrome` (or edge/firefox)."
                } else {
                    ""
                };
                bail!("yt-dlp exited with error:\n{}{}", err_text.trim(), hint);
            }
        }

        std::thread::sleep(Duration::from_millis(100));
    }

    let _ = child.wait();
    if timed_out {
        println!(
            "{} Live recording stopped after {:?}. Check {}",
            style("✓").green().bold(),
            opts.duration.unwrap(),
            opts.output_dir.display()
        );
    } else if interrupted.load(Ordering::SeqCst) {
        println!(
            "{} Stopped by user. Partial/recorded file (if any) is in {}",
            style("!").yellow().bold(),
            opts.output_dir.display()
        );
    }
    Ok(())
}
