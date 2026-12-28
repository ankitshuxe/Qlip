# Qlip

A fast, CMD-native Rust CLI for downloading, clipping, and recording videos, audio, and livestreams from YouTube, YouTube Live, Twitch Live & VODs, Instagram, Kick, and other `yt-dlp`-supported platforms.

## Features

- **Direct & Interactive Modes** — Run `qlip` with no arguments for a guided CMD wizard, or pass a URL and flags directly.
- **High-Quality Thumbnails** — Save the highest-resolution thumbnail alongside video/audio (`-t` / `--thumbnail`) or standalone (`qlip thumb <URL>`), defaulting to original lossless quality (`best`) with optional `png`, `jpg`, or `webp`.
- **Fast Stream-Copy Clipping** — Use `--clip START-END` for frame-accurate cuts or add `--fast-cut` to skip re-encoding.
- **Live Stream Recording** — Record active YouTube and Twitch livestreams with optional `--duration` timers, `--live-from-start`, clean Windows process-tree shutdown, and automatic `.part` → `.mp4` finalization.
- **Vertical Video Aware** — Orientation-aware `-q <N>p` selection ensures YouTube Shorts and Instagram Reels download true `720x1280` / `1080x1920` instead of downscaling.
- **Audio Extraction** — Extract 192kbps MP3 audio with `-q mp3`.
- **Platform-Aware Defaults** — Uses `yt-dlp`'s automatic client selection for YouTube and Kick (automatically uses browser impersonation when `curl_cffi` is installed without crashing when it isn't).
- **Browser Cookies Support** — Use `--cookies chrome|edge|firefox|brave` for login-gated or rate-limited content.
- **Persistent Config, Diagnostics & Updates** — Save defaults in `config.toml` via `qlip config`, check `yt-dlp`/`ffmpeg`/`ffprobe` health with `qlip doctor`, and upgrade `yt-dlp` with `qlip update`.

## Prerequisites

Qlip orchestrates two external media tools on Windows:

