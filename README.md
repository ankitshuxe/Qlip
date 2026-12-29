<div align="center">

# Qlip LLM

**Download, clip, auto-short & grab PNG thumbnails from YouTube, Shorts, Twitch, Kick & Instagram — in plain English.**

[![Release](https://img.shields.io/github/v/release/ankitshuxe/Qlip-LLM?include_prereleases&style=flat-square)](https://github.com/ankitshuxe/Qlip-LLM/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](LICENSE)
[![Platform: Windows | Linux | macOS](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-0078D6?style=flat-square)](#install)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square)](#build-from-source)

[Install](#install) · [Usage](#usage) · [Commands](#commands) · [Docs](documentation/README.md)

</div>

---

```text
> qlip
? Choose an option (Ctrl+C to exit)
> ✨ Ask Qlip     (type what you want in plain English)
  📖 Guide        (prompt examples, commands & tips)
  ⚙  Settings     (pick save folders, quality, cookies, updates)
```

Just type what you want in **Ask Qlip** — no API keys, no flags to memorize:

```text
download this https://...
give me mp3 audio of https://...
clip this stream https://... from 55:30 to 55:40
give me 20 funny shorts from this stream https://...
compile this stream https://... for 40 min with 4 parts
record this live https://... for 5 minutes
give me thumbnail of https://...
```

## Install

### Windows
1. Download **`qlip-windows-x86_64.zip`** from [Releases](https://github.com/ankitshuxe/Qlip-LLM/releases) and extract it.
2. Double-click **`install.bat`** — auto-checks/installs `yt-dlp` & `ffmpeg`, installs `qlip.exe`, and adds it to `PATH`.
3. Open a new Command Prompt and run **`qlip`**.

### macOS & Linux (One-Liner)
```bash
curl -fsSL https://raw.githubusercontent.com/ankitshuxe/Qlip-LLM/master/install.sh | bash
```
Install `ffmpeg` & `yt-dlp`:
- **macOS:** `brew install ffmpeg yt-dlp`
- **Ubuntu/Debian:** `sudo apt install ffmpeg && pipx install yt-dlp`

<details>
<summary><b>Build from source (Rust — Windows / Linux / macOS)</b></summary>

```bash
git clone https://github.com/ankitshuxe/Qlip-LLM.git
cd Qlip-LLM
cargo build --release
```

Windows package ZIP: `powershell -NoProfile -ExecutionPolicy Bypass -File installer\build-package.ps1`

</details>

## What It Does

- **Plain-English prompt box** — Local parser (`<1 ms`, no API) understands everyday phrasing.
- **Auto-Shorts (`qlip shorts`)** — Turns full streams into 9:16 vertical Shorts with facecam on top, tight Helvetica title banner, gameplay/screen below, and word-by-word captions.
- **Built-in free AI + custom API key** — Auto-picks moments using free **`Pollinations.ai`** (no key needed) or your own **Groq / Gemini / OpenRouter / Custom** key in `qlip settings`.
- **Stream Compilation (`qlip compile`)** — Condenses 2–3h+ streams into one 30–50 min highlight MP4 (3–5 long chapters) with YouTube-ready chapter timestamps.
- **PNG thumbnails by default** — Parallel direct YouTube fetch (~10× faster).
- **Separate Downloads & Clips folders** — Pick any folder visually in `qlip settings`.
- **Clean live recordings** — Remuxes Twitch, YouTube Live & Kick streams into playable MP4s.
- **Cookie verification helper** — Supports `cookies.txt` (for Chrome/Edge) and `firefox`, remembered automatically in settings.
- **4K-safe clipping** — Precise `-q best` clips preserve 4K/1440p; `--fast-cut` does instant stream copy.
- **Cross-platform (Windows, Linux & macOS)** — Single native Rust binary with OS-aware pickers, Unix process-group cleanup, `install.sh`, and automated GitHub Actions release builds.
- **YouTube captions first (`qlip transcript`)** — Fetches uploaded or `<lang>-orig` auto-captions (`json3` per-word offsets, `vtt` fallback, never auto-translate) with zero video download. Exports `txt`, `srt`, `vtt`, and `json`.
- **Hook-first timeline splicing (`qlip cut` / `qlip stitch`)** — Splice multiple ranges in any play order (`--timeline "1:30-1:35 + 0:00-0:15"`), cut bumpers (`--skip "0:06-0:14"`), and automatically re-time existing word-timestamp JSONs in one FFmpeg pass with 30 ms anti-click audio fades.
- **Universal aspect reframing (`qlip crop`)** — Convert videos to `9:16`, `1:1`, `4:5`, `16:9`, `4:3`, or custom `W:H` with `blur`, `center`, `pad`, or `stretch`.
- **Kinetic ASS subtitles & ducked BGM (`qlip subtitle`)** — 5 built-in presets (`default`, `hormozi`, `storyteller`, `cinematic`, `standard`), `--no-scale` jitter fix, safe temp staging, and looped background music with `sidechaincompress` speech ducking.
- **Structured workspace & AI-agent ready** — `~/.qlip` (or local `./.qlip`) with `downloads/`, `transcripts/`, `segments/`, and `output/`, plus `qlip info --json`, `qlip list --json`, and a bundled [skills/qlip/SKILL.md](skills/qlip/SKILL.md).

## Commands

| Command | Alias | Purpose |
|---|---|---|
| `qlip` | — | 3-button launcher (`Ask Qlip`, `Guide`, `Settings`) |
| `qlip get <URL>` | `dl` | Download video, MP3 (`-q mp3`), or live stream (`--duration 5m`) |
| `qlip clip <URL> -r START-END` | — | Clip a range into your **Clips folder** (`--fast-cut` optional) |
| `qlip shorts <URL>` | `auto` | Auto-generate vertical 9:16 Shorts (`--clips 20 --topic ...`) |
| `qlip compile <URL>` | — | Compile a 2-3h+ stream into one 30-50m video (`3-5` long chapters + timestamps) |
| `qlip thumb <URL>` | — | Download highest-quality **PNG** thumbnail |
| `qlip transcript <URL\|JSON>` | — | Export timed transcript (`txt`, `srt`, `vtt`, `json`) using YouTube captions first |
| `qlip cut <VIDEO>` | — | Cut or splice a local video (`--timeline`, `--timeline-file`, `--skip`, `--reencode`) |
| `qlip stitch <VIDEO>` | — | Splice segments in play order and re-time word-timestamp JSON (`--subtitles`) |
| `qlip crop <VIDEO>` | `reframe` | Reframe aspect ratio (`9:16`, `1:1`, `4:5`, `16:9`, `W:H`) with `blur`/`center`/`pad`/`stretch` |
| `qlip subtitle <VIDEO>` | — | Burn kinetic ASS subtitles (`--style`, `--no-scale`) & mix ducked BGM (`--bgm`) |
| `qlip list [category]` | `ls` | List cached workspace assets (`--json` for agents/scripts) |
| `qlip settings` | `config` | Visual folder picker, defaults, `cookies.txt`, `doctor`, `update` |
| `qlip info [URL]` | — | Inspect media metadata or workspace paths (`--json`) |
| `qlip doctor` / `update` | — | Check setup (`yt-dlp`, `ffmpeg`, `ffprobe`) or upgrade `yt-dlp` |

## Links

[Documentation](documentation/README.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [MIT License](LICENSE)
