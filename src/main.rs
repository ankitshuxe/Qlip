mod compile;
mod config;
mod interactive;
mod nl;
mod platform;
mod runner;
mod shorts;
mod time_util;

use anyhow::Result;
use clap::{Args, Parser, Subcommand, ValueEnum};
use compile::{run_compile, CompileOptions};
use config::{load_config, pick_folder_dialog, save_config, QlipConfig};
use console::style;
use interactive::{print_settings, run_interactive, run_settings_menu};
use runner::{check_ffmpeg, check_ffprobe, fetch_info, find_binary, require_yt_dlp, run_download, DownloadOptions};
use shorts::{run_shorts_clipper, ShortsOptions};
use std::path::PathBuf;
use std::process::Command;
use time_util::{format_seconds, parse_clip_range, parse_duration_str};

#[derive(Parser)]
#[command(
    name = "qlip",
    version,
    about = "Easy CLI to download, clip, and grab thumbnails from YouTube, Shorts, YT Live, Twitch Live, Instagram, and more.",
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Direct URL shorthand (same as `qlip get <URL>`)
    #[arg(value_name = "URL")]
    url: Option<String>,

    #[command(flatten)]
    dl_flags: DlFlags,
}

#[derive(ValueEnum, Clone, Copy, Debug)]
enum ThumbFormat {
    /// Original highest-resolution thumbnail (no lossy re-encode)
    Best,
    /// Lossless PNG
    Png,
    /// JPEG
    Jpg,
    /// WebP
    Webp,
}

