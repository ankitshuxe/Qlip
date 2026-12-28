use crate::config::QlipConfig;
use anyhow::{bail, Context, Result};
use console::style;
use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct ShortsOptions {
    pub url: String,
    pub topic: String,
    pub clips: u32,
    pub focus: Option<String>,
    pub layout: String,
    pub section: Option<String>,
    pub cookies_browser: Option<String>,
    pub fast: bool,
}

/// Locate the local `streamclips.py` script bundled with the Stream Clips skill.
pub fn find_streamclips_script() -> Option<PathBuf> {
    if let Ok(custom) = env::var("QLIP_STREAMCLIPS_PATH") {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"))?;
    let candidate = PathBuf::from(home)
        .join(".gemini")
        .join("config")
        .join("skills")
        .join("stream-clips")
        .join("scripts")
        .join("streamclips.py");
    if candidate.is_file() {
        return Some(candidate);
    }
    None
}

fn find_python() -> Option<&'static str> {
    for bin in ["python", "py", "python3"] {
        if Command::new(bin)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Some(bin);
        }
    }
    None
}

pub fn build_shorts_args(script: &PathBuf, opts: &ShortsOptions) -> Vec<String> {
    let mut args = vec![
        script.to_string_lossy().to_string(),
        "clip".to_string(),
        opts.url.clone(),
        "--topic".to_string(),
        opts.topic.clone(),
        "--clips".to_string(),
        opts.clips.to_string(),
        "--layout".to_string(),
        opts.layout.clone(),
    ];

    if let Some(ref f) = opts.focus {
        if !f.trim().is_empty() {
            args.push("--focus".into());
            args.push(f.clone());
        }
    }
    if let Some(ref sec) = opts.section {
        if !sec.trim().is_empty() {
            args.push("--section".into());
            args.push(sec.clone());
        }
    }
    if let Some(ref browser) = opts.cookies_browser {
        args.push("--cookies".into());
        args.push(browser.clone());
    }
    if opts.fast {
        args.push("--fast".into());
    }
    args
}

pub fn run_shorts_clipper(opts: &ShortsOptions, cfg: &QlipConfig) -> Result<()> {
    let script = find_streamclips_script().context(
        "Could not find `streamclips.py`.\n\
         Expected at: %USERPROFILE%\\.gemini\\config\\skills\\stream-clips\\scripts\\streamclips.py\n\
         Tip: Set env var QLIP_STREAMCLIPS_PATH if installed elsewhere.",
    )?;
    let python = find_python().context(
        "Could not find Python (`python`, `py`, or `python3`). Install Python 3.10+ to use `qlip shorts`.",
    )?;

    let mut effective_opts = opts.clone();
    if effective_opts.cookies_browser.is_none() {
        effective_opts.cookies_browser = cfg.default_cookies_browser.clone();
    }

    println!(
        "{}",
        style("╭─ Qlip Auto-Shorts Clipper (9:16) ──────────────────────────╮").cyan()
    );
    println!("  Stream  : {}", style(&effective_opts.url).bold());
    println!(
        "  Topic   : {}  |  Target: {} Shorts  |  Layout: {}",
        style(&effective_opts.topic).green(),
        style(effective_opts.clips).green(),
        style(&effective_opts.layout).green()
    );
    if let Some(ref f) = effective_opts.focus {
        println!("  Focus   : {}", f);
    }
    if let Some(ref s) = effective_opts.section {
        println!("  Section : {}", s);
    }
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
    );
    println!();

    let args = build_shorts_args(&script, &effective_opts);
    let status = Command::new(python)
        .args(&args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("Failed to run {} {}", python, script.display()))?;

    match status.code() {
        Some(0) => {
            println!();
            println!(
                "{} Auto-Shorts finished! Check the output folder and `POSTING.md` for captions.",
                style("✓").green().bold()
            );
            Ok(())
        }
        Some(3) => {
            println!();
            println!(
                "{}",
                style("╭─ AI Moment Selection Ready ────────────────────────────────╮").yellow()
            );
            println!("  Transcripts & audio spikes are ready! Because no standalone");
            println!("  AI CLI (claude/codex/gemini/opencode) was found, answer the");
            println!("  generated `part_*.prompt.txt` files and re-run the same");
            println!("  command (or ask your AI agent to run stream-clips).");
            println!(
                "{}",
                style("╰────────────────────────────────────────────────────────────╯").yellow()
            );
            Ok(())
        }
        code => bail!("streamclips exited with code {:?}", code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_shorts_args() {
        let script = PathBuf::from("streamclips.py");
        let opts = ShortsOptions {
            url: "https://www.twitch.tv/videos/123".into(),
            topic: "coding".into(),
            clips: 20,
            focus: Some("funny bugs".into()),
            layout: "stack".into(),
            section: Some("0:30:00-1:30:00".into()),
            cookies_browser: Some("firefox".into()),
            fast: true,
        };
        let args = build_shorts_args(&script, &opts);
        assert!(args.contains(&"--clips".to_string()));
        assert!(args.contains(&"20".to_string()));
        assert!(args.contains(&"--layout".to_string()));
        assert!(args.contains(&"stack".to_string()));
        assert!(args.contains(&"--focus".to_string()));
        assert!(args.contains(&"--fast".to_string()));
    }
}
