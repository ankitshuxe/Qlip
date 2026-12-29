use crate::ass::SpeechInterval;
use crate::timeline::{TimelineSegment, SPLICE_FADE_SECONDS};
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct VideoMeta {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
}

#[derive(Debug, Clone)]
pub struct AspectPreset {
    pub width: u32,
    pub height: u32,
    pub name: String,
}

impl AspectPreset {
    pub fn parse(spec: &str) -> Self {
        let clean = spec.trim().to_lowercase().replace('x', ":");
        match clean.as_str() {
            "9:16" | "vertical" | "shorts" | "reels" | "tiktok" => Self {
                width: 1080,
                height: 1920,
                name: "9:16".into(),
            },
            "1:1" | "square" | "feed" => Self {
                width: 1080,
                height: 1080,
                name: "1:1".into(),
            },
            "4:5" | "portrait" => Self {
                width: 1080,
                height: 1350,
                name: "4:5".into(),
            },
            "16:9" | "landscape" | "horizontal" => Self {
                width: 1920,
                height: 1080,
                name: "16:9".into(),
            },
            "4:3" => Self {
                width: 1440,
                height: 1080,
                name: "4:3".into(),
            },
            other => {
                if let Some((ws, hs)) = other.split_once(':') {
                    if let (Ok(w), Ok(h)) = (ws.parse::<f64>(), hs.parse::<f64>()) {
                        if w > 0.0 && h > 0.0 {
                            if w >= h {
                                let height = 1080u32;
                                let width = (((height as f64 * w / h) / 2.0).round() as u32) * 2;
                                return Self {
                                    width,
                                    height,
                                    name: format!("{}:{}", ws, hs),
                                };
                            } else {
                                let width = 1080u32;
                                let height = (((width as f64 * h / w) / 2.0).round() as u32) * 2;
                                return Self {
                                    width,
                                    height,
                                    name: format!("{}:{}", ws, hs),
                                };
                            }
                        }
                    }
                }
                Self {
                    width: 1080,
                    height: 1920,
                    name: "9:16".into(),
                }
            }
        }
    }

    pub fn slug(&self) -> String {
        self.name.replace(':', "x")
    }
}

fn fmt_t(sec: f64) -> String {
    format!("{:.3}", sec)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

/// Escape a filesystem path for use inside an FFmpeg `ass='...'` filtergraph expression.
pub fn escape_filter_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        if matches!(ch, ':' | '\'' | '[' | ']' | ',' | ';') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[derive(Deserialize)]
struct ProbeDoc {
    streams: Option<Vec<ProbeStream>>,
    format: Option<ProbeFormat>,
}

#[derive(Deserialize)]
struct ProbeStream {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    duration: Option<String>,
}

#[derive(Deserialize)]
struct ProbeFormat {
    duration: Option<String>,
}

pub fn probe_video(ffprobe: &Path, input: &Path) -> Result<VideoMeta> {
    let out = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,width,height,duration",
            "-show_entries",
            "format=duration",
            "-of",
            "json",
        ])
        .arg(input)
        .output()
        .with_context(|| format!("Failed to run ffprobe on {}", input.display()))?;
    if !out.status.success() {
        bail!(
            "ffprobe failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let doc: ProbeDoc = serde_json::from_slice(&out.stdout).context("Invalid ffprobe JSON")?;
    let streams = doc.streams.unwrap_or_default();
    let video = streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"));
    let has_audio = streams
        .iter()
        .any(|s| s.codec_type.as_deref() == Some("audio"));
    let dur_str = video
        .and_then(|v| v.duration.as_deref())
        .or_else(|| doc.format.as_ref().and_then(|f| f.duration.as_deref()))
        .unwrap_or("0");
    let duration = dur_str.parse::<f64>().unwrap_or(0.0);
    Ok(VideoMeta {
        duration: if duration.is_finite() { duration } else { 0.0 },
        width: video.and_then(|v| v.width).unwrap_or(0),
        height: video.and_then(|v| v.height).unwrap_or(0),
        has_audio,
    })
}

fn run_ff(ffmpeg: &Path, args: &[String], label: &str) -> Result<()> {
    let out = Command::new(ffmpeg)
        .args(args)
        .output()
        .with_context(|| format!("Failed to execute ffmpeg ({})", label))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("ffmpeg {} failed:\n{}", label, stderr.trim());
    }
    Ok(())
}

