# Architecture & Internals

## Project Structure

```text
Qlip/
├── Cargo.toml              # Rust dependencies & package metadata
├── .gitignore
├── documentation/          # Project documentation
└── src/
    ├── main.rs             # CLI entrypoint (clap parser, subcommands, doctor)
    ├── config.rs           # Persistent TOML config (%APPDATA%\qlip\config.toml)
    ├── interactive.rs      # Interactive CMD prompt wizard (dialoguer + indicatif)
    ├── platform.rs         # URL platform detection (YouTube, Twitch, Instagram, Kick)
    ├── runner.rs           # yt-dlp / ffmpeg discovery, arg builder, progress & Ctrl+C
    └── time_util.rs        # Time, clip range, and duration parsing + unit tests
```

## Module Responsibilities

- **`main.rs`**: Defines the `qlip` CLI with `clap` (`dl`, `info`, `config`, `doctor`, direct `<URL>` shorthand, and no-args fallback to interactive mode).
- **`config.rs`**: Loads and saves `QlipConfig` using `directories::ProjectDirs`. Defaults output to `~/Downloads/Qlip` and quality to `best`.
- **`platform.rs`**: Classifies URLs into `YouTube`, `Twitch`, `Instagram`, `Kick`, or `Other` for platform-specific labels and helpful error hints (e.g., Instagram cookie tips). `yt-dlp`'s automatic client selection / impersonation is left enabled so Kick doesn't crash when `curl_cffi` is not installed.
- **`runner.rs`**:
  - Locates `yt-dlp`, `ffmpeg`, and `ffprobe` via config overrides, `PATH`, or common Windows Python/WinGet paths.
  - Parses `yt-dlp --dump-single-json` for `qlip info` and interactive mode, computing short-edge quality tiers for vertical Shorts/Reels and surfacing `live_status` (`LIVE`, `UPCOMING`, `VOD`).
  - Orientation-aware `-q <N>p` selection (`aspect_ratio>=1` caps height; `aspect_ratio<1` caps width).
  - Streams structured progress (`QLIP_PROG|percent|speed|eta`) using `recv_timeout(50ms)` and a bounded stderr buffer (200 lines) into an `indicatif` progress bar.
  - Handles `--clip` via `--download-sections *HH:MM:SS-HH:MM:SS` with `--force-keyframes-at-cuts` (or stream-copy with `--fast-cut`).
  - Supports high-quality thumbnails (`--write-thumbnail`, optional `--convert-thumbnails png|jpg|webp`, default `best`).
  - On `--duration` timeout or `Ctrl+C`, kills the full process tree (`taskkill /T /F /PID` on Windows) and finalizes `.part` files to `.mp4`.
  - Prints exact saved file path(s) and sizes on completion.
- **`time_util.rs`**: Validates and converts `SS` / `MM:SS` / `HH:MM:SS` timestamps, `START-END` clip ranges, and `30s`/`5m`/`1h` duration strings.
