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
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct CompileOptions {
    pub url: String,
    /// `None` = auto-scale based on total stream length (3h->35m, 6h->55m, 8-10h->90m).
    pub target_minutes: Option<u32>,
    /// `None` = auto-choose 3-6 long chapters based on target length.
    pub segments: Option<u32>,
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
    id: Option<String>,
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

/// Auto-scale compilation target length (minutes) and chapter count to the stream duration:
///   < 1h   -> ~50% of stream (min 10m), 2-3 chapters
///   1-3.5h -> 30-40 min (35m), 4 chapters
///   3.5-5h -> 45 min, 4 chapters
///   5-7.5h -> 50-60 min (55m), 5 chapters
///   7.5h+  -> 90 min (1.5 hours), 5-6 chapters
pub fn auto_target_plan(total_sec: u64) -> (u32, u32) {
    let hours = total_sec as f64 / 3600.0;
    if hours < 1.0 {
        let mins = ((total_sec / 60) / 2).clamp(10, 30) as u32;
        let segs = if mins >= 20 { 3 } else { 2 };
        (mins, segs)
    } else if hours <= 3.5 {
        (35, 4)
    } else if hours <= 5.0 {
        (45, 4)
    } else if hours <= 7.5 {
        (55, 5)
    } else {
        (90, 6)
    }
}

type StreamMeta = (Option<String>, String, u64, Vec<(u64, u64, String)>);

fn fetch_meta_with_chapters(
    url: &str,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
    cfg: &QlipConfig,
) -> Result<StreamMeta> {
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
        bail!(
            "yt-dlp failed while reading stream metadata:\n{}",
            stderr.trim()
        );
    }

    let raw: RawMeta =
        serde_json::from_slice(&output.stdout).context("Failed to parse stream metadata JSON")?;
    let title = raw
        .title
        .unwrap_or_else(|| "Stream Compilation".to_string());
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

    Ok((raw.id, title, duration, chapters))
}

/// Check if `stream-clips` already cached Whisper transcript/spike prompts for this stream ID.
fn try_cached_transcript_pick(
    video_id: Option<&str>,
    title: &str,
    total_sec: u64,
    target_minutes: u32,
    segments: u32,
    cfg: &QlipConfig,
) -> Option<Vec<CompileSegment>> {
    let vid = video_id?;
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"))?;
    let cache_root = PathBuf::from(home)
        .join("Desktop")
        .join("short-clips")
        .join(".cache");
    if !cache_root.is_dir() {
        return None;
    }

    let clean_vid: String = vid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let numeric_vid = clean_vid.trim_start_matches('v');
    if numeric_vid.is_empty() {
        return None;
    }

    let mut matched_picks_dir: Option<PathBuf> = None;
    if let Ok(entries) = fs::read_dir(&cache_root) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.contains(&numeric_vid.to_lowercase()) {
                let picks = e.path().join("picks");
                if picks.is_dir() {
                    matched_picks_dir = Some(picks);
                    break;
                }
            }
        }
    }
    let picks_dir = matched_picks_dir?;

    // Score each 10-minute transcript block by real <<VOLUME +N dB>> and <<CHAT Nx>> spikes!
    let mut blocks: Vec<(u64, u64, usize, String)> = Vec::new();
    if let Ok(entries) = fs::read_dir(&picks_dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with("part_") || !name.ends_with(".prompt.txt") {
                continue;
            }
            let num_str = name
                .trim_start_matches("part_")
                .trim_end_matches(".prompt.txt");
            let start_sec: u64 = match num_str.parse() {
                Ok(v) => v,
                Err(_) => continue,
            };
            let text = match fs::read_to_string(e.path()) {
                Ok(t) => t,
                Err(_) => continue,
            };
            let vol_spikes = text
                .lines()
                .filter(|l| l.starts_with('[') && l.contains("<<VOLUME +"))
                .count();
            let chat_spikes = text
                .lines()
                .filter(|l| l.starts_with('[') && l.contains("<<CHAT "))
                .count();
            let score = vol_spikes * 3 + chat_spikes * 6;
            // Keep a short snippet of the loudest actual transcript line (must start with `[`).
            let snippet = text
                .lines()
                .find(|l| l.starts_with('[') && (l.contains("<<VOLUME +") || l.contains("<<CHAT ")))
                .map(|l| l.chars().take(120).collect::<String>())
                .unwrap_or_else(|| "High-energy moment".to_string());
            let end_sec = (start_sec + 600).min(total_sec);
            if end_sec > start_sec {
                blocks.push((start_sec, end_sec, score, snippet));
            }
        }
    }

    if blocks.len() < 2 {
        return None;
    }

    println!(
        "  {} Found {} cached Whisper transcript blocks — ranking by volume/chat spikes!",
        style("⚡").cyan().bold(),
        blocks.len()
    );

    let seg_len = ((target_minutes as u64) * 60 / (segments.max(1) as u64)).max(120);
    let mut ranked = blocks.clone();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.2));

    let chosen = pick_top_non_overlapping(&ranked, seg_len, total_sec, segments);
    if chosen.is_empty() {
        return None;
    }

    // Try naming the picked segments nicely with AI if available.
    let named = name_segments_with_ai(title, &chosen, cfg).unwrap_or(chosen);
    Some(named)
}

