use crate::compile::{run_compile, CompileOptions};
use crate::config::{
    config_file_path, pick_cookies_file_dialog, pick_folder_dialog, save_config, QlipConfig,
};
use crate::nl::{parse_prompt, Intent};
use crate::runner::{
    fetch_info, is_dpapi_cookie_error, is_youtube_bot_check, require_yt_dlp, run_download,
    DownloadOptions, MediaInfo,
};
use crate::shorts::{run_shorts_clipper, ShortsOptions};
use crate::time_util::{format_seconds, parse_clip_range, parse_duration_str};
use anyhow::Result;
use console::style;
use dialoguer::{theme::ColorfulTheme, Input, Select};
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
        style(
            cfg.default_thumb_format
                .as_deref()
                .unwrap_or("png")
                .to_uppercase()
        )
        .green(),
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

enum CookieChoice {
    Browser(String),
    File(PathBuf),
    Cancel,
}

fn pick_cookies_file_interactive(theme: &ColorfulTheme) -> Result<Option<PathBuf>> {
    let choices = vec![
        "🗂  Select cookies.txt file window",
        "⌨  Type or paste cookies.txt path",
        "↩  Cancel",
    ];
    let idx = Select::with_theme(theme)
        .with_prompt("Choose cookies.txt file")
        .items(&choices)
        .default(0)
        .interact()?;
    match idx {
        0 => Ok(pick_cookies_file_dialog()),
        1 => {
            let p: String = Input::with_theme(theme)
                .with_prompt("Path to cookies.txt")
                .interact_text()?;
            let trimmed = p.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(PathBuf::from(trimmed)))
            }
        }
        _ => Ok(None),
    }
}

fn prompt_retry_cookies(theme: &ColorfulTheme, dpapi_hit: bool) -> Result<CookieChoice> {
    println!();
    if dpapi_hit {
        println!(
            "{}",
            style("╭─ Chrome/Edge Cookie Lock (Windows DPAPI) ──────────────────╮").yellow()
        );
        println!("  Windows blocks apps from reading Chrome/Edge cookies directly.");
        println!("  Pick a cookies.txt file (best) or use Firefox instead.");
        println!(
            "{}",
            style("╰────────────────────────────────────────────────────────────╯").yellow()
        );
    } else {
        println!(
            "{}",
            style("╭─ YouTube Verification Needed ──────────────────────────────╮").yellow()
        );
        println!("  YouTube asked to verify you're signed in before continuing.");
        println!("  Best on Windows: cookies.txt file or Firefox (no DPAPI lock).");
        println!(
            "{}",
            style("╰────────────────────────────────────────────────────────────╯").yellow()
        );
    }
    let choices = vec![
        "📄 Use a cookies.txt file (best for Chrome/Edge on Windows)",
        "🦊 firefox (works directly, no Windows DPAPI lock)",
        "Cancel",
    ];
    let idx = Select::with_theme(theme)
        .with_prompt("Choose once — Qlip will always remember it")
        .items(&choices)
        .default(0)
        .interact()?;
    match idx {
        0 => match pick_cookies_file_interactive(theme)? {
            Some(p) => Ok(CookieChoice::File(p)),
            None => Ok(CookieChoice::Cancel),
        },
        1 => Ok(CookieChoice::Browser("firefox".to_string())),
        _ => Ok(CookieChoice::Cancel),
    }
}

