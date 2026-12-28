use crate::config::{config_file_path, pick_folder_dialog, save_config, QlipConfig};
use crate::runner::{fetch_info, require_yt_dlp, run_download, DownloadOptions};
use crate::time_util::{format_seconds, parse_clip_range, parse_duration_str};
use anyhow::Result;
use console::style;
use dialoguer::{theme::ColorfulTheme, Input, Select};
use indicatif::{ProgressBar, ProgressStyle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn prompt_cookies_if_instagram(url: &str, current: Option<String>, theme: &ColorfulTheme) -> Result<Option<String>> {
    if url.to_lowercase().contains("instagram.com") && current.is_none() {
        let cookie_choices = vec!["None", "chrome", "edge", "firefox", "brave"];
        let idx = Select::with_theme(theme)
            .with_prompt("Instagram may need browser cookies. Use cookies from")
            .items(&cookie_choices)
            .default(0)
            .interact()?;
        if idx > 0 {
            return Ok(Some(cookie_choices[idx].to_string()));
        }
    }
    Ok(current)
}

fn fetch_info_with_spinner(url: &str, cookies: Option<&str>, cfg: &QlipConfig) -> Result<crate::runner::MediaInfo> {
    let spinner = ProgressBar::new_spinner();
    spinner.set_style(ProgressStyle::with_template("{spinner:.cyan} {msg}").unwrap());
    spinner.set_message("Fetching media info...");
    spinner.enable_steady_tick(Duration::from_millis(80));
    let info = fetch_info(url.trim(), cookies, cfg);
    spinner.finish_and_clear();
    info
}

fn pick_or_type_folder(label: &str, current: &Path, theme: &ColorfulTheme) -> Result<Option<PathBuf>> {
    let choices = vec![
        "Open folder picker window (recommended)",
        "Type or paste a folder path",
        "Cancel",
    ];
    let idx = Select::with_theme(theme)
        .with_prompt(format!("Choose {}", label))
        .items(&choices)
        .default(0)
        .interact()?;

    match idx {
        0 => {
            println!("{} Opening Windows folder picker...", style("==>").cyan().bold());
            if let Some(selected) = pick_folder_dialog(&format!("Select Qlip {}", label), Some(current)) {
                Ok(Some(selected))
            } else {
                println!("{}", style("Folder picker cancelled.").dim());
                Ok(None)
            }
        }
        1 => {
            let input: String = Input::with_theme(theme)
                .with_prompt(format!("Enter {} path", label))
                .default(current.to_string_lossy().to_string())
                .interact_text()?;
            let trimmed = input.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(PathBuf::from(trimmed)))
            }
        }
        _ => Ok(None),
    }
}

pub fn print_settings(cfg: &QlipConfig) -> Result<()> {
    let path = config_file_path()?;
    println!("{}", style("Current Qlip Settings").cyan().bold());
    println!("  Settings file   : {}", path.display());
    println!("  Downloads folder: {}", cfg.output_dir.display());
    let clips_label = match &cfg.clips_dir {
        Some(p) => p.display().to_string(),
        None => format!("{} (same as Downloads)", cfg.output_dir.display()),
    };
    println!("  Clips folder    : {}", clips_label);
    println!("  Default quality : {}", cfg.default_quality);
    println!(
        "  Thumbnail format: {}",
        cfg.default_thumb_format.as_deref().unwrap_or("best")
    );
    println!(
        "  Browser cookies : {}",
        cfg.default_cookies_browser.as_deref().unwrap_or("none")
    );
    Ok(())
}

