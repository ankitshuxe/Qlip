mod config;
mod interactive;
mod platform;
mod runner;
mod time_util;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use config::{config_file_path, load_config, save_config, QlipConfig};
use console::style;
use runner::{check_ffmpeg, fetch_info, find_binary, run_download, DownloadOptions};
use std::path::PathBuf;
use std::process::Command;
use time_util::{format_seconds, parse_clip_range, parse_duration_str};

#[derive(Parser)]
#[command(
    name = "qlip",
    version,
    about = "CMD-native CLI to download and clip YouTube, YouTube Live, Twitch Live, Instagram, and more.",
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Direct URL shorthand (same as `qlip dl <URL>`)
    #[arg(value_name = "URL")]
    url: Option<String>,

    #[command(flatten)]
    dl_flags: DlFlags,
}

#[derive(Subcommand)]
enum Commands {
    /// Download or clip a video / livestream / audio
    Dl(DlArgs),

    /// Inspect video or stream metadata and available qualities
    Info {
        /// Media URL
        url: String,
        /// Browser to read cookies from (chrome, edge, firefox, brave)
        #[arg(long)]
        cookies: Option<String>,
    },

    /// View or update default qlip settings
    Config {
        /// Show current config
        #[arg(long)]
        show: bool,
        /// Set default output directory
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Set default quality (e.g. best, 1080p, 720p, mp3)
        #[arg(short, long)]
        quality: Option<String>,
        /// Set default browser for cookies (e.g. chrome, edge, none)
        #[arg(long)]
        cookies: Option<String>,
        /// Reset config to defaults
        #[arg(long)]
        reset: bool,
    },

    /// Check yt-dlp and ffmpeg installation status
    Doctor,
}

#[derive(Args, Clone, Default)]
struct DlFlags {
    /// Quality: best, 2160p, 1440p, 1080p, 720p, 480p, 360p, or mp3
    #[arg(short, long)]
    quality: Option<String>,

    /// Clip time range (START-END, e.g. 00:01:20-00:02:45 or 1:20-2:45)
    #[arg(short, long)]
    clip: Option<String>,

    /// Output directory
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Custom output filename (without extension)
    #[arg(short = 'n', long)]
    name: Option<String>,

    /// Browser to read cookies from (chrome, edge, firefox, brave)
    #[arg(long)]
    cookies: Option<String>,

    /// Record YouTube Live from the start (DVR)
    #[arg(long)]
    live_from_start: bool,

    /// Stop live recording after duration (e.g. 30s, 5m, 1h)
    #[arg(short, long)]
    duration: Option<String>,
}

#[derive(Args)]
struct DlArgs {
    /// Media URL (YouTube, YT Live, Twitch Live/VOD, Instagram, Kick, etc.)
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

    let opts = DownloadOptions {
        url,
        quality: flags.quality.unwrap_or_else(|| cfg.default_quality.clone()),
        clip_range,
        output_dir: flags.output.unwrap_or_else(|| cfg.output_dir.clone()),
        filename: flags.name,
        cookies_browser: flags.cookies.or_else(|| cfg.default_cookies_browser.clone()),
        live_from_start: flags.live_from_start,
        duration,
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
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = load_config()?;

    match cli.command {
        Some(Commands::Dl(args)) => execute_download(args.url, args.flags, &cfg),
        Some(Commands::Info { url, cookies }) => {
            let ck = cookies.or_else(|| cfg.default_cookies_browser.clone());
            let info = fetch_info(&url, ck.as_deref(), &cfg)?;
            println!("{}", style(&info.title).cyan().bold());
            println!("  Platform : {}", info.platform.label());
            println!("  Uploader : {}", info.uploader);
            if info.is_live {
                println!("  Status   : {}", style("LIVE").red().bold());
            } else if let Some(d) = info.duration_sec {
                println!("  Duration : {}", format_seconds(d));
            }
            println!("  Qualities: {}", info.qualities.join(", "));
            Ok(())
        }
        Some(Commands::Config {
            show: _,
            output,
            quality,
            cookies,
            reset,
        }) => {
            let mut changed = false;
            if reset {
                cfg = QlipConfig::default();
                changed = true;
            }
            if let Some(o) = output {
                cfg.output_dir = o;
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
            if changed {
                let path = save_config(&cfg)?;
                println!("{} Saved config to {}", style("✓").green().bold(), path.display());
            }
            let path = config_file_path()?;
            println!("{}", style("Current Qlip Config").cyan().bold());
            println!("  Config file : {}", path.display());
            println!("  Output dir  : {}", cfg.output_dir.display());
            println!("  Quality     : {}", cfg.default_quality);
            println!(
                "  Cookies     : {}",
                cfg.default_cookies_browser.as_deref().unwrap_or("none")
            );
            Ok(())
        }
        Some(Commands::Doctor) => {
            run_doctor(&cfg);
            Ok(())
        }
        None => {
            if let Some(url) = cli.url {
                execute_download(url, cli.dl_flags, &cfg)
            } else {
                interactive::run_interactive(&cfg)
            }
        }
    }
}