pub fn build_reframe_args(
    input: &Path,
    output: &Path,
    aspect: &AspectPreset,
    mode: &str,
) -> Vec<String> {
    let (tw, th) = (aspect.width, aspect.height);
    let mut args = vec![
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
    ];
    match mode.trim().to_lowercase().as_str() {
        "blur" => {
            let filter = format!(
                "[0:v]scale={tw}:{th}:force_original_aspect_ratio=increase,crop={tw}:{th},gblur=sigma=30,setsar=1[bg];\
                 [0:v]scale={tw}:{th}:force_original_aspect_ratio=decrease,setsar=1[fg];\
                 [bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1"
            );
            args.extend(["-filter_complex".into(), filter]);
        }
        "pad" => {
            let vf = format!(
                "scale={tw}:{th}:force_original_aspect_ratio=decrease,pad={tw}:{th}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1"
            );
            args.extend(["-vf".into(), vf]);
        }
        "stretch" => {
            args.extend(["-vf".into(), format!("scale={tw}:{th},setsar=1")]);
        }
        _ => {
            let vf = format!(
                "scale={tw}:{th}:force_original_aspect_ratio=increase,crop={tw}:{th}:(iw-ow)/2:(ih-oh)/2,setsar=1"
            );
            args.extend(["-vf".into(), vf]);
        }
    }
    args.extend([
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "fast".into(),
        "-crf".into(),
        "18".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:a".into(),
        "copy".into(),
        output.to_string_lossy().to_string(),
    ]);
    args
}

pub fn reframe_video(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    aspect: &AspectPreset,
    mode: &str,
) -> Result<()> {
    let args = build_reframe_args(input, output, aspect, mode);
    run_ff(ffmpeg, &args, "reframe")
}

/// Stage ASS file into a clean temp directory before burning so special characters
/// in video titles never break FFmpeg's filtergraph parser.
pub fn burn_subtitles(ffmpeg: &Path, input: &Path, ass_path: &Path, output: &Path) -> Result<()> {
    let stage_dir = env::temp_dir().join(format!("qlip_sub_{}", std::process::id()));
    fs::create_dir_all(&stage_dir)?;
    let staged_ass = stage_dir.join("subtitles.ass");
    fs::copy(ass_path, &staged_ass)
        .with_context(|| format!("Failed to stage ASS file {}", ass_path.display()))?;

    let args = vec![
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-vf".to_string(),
        format!("ass='{}'", escape_filter_path(&staged_ass)),
        "-c:v".to_string(),
        "libx264".to_string(),
        "-preset".to_string(),
        "fast".to_string(),
        "-crf".to_string(),
        "18".to_string(),
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
        "-c:a".to_string(),
        "copy".to_string(),
        output.to_string_lossy().to_string(),
    ];
    let res = run_ff(ffmpeg, &args, "burn subtitles");
    let _ = fs::remove_dir_all(&stage_dir);
    res
}

pub fn build_cut_args(
    input: &Path,
    output: &Path,
    start: f64,
    duration: f64,
    reencode: bool,
) -> Vec<String> {
    let mut args = vec![
        "-y".to_string(),
        "-ss".to_string(),
        fmt_t(start),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-t".to_string(),
        fmt_t(duration),
    ];
    if reencode {
        args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "fast".into(),
            "-crf".into(),
            "18".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "192k".into(),
        ]);
    } else {
        args.extend([
            "-c".into(),
            "copy".into(),
            "-avoid_negative_ts".into(),
            "make_zero".into(),
        ]);
    }
    args.push(output.to_string_lossy().to_string());
    args
}

pub fn cut_video(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    start: f64,
    duration: f64,
    reencode: bool,
) -> Result<()> {
    let args = build_cut_args(input, output, start, duration, reencode);
    run_ff(ffmpeg, &args, "cut")
}

/// Splice multiple segments of one video in play order in a single FFmpeg pass,
/// with per-segment fast `-ss`/`-t -i` seeks and 30 ms anti-click audio fades.
pub fn build_timeline_splice_args(
    input: &Path,
    output: &Path,
    segments: &[TimelineSegment],
    has_audio: bool,
    fade: f64,
) -> Result<Vec<String>> {
    if segments.is_empty() {
        bail!("At least one segment is required for splicing");
    }
    if segments.len() == 1 {
        let s = &segments[0];
        return Ok(build_cut_args(
            input,
            output,
            s.start,
            s.end - s.start,
            true,
        ));
    }

    let mut args = vec!["-y".to_string()];
    for s in segments {
        args.extend([
            "-ss".into(),
            fmt_t(s.start),
            "-t".into(),
            fmt_t(s.end - s.start),
            "-i".into(),
            input.to_string_lossy().to_string(),
        ]);
    }

    let mut filters = Vec::new();
    let mut concat_in = Vec::new();
    let last = segments.len() - 1;
    for (idx, seg) in segments.iter().enumerate() {
        filters.push(format!("[{idx}:v]setpts=PTS-STARTPTS[v{idx}]"));
        concat_in.push(format!("[v{idx}]"));
        if has_audio {
            let mut chain = vec!["asetpts=PTS-STARTPTS".to_string()];
            if fade > 0.0 {
                if idx > 0 {
                    chain.push(format!("afade=t=in:st=0:d={}", fmt_t(fade)));
                }
                if idx < last {
                    let out_at = ((seg.end - seg.start) - fade).max(0.0);
                    chain.push(format!(
                        "afade=t=out:st={}:d={}",
                        fmt_t(out_at),
                        fmt_t(fade)
                    ));
                }
            }
            filters.push(format!("[{idx}:a]{}[a{idx}]", chain.join(",")));
            concat_in.push(format!("[a{idx}]"));
        }
    }

    let a_n = if has_audio { 1 } else { 0 };
    let a_out = if has_audio { "[a]" } else { "" };
    filters.push(format!(
        "{}concat=n={}:v=1:a={a_n}[v]{a_out}",
        concat_in.join(""),
        segments.len()
    ));

    args.extend([
        "-filter_complex".into(),
        filters.join(";"),
        "-map".into(),
        "[v]".into(),
    ]);
    if has_audio {
        args.extend(["-map".into(), "[a]".into()]);
    }
    args.extend([
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "fast".into(),
        "-crf".into(),
        "18".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
    ]);
    if has_audio {
        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]);
    }
    args.push(output.to_string_lossy().to_string());
    Ok(args)
}

