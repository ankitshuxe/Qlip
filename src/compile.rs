use crate::config::QlipConfig;
use crate::runner::{check_ffmpeg, require_yt_dlp, run_download, DownloadOptions};
use crate::shorts::{call_openai_compatible, resolve_ai_chain};
use crate::time_util::format_seconds;
use anyhow::{bail, Context, Result};
use console::style;
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct CompileOptions {
    pub url: String,
    pub target_minutes: u32,
    pub segments: u32,
    pub quality: String,
    pub output_dir: PathBuf,
    pub filename: Option<String>,
    pub cookies_browser: Option<String>,
    pub cookies_file: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct CompileSegment {
    pub start: u64,
    pub end: u64,
    pub title: String,
}

#[derive(Deserialize)]
struct RawMeta {
    title: Option<String>,
    duration: Option<f64>,
    chapters: Option<Vec<RawChapter>>,
}

#[derive(Deserialize)]
struct RawChapter {
    title: Option<String>,
    start_time: Option<f64>,
    end_time: Option<f64>,
}

#[derive(Deserialize)]
struct AiSegment {
    start: f64,
    end: f64,
    title: Option<String>,
}

fn fetch_meta_with_chapters(
    url: &str,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
    cfg: &QlipConfig,
) -> Result<(String, u64, Vec<(u64, u64, String)>)> {
    let yt_dlp = require_yt_dlp(cfg)?;
    let mut args = vec![
        "--dump-single-json".to_string(),
        "--no-playlist".to_string(),
        "--no-warnings".to_string(),
        "--no-update".to_string(),
    ];
    if let Some(file) = cookies_file {
        args.push("--cookies".into());
        args.push(file.to_string_lossy().to_string());
    } else if let Some(browser) = cookies_browser {
        args.push("--cookies-from-browser".into());
        args.push(browser.to_string());
    }
    args.push(url.to_string());

    let output = Command::new(&yt_dlp)
        .args(&args)
        .output()
        .with_context(|| format!("Failed to execute {}", yt_dlp.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("yt-dlp failed while reading stream metadata:\n{}", stderr.trim());
    }

    let raw: RawMeta = serde_json::from_slice(&output.stdout)
        .context("Failed to parse stream metadata JSON")?;
    let title = raw.title.unwrap_or_else(|| "Stream Compilation".to_string());
    let duration = raw.duration.unwrap_or(0.0).max(0.0) as u64;
    let chapters = raw
        .chapters
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| {
            let s = c.start_time?.max(0.0) as u64;
            let e = c.end_time?.max(0.0) as u64;
            if e > s {
                Some((s, e, c.title.unwrap_or_else(|| "Highlight".to_string())))
            } else {
                None
            }
        })
        .collect();

    Ok((title, duration, chapters))
}

/// Deterministic fallback: pick `segments` long, evenly spaced chapters across the stream arc
/// (skipping the dead opening ~2% and trailing ~2%).
pub fn plan_even_segments(total_sec: u64, target_minutes: u32, segments: u32) -> Vec<CompileSegment> {
    let count = segments.clamp(1, 8) as u64;
    if total_sec == 0 {
        return vec![];
    }

    let target_sec = (target_minutes as u64).saturating_mul(60).min(total_sec);
    if target_sec >= total_sec || count == 1 {
        return vec![CompileSegment {
            start: 0,
            end: target_sec.max(1).min(total_sec),
            title: "Main Highlight".to_string(),
        }];
    }

    let seg_len = (target_sec / count).max(60).min(total_sec / count);
    let pad_start = (total_sec / 50).min(180); // skip opening ~2% (max 3m)
    let pad_end = (total_sec / 50).min(180);
    let usable_start = pad_start;
    let usable_end = total_sec.saturating_sub(pad_end).max(usable_start + seg_len);
    let span = usable_end.saturating_sub(usable_start);

    let step = if count > 1 && span > seg_len {
        (span - seg_len) / (count - 1)
    } else {
        0
    };

    let labels = [
        "Opening Highlight",
        "Early Peak",
        "Mid-Stream Moment",
        "Late Climax",
        "Finale Highlight",
        "Bonus Moment",
        "Extra Highlight",
        "Closing Moment",
    ];

    let mut out = Vec::new();
    for i in 0..count {
        let start = (usable_start + i * step).min(total_sec.saturating_sub(seg_len));
        let end = (start + seg_len).min(total_sec);
        let label = labels
            .get(i as usize)
            .copied()
            .unwrap_or("Highlight")
            .to_string();
        out.push(CompileSegment {
            start,
            end,
            title: label,
        });
    }
    out
}

fn try_ai_chapter_pick(
    title: &str,
    total_sec: u64,
    chapters: &[(u64, u64, String)],
    target_minutes: u32,
    segments: u32,
    cfg: &QlipConfig,
) -> Option<Vec<CompileSegment>> {
    if chapters.len() < 2 {
        return None;
    }

    let chapter_lines: String = chapters
        .iter()
        .take(120)
        .map(|(s, e, t)| format!("[{}-{}] {}", format_seconds(*s), format_seconds(*e), t))
        .collect::<Vec<_>>()
        .join("\n");

    let prompt = format!(
        "You are editing a {target_minutes}-minute highlight compilation from a long stream titled \"{title}\" (total length {}).\n\
         Pick exactly {segments} non-overlapping, most intriguing and enjoyable segments totaling roughly {target_minutes} minutes.\n\
         Avoid intro/AFK/brb/outro chapters. Return ONLY a JSON array like:\n\
         [{{\"start\": 600, \"end\": 1200, \"title\": \"Short chapter title\"}}]\n\
         Start and end are in SECONDS (0 to {total_sec}).\n\n\
         CHAPTERS:\n{chapter_lines}",
        format_seconds(total_sec)
    );

    let chain = resolve_ai_chain(cfg);
    for ep in &chain {
        if let Ok(json_arr) = call_openai_compatible(ep, &prompt) {
            if let Ok(items) = serde_json::from_str::<Vec<AiSegment>>(&json_arr) {
                let mut valid: Vec<CompileSegment> = items
                    .into_iter()
                    .filter_map(|it| {
                        let s = it.start.max(0.0) as u64;
                        let e = (it.end.max(0.0) as u64).min(total_sec);
                        if e > s + 30 {
                            Some(CompileSegment {
                                start: s,
                                end: e,
                                title: it.title.unwrap_or_else(|| "Highlight".to_string()),
                            })
                        } else {
                            None
                        }
                    })
                    .collect();
                if !valid.is_empty() {
                    valid.sort_by_key(|c| c.start);
                    println!(
                        "  {} Selected {} chapters via {}",
                        style("✓").green().bold(),
                        valid.len(),
                        ep.name
                    );
                    return Some(valid);
                }
            }
        }
    }
    None
}

fn sanitize_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let compact = cleaned.split_whitespace().collect::<Vec<_>>().join("_");
    let stem: String = compact.chars().take(60).collect();
    if stem.is_empty() {
        "stream_compilation".to_string()
    } else {
        format!("{}_compilation", stem)
    }
}