impl ThumbFormat {
    fn as_str(self) -> &'static str {
        match self {
            ThumbFormat::Best => "best",
            ThumbFormat::Png => "png",
            ThumbFormat::Jpg => "jpg",
            ThumbFormat::Webp => "webp",
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Download a video, audio (MP3), or livestream
    #[command(visible_alias = "dl", alias = "download")]
    Get(DlArgs),

    /// Clip a specific time range from a video (saves to your Clips folder)
    Clip {
        /// Media URL
        url: String,
        /// Time range to clip (START-END, e.g. 0:10-0:30 or 00:01:20-00:02:45)
        #[arg(short = 'r', long = "range", alias = "clip")]
        range: String,
        /// Quality: best, 2160p, 1440p, 1080p, 720p, 480p, 360p, or mp3
        #[arg(short, long)]
        quality: Option<String>,
        /// Output directory (defaults to your Clips folder in settings)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Custom output filename (without extension)
        #[arg(short = 'n', long)]
        name: Option<String>,
        /// Browser to read cookies from (chrome, edge, firefox, brave)
        #[arg(long)]
        cookies: Option<String>,
        /// Path to a Netscape cookies.txt file (best for Chrome/Edge on Windows)
        #[arg(long)]
        cookies_file: Option<PathBuf>,
        /// Also save the highest-quality thumbnail
        #[arg(short = 't', long)]
        thumbnail: bool,
        /// Thumbnail format: best, png, jpg, or webp
        #[arg(long, value_enum)]
        thumb_format: Option<ThumbFormat>,
        /// Faster stream-copy clip (skips keyframe re-encoding)
        #[arg(long)]
        fast_cut: bool,
    },

    /// Download the highest-quality thumbnail only
    Thumb {
        /// Media URL
        url: String,
        /// Output directory (defaults to your Downloads folder in settings)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Custom output filename (without extension)
        #[arg(short = 'n', long)]
        name: Option<String>,
        /// Thumbnail format: best (original highest quality), png, jpg, or webp
        #[arg(short, long, value_enum)]
        format: Option<ThumbFormat>,
        /// Browser to read cookies from (chrome, edge, firefox, brave)
        #[arg(long)]
        cookies: Option<String>,
        /// Path to a Netscape cookies.txt file (best for Chrome/Edge on Windows)
        #[arg(long)]
        cookies_file: Option<PathBuf>,
    },

    /// Auto-generate vertical 9:16 Shorts from a full stream (facecam on top, title banner, captions)
    #[command(visible_alias = "auto")]
    Shorts {
        /// Stream or VOD URL (YouTube, Twitch, Kick)
        url: String,
        /// Topic of the stream (e.g. "GTA 6", "coding", "Valorant", "podcast")
        #[arg(short, long, default_value = "highlights")]
        topic: String,
        /// Number of best Shorts to generate (e.g. 5, 10, 20)
        #[arg(short = 'c', long, default_value_t = 20)]
        clips: u32,
        /// Extra direction for AI picking (e.g. "funny moments, rage, building cool stuff")
        #[arg(long)]
        focus: Option<String>,
        /// Vertical 9:16 layout: auto, stack (facecam top + screen bottom), crop, or blur
        #[arg(long, default_value = "stack")]
        layout: String,
        /// Only scan a section of the stream (h:mm:ss-h:mm:ss)
        #[arg(long)]
        section: Option<String>,
        /// Browser cookies (e.g. firefox, chrome)
        #[arg(long)]
        cookies: Option<String>,
        /// Use hardware video encoding when available
        #[arg(long)]
        fast: bool,
        /// Caption language script ("en" = Latin/Roman script for English & Hindi/Hinglish)
        #[arg(short, long, default_value = "en")]
        language: String,
    },

    /// Compile a long stream into a highlight video (auto-scales: 3h->35m, 6h->55m, 8-10h->90m)
    Compile {
        /// Stream or VOD URL (YouTube, Twitch, Kick)
        url: String,
        /// Target total length in minutes (omit to auto-scale by stream length)
        #[arg(short, long)]
        minutes: Option<u32>,
        /// Number of long chapters/segments (omit to auto-choose 3-6 chapters)
        #[arg(short, long)]
        segments: Option<u32>,
        /// Quality: best, 2160p, 1440p, 1080p, 720p, 480p, 360p
        #[arg(short, long)]
        quality: Option<String>,
        /// Output directory (defaults to your Downloads folder)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Custom output filename (without extension)
        #[arg(short = 'n', long)]
        name: Option<String>,
        /// Browser cookies (e.g. firefox)
        #[arg(long)]
        cookies: Option<String>,
        /// Path to a Netscape cookies.txt file
        #[arg(long)]
        cookies_file: Option<PathBuf>,
    },

    /// Easy settings menu (pick save folders, quality, cookies, check setup, updates)
    #[command(visible_alias = "config")]
    Settings {
        /// Show current settings without opening the menu
        #[arg(long)]
        show: bool,
        /// Set default Downloads folder
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Set default Clips folder (where clipped videos are saved)
        #[arg(long)]
        clips_output: Option<PathBuf>,
        /// Open Windows folder picker to choose Downloads folder
        #[arg(long)]
        pick_output: bool,
        /// Open Windows folder picker to choose Clips folder
        #[arg(long)]
        pick_clips: bool,
        /// Set default quality (e.g. best, 1080p, 720p, mp3)
        #[arg(short, long)]
        quality: Option<String>,
        /// Set default browser for cookies (e.g. chrome, edge, firefox, none)
        #[arg(long)]
        cookies: Option<String>,
        /// Set default cookies.txt file path (use "none" to clear)
        #[arg(long)]
        cookies_file: Option<String>,
        /// Set default thumbnail format (best, png, jpg, webp)
        #[arg(long, value_enum)]
        thumb_format: Option<ThumbFormat>,
        /// Set AI provider for Auto-Shorts (auto, pollinations, groq, gemini, openrouter, custom)
        #[arg(long)]
        ai_provider: Option<String>,
        /// Set custom AI API key for Auto-Shorts (use "none" to clear)
        #[arg(long)]
        ai_key: Option<String>,
        /// Set custom AI model name for Auto-Shorts
        #[arg(long)]
        ai_model: Option<String>,
        /// Set custom OpenAI-compatible API URL for Auto-Shorts
        #[arg(long)]
        ai_base_url: Option<String>,
        /// Reset all settings to defaults
        #[arg(long)]
        reset: bool,
    },

    /// Inspect video or stream metadata and available qualities
    Info {
        /// Media URL
        url: String,
        /// Browser to read cookies from (chrome, edge, firefox, brave)
        #[arg(long)]
        cookies: Option<String>,
        /// Path to a Netscape cookies.txt file (best for Chrome/Edge on Windows)
        #[arg(long)]
        cookies_file: Option<PathBuf>,
    },

    /// Check yt-dlp, ffmpeg, and ffprobe installation status
    Doctor,

    /// Update yt-dlp to the latest version
    Update,
}

#[derive(Args, Clone, Default)]
struct DlFlags {
    /// Quality: best, 2160p, 1440p, 1080p, 720p, 480p, 360p, or mp3
    #[arg(short, long)]
    quality: Option<String>,

