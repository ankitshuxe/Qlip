<div align="center">

# Qlip

**A fast, beginner-friendly CLI to download, clip & grab thumbnails from YouTube, Shorts, Twitch, Kick & Instagram.**

[![Release](https://img.shields.io/github/v/release/ankitshuxe/Qlip?include_prereleases&style=flat-square)](https://github.com/ankitshuxe/Qlip/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D6?style=flat-square)](#install)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)](#build-from-source)

[Install](#install) · [Quick Start](#quick-start) · [Commands](#commands) · [Settings](#settings) · [Docs](documentation/README.md)

</div>

---

```text
> qlip
QLIP  Easy Video, Clip & Thumbnail Downloader

? What would you like to do?
> Download a video, audio (MP3), or live stream
  Clip a short part of a video (Start - End)
  Download highest-quality thumbnail only
  Inspect video / stream info
  Settings (pick save folders, quality, cookies, updates)
  Exit
```

No flags to memorize — just run `qlip` for the guided menu, or use one of the 5 simple commands below.

## Highlights

- **5 simple commands** — `qlip`, `get`, `clip`, `thumb`, and `settings` (no complicated syntax).
- **Visual folder picker** — Set separate **Downloads** and **Clips** folders right from `qlip settings`.
- **High-quality thumbnails (~10× faster on YouTube)** — Max-resolution thumbnails by default (`best`, `png`, `jpg`, `webp`) via parallel direct `i.ytimg.com` fetching with `yt-dlp` fallback.
- **Fast clipping & 4K preservation** — Frame-accurate clips keep full 4K/1440p on `-q best`; add `--fast-cut` for instant stream-copy cuts.
- **Vertical video aware** — Shorts and Reels download true `720×1280` / `1080×1920` instead of downscaling.
- **Clean live recording** — Timed `--duration` recordings finalize cleanly from `.part` to `.mp4` and terminate the full process tree on Windows.
- **Tiny native binary** — `qlip.exe` starts in **~16 ms** (~1.4 MB zipped installer).

## Supported Platforms

| Platform | Video / VOD | Clip | Live Recording | Thumbnail |
|---|:---:|:---:|:---:|:---:|
| YouTube | ✅ | ✅ | — | ✅ (fast-path) |
| YouTube Shorts | ✅ | ✅ | — | ✅ (fast-path) |
| YouTube Live | — | — | ✅ | ✅ (fast-path) |
| Twitch Live & VOD | ✅ | ✅ | ✅ | ✅ |
| Instagram Reels | ✅ | ✅ | — | ✅ |
| Kick Live | — | — | ✅ | *(stream-dependent)* |

> Works on any other site supported by [`yt-dlp`](https://github.com/yt-dlp/yt-dlp). For login-gated posts (e.g., some Instagram links), pass `--cookies chrome|edge|firefox|brave`.

## Install

### Option 1: Easy Windows Installer (Recommended)

1. Download **`qlip-windows-x86_64.zip`** from the [Releases](https://github.com/ankitshuxe/Qlip/releases) page and extract it.
2. Double-click **`install.bat`**.
   - Checks your system for `yt-dlp` and `ffmpeg`.
   - Installs anything missing automatically via `winget` (or `pip` fallback for `yt-dlp`).
   - Installs `qlip.exe` to `%LOCALAPPDATA%\Programs\Qlip` (no Admin required) and adds it to your `PATH`.
3. Open a new Command Prompt and run `qlip`.

To uninstall, double-click **`uninstall.bat`**.

<details>
<summary><b>Option 2: Build from Source (Rust)</b></summary>

<br>

Requires Rust (`cargo` / `rustc`), `yt-dlp`, and `ffmpeg`:

```cmd
winget install yt-dlp.yt-dlp
winget install Gyan.FFmpeg

git clone https://github.com/ankitshuxe/Qlip.git
cd Qlip
cargo build --release
copy /Y target\release\qlip.exe "%USERPROFILE%\.cargo\bin\qlip.exe"
```

To build the distributable installer ZIP:

```cmd
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build-package.ps1
```

</details>

## Quick Start

```cmd
:: Guided interactive menu (best for beginners)
qlip

:: Download best quality video
qlip get "https://www.youtube.com/watch?v=..."

:: Extract 192kbps MP3 audio
qlip get "https://www.youtube.com/watch?v=..." -q mp3

:: Clip a segment (auto-saves to your Clips folder)
qlip clip "https://www.youtube.com/watch?v=..." -r 0:10-0:30

:: Fast stream-copy clip (zero re-encoding)
qlip clip "https://www.youtube.com/watch?v=..." -r 0:10-0:30 --fast-cut

:: Download highest-quality thumbnail only (or add -f png)
qlip thumb "https://www.youtube.com/watch?v=..."

:: Record a Twitch, YouTube, or Kick livestream for 5 minutes
qlip get "https://www.twitch.tv/streamer" --duration 5m

:: Open the interactive settings menu (pick save folders visually)
qlip settings
```

## Commands

| Command | Alias | Description |
|---|---|---|
| `qlip` | — | Guided home menu (download, clip, thumbnail, info, settings) |
| `qlip get <URL> [FLAGS]` | `dl`, `download` | Download a video, audio (`-q mp3`), or live stream |
| `qlip clip <URL> -r START-END` | — | Clip a segment (saves to your **Clips folder**) |
| `qlip thumb <URL> [FLAGS]` | — | Download highest-quality thumbnail only |
| `qlip settings [FLAGS]` | `config` | Interactive settings menu (Downloads & Clips folders, defaults, updates) |

**Utilities** (also accessible from `qlip` and `qlip settings`):

| Command | Description |
|---|---|
| `qlip info <URL>` | Inspect title, uploader, live/VOD status, and available resolutions |
| `qlip doctor` | Verify `yt-dlp`, `ffmpeg`, `ffprobe`, and warn if `yt-dlp` is >90 days old |
| `qlip update` | Upgrade `yt-dlp` via `yt-dlp -U` |

### Common Flags

| Flag | Short | Description |
|---|---|---|
| `--quality <Q>` | `-q` | `best`, `2160p`, `1440p`, `1080p`, `720p`, `480p`, `360p`, `mp3` |
| `--clip <START-END>` | `-c` | Time range (`SS`, `MM:SS`, or `HH:MM:SS`) |
| `--output <DIR>` | `-o` | Override output directory for this run |
| `--name <NAME>` | `-n` | Custom output filename (without extension) |
| `--cookies <BROWSER>` | | Use cookies from `chrome`, `edge`, `firefox`, or `brave` |
| `--duration <TIME>` | `-d` | Stop live recording after duration (`30s`, `5m`, `1h`) |
| `--live-from-start` | | Record YouTube Live from the beginning (DVR) |
| `--thumbnail` | `-t` | Also save the highest-quality thumbnail |
| `--thumb-format <FMT>` | | `best` (default), `png`, `jpg`, or `webp` |
| `--fast-cut` | | Faster stream-copy clip (skips keyframe re-encoding) |

## Settings

Run `qlip settings` with no flags to use the interactive menu and Windows folder picker, or script it directly:

```cmd
qlip settings --show
qlip settings --pick-output
qlip settings --pick-clips
qlip settings --output D:\Videos\Qlip --clips-output D:\Videos\QlipClips --quality 1080p
qlip settings --thumb-format best --cookies chrome
qlip settings --reset
```

## Documentation

- [Documentation Index](documentation/README.md)
- [Installation & Setup](documentation/installation.md)
- [Usage & Commands](documentation/usage.md)
- [Architecture & Internals](documentation/architecture.md)
- [Configuration & Troubleshooting](documentation/configuration.md)
- [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

## License

Licensed under the [MIT License](LICENSE).
