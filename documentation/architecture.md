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
- **`platform.rs`**: Classifies URLs into `YouTube`, `Twitch`, `Instagram`, `Kick`, or `Other` so platform-specific flags are applied automatically:
  - **YouTube** (without cookies): passes `--extractor-args youtube:player_client=android`.
  - **Kick**: passes `--impersonate chrome` for Cloudflare-protected streams.
- **`runner.rs`**:
  - Locates `yt-dlp` and `ffmpeg` via config overrides, `PATH`, or common Windows Python/WinGet paths.
  - Parses `yt-dlp --dump-single-json` for `qlip info` and interactive mode.
  - Streams structured progress (`QLIP_PROG|percent|speed|eta`) into an `indicatif` progress bar.
  - Handles `--clip` via `--download-sections *HH:MM:SS-HH:MM:SS --force-keyframes-at-cuts`.
  - Handles `--duration` timers and `Ctrl+C` (`ctrlc`) to stop live stream recordings cleanly.
- **`time_util.rs`**: Validates and converts `SS` / `MM:SS` / `HH:MM:SS` timestamps, `START-END` clip ranges, and `30s`/`5m`/`1h` duration strings.