    /// Clip time range (START-END, e.g. 00:01:20-00:02:45 or 1:20-2:45)
    #[arg(short, long)]
    clip: Option<String>,

    /// Output directory (uses Clips folder if clipping, otherwise Downloads folder)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Custom output filename (without extension)
    #[arg(short = 'n', long)]
    name: Option<String>,

    /// Browser to read cookies from (chrome, edge, firefox, brave)
    #[arg(long)]
    cookies: Option<String>,

    /// Path to a Netscape cookies.txt file (best for Chrome/Edge on Windows)
    #[arg(long)]
    cookies_file: Option<PathBuf>,

    /// Record YouTube Live from the start (DVR)
    #[arg(long)]
    live_from_start: bool,

    /// Stop live recording after duration (e.g. 30s, 5m, 1h)
    #[arg(short, long)]
    duration: Option<String>,

    /// Also save the thumbnail (highest quality by default)
    #[arg(short = 't', long)]
    thumbnail: bool,

    /// Download only the thumbnail (skip video/audio)
    #[arg(long)]
    thumb_only: bool,

    /// Thumbnail format: best (original highest quality), png, jpg, or webp
    #[arg(long, value_enum)]
    thumb_format: Option<ThumbFormat>,

    /// Faster stream-copy clip (skips keyframe re-encoding; less frame-accurate)
    #[arg(long)]
    fast_cut: bool,
}

#[derive(Args)]
struct DlArgs {
    /// Media URL (YouTube, Shorts, YT Live, Twitch Live/VOD, Instagram, Kick, etc.)
    url: String,

    #[command(flatten)]
    flags: DlFlags,
}

fn execute_download(url: String, flags: DlFlags, cfg: &QlipConfig) -> Result<()> {
    let clip_range = match flags.clip {
        Some(ref r) => Some(parse_clip_range(r)?),
        None => None,
    };
    let duration = match flags.duration {
        Some(ref d) => Some(parse_duration_str(d)?),
        None => None,
    };

    let output_dir = flags.output.unwrap_or_else(|| {
        if clip_range.is_some() {
            cfg.effective_clips_dir()
        } else {
            cfg.output_dir.clone()
        }
    });

    let opts = DownloadOptions {
        url,
        quality: flags.quality.unwrap_or_else(|| cfg.default_quality.clone()),
        clip_range,
        output_dir,
        filename: flags.name,
        cookies_browser: flags.cookies.or_else(|| cfg.default_cookies_browser.clone()),
        cookies_file: flags.cookies_file.or_else(|| cfg.default_cookies_file.clone()),
        live_from_start: flags.live_from_start,
        duration,
        thumbnail: flags.thumbnail,
        thumb_only: flags.thumb_only,
        thumb_format: flags
            .thumb_format
            .map(|f| f.as_str().to_string())
            .or_else(|| cfg.default_thumb_format.clone())
            .or_else(|| Some("png".to_string())),
        fast_cut: flags.fast_cut,
    };
    run_download(&opts, cfg)
}

fn run_doctor(cfg: &QlipConfig) {
    println!("{}", style("Qlip Environment Check").cyan().bold());
    match find_binary("yt-dlp", cfg.yt_dlp_path.as_deref()) {
        Some(p) => {
            let ver = Command::new(&p)
                .arg("--version")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|| "unknown".into());
            println!("  {} yt-dlp {} ({})", style("✓").green().bold(), ver, p.display());
            if is_yt_dlp_older_than_90_days(&ver) {
                println!(
                    "  {} yt-dlp {} may be older than 90 days. Run `qlip update` to upgrade.",
                    style("!").yellow().bold(),
                    ver
                );
            }
        }
        None => {
            println!(
                "  {} yt-dlp not found. Install: winget install yt-dlp.yt-dlp",
                style("✗").red().bold()
            );
        }
    }

    match check_ffmpeg(cfg) {
        Some(p) => {
            println!("  {} ffmpeg ({})", style("✓").green().bold(), p.display());
        }
        None => {
            println!(
                "  {} ffmpeg not found. Install: winget install Gyan.FFmpeg",
                style("✗").red().bold()
            );
        }
    }

