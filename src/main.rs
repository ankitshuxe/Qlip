mod ass;
mod captions;
mod compile;
mod config;
mod ffmpeg;
mod interactive;
mod nl;
mod platform;
mod runner;
mod shorts;
mod time_util;
mod timeline;
mod workspace;

use anyhow::Result;
use ass::{generate_kinetic_ass, KineticAssOptions, WordTimestamp};
use captions::{
    fetch_youtube_captions, render_transcript, slice_words, CaptionsMode, TranscriptFormat,
};
use clap::{Args, Parser, Subcommand, ValueEnum};
use compile::{run_compile, CompileOptions};
use config::{load_config, pick_folder_dialog, save_config, QlipConfig};
use console::style;
use ffmpeg::{
    burn_subtitles, cut_video, mix_bgm, probe_video, reframe_video, splice_timeline, AspectPreset,
};
use interactive::{print_settings, run_interactive, run_settings_menu};
use runner::{
    check_ffmpeg, check_ffprobe, fetch_info, find_binary, install_hint_ffmpeg, install_hint_yt_dlp,
    require_yt_dlp, run_download, DownloadOptions,
};
use shorts::{run_shorts_clipper, ShortsOptions};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use time_util::{format_seconds, parse_clip_range, parse_duration_str};
use timeline::{
    load_timeline_file, parse_range_list, remap_timeline_word_timestamps, resolve_timeline,
    timeline_suffix, TimeWindow,
};
use workspace::{dir_stats, Workspace};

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

    /// Inspect video/stream metadata OR Qlip workspace info (`qlip info --json`)
    Info {
        /// Media URL (omit to inspect Qlip workspace paths & cached assets)
        url: Option<String>,
        /// Output workspace info as JSON (for AI agents & scripts)
        #[arg(long)]
        json: bool,
        /// Browser to read cookies from (chrome, edge, firefox, brave)
        #[arg(long)]
        cookies: Option<String>,
        /// Path to a Netscape cookies.txt file
        #[arg(long)]
        cookies_file: Option<PathBuf>,
    },

    /// List cached workspace assets (downloads, transcripts, segments, output, all)
    #[command(visible_alias = "ls")]
    List {
        /// Asset category: downloads, transcripts, segments, output, or all
        #[arg(default_value = "all")]
        category: String,
        /// Output list as JSON (for AI agents & scripts)
        #[arg(long)]
        json: bool,
    },

    /// Export a timed transcript (TXT, SRT, VTT, JSON) from a YouTube URL or JSON file (captions first!)
    Transcript {
        /// YouTube URL or path to a word-timestamp JSON file
        source: String,
        /// Spoken language code (e.g. en, hi, id, es)
        #[arg(short, long, default_value = "en")]
        lang: String,
        /// Export format: txt, srt, vtt, or json
        #[arg(short, long, default_value = "txt")]
        format: String,
        /// YouTube captions mode: auto, only, or off
        #[arg(long, default_value = "auto")]
        captions: String,
        /// Optional time range (START-END, times in output start at 0)
        #[arg(short, long)]
        range: Option<String>,
        /// Output file path (defaults to workspace transcripts folder)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Browser to read cookies from
        #[arg(long)]
        cookies: Option<String>,
        /// Path to a Netscape cookies.txt file
        #[arg(long)]
        cookies_file: Option<PathBuf>,
    },

    /// Cut or splice a local video (`--timeline` / `--skip` supported in one FFmpeg pass)
    Cut {
        /// Local video path
        video: PathBuf,
        /// Single time range (START-END)
        #[arg(short, long)]
        range: Option<String>,
        /// Hook-first timeline segments in play order (e.g. "1:30-1:35 + 0:00-0:15")
        #[arg(long, alias = "ranges")]
        timeline: Option<String>,
        /// JSON manifest file of segments ([{ "start", "end"|"duration", "tag"? }])
        #[arg(long)]
        timeline_file: Option<PathBuf>,
        /// Windows to skip/exclude (e.g. "0:06-0:14, 1:10-1:20")
        #[arg(long, alias = "exclude")]
        skip: Option<String>,
        /// Re-encode single range with libx264 (multi-segment always re-encodes frame-accurately)
        #[arg(long)]
        reencode: bool,
        /// Output MP4 path
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Splice segments in play order and re-time an existing word-timestamp JSON onto the result
    Stitch {
        /// Local video path
        video: PathBuf,
        /// Base range to cut `--skip` windows out of
        #[arg(short, long)]
        range: Option<String>,
        /// Segments in play order (e.g. "1:30-1:35 + 0:00-0:15")
        #[arg(long, alias = "ranges")]
        timeline: Option<String>,
        /// JSON manifest file of segments
        #[arg(long)]
        timeline_file: Option<PathBuf>,
        /// Windows to skip/exclude
        #[arg(long, alias = "exclude")]
        skip: Option<String>,
        /// Source word-timestamp JSON to re-time onto the stitched clip
        #[arg(long)]
        subtitles: Option<PathBuf>,
        /// Where to write re-timed word-timestamp JSON
        #[arg(long)]
        output_subtitles: Option<PathBuf>,
        /// Output MP4 path
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Reframe a local video to 9:16, 1:1, 4:5, 16:9, 4:3, or custom W:H
    #[command(visible_alias = "reframe")]
    Crop {
        /// Local video path
        video: PathBuf,
        /// Target aspect ratio (9:16, 1:1, 4:5, 16:9, 4:3, or W:H)
        #[arg(short, long, default_value = "9:16")]
        aspect: String,
        /// Framing mode: blur, center, pad, or stretch
        #[arg(short, long, default_value = "blur")]
        mode: String,
        /// Output MP4 path
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Burn kinetic ASS subtitles (from .ass or word-timestamp .json) and optionally mix ducked BGM
    Subtitle {
        /// Local video path
        video: PathBuf,
        /// Path to .ass file or word-timestamp .json file
        #[arg(short, long, alias = "timestamps")]
        sub: PathBuf,
        /// Typography style preset: default, hormozi, storyteller, cinematic, standard
        #[arg(long, default_value = "default")]
        style: String,
        /// Font size override
        #[arg(long)]
        font_size: Option<u32>,
        /// Inactive text color override (ASS hex, e.g. "&H00FFFFFF")
        #[arg(long)]
        primary_color: Option<String>,
        /// Active word highlight color override (ASS hex, e.g. "&H0000FF00")
        #[arg(long)]
        highlight_color: Option<String>,
        /// Disable pop-scale animation (eliminates vertical line-height jitter in libass)
        #[arg(long)]
        no_scale: bool,
        /// Optional background music track to loop and mix
        #[arg(long)]
        bgm: Option<PathBuf>,
        /// BGM volume multiplier (default: 0.10)
        #[arg(long, default_value_t = 0.10)]
        bgm_volume: f64,
        /// Disable sidechain audio ducking (constant volume BGM)
        #[arg(long)]
        no_ducking: bool,
        /// Output MP4 path
        #[arg(short, long)]
        output: Option<PathBuf>,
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
        cookies_browser: flags
            .cookies
            .or_else(|| cfg.default_cookies_browser.clone()),
        cookies_file: flags
            .cookies_file
            .or_else(|| cfg.default_cookies_file.clone()),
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
            println!(
                "  {} yt-dlp {} ({})",
                style("✓").green().bold(),
                ver,
                p.display()
            );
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
                "  {} yt-dlp not found. Install: {}",
                style("✗").red().bold(),
                install_hint_yt_dlp()
            );
        }
    }

    match check_ffmpeg(cfg) {
        Some(p) => {
            println!("  {} ffmpeg ({})", style("✓").green().bold(), p.display());
        }
        None => {
            println!(
                "  {} ffmpeg not found. Install: {}",
                style("✗").red().bold(),
                install_hint_ffmpeg()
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
                if let Some(dir) =
                    pick_folder_dialog("Select Qlip Downloads folder", Some(&cfg.output_dir))
                {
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
                println!(
                    "{} Saved settings to {}",
                    style("✓").green().bold(),
                    path.display()
                );
            }
            print_settings(&cfg)?;
            Ok(())
        }
        Some(Commands::Info {
            url,
            json,
            cookies,
            cookies_file,
        }) => {
            let Some(url) = url else {
                let ws = Workspace::resolve(&cfg);
                ws.ensure_dirs()?;
                let payload = serde_json::json!({
                    "workspace": {
                        "root": ws.root.to_string_lossy(),
                        "downloads": dir_stats(&ws.downloads),
                        "transcripts": dir_stats(&ws.transcripts),
                        "segments": dir_stats(&ws.segments),
                        "output": dir_stats(&ws.output),
                    },
                    "settings": {
                        "output_dir": cfg.output_dir.to_string_lossy(),
                        "clips_dir": cfg.effective_clips_dir().to_string_lossy(),
                        "default_quality": cfg.default_quality,
                        "ai_provider": cfg.ai_provider.as_deref().unwrap_or("auto"),
                        "stt_url": cfg.stt_url.as_deref().unwrap_or("not configured"),
                    },
                    "binaries": {
                        "yt_dlp": find_binary("yt-dlp", cfg.yt_dlp_path.as_deref()).map(|p| p.to_string_lossy().to_string()),
                        "ffmpeg": check_ffmpeg(&cfg).map(|p| p.to_string_lossy().to_string()),
                        "ffprobe": check_ffprobe(&cfg).map(|p| p.to_string_lossy().to_string()),
                    }
                });
                if json {
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                } else {
                    println!("{}", style("Qlip Workspace Info").cyan().bold());
                    println!("  Root        : {}", ws.root.display());
                    for (label, p) in [
                        ("Downloads  ", &ws.downloads),
                        ("Transcripts", &ws.transcripts),
                        ("Segments   ", &ws.segments),
                        ("Output     ", &ws.output),
                    ] {
                        let st = dir_stats(p);
                        println!(
                            "  {} : {} ({} files, {:.2} MB)",
                            label, st.path, st.files, st.size_mb
                        );
                    }
                }
                return Ok(());
            };
            let ck = cookies.or_else(|| cfg.default_cookies_browser.clone());
            let ckf = cookies_file.or_else(|| cfg.default_cookies_file.clone());
            let info = fetch_info(&url, ck.as_deref(), ckf.as_deref(), &cfg)?;
            if json {
                let payload = serde_json::json!({
                    "title": info.title,
                    "platform": info.platform.label(),
                    "uploader": info.uploader,
                    "duration_sec": info.duration_sec,
                    "is_live": info.is_live,
                    "live_status": info.live_status,
                    "qualities": info.qualities,
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
                return Ok(());
            }
            println!("{}", style(&info.title).cyan().bold());
            println!("  Platform : {}", info.platform.label());
            println!("  Uploader : {}", info.uploader);
            if info.is_live {
                println!("  Status   : {}", style("LIVE").red().bold());
            } else if let Some(ref st) = info.live_status {
                match st.as_str() {
                    "is_upcoming" => println!("  Status   : {}", style("UPCOMING").yellow().bold()),
                    "was_live" => {
                        let dur = info
                            .duration_sec
                            .map(format_seconds)
                            .unwrap_or_else(|| "unknown".into());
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
        Some(Commands::List { category, json }) => {
            let ws = Workspace::resolve(&cfg);
            ws.ensure_dirs()?;
            let assets = ws.list_assets(&category);
            if json {
                println!("{}", serde_json::to_string_pretty(&assets)?);
                return Ok(());
            }
            if assets.is_empty() {
                println!("No assets found in '{}' ({})", category, ws.root.display());
            } else {
                for a in assets {
                    println!(
                        "  [{}] {} ({:.2} MB) — {}",
                        a.category,
                        a.name,
                        a.size_bytes as f64 / (1024.0 * 1024.0),
                        a.path
                    );
                }
            }
            Ok(())
        }
        Some(Commands::Transcript {
            source,
            lang,
            format,
            captions,
            range,
            output,
            cookies,
            cookies_file,
        }) => {
            let fmt = TranscriptFormat::parse(&format)?;
            let mode = CaptionsMode::parse(&captions)?;
            let ws = Workspace::resolve(&cfg);
            ws.ensure_dirs()?;

            let (mut words, dur, base_name) = if source.starts_with("http://")
                || source.starts_with("https://")
            {
                if mode == CaptionsMode::Off {
                    anyhow::bail!("--captions off requires a local Whisper/STT endpoint (not yet configured).");
                }
                let ck = cookies.or_else(|| cfg.default_cookies_browser.clone());
                let ckf = cookies_file.or_else(|| cfg.default_cookies_file.clone());
                let res =
                    fetch_youtube_captions(&source, &lang, ck.as_deref(), ckf.as_deref(), &cfg)?
                        .ok_or_else(|| {
                            anyhow::anyhow!("No usable '{}' captions found for {}", lang, source)
                        })?;
                println!(
                    "{} Using YouTube captions ({:?}, track {}, {:?}): {} words",
                    style("✓").green().bold(),
                    res.kind,
                    res.track,
                    res.timing,
                    res.words.len()
                );
                let d = res
                    .duration
                    .or_else(|| res.words.last().map(|w| w.end))
                    .unwrap_or(0.0);
                (res.words, d, res.name)
            } else {
                let raw = fs::read_to_string(&source)?;
                let val: serde_json::Value =
                    serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
                let ws_arr = if val.is_array() {
                    serde_json::from_value::<Vec<WordTimestamp>>(val)?
                } else {
                    serde_json::from_value::<Vec<WordTimestamp>>(
                        val.get("words")
                            .cloned()
                            .unwrap_or(serde_json::Value::Array(vec![])),
                    )?
                };
                let d = ws_arr.last().map(|w| w.end).unwrap_or(0.0);
                let stem = PathBuf::from(&source)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "transcript".into());
                (ws_arr, d, stem)
            };

            let mut out_dur = dur;
            if let Some(ref r) = range {
                let (s, e) = parse_clip_range(r)?;
                let d = (e - s) as f64;
                words = slice_words(&words, s as f64, d);
                out_dur = d;
            }

            let rendered = render_transcript(&words, out_dur, fmt, &source);
            let out_path = output.unwrap_or_else(|| {
                ws.transcripts
                    .join(format!("{}_transcript.{}", base_name, fmt.ext()))
            });
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&out_path, rendered)?;
            println!(
                "{} Saved transcript: {}",
                style("✓").green().bold(),
                out_path.display()
            );
            Ok(())
        }
        Some(Commands::Cut {
            video,
            range,
            timeline,
            timeline_file,
            skip,
            reencode,
            output,
        }) => {
            let ffmpeg = check_ffmpeg(&cfg).ok_or_else(|| {
                anyhow::anyhow!("ffmpeg not found. Install: {}", install_hint_ffmpeg())
            })?;
            let ffprobe = check_ffprobe(&cfg);
            let ws = Workspace::resolve(&cfg);
            ws.ensure_dirs()?;

            let raw_segs = if let Some(ref tf) = timeline_file {
                load_timeline_file(tf)?
            } else if let Some(ref tl) = timeline {
                parse_range_list(tl)?
            } else if let Some(ref r) = range {
                parse_range_list(r)?
            } else {
                vec![]
            };
            let skips: Vec<TimeWindow> = match skip {
                Some(ref sk) => parse_range_list(sk)?
                    .into_iter()
                    .map(|s| TimeWindow {
                        start: s.start,
                        end: s.end,
                    })
                    .collect(),
                None => vec![],
            };
            let meta = ffprobe
                .as_deref()
                .and_then(|fp| probe_video(fp, &video).ok());
            let resolved =
                resolve_timeline(&raw_segs, &skips, 0.0, meta.as_ref().map(|m| m.duration))?;
            let stem = video
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "clip".into());
            let out_path = output.unwrap_or_else(|| {
                ws.segments
                    .join(format!("{}{}.mp4", stem, timeline_suffix(&resolved)))
            });
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }

            if resolved.len() == 1 && skips.is_empty() {
                let s = &resolved[0];
                cut_video(
                    &ffmpeg,
                    &video,
                    &out_path,
                    s.start,
                    s.end - s.start,
                    reencode,
                )?;
            } else {
                let has_audio = meta.map(|m| m.has_audio).unwrap_or(true);
                splice_timeline(&ffmpeg, &video, &out_path, &resolved, has_audio)?;
            }
            println!(
                "{} Saved cut: {}",
                style("✓").green().bold(),
                out_path.display()
            );
            Ok(())
        }
        Some(Commands::Stitch {
            video,
            range,
            timeline,
            timeline_file,
            skip,
            subtitles,
            output_subtitles,
            output,
        }) => {
            let ffmpeg = check_ffmpeg(&cfg).ok_or_else(|| {
                anyhow::anyhow!("ffmpeg not found. Install: {}", install_hint_ffmpeg())
            })?;
            let ffprobe = check_ffprobe(&cfg);
            let ws = Workspace::resolve(&cfg);
            ws.ensure_dirs()?;

            let raw_segs = if let Some(ref tf) = timeline_file {
                load_timeline_file(tf)?
            } else if let Some(ref tl) = timeline {
                parse_range_list(tl)?
            } else if let Some(ref r) = range {
                parse_range_list(r)?
            } else {
                vec![]
            };
            let skips: Vec<TimeWindow> = match skip {
                Some(ref sk) => parse_range_list(sk)?
                    .into_iter()
                    .map(|s| TimeWindow {
                        start: s.start,
                        end: s.end,
                    })
                    .collect(),
                None => vec![],
            };
            let meta = ffprobe
                .as_deref()
                .and_then(|fp| probe_video(fp, &video).ok());
            let resolved =
                resolve_timeline(&raw_segs, &skips, 0.0, meta.as_ref().map(|m| m.duration))?;
            let stem = video
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "clip".into());
            let suf = timeline_suffix(&resolved);
            let out_path =
                output.unwrap_or_else(|| ws.segments.join(format!("{}_stitched{}.mp4", stem, suf)));
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let has_audio = meta.map(|m| m.has_audio).unwrap_or(true);
            splice_timeline(&ffmpeg, &video, &out_path, &resolved, has_audio)?;
            println!(
                "{} Saved stitched video: {}",
                style("✓").green().bold(),
                out_path.display()
            );

            if let Some(ref sub_path) = subtitles {
                let raw = fs::read_to_string(sub_path)?;
                let val: serde_json::Value =
                    serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
                let src_words: Vec<WordTimestamp> = if val.is_array() {
                    serde_json::from_value(val)?
                } else {
                    serde_json::from_value(
                        val.get("words")
                            .cloned()
                            .unwrap_or(serde_json::Value::Array(vec![])),
                    )?
                };
                let remapped = remap_timeline_word_timestamps(&src_words, &resolved);
                let out_sub = output_subtitles.unwrap_or_else(|| {
                    ws.transcripts
                        .join(format!("{}_stitched{}.whisper.json", stem, suf))
                });
                if let Some(parent) = out_sub.parent() {
                    fs::create_dir_all(parent)?;
                }
                let json = serde_json::to_string_pretty(&serde_json::json!({
                    "timeline": resolved,
                    "words": remapped,
                }))?;
                fs::write(&out_sub, json)?;
                println!(
                    "{} Saved re-timed subtitles: {}",
                    style("✓").green().bold(),
                    out_sub.display()
                );
            }
            Ok(())
        }
        Some(Commands::Crop {
            video,
            aspect,
            mode,
            output,
        }) => {
            let ffmpeg = check_ffmpeg(&cfg).ok_or_else(|| {
                anyhow::anyhow!("ffmpeg not found. Install: {}", install_hint_ffmpeg())
            })?;
            let ws = Workspace::resolve(&cfg);
            ws.ensure_dirs()?;
            let preset = AspectPreset::parse(&aspect);
            let stem = video
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "video".into());
            let out_path = output.unwrap_or_else(|| {
                ws.segments
                    .join(format!("{}_{}_{}.mp4", stem, preset.slug(), mode))
            });
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            reframe_video(&ffmpeg, &video, &out_path, &preset, &mode)?;
            println!(
                "{} Saved reframed video: {}",
                style("✓").green().bold(),
                out_path.display()
            );
            Ok(())
        }
        Some(Commands::Subtitle {
            video,
            sub,
            style: preset_name,
            font_size,
            primary_color,
            highlight_color,
            no_scale,
            bgm,
            bgm_volume,
            no_ducking,
            output,
        }) => {
            let ffmpeg = check_ffmpeg(&cfg).ok_or_else(|| {
                anyhow::anyhow!("ffmpeg not found. Install: {}", install_hint_ffmpeg())
            })?;
            let ffprobe = check_ffprobe(&cfg);
            let ws = Workspace::resolve(&cfg);
            ws.ensure_dirs()?;

            let stem = video
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "video".into());
            let is_ass = sub
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("ass"));

            let ass_path = if is_ass {
                sub.clone()
            } else {
                let raw = fs::read_to_string(&sub)?;
                let val: serde_json::Value =
                    serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
                let words: Vec<WordTimestamp> = if val.is_array() {
                    serde_json::from_value(val)?
                } else {
                    serde_json::from_value(
                        val.get("words")
                            .cloned()
                            .unwrap_or(serde_json::Value::Array(vec![])),
                    )?
                };
                let ass_text = generate_kinetic_ass(
                    &words,
                    &KineticAssOptions {
                        style: preset_name,
                        font_size,
                        primary_color,
                        highlight_color,
                        no_scale,
                        ..Default::default()
                    },
                );
                let target_ass = ws.transcripts.join(format!("{}.ass", stem));
                fs::write(&target_ass, ass_text)?;
                target_ass
            };

            let out_path =
                output.unwrap_or_else(|| ws.output.join(format!("{}_subtitled.mp4", stem)));
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }

            if let Some(ref bgm_path) = bgm {
                let burned_tmp = ws.segments.join(format!("{}_burned_tmp.mp4", stem));
                burn_subtitles(&ffmpeg, &video, &ass_path, &burned_tmp)?;
                let has_audio = ffprobe
                    .as_deref()
                    .and_then(|fp| probe_video(fp, &burned_tmp).ok())
                    .map(|m| m.has_audio)
                    .unwrap_or(true);
                mix_bgm(
                    &ffmpeg,
                    &burned_tmp,
                    bgm_path,
                    &out_path,
                    bgm_volume,
                    !no_ducking,
                    has_audio,
                )?;
                let _ = fs::remove_file(&burned_tmp);
            } else {
                burn_subtitles(&ffmpeg, &video, &ass_path, &out_path)?;
            }
            println!(
                "{} Saved subtitled video: {}",
                style("✓").green().bold(),
                out_path.display()
            );
            Ok(())
        }
        Some(Commands::Doctor) => {
            run_doctor(&cfg);
            Ok(())
        }
        Some(Commands::Update) => {
            let yt_dlp = require_yt_dlp(&cfg)?;
            println!(
                "{} Updating yt-dlp via {} -U ...",
                style("==>").cyan().bold(),
                yt_dlp.display()
            );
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
