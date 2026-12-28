# Usage & Commands

## Command Overview

| Command | Description |
|---|---|
| `qlip` | Launch interactive CMD wizard |
| `qlip <URL>` | Direct download shorthand (same as `qlip dl <URL>`) |
| `qlip dl <URL> [FLAGS]` | Download, clip, or record a video/stream/audio |
| `qlip info <URL>` | Inspect title, uploader, duration/live status, and available resolutions |
| `qlip config [FLAGS]` | View or update default output folder, quality, and cookies browser |
| `qlip doctor` | Verify `yt-dlp` and `ffmpeg` availability and versions |

---

## `qlip dl` Flags

| Flag | Short | Description | Example |
|---|---|---|---|
| `--quality <Q>` | `-q` | `best`, `2160p`, `1440p`, `1080p`, `720p`, `480p`, `360p`, `mp3` | `-q 1080p` |
| `--clip <START-END>` | `-c` | Precise time range (`SS`, `MM:SS`, or `HH:MM:SS`) | `--clip 1:20-2:45` |
| `--output <DIR>` | `-o` | Custom output directory | `-o D:\Clips` |
| `--name <NAME>` | `-n` | Custom output filename (without extension) | `-n epic_moment` |
| `--cookies <BROWSER>` | | Read cookies from `chrome`, `edge`, `firefox`, or `brave` | `--cookies chrome` |
| `--live-from-start` | | Record YouTube Live from start (when DVR is enabled) | `--live-from-start` |
| `--duration <TIME>` | `-d` | Stop live recording after duration (`30s`, `5m`, `1h30m`) | `-d 5m` |

---

## Platform Examples

### YouTube Video & Shorts
```cmd
:: Best quality MP4
qlip "https://www.youtube.com/watch?v=..."

:: 1080p clip from 01:20 to 02:45
qlip dl "https://www.youtube.com/watch?v=..." --clip 00:01:20-00:02:45 -q 1080p

:: Extract 192kbps MP3 audio
qlip dl "https://www.youtube.com/watch?v=..." -q mp3
```

### YouTube Live
```cmd
:: Record active livestream until you press Ctrl+C
qlip dl "https://www.youtube.com/watch?v=..."

:: Record livestream for 10 minutes
qlip dl "https://www.youtube.com/watch?v=..." --duration 10m

:: Record from the beginning of the stream (DVR)
qlip dl "https://www.youtube.com/watch?v=..." --live-from-start
```

### Twitch Live & VODs
```cmd
:: Record a live Twitch stream for 5 minutes
qlip dl "https://www.twitch.tv/streamer" -d 5m

:: Clip a Twitch VOD
qlip dl "https://www.twitch.tv/videos/123456789" --clip 12:30-14:00 -q 1080p
```

### Instagram (Reels, Posts, Stories)
```cmd
:: Download an Instagram Reel (use --cookies if Instagram asks for login)
qlip dl "https://www.instagram.com/reel/..." --cookies chrome
```

### Interactive Mode
Run `qlip` with no arguments to step through:
1. URL input
2. Browser cookies prompt (auto-offered for Instagram links)
3. Live metadata lookup (title, uploader, duration / `LIVE` badge)
4. Mode selection (Full Video / Precise Clip / Audio MP3 / Live Record)
5. Quality selection from detected resolutions
6. Output folder selection