/// Fast audio-energy scan across the whole stream:
/// Downloads audio-only, measures loudness spikes every 15s using ffmpeg `astats`,
/// and picks the top `segments` non-overlapping highest-energy windows (never random!).
#[allow(clippy::too_many_arguments)]
fn try_audio_energy_pick(
    url: &str,
    title: &str,
    total_sec: u64,
    target_minutes: u32,
    segments: u32,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
    ffmpeg: &Path,
    cfg: &QlipConfig,
) -> Option<Vec<CompileSegment>> {
    let yt_dlp = require_yt_dlp(cfg).ok()?;
    let scan_dir = env::temp_dir().join(format!("qlip_scan_{}", std::process::id()));
    let _ = fs::create_dir_all(&scan_dir);
    let audio_path = scan_dir.join("audio.m4a");

    println!(
        "  {} Analyzing stream audio energy to find the most intriguing parts (no video download yet)...",
        style("==>").cyan().bold()
    );

    let mut args = vec![
        "--no-playlist".to_string(),
        "--no-warnings".to_string(),
        "--no-update".to_string(),
        "-f".to_string(),
        "worstaudio[ext=m4a]/worstaudio/bestaudio".to_string(),
        "-o".to_string(),
        audio_path.to_string_lossy().to_string(),
    ];
    if let Some(file) = cookies_file {
        args.push("--cookies".into());
        args.push(file.to_string_lossy().to_string());
    } else if let Some(browser) = cookies_browser {
        args.push("--cookies-from-browser".into());
        args.push(browser.to_string());
    }
    args.push(url.to_string());

    let dl_ok = Command::new(&yt_dlp)
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !dl_ok || !audio_path.is_file() {
        let _ = fs::remove_dir_all(&scan_dir);
        return None;
    }

    // Measure RMS loudness per 10-second chunk using ffmpeg `astats` metadata.
    let probe = Command::new(ffmpeg)
        .args([
            "-hide_banner",
            "-nostats",
            "-i",
            &audio_path.to_string_lossy(),
            "-vn",
            "-af",
            "asetnsamples=160000,astats=metadata=1:reset=1,ametadata=print:key=lavfi.astats.Overall.RMS_level",
            "-f",
            "null",
            "-",
        ])
        .output();

    let _ = fs::remove_dir_all(&scan_dir);

    let out = match probe {
        Ok(o) => o,
        Err(_) => return None,
    };

    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut samples: Vec<(u64, f64)> = Vec::new();
    let mut cur_sec: u64 = 0;
    for line in stderr.lines() {
        if let Some(pos) = line.find("pts_time:") {
            let num = line[pos + 9..].split_whitespace().next().unwrap_or("0");
            if let Ok(t) = num.parse::<f64>() {
                cur_sec = t.max(0.0) as u64;
            }
        } else if let Some(pos) = line.find("RMS_level=") {
            let val = line[pos + 10..].trim();
            if let Ok(db) = val.parse::<f64>() {
                if db.is_finite() && db > -90.0 {
                    samples.push((cur_sec, db));
                }
            }
        }
    }

    if samples.len() < 10 {
        return None;
    }

    // Aggregate into candidate windows of size `seg_len` and score by loudness + dynamic variation
    // (shouting, laughing, hype, and action produce high peak-to-average energy!).
    let count = segments.clamp(1, 8) as u64;
    let target_sec = (target_minutes as u64).saturating_mul(60).min(total_sec);
    let seg_len = (target_sec / count).max(120).min(total_sec / count);
    let stride = 60u64; // evaluate every 1 minute

    let mut windows: Vec<(u64, u64, usize, String)> = Vec::new();
    let mut start = 60u64; // skip first minute
    while start + seg_len <= total_sec.saturating_sub(60) {
        let end = start + seg_len;
        let vals: Vec<f64> = samples
            .iter()
            .filter(|(t, _)| *t >= start && *t <= end)
            .map(|(_, db)| *db)
            .collect();
        if !vals.is_empty() {
            let mean = vals.iter().sum::<f64>() / vals.len() as f64;
            let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / vals.len() as f64;
            let std_dev = var.sqrt();
            let max_db = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            // High energy + big dynamic swings (reactions, laughs, action) score highest.
            let score_f = ((mean + 60.0) * 1.5 + std_dev * 8.0 + (max_db + 40.0) * 1.2).max(0.0);
            windows.push((
                start,
                end,
                score_f as usize,
                format!("High-energy moment (peak {:.0} dB)", max_db),
            ));
        }
        start += stride;
    }

    if windows.is_empty() {
        return None;
    }

    windows.sort_by_key(|a| std::cmp::Reverse(a.2));
    let chosen = pick_top_non_overlapping(&windows, seg_len, total_sec, segments);
    if chosen.is_empty() {
        return None;
    }

    println!(
        "  {} Found {} peak high-energy chapters via audio analysis!",
        style("✓").green().bold(),
        chosen.len()
    );
    let _ = title;
    Some(chosen)
}

