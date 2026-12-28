# Contributing to Qlip

Thanks for your interest in improving Qlip!

## Reporting Bugs
Please open a [Bug Report](.github/ISSUE_TEMPLATE/bug_report.md) and include:
- Output of `qlip doctor`
- The exact command you ran (omit personal cookies/tokens)
- The error message printed by Qlip

## Suggesting Features
Open a [Feature Request](.github/ISSUE_TEMPLATE/feature_request.md) describing what you'd like to do and how you'd expect to run it from the terminal.

## Local Development
Requires Rust (`cargo` and `rustc`), `yt-dlp`, and `ffmpeg`.

```cmd
cargo test
cargo build --release
```

To build the Windows installer ZIP package:

```cmd
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build-package.ps1
```

## Pull Request Checklist
- Keep changes focused and minimal.
- Run `cargo test` and verify zero compiler warnings.
- Update `README.md` or `documentation/` if adding or changing CLI flags.
