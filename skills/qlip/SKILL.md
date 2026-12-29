---
name: qlip
description: Cross-platform Rust CLI (Windows, Linux, macOS) to download, clip, splice hook-first timelines, fetch YouTube captions & timed transcripts, reframe aspect ratios, burn kinetic ASS subtitles, trim silence, mix ducked BGM, grab PNG thumbnails, and compile long streams.
---

# Qlip CLI Skill

Use `qlip` for deterministic, scriptable video downloading, clipping, transcription, reframing, and compilation across **Windows, Linux, and macOS**.

## Setup & Verification

```bash
qlip --version
qlip doctor
```

If missing:
- **macOS / Linux:** `curl -fsSL https://raw.githubusercontent.com/ankitshuxe/Qlip-LLM/main/install.sh | bash`
- **Dependencies:**
  - macOS: `brew install ffmpeg yt-dlp`
  - Ubuntu/Debian: `sudo apt install ffmpeg && pipx install yt-dlp`
  - Windows: `winget install Gyan.FFmpeg yt-dlp.yt-dlp`

## Agent Introspection (Reuse Cached Assets)

```bash
qlip info --json
qlip list all --json
qlip list downloads --json
qlip list transcripts --json
qlip list segments --json
qlip list output --json
```

Workspace resolves in order: `QLIP_WORKSPACE_DIR` → `workspace_dir` in config → `./.qlip` (if present) → `~/.qlip`.

## High-Value Workflows

### 1. Timed Transcript (YouTube Captions First — No Download)
```bash
qlip transcript "https://youtu.be/EXAMPLE_ID" --lang en --format txt -o /tmp/talk.txt
qlip transcript "https://youtu.be/EXAMPLE_ID" --lang en --range 10:00-25:00 --format json
```
Reads uploaded captions or `<lang>-orig` auto-recognition (`json3` per-word offsets, `vtt` fallback). Never uses auto-translated tracks.

### 2. Hook-First Timeline Splicing & Skip Windows
```bash
qlip cut input.mp4 --timeline "1:30-1:35 + 0:00-0:15 + 0:25-0:50" -o hooked.mp4
qlip cut input.mp4 --range 0:00-1:30 --skip "0:06-0:14, 1:10-1:20" -o clean.mp4
qlip stitch input.mp4 --timeline "1:30-1:35 + 0:00-0:15" --subtitles source.json -o stitched.mp4
```

### 3. Reframe Aspect Ratio
```bash
qlip crop input.mp4 --aspect 9:16 --mode blur -o vertical.mp4
qlip crop input.mp4 --aspect 1:1 --mode center -o square.mp4
```

### 4. Burn Kinetic Subtitles + Ducked BGM
```bash
qlip subtitle vertical.mp4 --sub words.json --style hormozi --no-scale --bgm music.mp3 --bgm-volume 0.10 -o final.mp4
```
Built-in `--style` presets: `default`, `hormozi`, `storyteller`, `cinematic`, `standard`.

### 5. Download, Clip, Thumbnail, Compile & Live Recording
```bash
qlip get "<URL>" -q 1080p
qlip clip "<URL>" -r 1:20-2:45
qlip thumb "<URL>" --format png
qlip compile "<URL>" --minutes 35 --segments 4
qlip get "<LIVE_URL>" --duration 5m
```