/// Greedily pick the top `segments` highest-scoring non-overlapping windows and sort chronologically.
pub fn pick_top_non_overlapping(
    ranked: &[(u64, u64, usize, String)],
    seg_len: u64,
    total_sec: u64,
    segments: u32,
) -> Vec<CompileSegment> {
    let want = segments.clamp(1, 8) as usize;
    let mut selected: Vec<CompileSegment> = Vec::new();
    let min_gap = 60u64;

    for (s, e, _score, label) in ranked {
        if selected.len() >= want {
            break;
        }
        let end = (*s + seg_len).max(*e).min(total_sec);
        let start = *s;
        if end <= start {
            continue;
        }
        let overlaps = selected
            .iter()
            .any(|existing| start < existing.end + min_gap && end + min_gap > existing.start);
        if !overlaps {
            selected.push(CompileSegment {
                start,
                end,
                title: label.clone(),
            });
        }
    }

    selected.sort_by_key(|c| c.start);
    let fallback_names = [
        "Opening Highlight",
        "Big Moment",
        "Peak Action",
        "Standout Highlight",
        "Late Climax",
        "Finale Highlight",
    ];
    for (i, seg) in selected.iter_mut().enumerate() {
        if seg.title.starts_with("High-energy moment") || seg.title.starts_with('[') {
            seg.title = fallback_names
                .get(i)
                .copied()
                .unwrap_or("Highlight")
                .to_string();
        }
    }
    selected
}