- [`yt-dlp`](https://github.com/yt-dlp/yt-dlp)
- [`ffmpeg`](https://ffmpeg.org/)

Install both with WinGet:

```cmd
winget install yt-dlp.yt-dlp
winget install Gyan.FFmpeg
```

Verify detection with:

```cmd
qlip doctor
```

## Installation from Source

Requires Rust (`cargo` and `rustc`).

```cmd
git clone https://github.com/ankitshuxe/Qlip.git
cd Qlip
cargo build --release
copy /Y target\release\qlip.exe "%USERPROFILE%\.cargo\bin\qlip.exe"
```

> **Windows GNU toolchain note:** If using `stable-x86_64-pc-windows-gnu` without a system-wide MinGW install, add Rust's self-contained MinGW binaries to `PATH` before building:
>
> ```cmd
> set PATH=%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%
> cargo build --release
> ```

Make sure `%USERPROFILE%\.cargo\bin` is in your Windows `PATH`.

## Quick Start

```cmd
:: Launch interactive wizard
qlip

:: Download best quality MP4
qlip "https://www.youtube.com/watch?v=dQw4w9WgXcQ"

:: Clip a specific segment at 1080p
qlip dl "https://www.youtube.com/watch?v=..." --clip 00:01:20-00:02:45 -q 1080p

:: Extract MP3 audio
qlip dl "https://www.youtube.com/watch?v=..." -q mp3

:: Record a Twitch or YouTube livestream for 5 minutes
qlip dl "https://www.twitch.tv/streamer" --duration 5m

:: Record YouTube Live from start (when DVR is enabled)
qlip dl "https://www.youtube.com/watch?v=..." --live-from-start

:: Download an Instagram Reel with browser cookies
qlip dl "https://www.instagram.com/reel/..." --cookies chrome

:: Download highest-quality thumbnail only (original format by default)
qlip thumb "https://www.youtube.com/watch?v=..."

:: Download thumbnail as lossless PNG
qlip thumb "https://www.youtube.com/watch?v=..." -f png

:: Clip + save thumbnail in one command
qlip dl "https://www.youtube.com/watch?v=..." --clip 0:00-0:10 -t

:: Fast stream-copy clip (skip keyframe re-encoding)
qlip dl "https://www.youtube.com/watch?v=..." --clip 0:00-0:30 --fast-cut

:: Check environment and update yt-dlp
qlip doctor
qlip update

:: Inspect video metadata and available resolutions
qlip info "https://www.youtube.com/watch?v=..."
```

## 5 Easy Main Commands

| Command | Alias | Description |
|---|---|---|
| `qlip` | — | Guided home menu (no flags to memorize!) |
| `qlip get <URL> [FLAGS]` | `dl`, `download` | Download a video, audio (MP3), or livestream |
| `qlip clip <URL> -r START-END` | — | Clip a segment (saves to your **Clips folder**) |
| `qlip thumb <URL> [FLAGS]` | — | Download highest-quality thumbnail only |
| `qlip settings [FLAGS]` | `config` | Interactive settings menu (pick Downloads & Clips folders visually, quality, cookies, updates) |

Handy utilities (also accessible from `qlip` and `qlip settings`):

| Command | Description |
|---|---|
| `qlip info <URL>` | Show title, uploader, duration/live status, and available resolutions |
| `qlip doctor` | Check `yt-dlp`, `ffmpeg`, and `ffprobe` availability and version age |
| `qlip update` | Upgrade `yt-dlp` via `yt-dlp -U` |

### Common `qlip dl` Flags

| Flag | Short | Description |
|---|---|---|
| `--quality <Q>` | `-q` | `best`, `2160p`, `1440p`, `1080p`, `720p`, `480p`, `360p`, `mp3` |
| `--clip <START-END>` | `-c` | Precise time range (`SS`, `MM:SS`, or `HH:MM:SS`) |
| `--output <DIR>` | `-o` | Custom output directory |
| `--name <NAME>` | `-n` | Custom output filename (without extension) |
| `--cookies <BROWSER>` | | Read cookies from `chrome`, `edge`, `firefox`, or `brave` |
| `--live-from-start` | | Record YouTube Live from the beginning (DVR) |
| `--duration <TIME>` | `-d` | Stop live recording after duration (`30s`, `5m`, `1h30m`) |
| `--thumbnail` | `-t` | Also save the highest-quality thumbnail alongside media |
| `--thumb-only` | | Download only the thumbnail (skip video/audio) |
| `--thumb-format <FMT>` | | `best` (original, default), `png`, `jpg`, or `webp` |
| `--fast-cut` | | Faster stream-copy clip (skips keyframe re-encoding) |

## Settings (Downloads & Clips Folders)

Run `qlip settings` with no flags to open an easy interactive menu (with a native Windows folder picker dialog), or use flags directly:

```cmd
:: Open interactive settings menu (recommended for beginners)
qlip settings

:: Show current settings and file path
qlip settings --show

:: Open Windows folder picker to choose where Downloads and Clips are saved
qlip settings --pick-output
qlip settings --pick-clips

:: Set separate folders and defaults from CMD
qlip settings --output D:\Videos\Qlip --clips-output D:\Videos\QlipClips --quality 1080p --thumb-format best

:: Set default cookies browser (use "none" to clear)
qlip settings --cookies chrome

:: Reset to defaults
qlip settings --reset
```

## Project Structure

```text
Qlip/
├── Cargo.toml
├── Cargo.lock
├── documentation/          # Full CLI docs
│   ├── README.md
│   ├── installation.md
│   ├── usage.md
│   ├── architecture.md
│   └── configuration.md
└── src/
    ├── main.rs             # CLI entrypoint (clap parser, subcommands, doctor)
    ├── config.rs           # Persistent TOML configuration
    ├── interactive.rs      # Interactive CMD wizard
    ├── platform.rs         # URL platform detection & flags
    ├── runner.rs           # yt-dlp / ffmpeg discovery, execution & progress
    └── time_util.rs        # Time, clip range, and duration parsing + tests
```

## Documentation

- [Documentation Index](documentation/README.md)
- [Installation & Setup](documentation/installation.md)
- [Usage & Commands](documentation/usage.md)
- [Architecture & Internals](documentation/architecture.md)
- [Configuration & Troubleshooting](documentation/configuration.md)
