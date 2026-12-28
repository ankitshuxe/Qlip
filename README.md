# Qlip

A fast, CMD-native Rust CLI for downloading, clipping, and recording videos, audio, and livestreams from YouTube, YouTube Live, Twitch Live & VODs, Instagram, Kick, and other `yt-dlp`-supported platforms.

## Features

- **Direct & Interactive Modes** — Run `qlip` with no arguments for a guided CMD wizard, or pass a URL and flags directly.
- **Precise Clipping** — Download exact segments (`SS`, `MM:SS`, or `HH:MM:SS`) using `--clip START-END` with keyframe-accurate cuts.
- **Live Stream Recording** — Record active YouTube and Twitch livestreams with optional `--duration` timers, `--live-from-start` (when DVR is enabled), and clean `Ctrl+C` stopping.
- **Audio Extraction** — Extract 192kbps MP3 audio with `-q mp3`.
- **Platform-Aware Defaults** — Automatically applies YouTube `android` client fallback (when no cookies are used) and `--impersonate chrome` for Cloudflare-protected Kick streams.
- **Browser Cookies Support** — Use `--cookies chrome|edge|firefox|brave` for login-gated or rate-limited content (such as Instagram Reels).
- **Persistent Config & Diagnostics** — Save defaults in `config.toml` via `qlip config` and verify dependencies with `qlip doctor`.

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

:: Inspect video metadata and available resolutions
qlip info "https://www.youtube.com/watch?v=..."
```

## Commands

| Command | Description |
|---|---|
| `qlip` | Launch the interactive CMD wizard |
| `qlip <URL>` | Direct download shorthand (same as `qlip dl <URL>`) |
| `qlip dl <URL> [FLAGS]` | Download, clip, or record a video, audio track, or livestream |
| `qlip info <URL>` | Show title, uploader, duration/live status, and available resolutions |
| `qlip config [FLAGS]` | View or update default output folder, quality, and cookies browser |
| `qlip doctor` | Check `yt-dlp` and `ffmpeg` availability and versions |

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

## Configuration

Defaults are stored in `%APPDATA%\qlip\qlip\config\config.toml`:

```cmd
:: Show current config and file path
qlip config --show

:: Set default output directory and quality
qlip config --output D:\Videos\Qlip --quality 1080p

:: Set default cookies browser (use "none" to clear)
qlip config --cookies chrome

:: Reset to defaults
qlip config --reset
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
