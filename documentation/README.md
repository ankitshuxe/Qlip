# Qlip CLI Documentation

**Qlip** is a fast, CMD-native Rust CLI for downloading and clipping videos, audio, and livestreams from YouTube, YouTube Live, Twitch Live & VODs, Instagram, Kick, and other `yt-dlp`-supported platforms.

## Documentation Index

- [Installation & Setup](installation.md) — Installing `qlip`, `yt-dlp`, and `ffmpeg`, and adding `qlip` to Windows `PATH`
- [Usage & Commands](usage.md) — All CLI commands, flags, interactive mode, and platform-specific examples
- [Architecture & Internals](architecture.md) — Codebase layout, module responsibilities, and how `qlip` orchestrates `yt-dlp` and `ffmpeg`
- [Configuration & Troubleshooting](configuration.md) — `config.toml` schema, environment diagnostics (`qlip doctor`), and common fixes

## Quick Start

```cmd
:: Interactive wizard (no arguments)
qlip

:: Download best quality MP4
qlip "https://www.youtube.com/watch?v=dQw4w9WgXcQ"

:: Clip a specific segment (HH:MM:SS-HH:MM:SS or MM:SS-MM:SS)
qlip dl "https://www.youtube.com/watch?v=..." --clip 00:01:20-00:02:45 -q 1080p

:: Record Twitch Live or YouTube Live for 5 minutes
qlip dl "https://www.twitch.tv/streamer" --duration 5m

:: Download Instagram Reel with browser cookies
qlip dl "https://www.instagram.com/reel/..." --cookies chrome
```