pub fn run_settings_menu(cfg: &mut QlipConfig, run_doctor_fn: fn(&QlipConfig)) -> Result<()> {
    let theme = ColorfulTheme::default();
    loop {
        println!();
        print_settings(cfg)?;
        println!();

        let items = vec![
            "Change Downloads folder (videos, audio, live, thumbnails)",
            "Change Clips folder (for clipped videos)",
            "Change default video quality",
            "Change default thumbnail format",
            "Change default browser cookies",
            "Check setup (yt-dlp, ffmpeg, ffprobe)",
            "Update yt-dlp",
            "Reset all settings to defaults",
            "Back / Done",
        ];

        let choice = Select::with_theme(&theme)
            .with_prompt("Qlip Settings")
            .items(&items)
            .default(0)
            .interact()?;

        let mut changed = false;
        match choice {
            0 => {
                if let Some(dir) = pick_or_type_folder("Downloads folder", &cfg.output_dir, &theme)? {
                    cfg.output_dir = dir;
                    changed = true;
                }
            }
            1 => {
                let current_clips = cfg.effective_clips_dir();
                if let Some(dir) = pick_or_type_folder("Clips folder", &current_clips, &theme)? {
                    cfg.clips_dir = Some(dir);
                    changed = true;
                }
            }
            2 => {
                let qualities = vec!["best", "2160p", "1440p", "1080p", "720p", "480p", "360p", "mp3"];
                let idx = Select::with_theme(&theme)
                    .with_prompt("Default quality")
                    .items(&qualities)
                    .default(0)
                    .interact()?;
                cfg.default_quality = qualities[idx].to_string();
                changed = true;
            }
            3 => {
                let fmts = vec!["best (original highest quality)", "png", "jpg", "webp"];
                let idx = Select::with_theme(&theme)
                    .with_prompt("Default thumbnail format")
                    .items(&fmts)
                    .default(0)
                    .interact()?;
                cfg.default_thumb_format = Some(match idx {
                    1 => "png",
                    2 => "jpg",
                    3 => "webp",
                    _ => "best",
                }.to_string());
                changed = true;
            }
            4 => {
                let browsers = vec!["none", "chrome", "edge", "firefox", "brave"];
                let idx = Select::with_theme(&theme)
                    .with_prompt("Default browser for cookies")
                    .items(&browsers)
                    .default(0)
                    .interact()?;
                cfg.default_cookies_browser = if idx == 0 {
                    None
                } else {
                    Some(browsers[idx].to_string())
                };
                changed = true;
            }
            5 => {
                println!();
                run_doctor_fn(cfg);
            }
            6 => {
                let yt_dlp = require_yt_dlp(cfg)?;
                println!("{} Updating yt-dlp...", style("==>").cyan().bold());
                let _ = Command::new(&yt_dlp).arg("-U").status()?;
            }
            7 => {
                *cfg = QlipConfig::default();
                changed = true;
            }
            _ => break,
        }

        if changed {
            let path = save_config(cfg)?;
            println!("{} Saved settings to {}", style("✓").green().bold(), path.display());
        }
    }
    Ok(())
}