fn fetch_info_with_spinner(
    url: &str,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
    cfg: &QlipConfig,
) -> Result<MediaInfo> {
    let spinner = ProgressBar::new_spinner();
    spinner.set_style(ProgressStyle::with_template("{spinner:.cyan} {msg}").unwrap());
    spinner.set_message("Fetching media info...");
    spinner.enable_steady_tick(Duration::from_millis(80));
    let info = fetch_info(url.trim(), cookies_browser, cookies_file, cfg);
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
        "  Cookies file    : {}",
        cfg.default_cookies_file
            .as_deref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "none".to_string())
    );
    let ai_key_status = match cfg.ai_api_key.as_deref().filter(|k| !k.trim().is_empty()) {
        Some(_) => "saved (hidden)",
        None => "none (using free fallback)",
    };
    println!(
        "  AI model picker : {} | key: {}{}",
        cfg.ai_provider.as_deref().unwrap_or("auto"),
        ai_key_status,
        cfg.ai_model
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .map(|m| format!(" | model: {}", m))
            .unwrap_or_default()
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
            "🍪 Change default browser cookies (firefox / none / ...)",
            "📄 Set cookies.txt file (best for Chrome/Edge on Windows)",
            "🤖 AI Model & Custom API Key (for Auto-Shorts)",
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
                let qualities = vec![
                    "best", "2160p", "1440p", "1080p", "720p", "480p", "360p", "mp3",
                ];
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
                let browsers = vec!["none", "firefox"];
                let idx = Select::with_theme(&theme)
                    .with_prompt("Default browser for cookies (Chrome/Edge: use cookies.txt)")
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
                if let Some(p) = pick_cookies_file_interactive(&theme)? {
                    cfg.default_cookies_file = Some(p);
                    changed = true;
                }
            }
            6 => {
                let providers = vec![
                    "auto (saved key -> env vars -> free Pollinations.ai)",
                    "pollinations (100% free, no API key needed)",
                    "groq (free tier — fast Llama 3.3 70B)",
                    "gemini (free tier — Google Gemini 2.0 Flash)",
                    "openrouter (free & paid models)",
                    "custom (any OpenAI-compatible API URL)",
                    "Clear saved API key",
                ];
                let idx = Select::with_theme(&theme)
                    .with_prompt("AI provider for Auto-Shorts moment picking")
                    .items(&providers)
                    .default(0)
                    .interact()?;
                match idx {
                    0 => cfg.ai_provider = Some("auto".to_string()),
                    1 => {
                        cfg.ai_provider = Some("pollinations".to_string());
                        cfg.ai_api_key = None;
                    }
                    2 => {
                        cfg.ai_provider = Some("groq".to_string());
                        let key: String = Input::with_theme(&theme)
                            .with_prompt(
                                "Groq API key (free at console.groq.com, blank = keep current)",
                            )
                            .allow_empty(true)
                            .interact_text()?;
                        if !key.trim().is_empty() {
                            cfg.ai_api_key = Some(key.trim().to_string());
                        }
                    }
                    3 => {
                        cfg.ai_provider = Some("gemini".to_string());
                        let key: String = Input::with_theme(&theme)
                            .with_prompt("Gemini API key (free at aistudio.google.com, blank = keep current)")
                            .allow_empty(true)
                            .interact_text()?;
                        if !key.trim().is_empty() {
                            cfg.ai_api_key = Some(key.trim().to_string());
                        }
                    }
                    4 => {
                        cfg.ai_provider = Some("openrouter".to_string());
                        let key: String = Input::with_theme(&theme)
                            .with_prompt("OpenRouter API key (blank = keep current)")
                            .allow_empty(true)
                            .interact_text()?;
                        if !key.trim().is_empty() {
                            cfg.ai_api_key = Some(key.trim().to_string());
                        }
                        let model: String = Input::with_theme(&theme)
                            .with_prompt("Model (blank = meta-llama/llama-3.3-70b-instruct:free)")
                            .allow_empty(true)
                            .interact_text()?;
                        if !model.trim().is_empty() {
                            cfg.ai_model = Some(model.trim().to_string());
                        }
                    }
                    5 => {
                        cfg.ai_provider = Some("custom".to_string());
                        let url: String = Input::with_theme(&theme)
                            .with_prompt("OpenAI-compatible chat/completions URL")
                            .interact_text()?;
                        if !url.trim().is_empty() {
                            cfg.ai_base_url = Some(url.trim().to_string());
                        }
                        let model: String = Input::with_theme(&theme)
                            .with_prompt("Model name (e.g. gpt-4o-mini)")
                            .interact_text()?;
                        if !model.trim().is_empty() {
                            cfg.ai_model = Some(model.trim().to_string());
                        }
                        let key: String = Input::with_theme(&theme)
                            .with_prompt("API key (blank if none)")
                            .allow_empty(true)
                            .interact_text()?;
                        cfg.ai_api_key = if key.trim().is_empty() {
                            None
                        } else {
                            Some(key.trim().to_string())
                        };
                    }
                    6 => {
                        cfg.ai_api_key = None;
                        cfg.ai_base_url = None;
                        cfg.ai_model = None;
                        cfg.ai_provider = Some("auto".to_string());
                    }
                    _ => {}
                }
                changed = true;
            }
            7 => {
                println!();
                run_doctor_fn(cfg);
            }
            8 => {
                let yt_dlp = require_yt_dlp(cfg)?;
                println!("{} Updating yt-dlp...", style("==>").cyan().bold());
                let _ = Command::new(&yt_dlp).arg("-U").status()?;
            }
            9 => {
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

fn print_prompt_guide() {
    println!();
    println!(
        "{}",
        style("╭─ Qlip Prompt Guide (plain English examples) ───────────────╮").cyan()
    );
    println!("  {} Download a video:", style("🎬").bold());
    println!("     {}", style("download this https://...").green());
    println!(
        "     {}",
        style("I want you to download me this https://... in 1080p").green()
    );
    println!("     {}", style("give me mp4 of https://... 720p").green());
    println!();
    println!("  {} Download audio (MP3):", style("🎵").bold());
    println!(
        "     {}",
        style("grab me the mp3 audio of https://...").green()
    );
    println!();
    println!("  {} Clip a specific part:", style("✂️ ").bold());
    println!(
        "     {}",
        style("clip this stream https://... from 55:30 to 55:40").green()
    );
    println!(
        "     {}",
        style("cut between 1:20 and 2:45 https://... fast").green()
    );
    println!();
    println!(
        "  {} Auto-generate vertical 9:16 Shorts:",
        style("🤖").bold()
    );
    println!(
        "     {}",
        style("give me 20 funny shorts from this stream https://...").green()
    );
    println!(
        "     {}",
        style("make 10 viral coding shorts from https://...").green()
    );
    println!();
    println!(
        "  {} Compile a long stream (30-50 min, 3-5 chapters):",
        style("🎞 ").bold()
    );
    println!("     {}", style("compile this stream https://...").green());
    println!(
        "     {}",
        style("give me a compilation video of https://... for 35 min with 5 parts").green()
    );
    println!();
    println!("  {} Record a live stream:", style("🔴").bold());
    println!(
        "     {}",
        style("record this live https://... for 5 minutes").green()
    );
    println!();
    println!("  {} Download PNG thumbnail:", style("🖼 ").bold());
    println!("     {}", style("give me thumbnail of https://...").green());
    println!();
    println!("  {} Direct shortcuts:", style("⚡").bold());
    println!(
        "     {}",
        style("settings  |  doctor  |  update  |  menu  |  exit").dim()
    );
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
    );
    println!();
}

