# Configuration & Troubleshooting

## Configuration (`qlip config`)

Qlip stores user defaults in:

- **Windows**: `%APPDATA%\qlip\qlip\config\config.toml` (exact path shown by `qlip config --show`)

### Example `config.toml`

```toml
output_dir = "C:\\Users\\YourName\\Downloads\\Qlip"
default_quality = "best"
default_thumb_format = "best"
default_cookies_browser = "chrome"
# Optional binary overrides:
# yt_dlp_path = "C:\\path\\to\\yt-dlp.exe"
# ffmpeg_path = "C:\\path\\to\\ffmpeg.exe"
```

### Updating Config from CMD

```cmd
:: Show current settings and config file path
qlip config --show

:: Change default download folder, quality, and thumbnail format
qlip config --output D:\Videos\Qlip --quality 1080p --thumb-format png

:: Always use Chrome cookies by default (helpful for Instagram)
qlip config --cookies chrome

:: Clear default cookies browser
qlip config --cookies none

:: Reset everything to defaults
qlip config --reset
```

---

## Troubleshooting

### `yt-dlp.exe` not found
Run `qlip doctor` to check detection. If missing, install with `winget install yt-dlp.yt-dlp` or set `yt_dlp_path` in `config.toml`.

### `ffmpeg` not found
Merging `1080p`+ video/audio, `--clip`, and `-q mp3` require `ffmpeg`. Install with `winget install Gyan.FFmpeg`.

### Instagram asks for login / rate-limits
Pass `--cookies chrome` (or `edge` / `firefox` / `brave`) while logged into Instagram in that browser, or save it as your default with `qlip config --cookies chrome`.

### YouTube bot-check or 403 errors
Update `yt-dlp` to the latest version (`yt-dlp -U` or `pip install -U yt-dlp`).
