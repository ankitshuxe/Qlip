# Installation & Setup

## Prerequisites

Qlip is a native Windows executable (`qlip.exe`) that orchestrates two external media tools:

1. **`yt-dlp`** — Media extraction, format selection, live stream handling, and section downloading
2. **`ffmpeg`** — Video/audio merging (1080p+ MP4), keyframe-accurate clipping, and MP3 audio extraction

Check whether both are detected by running:

```cmd
qlip doctor
```

### Installing Missing Dependencies on Windows

```cmd
:: Install yt-dlp
winget install yt-dlp.yt-dlp

:: Install ffmpeg
winget install Gyan.FFmpeg
```

> **Note:** Qlip automatically searches `PATH` as well as common Windows install locations (`%APPDATA%\Python\Python*\Scripts\yt-dlp.exe` and `%LOCALAPPDATA%\Microsoft\WinGet\Links\yt-dlp.exe`).

## Building & Installing Qlip from Source

Qlip is built with Rust (`cargo` + `rustc`).

If you are using the `stable-x86_64-pc-windows-gnu` toolchain without a system-wide MinGW installation, include Rust's self-contained MinGW binaries on `PATH` when building:

```cmd
set PATH=%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%
cargo build --release --offline
```

To install `qlip.exe` into `%USERPROFILE%\.cargo\bin` (so `qlip` works from any Command Prompt window):

```cmd
copy /Y target\release\qlip.exe "%USERPROFILE%\.cargo\bin\qlip.exe"
```

Make sure `%USERPROFILE%\.cargo\bin` is included in your Windows `PATH` environment variable.