pub fn run_interactive(cfg: &mut QlipConfig, run_doctor_fn: fn(&QlipConfig)) -> Result<()> {
    let theme = ColorfulTheme::default();
    print_banner(cfg);

    loop {
        let buttons = vec![
            "✨ Ask Qlip     (type what you want in plain English)",
            "📖 Guide        (prompt examples, commands & tips)",
            "⚙  Settings     (pick save folders, quality, cookies, updates)",
        ];

        let choice = Select::with_theme(&theme)
            .with_prompt("Choose an option (Ctrl+C to exit)")
            .items(&buttons)
            .default(0)
            .interact()?;

        match choice {
            0 => {
                println!();
                let prompt_text: String = Input::with_theme(&theme)
                    .with_prompt("Tell Qlip what you want (paste a link + plain English)")
                    .allow_empty(true)
                    .interact_text()?;

                if prompt_text.trim().is_empty() {
                    continue;
                }

                match parse_prompt(&prompt_text) {
                    Some(Intent::Exit) => return Ok(()),
                    Some(Intent::Menu) => return run_visual_menu(cfg, run_doctor_fn),
                    Some(Intent::Settings) => {
                        run_settings_menu(cfg, run_doctor_fn)?;
                    }
                    Some(intent) => {
                        println!(
                            "  {} {}",
                            style("⚡ Understood:").cyan().bold(),
                            style(intent.summary()).bold()
                        );
                        println!();
                        return execute_intent(intent, cfg, run_doctor_fn, &theme);
                    }
                    None => {
                        println!(
                            "{}",
                            style(
                                "  Couldn't spot a URL or command — check the Guide or try again."
                            )
                            .yellow()
                        );
                        println!();
                    }
                }
            }
            1 => {
                print_prompt_guide();
            }
            _ => {
                run_settings_menu(cfg, run_doctor_fn)?;
            }
        }
    }
}