pub fn run_compile(opts: &CompileOptions, cfg: &QlipConfig) -> Result<()> {
    let ffmpeg = check_ffmpeg(cfg).context(
        "`ffmpeg` is required to stitch compilation segments together. Install via `winget install Gyan.FFmpeg`.",
    )?;

    fs::create_dir_all(&opts.output_dir)?;

    println!(
        "{}",
        style("╭─ Qlip Stream Compilation Builder ──────────────────────────╮").cyan()
    );
    println!("  Stream  : {}", style(&opts.url).bold());
    println!(
        "  Target  : ~{} min  |  Chapters: {}  |  Quality: {}",
        style(opts.target_minutes).green(),
        style(opts.segments).green(),
        style(&opts.quality).green()
    );
    println!("  Save to : {}", opts.output_dir.display());
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
    );
    println!();

    println!("{} Reading stream metadata & chapters...", style("==>").cyan().bold());
    let (title, duration_sec, chapters) = fetch_meta_with_chapters(
        &opts.url,
        opts.cookies_browser.as_deref(),
        opts.cookies_file.as_deref(),
        cfg,
    )?;

    if duration_sec == 0 {
        bail!("Could not determine stream duration (is it currently live? Use a VOD/video URL for compilations).");
    }

    println!(
        "  {} {} ({})",
        style("Found:").bold(),
        title,
        format_seconds(duration_sec)
    );

    let plan = try_ai_chapter_pick(
        &title,
        duration_sec,
        &chapters,
        opts.target_minutes,
        opts.segments,
        cfg,
    )
    .unwrap_or_else(|| {
        if chapters.len() < 2 {
            println!(
                "  {} No chapter markers found — picking {} evenly spaced highlight blocks across the stream.",
                style("ℹ").cyan().bold(),
                opts.segments
            );
        }
        plan_even_segments(duration_sec, opts.target_minutes, opts.segments)
    });

    if plan.is_empty() {
        bail!("Could not plan any compilation segments for this video.");
    }

    let total_planned: u64 = plan.iter().map(|s| s.end - s.start).sum();
    println!();
    println!(
        "{}",
        style("╭─ Planned Compilation Chapters ─────────────────────────────╮").cyan()
    );
    for (i, seg) in plan.iter().enumerate() {
        println!(
            "  {}. [{} -> {}]  {} ({} min)",
            i + 1,
            format_seconds(seg.start),
            format_seconds(seg.end),
            seg.title,
            (seg.end - seg.start) / 60
        );
    }
    println!(
        "  Total length: ~{} min",
        style(total_planned / 60).green().bold()
    );
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
    );
    println!();

    let temp_dir = env::temp_dir().join(format!("qlip_compile_{}", std::process::id()));
    fs::create_dir_all(&temp_dir)?;

    let mut segment_files = Vec::new();
    for (i, seg) in plan.iter().enumerate() {
        let stem = format!("seg_{:02}", i + 1);
        println!(
            "{} Downloading chapter {}/{}: {}",
            style("==>").cyan().bold(),
            i + 1,
            plan.len(),
            seg.title
        );
        let dl_opts = DownloadOptions {
            url: opts.url.clone(),
            quality: opts.quality.clone(),
            clip_range: Some((seg.start, seg.end)),
            output_dir: temp_dir.clone(),
            filename: Some(stem.clone()),
            cookies_browser: opts.cookies_browser.clone(),
            cookies_file: opts.cookies_file.clone(),
            live_from_start: false,
            duration: None,
            thumbnail: false,
            thumb_only: false,
            thumb_format: None,
            fast_cut: true,
        };
        run_download(&dl_opts, cfg)?;
        let expected = temp_dir.join(format!("{}.mp4", stem));
        if expected.is_file() {
            segment_files.push(expected);
        }
    }

    if segment_files.is_empty() {
        let _ = fs::remove_dir_all(&temp_dir);
        bail!("No compilation segments were downloaded.");
    }

    // Build ffmpeg concat list file
    let concat_list = temp_dir.join("concat.txt");
    let list_body: String = segment_files
        .iter()
        .map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\'', "'\\''")))
        .collect();
    fs::write(&concat_list, list_body)?;

    let out_stem = opts
        .filename
        .as_deref()
        .map(|n| n.trim_end_matches(".mp4").to_string())
        .unwrap_or_else(|| sanitize_stem(&title));
    let final_mp4 = opts.output_dir.join(format!("{}.mp4", out_stem));

    println!("{} Stitching {} chapters into one video...", style("==>").cyan().bold(), segment_files.len());
    let copy_status = Command::new(&ffmpeg)
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            &concat_list.to_string_lossy(),
            "-c",
            "copy",
            "-movflags",
            "+faststart",
            &final_mp4.to_string_lossy(),
        ])
        .status()?;

    if !copy_status.success() {
        println!(
            "  {} Stream-copy concat failed — re-encoding smoothly for uniform playback...",
            style("!").yellow().bold()
        );
        let re_status = Command::new(&ffmpeg)
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "concat",
                "-safe",
                "0",
                "-i",
                &concat_list.to_string_lossy(),
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "22",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
                &final_mp4.to_string_lossy(),
            ])
            .status()?;
        if !re_status.success() {
            let _ = fs::remove_dir_all(&temp_dir);
            bail!("ffmpeg failed while stitching compilation.");
        }
    }

    // Write YouTube-ready chapter timestamps file alongside the compilation.
    let chapters_txt = opts.output_dir.join(format!("{}_chapters.txt", out_stem));
    let mut cursor: u64 = 0;
    let mut chap_lines = Vec::new();
    for seg in &plan {
        chap_lines.push(format!("{} {}", format_seconds(cursor), seg.title));
        cursor += seg.end - seg.start;
    }
    let _ = fs::write(&chapters_txt, chap_lines.join("\n") + "\n");
    let _ = fs::remove_dir_all(&temp_dir);

    println!();
    println!(
        "{}",
        style("╭─ Compilation Complete! ────────────────────────────────────╮").green()
    );
    println!("  {} {}", style("✓").green().bold(), final_mp4.display());
    println!(
        "  {} {} (paste into YouTube description!)",
        style("✓").green().bold(),
        chapters_txt.display()
    );
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").green()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plan_even_segments_3h_stream() {
        // 3 hour stream -> ~40 min across 4 segments
        let segs = plan_even_segments(3 * 3600, 40, 4);
        assert_eq!(segs.len(), 4);
        for w in segs.windows(2) {
            assert!(w[0].end <= w[1].start, "segments must not overlap");
        }
        let total: u64 = segs.iter().map(|s| s.end - s.start).sum();
        assert_eq!(total, 40 * 60);
    }

    #[test]
    fn test_plan_even_segments_short_stream() {
        let segs = plan_even_segments(1200, 40, 4);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].start, 0);
        assert_eq!(segs[0].end, 1200);
    }
}
