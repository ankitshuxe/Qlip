# Changelog

All notable changes to **Qlip** are documented in this file.

## [0.1.0] - 2026-12-28

### Added
- **Rust CMD-native CLI** replacing the legacy Python web app.
- **5 beginner-friendly main commands**: `qlip` (guided menu), `get` (alias `dl`), `clip`, `thumb`, and `settings` (alias `config`), plus utilities `info`, `doctor`, and `update`.
- **High-quality thumbnail downloading** (`qlip thumb`, `-t`/`--thumbnail`, `--thumb-only`, `--thumb-format best|png|jpg|webp`) with a parallel direct YouTube fast-path (`maxresdefault` → `sddefault` → `hqdefault`).
- **Separate Downloads & Clips folders** with a native Windows folder picker dialog inside `qlip settings`.
- **Fast stream-copy clipping** via `--fast-cut` (keeps full 4K/1440p VP9/AV1 on precise `-q best` clips).
- **Live stream recording** with `--duration`, `--live-from-start`, Windows full process-tree cleanup (`taskkill /T /F /PID`), and automatic `.part` → `.mp4` finalization.
- **Windows installer package** (`installer/`): double-click `install.bat` runs a system checker for `yt-dlp` and `ffmpeg`, installs missing dependencies, installs `qlip.exe` to `%LOCALAPPDATA%\Programs\Qlip`, and updates User `PATH`.
- **Diagnostics & updates**: `qlip doctor` checks `yt-dlp`, `ffmpeg`, `ffprobe`, and warns if `yt-dlp` is >90 days old; `qlip update` runs `yt-dlp -U`.

### Fixed
- Removed obsolete `youtube:player_client=android` override that broke YouTube and Shorts on modern `yt-dlp`.
- Removed hardcoded `--impersonate chrome` flag that crashed Kick when `curl_cffi` is not installed.
- Orientation-aware `-q <N>p` quality selection so vertical Shorts/Reels download true `720x1280` / `1080x1920` instead of downscaling.
- Exact `Saved: <path> (<size>)` output on every completed download, clip, thumbnail, and live recording.

### Verified Platforms
- YouTube, YouTube Shorts, YouTube Live, Twitch Live, Instagram Reels, and Kick Live.