fn execute_intent(
    intent: Intent,
    cfg: &mut QlipConfig,
    run_doctor_fn: fn(&QlipConfig),
    theme: &ColorfulTheme,
) -> Result<()> {
    match intent {
        Intent::Exit => Ok(()),
        Intent::Menu => run_visual_menu(cfg, run_doctor_fn),
        Intent::Settings => run_settings_menu(cfg, run_doctor_fn),
        Intent::Doctor => {
            run_doctor_fn(cfg);
            Ok(())
        }
        Intent::Update => {
            let yt_dlp = require_yt_dlp(cfg)?;
            println!("{} Updating yt-dlp...", style("==>").cyan().bold());
            let _ = Command::new(&yt_dlp).arg("-U").status()?;
            Ok(())
        }
        Intent::Info {
            url,
            cookies_browser,
        } => {
            let ck = cookies_browser.or_else(|| cfg.default_cookies_browser.clone());
            let info = fetch_info_with_spinner(
                &url,
                ck.as_deref(),
                cfg.default_cookies_file.as_deref(),
                cfg,
            )?;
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
            println!(
                "  Platform : {}  |  Uploader: {}",
                info.platform.label(),
                info.uploader
            );
            println!("  Length   : {}", dur_label);
            println!("  Qualities: {}", info.qualities.join(", "));
            println!(
                "{}",
                style("╰────────────────────────────────────────────────────────────╯").cyan()
            );
            Ok(())
        }
        Intent::Thumb {
            url,
            format,
            cookies_browser,
            output_dir,
        } => {
            let opts = DownloadOptions {
                url,
                quality: "thumb".to_string(),
                clip_range: None,
                output_dir: output_dir.unwrap_or_else(|| cfg.output_dir.clone()),
                filename: None,
                cookies_browser: cookies_browser.or_else(|| cfg.default_cookies_browser.clone()),
                cookies_file: cfg.default_cookies_file.clone(),
                live_from_start: false,
                duration: None,
                thumbnail: true,
                thumb_only: true,
                thumb_format: format
                    .or_else(|| cfg.default_thumb_format.clone())
                    .or_else(|| Some("png".to_string())),
                fast_cut: false,
            };
            run_download_with_retry(opts, cfg, theme)
        }
        Intent::Shorts {
            url,
            clips,
            topic,
            focus,
            layout,
            section,
            cookies_browser,
        } => {
            let opts = ShortsOptions {
                url,
                topic,
                clips,
                focus,
                layout,
                section,
                cookies_browser,
                fast: false,
                language: "en".to_string(),
            };
            run_shorts_clipper(&opts, cfg)
        }
        Intent::Compile {
            url,
            target_minutes,
            segments,
            quality,
            cookies_browser,
            output_dir,
        } => {
            let opts = CompileOptions {
                url,
                target_minutes,
                segments,
                quality: quality.unwrap_or_else(|| cfg.default_quality.clone()),
                output_dir: output_dir.unwrap_or_else(|| cfg.output_dir.clone()),
                filename: None,
                cookies_browser: cookies_browser.or_else(|| cfg.default_cookies_browser.clone()),
                cookies_file: cfg.default_cookies_file.clone(),
            };
            run_compile(&opts, cfg)
        }
        Intent::Clip {
            url,
            clip_range,
            quality,
            fast_cut,
            thumbnail,
            thumb_format,
            cookies_browser,
            output_dir,
        } => {
            let range = match clip_range {
                Some(r) => r,
                None => {
                    let s: String = Input::with_theme(theme)
                        .with_prompt("⏱  Clip range (START-END, e.g. 0:10-0:30)")
                        .interact_text()?;
                    parse_clip_range(&s)?
                }
            };
            let opts = DownloadOptions {
                url,
                quality: quality.unwrap_or_else(|| cfg.default_quality.clone()),
                clip_range: Some(range),
                output_dir: output_dir.unwrap_or_else(|| cfg.effective_clips_dir()),
                filename: None,
                cookies_browser: cookies_browser.or_else(|| cfg.default_cookies_browser.clone()),
                cookies_file: cfg.default_cookies_file.clone(),
                live_from_start: false,
                duration: None,
                thumbnail,
                thumb_only: false,
                thumb_format: thumb_format
                    .or_else(|| cfg.default_thumb_format.clone())
                    .or_else(|| Some("png".to_string())),
                fast_cut,
            };
            run_download_with_retry(opts, cfg, theme)
        }
        Intent::Download {
            url,
            quality,
            duration,
            cookies_browser,
            thumbnail,
            thumb_format,
            live_from_start,
            output_dir,
        } => {
            let opts = DownloadOptions {
                url,
                quality: quality.unwrap_or_else(|| cfg.default_quality.clone()),
                clip_range: None,
                output_dir: output_dir.unwrap_or_else(|| cfg.output_dir.clone()),
                filename: None,
                cookies_browser: cookies_browser.or_else(|| cfg.default_cookies_browser.clone()),
                cookies_file: cfg.default_cookies_file.clone(),
                live_from_start,
                duration,
                thumbnail,
                thumb_only: false,
                thumb_format: thumb_format
                    .or_else(|| cfg.default_thumb_format.clone())
                    .or_else(|| Some("png".to_string())),
                fast_cut: false,
            };
            run_download_with_retry(opts, cfg, theme)
        }
    }
}

