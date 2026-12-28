use crate::config::{config_file_path, pick_folder_dialog, save_config, QlipConfig};
use crate::runner::{
    fetch_info, is_youtube_bot_check, require_yt_dlp, run_download, DownloadOptions, MediaInfo,
};
use crate::time_util::{format_seconds, parse_clip_range, parse_duration_str};
use anyhow::Result;
use console::style;
use dialoguer::{theme::ColorfulTheme, Confirm, Input, Select};
use indicatif::{ProgressBar, ProgressStyle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn print_banner(cfg: &QlipConfig) {
    let art = r#"
   ____  _ _
  / __ \| (_)
 | |  | | |_ _ __
 | |  | | | | '_ \
 | |__| | | | |_) |
  \___\_\_|_| .__/
            | |
            |_|
"#;
    println!("{}", style(art.trim_start_matches('\n')).cyan().bold());
    println!(
        "  {} {}",
        style("Easy Video, Clip & Thumbnail Downloader").bold(),
        style("v0.1.0").dim()
    );
    println!(
        "{}",
        style("╭────────────────────────────────────────────────────────────╮").dim()
    );
    println!(
        "  📁 Downloads : {}",
        style(cfg.output_dir.display()).cyan()
    );
    let clips_str = match &cfg.clips_dir {
        Some(p) => p.display().to_string(),
        None => format!("{} (same)", cfg.output_dir.display()),
    };
    println!("  ✂️  Clips     : {}", style(clips_str).cyan());
    println!(
        "  ⚙  Defaults  : quality={} | thumb={} | cookies={}",
        style(&cfg.default_quality).green(),
        style(cfg.default_thumb_format.as_deref().unwrap_or("png").to_uppercase()).green(),
        style(cfg.default_cookies_browser.as_deref().unwrap_or("none")).yellow()
    );
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").dim()
    );
    println!();
}

fn prompt_cookies_if_instagram(
    url: &str,
    current: Option<String>,
    theme: &ColorfulTheme,
) -> Result<Option<String>> {
    if url.to_lowercase().contains("instagram.com") && current.is_none() {
        let cookie_choices = vec!["None", "chrome", "edge", "firefox", "brave"];
        let idx = Select::with_theme(theme)
            .with_prompt("🔐 Instagram may need browser cookies. Use cookies from")
            .items(&cookie_choices)
            .default(0)
            .interact()?;
        if idx > 0 {
            return Ok(Some(cookie_choices[idx].to_string()));
        }
    }
    Ok(current)
}

fn prompt_retry_cookies(theme: &ColorfulTheme) -> Result<Option<String>> {
    println!();
    println!(
        "{}",
        style("╭─ YouTube Verification Needed ──────────────────────────────╮").yellow()
    );
    println!("  YouTube asked to verify you're signed in before continuing.");
    println!("  Qlip can safely retry using your own local browser cookies.");
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").yellow()
    );
    let choices = vec!["chrome", "edge", "firefox", "brave", "Cancel"];
    let idx = Select::with_theme(theme)
        .with_prompt("Retry using cookies from")
        .items(&choices)
        .default(0)
        .interact()?;
    if idx < 4 {
        Ok(Some(choices[idx].to_string()))
    } else {
        Ok(None)
    }
}

fn fetch_info_with_spinner(
    url: &str,
    cookies: Option<&str>,
    cfg: &QlipConfig,
) -> Result<MediaInfo> {
    let spinner = ProgressBar::new_spinner();
    spinner.set_style(ProgressStyle::with_template("{spinner:.cyan} {msg}").unwrap());
    spinner.set_message("Fetching media info...");
    spinner.enable_steady_tick(Duration::from_millis(80));
    let info = fetch_info(url.trim(), cookies, cfg);
    spinner.finish_and_clear();
    info
}