pub fn run_interactive(cfg: &mut QlipConfig, run_doctor_fn: fn(&QlipConfig)) -> Result<()> {
    let theme = ColorfulTheme::default();
    println!(
        "{} {}",
        style("QLIP").cyan().bold(),
        style("Easy Video, Clip & Thumbnail Downloader").dim()
    );
    println!();

    let home_items = vec![
        "Download a video, audio (MP3), or live stream",
        "Clip a short part of a video (Start - End)",
        "Download highest-quality thumbnail only",
        "Inspect video / stream info",
        "Settings (pick save folders, quality, cookies, updates)",
        "Exit",
    ];

    let action = Select::with_theme(&theme)
        .with_prompt("What would you like to do?")
        .items(&home_items)
        .default(0)
        .interact()?;

    match action {
        4 => return run_settings_menu(cfg, run_doctor_fn),
        5 => return Ok(()),
        _ => {}
    }

    let url: String = Input::with_theme(&theme)
        .with_prompt("Paste URL (YouTube, Shorts, YT Live, Twitch, Instagram, Kick)")
        .interact_text()?;
    let url = url.trim().to_string();

    let cookies = prompt_cookies_if_instagram(&url, cfg.default_cookies_browser.clone(), &theme)?;
    let info = fetch_info_with_spinner(&url, cookies.as_deref(), cfg)?;

    let dur_label = if info.is_live {
        style("LIVE").red().bold().to_string()
    } else if let Some(d) = info.duration_sec {
        format_seconds(d)
    } else {
        "Unknown".to_string()
    };

    println!(
        "  {} {} ({} | {} | {})",
        style("Title:").bold(),
        info.title,
        info.platform.label(),
        info.uploader,
        dur_label
    );

    if action == 3 {
        println!("  Qualities: {}", info.qualities.join(", "));
        return Ok(());
    }

    let mut clip_range = None;
    let mut live_from_start = false;
    let mut duration = None;
    let mut forced_mp3 = false;
    let mut thumb_only = action == 2;
    let mut save_thumb = thumb_only;
    let mut fast_cut = false;

    if action == 1 && !info.is_live {
        let range_str: String = Input::with_theme(&theme)
            .with_prompt("Clip range (START-END, e.g. 0:10-0:30 or 00:01:20-00:02:45)")
            .interact_text()?;
        clip_range = Some(parse_clip_range(&range_str)?);
        let cut_choices = vec!["Precise cut (recommended)", "Fast cut (quicker, no re-encode)"];
        fast_cut = Select::with_theme(&theme)
            .with_prompt("Cut mode")
            .items(&cut_choices)
            .default(0)
            .interact()?
            == 1;
    } else if action == 0 {
        let modes = if info.is_live {
            vec![
                "Record Live Stream (until Ctrl+C or timer)",
                "Record Live Stream from Start (DVR)",
                "Audio Only (MP3)",
                "Thumbnail Only (Highest Quality)",
            ]
        } else {
            vec![
                "Full Video",
                "Audio Only (MP3)",
                "Video + High-Quality Thumbnail",
            ]
        };

        let mode_idx = Select::with_theme(&theme)
            .with_prompt("Select mode")
            .items(&modes)
            .default(0)
            .interact()?;

        if info.is_live {
            match mode_idx {
                1 => live_from_start = true,
                2 => forced_mp3 = true,
                3 => {
                    thumb_only = true;
                    save_thumb = true;
                }
                _ => {}
            }
            if !thumb_only {
                let dur_str: String = Input::with_theme(&theme)
                    .with_prompt("Recording duration (e.g. 5m, 30s, or blank for manual Ctrl+C)")
                    .allow_empty(true)
                    .interact_text()?;
                if !dur_str.trim().is_empty() {
                    duration = Some(parse_duration_str(&dur_str)?);
                }
            }
        } else {
            match mode_idx {
                1 => forced_mp3 = true,
                2 => save_thumb = true,
                _ => {}
            }
        }
    }

    let quality = if thumb_only {
        "thumb".to_string()
    } else if forced_mp3 {
        "mp3".to_string()
    } else {
        let q_idx = Select::with_theme(&theme)
            .with_prompt("Select quality")
            .items(&info.qualities)
            .default(0)
            .interact()?;
        info.qualities[q_idx].clone()
    };

    let default_dir = if clip_range.is_some() {
        cfg.effective_clips_dir()
    } else {
        cfg.output_dir.clone()
    };

    let folder_choices = vec![
        format!("Use default folder ({})", default_dir.display()),
        "Pick a different folder...".to_string(),
    ];
    let f_idx = Select::with_theme(&theme)
        .with_prompt("Where should this be saved?")
        .items(&folder_choices)
        .default(0)
        .interact()?;

    let output_dir = if f_idx == 1 {
        pick_or_type_folder("save folder", &default_dir, &theme)?.unwrap_or(default_dir)
    } else {
        default_dir
    };

    let opts = DownloadOptions {
        url,
        quality,
        clip_range,
        output_dir,
        filename: None,
        cookies_browser: cookies,
        live_from_start,
        duration,
        thumbnail: save_thumb,
        thumb_only,
        thumb_format: cfg.default_thumb_format.clone().or_else(|| Some("best".to_string())),
        fast_cut,
    };

    run_download(&opts, cfg)
}