fn run_download_with_retry(
    mut opts: DownloadOptions,
    cfg: &mut QlipConfig,
    theme: &ColorfulTheme,
) -> Result<()> {
    if let Err(err) = run_download(&opts, cfg) {
        let msg = format!("{:#}", err);
        let dpapi = is_dpapi_cookie_error(&msg);
        let bot = is_youtube_bot_check(&msg)
            && opts.cookies_browser.is_none()
            && opts.cookies_file.is_none();
        if dpapi || bot {
            match prompt_retry_cookies(theme, dpapi)? {
                CookieChoice::File(p) => {
                    cfg.default_cookies_file = Some(p.clone());
                    cfg.default_cookies_browser = None;
                    let _ = save_config(cfg);
                    println!(
                        "  {} Remembered cookies.txt in settings.",
                        style("✓").green().bold()
                    );
                    opts.cookies_file = Some(p);
                    opts.cookies_browser = None;
                    return run_download(&opts, cfg);
                }
                CookieChoice::Browser(b) => {
                    cfg.default_cookies_browser = Some(b.clone());
                    cfg.default_cookies_file = None;
                    let _ = save_config(cfg);
                    println!(
                        "  {} Remembered `{}` cookies in settings.",
                        style("✓").green().bold(),
                        b
                    );
                    opts.cookies_browser = Some(b);
                    opts.cookies_file = None;
                    return run_download(&opts, cfg);
                }
                CookieChoice::Cancel => {}
            }
        }
        return Err(err);
    }
    Ok(())
}