fn name_segments_with_ai(
    stream_title: &str,
    segs: &[CompileSegment],
    cfg: &QlipConfig,
) -> Option<Vec<CompileSegment>> {
    let lines: String = segs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            format!(
                "{}. [{}-{}] {}",
                i + 1,
                format_seconds(s.start),
                format_seconds(s.end),
                s.title
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let prompt = format!(
        "Give short, exciting 3-6 word chapter titles for these highlight segments from \"{stream_title}\".\n\
         Return ONLY a JSON array: [{{\"start\": <sec>, \"end\": <sec>, \"title\": \"...\"}}]\n\n{lines}"
    );
    let chain = resolve_ai_chain(cfg);
    for ep in &chain {
        if let Ok(json_arr) = call_openai_compatible(ep, &prompt) {
            if let Ok(items) = serde_json::from_str::<Vec<AiSegment>>(&json_arr) {
                if items.len() == segs.len() {
                    return Some(
                        segs.iter()
                            .zip(items)
                            .map(|(orig, ai)| CompileSegment {
                                start: orig.start,
                                end: orig.end,
                                title: ai
                                    .title
                                    .filter(|t| !t.trim().is_empty())
                                    .unwrap_or_else(|| orig.title.clone()),
                            })
                            .collect(),
                    );
                }
            }
        }
    }
    None
}

/// Deterministic fallback if metadata/audio analysis fails.
pub fn plan_even_segments(
    total_sec: u64,
    target_minutes: u32,
    segments: u32,
) -> Vec<CompileSegment> {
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
    let pad_start = (total_sec / 50).min(180);
    let pad_end = (total_sec / 50).min(180);
    let usable_start = pad_start;
    let usable_end = total_sec
        .saturating_sub(pad_end)
        .max(usable_start + seg_len);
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
        out.push(CompileSegment {
            start,
            end,
            title: labels
                .get(i as usize)
                .copied()
                .unwrap_or("Highlight")
                .to_string(),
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
                        "  {} Selected {} best chapters via {}",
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
    let ffmpeg = check_ffmpeg(cfg).with_context(|| {
        format!(
            "`ffmpeg` is required to stitch compilation segments together. Install via `{}`.",
            crate::runner::install_hint_ffmpeg()
        )
    })?;

    fs::create_dir_all(&opts.output_dir)?;

    println!(
        "{}",
        style("╭─ Qlip Stream Compilation Builder ──────────────────────────╮").cyan()
    );
    println!("  Stream  : {}", style(&opts.url).bold());
    println!(
        "  Quality : {}  |  Save to: {}",
        style(&opts.quality).green(),
        opts.output_dir.display()
    );
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
    );
    println!();

    println!(
        "{} Reading stream metadata & chapters...",
        style("==>").cyan().bold()
    );
    let (video_id, title, duration_sec, chapters) = fetch_meta_with_chapters(
        &opts.url,
        opts.cookies_browser.as_deref(),
        opts.cookies_file.as_deref(),
        cfg,
    )?;

    if duration_sec == 0 {
        bail!("Could not determine stream duration (is it currently live? Use a VOD/video URL for compilations).");
    }

    let (auto_mins, auto_segs) = auto_target_plan(duration_sec);
    let target_minutes = opts.target_minutes.unwrap_or(auto_mins);
    let segments = opts.segments.unwrap_or(auto_segs);

    println!(
        "  {} {} ({}) → auto-target: {} min across {} chapters",
        style("Found:").bold(),
        title,
        format_seconds(duration_sec),
        style(target_minutes).green().bold(),
        style(segments).green().bold()
    );

    // Priority 1: Real chapters + AI selection
    // Priority 2: Cached Whisper transcript & volume/chat spikes (from `qlip shorts`)
    // Priority 3: Fast audio-only energy peak analysis across the entire stream
    // Fallback:   Evenly spaced arc segments
    let plan = try_ai_chapter_pick(
        &title,
        duration_sec,
        &chapters,
        target_minutes,
        segments,
        cfg,
    )
    .or_else(|| {
        try_cached_transcript_pick(
            video_id.as_deref(),
            &title,
            duration_sec,
            target_minutes,
            segments,
            cfg,
        )
    })
    .or_else(|| {
        try_audio_energy_pick(
            &opts.url,
            &title,
            duration_sec,
            target_minutes,
            segments,
            opts.cookies_browser.as_deref(),
            opts.cookies_file.as_deref(),
            &ffmpeg,
            cfg,
        )
    })
    .unwrap_or_else(|| {
        println!(
            "  {} Falling back to evenly spaced highlight blocks across the stream.",
            style("!").yellow().bold()
        );
        plan_even_segments(duration_sec, target_minutes, segments)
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

    println!(
        "{} Stitching {} chapters into one video...",
        style("==>").cyan().bold(),
        segment_files.len()
    );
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
    fn test_auto_target_plan_scales_with_stream_length() {
        assert_eq!(auto_target_plan(3 * 3600), (35, 4));
        assert_eq!(auto_target_plan(6 * 3600), (55, 5));
        assert_eq!(auto_target_plan(9 * 3600), (90, 6));
        assert_eq!(auto_target_plan(10 * 3600), (90, 6));
    }

    #[test]
    fn test_pick_top_non_overlapping_picks_highest_scores() {
        let ranked = vec![
            (3600, 4200, 99, "Peak A".into()),
            (3700, 4300, 95, "Overlaps A".into()),
            (7200, 7800, 90, "Peak B".into()),
            (1000, 1600, 85, "Peak C".into()),
        ];
        let picked = pick_top_non_overlapping(&ranked, 600, 10800, 3);
        assert_eq!(picked.len(), 3);
        assert_eq!(picked[0].start, 1000);
        assert_eq!(picked[1].start, 3600);
        assert_eq!(picked[2].start, 7200);
    }

    #[test]
    fn test_plan_even_segments_3h_stream() {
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