    match check_ffprobe(cfg) {
        Some(p) => {
            println!("  {} ffprobe ({})", style("✓").green().bold(), p.display());
        }
        None => {
            println!(
                "  {} ffprobe not found (optional, bundled with ffmpeg)",
                style("!").yellow().bold()
            );
        }
    }
}

fn is_yt_dlp_older_than_90_days(ver: &str) -> bool {
    let parts: Vec<i64> = ver.split('.').filter_map(|s| s.parse().ok()).collect();
    if parts.len() != 3 {
        return false;
    }
    let now_days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    let (y, m, d) = (parts[0], parts[1], parts[2]);
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let ver_days = era * 146_097 + doe - 719_468;
    now_days - ver_days > 90
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = load_config()?;

    match cli.command {
        Some(Commands::Get(args)) => execute_download(args.url, args.flags, &cfg),
        Some(Commands::Clip {
            url,
            range,
            quality,
            output,
            name,
            cookies,
            cookies_file,
            thumbnail,
            thumb_format,
            fast_cut,
        }) => {
            let flags = DlFlags {
                quality,
                clip: Some(range),
                output,
                name,
                cookies,
                cookies_file,
                live_from_start: false,
                duration: None,
                thumbnail,
                thumb_only: false,
                thumb_format,
                fast_cut,
            };
            execute_download(url, flags, &cfg)
        }
        Some(Commands::Thumb {
            url,
            output,
            name,
            format,
            cookies,
            cookies_file,
        }) => {
            let opts = DownloadOptions {
                url,
                quality: "thumb".to_string(),
                clip_range: None,
                output_dir: output.unwrap_or_else(|| cfg.output_dir.clone()),
                filename: name,
                cookies_browser: cookies.or_else(|| cfg.default_cookies_browser.clone()),
                cookies_file: cookies_file.or_else(|| cfg.default_cookies_file.clone()),
                live_from_start: false,
                duration: None,
                thumbnail: true,
                thumb_only: true,
                thumb_format: format
                    .map(|f| f.as_str().to_string())
                    .or_else(|| cfg.default_thumb_format.clone())
                    .or_else(|| Some("png".to_string())),
                fast_cut: false,
            };
            run_download(&opts, &cfg)
        }
        Some(Commands::Shorts {
            url,
            topic,
            clips,
            focus,
            layout,
            section,
            cookies,
            fast,
            language,
        }) => {
            let opts = ShortsOptions {
                url,
                topic,
                clips,
                focus,
                layout,
                section,
                cookies_browser: cookies,
                fast,
                language,
            };
            run_shorts_clipper(&opts, &cfg)
        }
        Some(Commands::Compile {
            url,
            minutes,
            segments,
            quality,
            output,
            name,
            cookies,
            cookies_file,
        }) => {
            let opts = CompileOptions {
                url,
                target_minutes: minutes.map(|m| m.clamp(5, 180)),
                segments: segments.map(|s| s.clamp(1, 8)),
                quality: quality.unwrap_or_else(|| cfg.default_quality.clone()),
                output_dir: output.unwrap_or_else(|| cfg.output_dir.clone()),
                filename: name,
                cookies_browser: cookies.or_else(|| cfg.default_cookies_browser.clone()),
                cookies_file: cookies_file.or_else(|| cfg.default_cookies_file.clone()),
            };
            run_compile(&opts, &cfg)
        }
        Some(Commands::Settings {
            show,
            output,
            clips_output,
            pick_output,
            pick_clips,
            quality,
            cookies,
            cookies_file,
            thumb_format,
            ai_provider,
            ai_key,
            ai_model,
            ai_base_url,
            reset,
        }) => {
            let any_flag = show
                || output.is_some()
                || clips_output.is_some()
                || pick_output
                || pick_clips
                || quality.is_some()
                || cookies.is_some()
                || cookies_file.is_some()
                || thumb_format.is_some()
                || ai_provider.is_some()
                || ai_key.is_some()
                || ai_model.is_some()
                || ai_base_url.is_some()
                || reset;

            if !any_flag {
                return run_settings_menu(&mut cfg, run_doctor);
            }

            let mut changed = false;
            if reset {
                cfg = QlipConfig::default();
                changed = true;
            }
            if pick_output {
                if let Some(dir) = pick_folder_dialog("Select Qlip Downloads folder", Some(&cfg.output_dir)) {
                    cfg.output_dir = dir;
                    changed = true;
                }
            } else if let Some(o) = output {
                cfg.output_dir = o;
                changed = true;
            }
            if pick_clips {
                let cur = cfg.effective_clips_dir();
                if let Some(dir) = pick_folder_dialog("Select Qlip Clips folder", Some(&cur)) {
                    cfg.clips_dir = Some(dir);
                    changed = true;
                }
            } else if let Some(co) = clips_output {
                cfg.clips_dir = Some(co);
                changed = true;
            }
            if let Some(q) = quality {
                cfg.default_quality = q;
                changed = true;
            }
            if let Some(c) = cookies {
                cfg.default_cookies_browser = if c.eq_ignore_ascii_case("none") {
                    None
                } else {
                    Some(c)
                };
                changed = true;
            }
            if let Some(cf) = cookies_file {
                cfg.default_cookies_file = if cf.eq_ignore_ascii_case("none") {
                    None
                } else {
                    Some(PathBuf::from(cf))
                };
                changed = true;
            }
            if let Some(tf) = thumb_format {
                cfg.default_thumb_format = Some(tf.as_str().to_string());
                changed = true;
            }
            if let Some(p) = ai_provider {
                cfg.ai_provider = Some(p);
                changed = true;
            }
            if let Some(k) = ai_key {
                cfg.ai_api_key = if k.eq_ignore_ascii_case("none") {
                    None
                } else {
                    Some(k)
                };
                changed = true;
            }
            if let Some(m) = ai_model {
                cfg.ai_model = if m.eq_ignore_ascii_case("none") {
                    None
                } else {
                    Some(m)
                };
                changed = true;
            }
            if let Some(u) = ai_base_url {
                cfg.ai_base_url = if u.eq_ignore_ascii_case("none") {
                    None
                } else {
                    Some(u)
                };
                changed = true;
            }
            if changed {
                let path = save_config(&cfg)?;
                println!("{} Saved settings to {}", style("✓").green().bold(), path.display());
            }
            print_settings(&cfg)?;
            Ok(())
        }
        Some(Commands::Info { url, cookies, cookies_file }) => {
            let ck = cookies.or_else(|| cfg.default_cookies_browser.clone());
            let ckf = cookies_file.or_else(|| cfg.default_cookies_file.clone());
            let info = fetch_info(&url, ck.as_deref(), ckf.as_deref(), &cfg)?;
            println!("{}", style(&info.title).cyan().bold());
            println!("  Platform : {}", info.platform.label());
            println!("  Uploader : {}", info.uploader);
            if info.is_live {
                println!("  Status   : {}", style("LIVE").red().bold());
            } else if let Some(ref st) = info.live_status {
                match st.as_str() {
                    "is_upcoming" => println!("  Status   : {}", style("UPCOMING").yellow().bold()),
                    "was_live" => {
                        let dur = info.duration_sec.map(format_seconds).unwrap_or_else(|| "unknown".into());
                        println!("  Status   : VOD (was live, {})", dur);
                    }
                    _ => {
                        if let Some(d) = info.duration_sec {
                            println!("  Duration : {}", format_seconds(d));
                        }
                    }
                }
            } else if let Some(d) = info.duration_sec {
                println!("  Duration : {}", format_seconds(d));
            }
            println!("  Qualities: {}", info.qualities.join(", "));
            Ok(())
        }
        Some(Commands::Doctor) => {
            run_doctor(&cfg);
            Ok(())
        }
        Some(Commands::Update) => {
            let yt_dlp = require_yt_dlp(&cfg)?;
            println!("{} Updating yt-dlp via {} -U ...", style("==>").cyan().bold(), yt_dlp.display());
            let status = Command::new(&yt_dlp).arg("-U").status()?;
            if status.success() {
                Ok(())
            } else {
                anyhow::bail!("yt-dlp update exited with code {:?}", status.code());
            }
        }
        None => {
            if let Some(url) = cli.url {
                execute_download(url, cli.dl_flags, &cfg)
            } else {
                run_interactive(&mut cfg, run_doctor)
            }
        }
    }
}