fn pick_or_type_folder(
    label: &str,
    current: &Path,
    theme: &ColorfulTheme,
) -> Result<Option<PathBuf>> {
    let choices = vec![
        "🗂  Open folder picker window (recommended)",
        "⌨  Type or paste a folder path",
        "↩  Cancel",
    ];
    let idx = Select::with_theme(theme)
        .with_prompt(format!("Choose {}", label))
        .items(&choices)
        .default(0)
        .interact()?;

    match idx {
        0 => {
            println!(
                "{} Opening Windows folder picker...",
                style("==>").cyan().bold()
            );
            if let Some(selected) =
                pick_folder_dialog(&format!("Select Qlip {}", label), Some(current))
            {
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
    println!(
        "{}",
        style("╭─ Current Qlip Settings ────────────────────────────────────╮").cyan()
    );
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
        cfg.default_thumb_format.as_deref().unwrap_or("png")
    );
    println!(
        "  Browser cookies : {}",
        cfg.default_cookies_browser.as_deref().unwrap_or("none")
    );
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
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
            "📁 Change Downloads folder (videos, audio, live, thumbnails)",
            "✂️  Change Clips folder (for clipped videos)",
            "🎞  Change default video quality",
            "🖼  Change default thumbnail format (PNG / JPG / WebP / best)",
            "🍪 Change default browser cookies (helps with YouTube & IG)",
            "🩺 Check setup (yt-dlp, ffmpeg, ffprobe)",
            "🔄 Update yt-dlp",
            "♻  Reset all settings to defaults",
            "↩  Back / Done",
        ];

        let choice = Select::with_theme(&theme)
            .with_prompt("Qlip Settings")
            .items(&items)
            .default(0)
            .interact()?;

        let mut changed = false;
        match choice {
            0 => {
                if let Some(dir) = pick_or_type_folder("Downloads folder", &cfg.output_dir, &theme)?
                {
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
                let fmts = vec![
                    "png (recommended, lossless)",
                    "jpg (smaller file)",
                    "webp (modern web format)",
                    "best (original source format)",
                ];
                let idx = Select::with_theme(&theme)
                    .with_prompt("Default thumbnail format")
                    .items(&fmts)
                    .default(0)
                    .interact()?;
                cfg.default_thumb_format = Some(
                    match idx {
                        0 => "png",
                        1 => "jpg",
                        2 => "webp",
                        _ => "best",
                    }
                    .to_string(),
                );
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
            println!(
                "{} Saved settings to {}",
                style("✓").green().bold(),
                path.display()
            );
        }
    }
    Ok(())
}

pub fn run_interactive(cfg: &mut QlipConfig, run_doctor_fn: fn(&QlipConfig)) -> Result<()> {
    let theme = ColorfulTheme::default();
    print_banner(cfg);

    let home_items = vec![
        "🎬 Download a video, audio (MP3), or live stream",
        "✂️  Clip a short part of a video (Start - End)",
        "🖼  Download highest-quality thumbnail (PNG)",
        "ℹ  Inspect video / stream info",
        "⚙  Settings (pick save folders, quality, cookies, updates)",
        "✖  Exit",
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
        .with_prompt("🔗 Paste URL (YouTube, Shorts, YT Live, Twitch, Instagram, Kick)")
        .interact_text()?;
    let url = url.trim().to_string();

    let mut cookies = prompt_cookies_if_instagram(&url, cfg.default_cookies_browser.clone(), &theme)?;
    let info = match fetch_info_with_spinner(&url, cookies.as_deref(), cfg) {
        Ok(i) => i,
        Err(err) => {
            let msg = format!("{:#}", err);
            if cookies.is_none() && is_youtube_bot_check(&msg) {
                if let Some(browser) = prompt_retry_cookies(&theme)? {
                    cookies = Some(browser.clone());
                    let retry = fetch_info_with_spinner(&url, cookies.as_deref(), cfg)?;
                    if Confirm::with_theme(&theme)
                        .with_prompt(format!("Save `{}` as your default cookies browser?", browser))
                        .default(true)
                        .interact()?
                    {
                        cfg.default_cookies_browser = Some(browser);
                        let _ = save_config(cfg);
                    }
                    retry
                } else {
                    return Err(err);
                }
            } else {
                return Err(err);
            }
        }
    };

    let dur_label = if info.is_live {
        style("● LIVE").red().bold().to_string()
    } else if let Some(d) = info.duration_sec {
        format_seconds(d)
    } else {
        "Unknown".to_string()
    };

    println!(
        "{}",
        style("╭─ Media Found ──────────────────────────────────────────────╮").cyan()
    );
    println!("  Title    : {}", style(&info.title).bold());
    println!("  Platform : {}  |  Uploader: {}", info.platform.label(), info.uploader);
    println!("  Length   : {}", dur_label);
    println!("  Qualities: {}", info.qualities.join(", "));
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
    );
    println!();

    if action == 3 {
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
            .with_prompt("⏱  Clip range (START-END, e.g. 0:10-0:30 or 00:01:20-00:02:45)")
            .interact_text()?;
        clip_range = Some(parse_clip_range(&range_str)?);
        let cut_choices = vec![
            "🎯 Precise cut (frame-accurate, keeps 4K on best)",
            "⚡ Fast cut (quicker, no re-encode)",
        ];
        fast_cut = Select::with_theme(&theme)
            .with_prompt("Cut mode")
            .items(&cut_choices)
            .default(0)
            .interact()?
            == 1;
    } else if action == 0 {
        let modes = if info.is_live {
            vec![
                "🔴 Record Live Stream (until Ctrl+C or timer)",
                "⏪ Record Live Stream from Start (DVR)",
                "🎵 Audio Only (MP3)",
                "🖼  Thumbnail Only (PNG)",
            ]
        } else {
            vec![
                "🎬 Full Video",
                "🎵 Audio Only (MP3)",
                "🎬 Video + High-Quality Thumbnail (PNG)",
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
                    .with_prompt("⏱  Recording duration (e.g. 5m, 30s, or blank for manual Ctrl+C)")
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
        format!("📁 Use default folder ({})", default_dir.display()),
        "🗂  Pick a different folder...".to_string(),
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

    let mut opts = DownloadOptions {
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
        thumb_format: cfg
            .default_thumb_format
            .clone()
            .or_else(|| Some("png".to_string())),
        fast_cut,
    };

    if let Err(err) = run_download(&opts, cfg) {
        let msg = format!("{:#}", err);
        if opts.cookies_browser.is_none() && is_youtube_bot_check(&msg) {
            if let Some(browser) = prompt_retry_cookies(&theme)? {
                opts.cookies_browser = Some(browser);
                return run_download(&opts, cfg);
            }
        }
        return Err(err);
    }
    Ok(())
}