fn run_visual_menu(cfg: &mut QlipConfig, run_doctor_fn: fn(&QlipConfig)) -> Result<()> {
    let theme = ColorfulTheme::default();

    let home_items = vec![
        "🎬 Download a video, audio (MP3), or live stream",
        "✂️  Clip a short part of a video (Start - End)",
        "🤖 Auto-Shorts Clipper (best 20 vertical 9:16 Shorts from stream)",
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
        2 => {
            let url: String = Input::with_theme(&theme)
                .with_prompt("🔗 Paste stream / VOD URL (YouTube, Twitch, Kick)")
                .interact_text()?;
            let topic: String = Input::with_theme(&theme)
                .with_prompt("🏷  Topic (e.g. coding, GTA 6, Valorant, podcast)")
                .default("highlights".to_string())
                .interact_text()?;
            let clips_str: String = Input::with_theme(&theme)
                .with_prompt("🔢 How many best Shorts? (e.g. 5, 10, 20)")
                .default("20".to_string())
                .interact_text()?;
            let clips: u32 = clips_str.trim().parse().unwrap_or(20).max(1);
            let focus: String = Input::with_theme(&theme)
                .with_prompt("🎯 Focus (optional, e.g. funny moments, fails, building)")
                .allow_empty(true)
                .interact_text()?;
            let section: String = Input::with_theme(&theme)
                .with_prompt(
                    "⏱  Section only? (optional, e.g. 0:30:00-1:30:00, blank = whole stream)",
                )
                .allow_empty(true)
                .interact_text()?;
            let layout_choices = vec![
                "stack (facecam on top + gameplay/screen on bottom, like Shorts)",
                "auto (picks stack / crop / blur automatically)",
                "crop (follows face full-screen)",
                "blur (full frame over blurred background)",
            ];
            let l_idx = Select::with_theme(&theme)
                .with_prompt("📱 Vertical 9:16 layout")
                .items(&layout_choices)
                .default(0)
                .interact()?;
            let layout = match l_idx {
                1 => "auto",
                2 => "crop",
                3 => "blur",
                _ => "stack",
            }
            .to_string();

            let opts = ShortsOptions {
                url: url.trim().to_string(),
                topic: topic.trim().to_string(),
                clips,
                focus: if focus.trim().is_empty() {
                    None
                } else {
                    Some(focus.trim().to_string())
                },
                layout,
                section: if section.trim().is_empty() {
                    None
                } else {
                    Some(section.trim().to_string())
                },
                cookies_browser: cfg.default_cookies_browser.clone(),
                fast: false,
                language: "en".to_string(),
            };
            return run_shorts_clipper(&opts, cfg);
        }
        5 => return run_settings_menu(cfg, run_doctor_fn),
        6 => return Ok(()),
        _ => {}
    }

    let url: String = Input::with_theme(&theme)
        .with_prompt("🔗 Paste URL (YouTube, Shorts, YT Live, Twitch, Instagram, Kick)")
        .interact_text()?;
    let url = url.trim().to_string();

    let mut cookies_browser =
        prompt_cookies_if_instagram(&url, cfg.default_cookies_browser.clone(), &theme)?;
    let mut cookies_file = cfg.default_cookies_file.clone();
    let info = loop {
        match fetch_info_with_spinner(
            &url,
            cookies_browser.as_deref(),
            cookies_file.as_deref(),
            cfg,
        ) {
            Ok(i) => break i,
            Err(err) => {
                let msg = format!("{:#}", err);
                let dpapi = is_dpapi_cookie_error(&msg);
                let bot = is_youtube_bot_check(&msg)
                    && cookies_browser.is_none()
                    && cookies_file.is_none();
                if dpapi || bot {
                    match prompt_retry_cookies(&theme, dpapi)? {
                        CookieChoice::File(p) => {
                            cookies_file = Some(p.clone());
                            cookies_browser = None;
                            cfg.default_cookies_file = Some(p);
                            cfg.default_cookies_browser = None;
                            let _ = save_config(cfg);
                            println!(
                                "  {} Remembered cookies.txt in settings.",
                                style("✓").green().bold()
                            );
                        }
                        CookieChoice::Browser(b) => {
                            cookies_browser = Some(b.clone());
                            cookies_file = None;
                            cfg.default_cookies_browser = Some(b.clone());
                            cfg.default_cookies_file = None;
                            let _ = save_config(cfg);
                            println!(
                                "  {} Remembered `{}` cookies in settings.",
                                style("✓").green().bold(),
                                b
                            );
                        }
                        CookieChoice::Cancel => return Err(err),
                    }
                } else {
                    return Err(err);
                }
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
    println!(
        "  Platform : {}  |  Uploader: {}",
        info.platform.label(),
        info.uploader
    );
    println!("  Length   : {}", dur_label);
    println!("  Qualities: {}", info.qualities.join(", "));
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
    );
    println!();

    if action == 4 {
        return Ok(());
    }

    let mut clip_range = None;
    let mut live_from_start = false;
    let mut duration = None;
    let mut forced_mp3 = false;
    let mut thumb_only = action == 3;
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
        cookies_browser,
        cookies_file,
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
        let dpapi = is_dpapi_cookie_error(&msg);
        let bot = is_youtube_bot_check(&msg)
            && opts.cookies_browser.is_none()
            && opts.cookies_file.is_none();
        if dpapi || bot {
            match prompt_retry_cookies(&theme, dpapi)? {
                CookieChoice::File(p) => {
                    opts.cookies_file = Some(p);
                    return run_download(&opts, cfg);
                }
                CookieChoice::Browser(b) => {
                    opts.cookies_browser = Some(b);
                    opts.cookies_file = None;
                    return run_download(&opts, cfg);
                }
                CookieChoice::Cancel => {}
            }
        }
        return Err(err);
    }
    Ok(())
}
