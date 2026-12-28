use crate::config::QlipConfig;
use crate::runner::{fetch_info, run_download, DownloadOptions};
use crate::time_util::{format_seconds, parse_clip_range, parse_duration_str};
use anyhow::Result;
use console::style;
use dialoguer::{theme::ColorfulTheme, Input, Select};
use indicatif::{ProgressBar, ProgressStyle};
use std::path::PathBuf;
use std::time::Duration;

pub fn run_interactive(cfg: &QlipConfig) -> Result<()> {
    let theme = ColorfulTheme::default();
    println!(
        "{} {}",
        style("QLIP").cyan().bold(),
        style("CMD Media Downloader & Clipper").dim()
    );
    println!();

    let url: String = Input::with_theme(&theme)
        .with_prompt("Paste URL (YouTube, YT Live, Twitch, Instagram, Kick)")
        .interact_text()?;

    let mut cookies = cfg.default_cookies_browser.clone();
    if url.to_lowercase().contains("instagram.com") && cookies.is_none() {
        let cookie_choices = vec!["None", "chrome", "edge", "firefox", "brave"];
        let idx = Select::with_theme(&theme)
            .with_prompt("Instagram often needs browser cookies. Use cookies from")
            .items(&cookie_choices)
            .default(0)
            .interact()?;
        if idx > 0 {
            cookies = Some(cookie_choices[idx].to_string());
        }
    }

    let spinner = ProgressBar::new_spinner();
    spinner.set_style(
        ProgressStyle::with_template("{spinner:.cyan} {msg}")
            .unwrap(),
    );
    spinner.set_message("Fetching media info...");
    spinner.enable_steady_tick(Duration::from_millis(80));

    let info = fetch_info(url.trim(), cookies.as_deref(), cfg);
    spinner.finish_and_clear();

    let info = info?;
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
    println!();

    let modes = if info.is_live {
        vec![
            "Record Live Stream (until Ctrl+C or timer)",
            "Record Live Stream from Start (--live-from-start)",
            "Audio Only (MP3)",
        ]
    } else {
        vec![
            "Full Video",
            "Precise Clip (Start - End)",
            "Audio Only (MP3)",
        ]
    };

    let mode_idx = Select::with_theme(&theme)
        .with_prompt("Select mode")
        .items(&modes)
        .default(0)
        .interact()?;

    let mut clip_range = None;
    let mut live_from_start = false;
    let mut duration = None;
    let mut forced_mp3 = false;

    if info.is_live {
        match mode_idx {
            0 => {}
            1 => live_from_start = true,
            2 => forced_mp3 = true,
            _ => {}
        }
        let dur_str: String = Input::with_theme(&theme)
            .with_prompt("Recording duration (e.g. 5m, 30s, or leave blank for manual Ctrl+C)")
            .allow_empty(true)
            .interact_text()?;
        if !dur_str.trim().is_empty() {
            duration = Some(parse_duration_str(&dur_str)?);
        }
    } else {
        match mode_idx {
            1 => {
                let range_str: String = Input::with_theme(&theme)
                    .with_prompt("Clip range (START-END, e.g. 00:01:20-00:02:45)")
                    .interact_text()?;
                clip_range = Some(parse_clip_range(&range_str)?);
            }
            2 => forced_mp3 = true,
            _ => {}
        }
    }

    let quality = if forced_mp3 {
        "mp3".to_string()
    } else {
        let q_idx = Select::with_theme(&theme)
            .with_prompt("Select quality")
            .items(&info.qualities)
            .default(0)
            .interact()?;
        info.qualities[q_idx].clone()
    };

    let out_str: String = Input::with_theme(&theme)
        .with_prompt("Output folder")
        .default(cfg.output_dir.to_string_lossy().to_string())
        .interact_text()?;

    let opts = DownloadOptions {
        url: url.trim().to_string(),
        quality,
        clip_range,
        output_dir: PathBuf::from(out_str),
        filename: None,
        cookies_browser: cookies,
        live_from_start,
        duration,
    };

    run_download(&opts, cfg)
}