pub fn splice_timeline(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    segments: &[TimelineSegment],
    has_audio: bool,
) -> Result<()> {
    let args = build_timeline_splice_args(input, output, segments, has_audio, SPLICE_FADE_SECONDS)?;
    run_ff(ffmpeg, &args, "splice timeline")
}

/// Mix a looped BGM track with optional `sidechaincompress` speech ducking.
pub fn build_mix_bgm_args(
    video: &Path,
    bgm: &Path,
    output: &Path,
    volume: f64,
    ducking: bool,
    has_audio: bool,
) -> Vec<String> {
    let filter = if !has_audio {
        format!("[1:a]volume={volume}[aout]")
    } else if ducking {
        format!(
            "[1:a]volume={volume}[bgm_vol];\
             [bgm_vol][0:a]sidechaincompress=threshold=0.12:ratio=4:attack=50:release=350[ducked];\
             [0:a][ducked]amix=inputs=2:duration=first:dropout_transition=2[aout]"
        )
    } else {
        format!(
            "[1:a]volume={volume}[bgm_vol];\
             [0:a][bgm_vol]amix=inputs=2:duration=first:dropout_transition=2[aout]"
        )
    };
    vec![
        "-y".into(),
        "-i".into(),
        video.to_string_lossy().to_string(),
        "-stream_loop".into(),
        "-1".into(),
        "-i".into(),
        bgm.to_string_lossy().to_string(),
        "-filter_complex".into(),
        filter,
        "-map".into(),
        "0:v".into(),
        "-map".into(),
        "[aout]".into(),
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "192k".into(),
        "-shortest".into(),
        output.to_string_lossy().to_string(),
    ]
}

pub fn mix_bgm(
    ffmpeg: &Path,
    video: &Path,
    bgm: &Path,
    output: &Path,
    volume: f64,
    ducking: bool,
    has_audio: bool,
) -> Result<()> {
    let args = build_mix_bgm_args(video, bgm, output, volume, ducking, has_audio);
    run_ff(ffmpeg, &args, "mix bgm")
}

/// Excise silent gaps by keeping only the specified speech intervals.
#[allow(dead_code)]
pub fn trim_silence(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    intervals: &[SpeechInterval],
    has_audio: bool,
) -> Result<()> {
    if intervals.is_empty() {
        bail!("At least one speech interval is required");
    }
    if intervals.len() == 1 {
        let i = &intervals[0];
        return cut_video(ffmpeg, input, output, i.start, i.end - i.start, true);
    }
    let segs: Vec<TimelineSegment> = intervals
        .iter()
        .map(|i| TimelineSegment::new(i.start, i.end, None))
        .collect();
    splice_timeline(ffmpeg, input, output, &segs, has_audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aspect_preset_parse() {
        let p = AspectPreset::parse("9:16");
        assert_eq!((p.width, p.height), (1080, 1920));
        let sq = AspectPreset::parse("1:1");
        assert_eq!((sq.width, sq.height), (1080, 1080));
        let custom = AspectPreset::parse("21:9");
        assert_eq!(custom.height, 1080);
    }

    #[test]
    fn test_escape_filter_path_windows_and_special_chars() {
        let p = Path::new(r"C:\tmp\my [clip]: test's.ass");
        let esc = escape_filter_path(p);
        assert!(esc.contains(r"C\:/tmp/my \[clip\]\: test\'s.ass"));
    }

    #[test]
    fn test_timeline_splice_uses_per_segment_seeks_and_afade() {
        let segs = vec![
            TimelineSegment::new(90.0, 95.0, None),
            TimelineSegment::new(0.0, 10.0, None),
        ];
        let args = build_timeline_splice_args(
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            &segs,
            true,
            0.03,
        )
        .unwrap();
        let fc = args
            .iter()
            .position(|a| a == "-filter_complex")
            .map(|i| &args[i + 1])
            .unwrap();
        assert!(fc.contains("afade=t=out"));
        assert!(fc.contains("afade=t=in"));
        assert!(fc.contains("concat=n=2:v=1:a=1"));
    }
}
