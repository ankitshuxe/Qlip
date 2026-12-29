use crate::ass::WordTimestamp;
use crate::config::QlipConfig;
use crate::runner::{curl_bin, extract_youtube_id, require_yt_dlp};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionsMode {
    Auto,
    Only,
    Off,
}

impl CaptionsMode {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "only" => Ok(Self::Only),
            "off" => Ok(Self::Off),
            other => bail!(
                "Invalid --captions mode '{}'. Use: auto, only, or off.",
                other
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptionKind {
    Uploaded,
    Recognized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptionTiming {
    Word,
    Estimated,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionResult {
    pub kind: CaptionKind,
    pub timing: CaptionTiming,
    pub track: String,
    pub translated: bool,
    pub name: String,
    pub duration: Option<f64>,
    pub words: Vec<WordTimestamp>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TrackFormat {
    pub ext: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VideoCaptionInfo {
    pub id: Option<String>,
    pub title: Option<String>,
    pub duration: Option<f64>,
    pub language: Option<String>,
    pub subtitles: Option<std::collections::HashMap<String, Vec<TrackFormat>>>,
    pub automatic_captions: Option<std::collections::HashMap<String, Vec<TrackFormat>>>,
}

#[derive(Debug, Clone)]
pub struct PickedTrack {
    pub kind: CaptionKind,
    pub track: String,
    pub url: String,
    pub ext: String,
}

fn round3(n: f64) -> f64 {
    (n * 1000.0).round() / 1000.0
}

fn pick_format(formats: &[TrackFormat]) -> Option<(String, String)> {
    for want in ["json3", "vtt"] {
        if let Some(f) = formats.iter().find(|f| {
            f.ext.as_deref() == Some(want) && f.url.as_deref().is_some_and(|u| !u.is_empty())
        }) {
            return Some((f.url.clone().unwrap(), want.to_string()));
        }
    }
    None
}

/// Select the best usable caption track for `lang`.
/// Priority:
/// 1. Human-uploaded captions matching `lang`
/// 2. `<lang>-orig` automatic speech recognition (or bare `<lang>` only if YouTube reports that as spoken language)
///
/// Never selects automatic translations.
pub fn pick_track(info: &VideoCaptionInfo, lang: &str) -> Option<PickedTrack> {
    let wanted = lang.trim().to_lowercase();
    let matches = |code: &str| {
        let c = code.to_lowercase();
        c == wanted || c.starts_with(&format!("{}-", wanted))
    };

    if let Some(ref subs) = info.subtitles {
        let mut keys: Vec<&String> = subs.keys().collect();
        keys.sort();
        for code in keys {
            if code == "live_chat" || !matches(code) || code.ends_with("-orig") {
                continue;
            }
            if let Some((url, ext)) = pick_format(&subs[code]) {
                return Some(PickedTrack {
                    kind: CaptionKind::Uploaded,
                    track: code.clone(),
                    url,
                    ext,
                });
            }
        }
    }

    if let Some(ref auto_caps) = info.automatic_captions {
        let spoken_base = info
            .language
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .split('-')
            .next()
            .unwrap_or("")
            .to_string();
        let spoken_here = !wanted.is_empty() && spoken_base == wanted;
        let mut candidates = vec![format!("{}-orig", wanted)];
        if spoken_here {
            candidates.push(wanted);
        }
        for code in candidates {
            if let Some(formats) = auto_caps.get(&code) {
                if let Some((url, ext)) = pick_format(formats) {
                    return Some(PickedTrack {
                        kind: CaptionKind::Recognized,
                        track: code,
                        url,
                        ext,
                    });
                }
            }
        }
    }

    None
}

fn spread_words(line: &str, start: f64, end: f64) -> Vec<WordTimestamp> {
    let tokens: Vec<&str> = line.split_whitespace().filter(|s| !s.is_empty()).collect();
    if tokens.is_empty() {
        return vec![];
    }
    let total_chars: usize = tokens.iter().map(|t| t.chars().count()).sum();
    let total = total_chars.max(1) as f64;
    let span_total = (end - start).max(0.0);
    let mut at = start;
    tokens
        .into_iter()
        .map(|w| {
            let span = span_total * (w.chars().count() as f64) / total;
            let wt = WordTimestamp {
                word: w.to_string(),
                start: round3(at),
                end: round3(at + span),
                probability: None,
                segment: None,
            };
            at += span;
            wt
        })
        .collect()
}

#[derive(Deserialize)]
struct Json3Doc {
    events: Option<Vec<Json3Event>>,
}

#[derive(Deserialize)]
struct Json3Event {
    #[serde(rename = "tStartMs")]
    t_start_ms: Option<f64>,
    #[serde(rename = "dDurationMs")]
    d_duration_ms: Option<f64>,
    segs: Option<Vec<Json3Seg>>,
}

#[derive(Deserialize)]
struct Json3Seg {
    utf8: Option<String>,
    #[serde(rename = "tOffsetMs")]
    t_offset_ms: Option<f64>,
}

pub fn parse_json3(body: &str) -> Result<(Vec<WordTimestamp>, CaptionTiming)> {
    let doc: Json3Doc = serde_json::from_str(body).context("Invalid json3 caption payload")?;
    let mut words = Vec::new();
    let mut word_timed = false;

    for ev in doc.events.unwrap_or_default() {
        let segs: Vec<Json3Seg> = ev
            .segs
            .unwrap_or_default()
            .into_iter()
            .filter(|s| s.utf8.as_deref().is_some_and(|u| !u.trim().is_empty()))
            .collect();
        if segs.is_empty() {
            continue;
        }
        let start = ev.t_start_ms.unwrap_or(0.0) / 1000.0;
        let end = start + ev.d_duration_ms.unwrap_or(0.0) / 1000.0;

        if segs.iter().any(|s| s.t_offset_ms.is_some()) {
            word_timed = true;
            for (i, seg) in segs.iter().enumerate() {
                let s = start + seg.t_offset_ms.unwrap_or(0.0) / 1000.0;
                let e = if let Some(next) = segs.get(i + 1) {
                    start + next.t_offset_ms.unwrap_or(0.0) / 1000.0
                } else {
                    end
                };
                let text = seg.utf8.as_deref().unwrap_or("").trim();
                if !text.is_empty() {
                    words.push(WordTimestamp {
                        word: text.to_string(),
                        start: round3(s),
                        end: round3(e),
                        probability: None,
                        segment: None,
                    });
                }
            }
        } else {
            let joined = segs
                .iter()
                .map(|s| s.utf8.as_deref().unwrap_or(""))
                .collect::<Vec<_>>()
                .join("");
            words.extend(spread_words(&joined, start, end));
        }
    }

    words.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for i in 0..words.len().saturating_sub(1) {
        let next_start = words[i + 1].start;
        if words[i].end > next_start {
            words[i].end = next_start;
        }
    }

    Ok((
        words,
        if word_timed {
            CaptionTiming::Word
        } else {
            CaptionTiming::Estimated
        },
    ))
}

fn parse_vtt_time(stamp: &str) -> Option<f64> {
    let parts: Vec<f64> = stamp
        .trim()
        .split(':')
        .filter_map(|p| p.parse().ok())
        .collect();
    match parts.len() {
        3 => Some(parts[0] * 3600.0 + parts[1] * 60.0 + parts[2]),
        2 => Some(parts[0] * 60.0 + parts[1]),
        _ => None,
    }
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

pub fn parse_vtt(body: &str) -> (Vec<WordTimestamp>, CaptionTiming) {
    let norm = body.replace("\r\n", "\n");
    let mut words = Vec::new();
    let mut seen = HashSet::new();

    for block in norm.split("\n\n") {
        let mut lines = block.lines();
        let mut cue_times: Option<(f64, f64)> = None;
        let mut text_lines = Vec::new();
        for line in &mut lines {
            if cue_times.is_none() && line.contains("-->") {
                if let Some((a, b)) = line.split_once("-->") {
                    let b_tok = b.split_whitespace().next().unwrap_or("");
                    if let (Some(s), Some(e)) = (parse_vtt_time(a), parse_vtt_time(b_tok)) {
                        cue_times = Some((s, e));
                    }
                }
            } else if cue_times.is_some() {
                text_lines.push(line);
            }
        }
        if let Some((s, e)) = cue_times {
            let cleaned = strip_tags(&text_lines.join(" "));
            let line = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
            if line.is_empty() {
                continue;
            }
            for w in spread_words(&line, s, e) {
                let key = format!("{}@{:.1}", w.word, w.start);
                if seen.insert(key) {
                    words.push(w);
                }
            }
        }
    }

    (words, CaptionTiming::Estimated)
}

pub fn slice_words(words: &[WordTimestamp], start: f64, duration: f64) -> Vec<WordTimestamp> {
    let end = start + duration;
    words
        .iter()
        .filter(|w| w.start >= start && w.start < end)
        .map(|w| WordTimestamp {
            word: w.word.clone(),
            start: round3(w.start - start),
            end: round3(w.end.min(end) - start),
            probability: w.probability,
            segment: w.segment,
        })
        .collect()
}

pub fn caption_video_name(info: &VideoCaptionInfo, url: &str) -> String {
    let id = info
        .id
        .clone()
        .or_else(|| extract_youtube_id(url))
        .unwrap_or_else(|| "video".to_string());
    let raw_title = info.title.as_deref().unwrap_or("video");
    let safe_title: String = raw_title
        .chars()
        .take(60)
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{} [{}]", safe_title, id)
}

pub fn fetch_caption_info(
    url: &str,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
    cfg: &QlipConfig,
) -> Result<VideoCaptionInfo> {
    let yt_dlp = require_yt_dlp(cfg)?;
    let mut args = vec![
        "-J".to_string(),
        "--skip-download".to_string(),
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

    let out = Command::new(&yt_dlp)
        .args(&args)
        .output()
        .with_context(|| format!("Failed to execute {}", yt_dlp.display()))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("yt-dlp caption lookup failed:\n{}", stderr.trim());
    }
    serde_json::from_slice(&out.stdout).context("Failed to parse yt-dlp caption JSON")
}

pub fn fetch_youtube_captions(
    url: &str,
    lang: &str,
    cookies_browser: Option<&str>,
    cookies_file: Option<&Path>,
    cfg: &QlipConfig,
) -> Result<Option<CaptionResult>> {
    if extract_youtube_id(url).is_none() {
        return Ok(None);
    }
    let info = fetch_caption_info(url, cookies_browser, cookies_file, cfg)?;
    let Some(picked) = pick_track(&info, lang) else {
        return Ok(None);
    };

    let out = Command::new(curl_bin())
        .args(["-fsSL", "--max-time", "30", &picked.url])
        .output()
        .with_context(|| format!("Failed to fetch caption track {}", picked.track))?;
    if !out.status.success() {
        bail!(
            "Failed to download caption track {} (curl exit {:?})",
            picked.track,
            out.status.code()
        );
    }
    let body = String::from_utf8_lossy(&out.stdout).to_string();

    let (words, timing) = if picked.ext == "json3" {
        parse_json3(&body)?
    } else {
        parse_vtt(&body)
    };
    if words.is_empty() {
        return Ok(None);
    }

    let spoken_base = info
        .language
        .as_deref()
        .unwrap_or("")
        .to_lowercase()
        .split('-')
        .next()
        .unwrap_or("")
        .to_string();
    let req_base = lang
        .to_lowercase()
        .split('-')
        .next()
        .unwrap_or("")
        .to_string();
    let translated =
        picked.kind == CaptionKind::Uploaded && !spoken_base.is_empty() && spoken_base != req_base;

    Ok(Some(CaptionResult {
        kind: picked.kind,
        timing,
        track: picked.track,
        translated,
        name: caption_video_name(&info, url),
        duration: info.duration,
        words,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscriptFormat {
    Txt,
    Srt,
    Vtt,
    Json,
}

impl TranscriptFormat {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "txt" | "text" => Ok(Self::Txt),
            "srt" => Ok(Self::Srt),
            "vtt" | "webvtt" => Ok(Self::Vtt),
            "json" => Ok(Self::Json),
            other => bail!(
                "Invalid transcript format '{}'. Use: txt, srt, vtt, or json.",
                other
            ),
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Srt => "srt",
            Self::Vtt => "vtt",
            Self::Json => "json",
        }
    }
}

fn format_cue_time(sec: f64, sep: char) -> String {
    let total_ms = (sec.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{:02}:{:02}:{:02}{}{:03}", h, m, s, sep, ms)
}

pub fn render_transcript(
    words: &[WordTimestamp],
    duration: f64,
    format: TranscriptFormat,
    source: &str,
) -> String {
    match format {
        TranscriptFormat::Srt => {
            let mut out = String::new();
            for (i, chunk) in words.chunks(4).enumerate() {
                let s = format_cue_time(chunk[0].start, ',');
                let e = format_cue_time(chunk[chunk.len() - 1].end, ',');
                let text = chunk
                    .iter()
                    .map(|w| w.word.trim())
                    .collect::<Vec<_>>()
                    .join(" ");
                out.push_str(&format!("{}\n{} --> {}\n{}\n\n", i + 1, s, e, text));
            }
            out
        }
        TranscriptFormat::Vtt => {
            let mut out = String::from("WEBVTT\n\n");
            for chunk in words.chunks(4) {
                let s = format_cue_time(chunk[0].start, '.');
                let e = format_cue_time(chunk[chunk.len() - 1].end, '.');
                let text = chunk
                    .iter()
                    .map(|w| w.word.trim())
                    .collect::<Vec<_>>()
                    .join(" ");
                out.push_str(&format!("{} --> {}\n{}\n\n", s, e, text));
            }
            out
        }
        TranscriptFormat::Json => {
            let text = words
                .iter()
                .map(|w| w.word.trim())
                .collect::<Vec<_>>()
                .join(" ");
            serde_json::to_string_pretty(&serde_json::json!({
                "source": source,
                "duration": duration,
                "text": text,
                "words": words,
            }))
            .unwrap_or_default()
        }
        TranscriptFormat::Txt => {
            let mut lines = vec![
                "=".repeat(60),
                "TRANSCRIPT EXPORT (QLIP)".to_string(),
                format!("Source   : {}", source),
                format!(
                    "Duration : {}m {}s ({:.1}s)",
                    (duration / 60.0) as u64,
                    (duration % 60.0) as u64,
                    duration
                ),
                format!("Words    : {}", words.len()),
                "=".repeat(60),
                String::new(),
            ];

            let mut cur: Vec<&WordTimestamp> = Vec::new();
            for (i, w) in words.iter().enumerate() {
                cur.push(w);
                let next = words.get(i + 1);
                let term = w.word.trim().ends_with(['.', '?', '!']);
                let pause = next.is_some_and(|n| n.start - w.end > 1.2);
                if term || pause || cur.len() >= 20 || next.is_none() {
                    let s = cur[0].start.max(0.0) as u64;
                    let e = cur[cur.len() - 1].end.max(0.0) as u64;
                    let text = cur
                        .iter()
                        .map(|cw| cw.word.trim())
                        .collect::<Vec<_>>()
                        .join(" ");
                    lines.push(format!(
                        "[{:02}:{:02} -> {:02}:{:02}] {}\n",
                        s / 60,
                        s % 60,
                        e / 60,
                        e % 60,
                        text
                    ));
                    cur.clear();
                }
            }
            lines.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pick_track_prefers_uploaded_and_skips_auto_translate() {
        let mut subs = std::collections::HashMap::new();
        subs.insert(
            "en".to_string(),
            vec![TrackFormat {
                ext: Some("json3".into()),
                url: Some("https://example.com/en.json3".into()),
            }],
        );
        let mut auto = std::collections::HashMap::new();
        auto.insert(
            "fr".to_string(),
            vec![TrackFormat {
                ext: Some("json3".into()),
                url: Some("https://example.com/fr-translated.json3".into()),
            }],
        );
        let info = VideoCaptionInfo {
            id: Some("abc12345678".into()),
            title: Some("Test".into()),
            duration: Some(60.0),
            language: Some("en".into()),
            subtitles: Some(subs),
            automatic_captions: Some(auto),
        };
        let picked = pick_track(&info, "en").unwrap();
        assert_eq!(picked.kind, CaptionKind::Uploaded);
        // Should NOT pick auto-translated French track when spoken language is English.
        assert!(pick_track(&info, "fr").is_none());
    }

    #[test]
    fn test_parse_json3_word_timing() {
        let sample = r#"{
            "events": [{
                "tStartMs": 1000,
                "dDurationMs": 2000,
                "segs": [
                    {"utf8": "Hello", "tOffsetMs": 0},
                    {"utf8": "world", "tOffsetMs": 500}
                ]
            }]
        }"#;
        let (words, timing) = parse_json3(sample).unwrap();
        assert_eq!(timing, CaptionTiming::Word);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].word, "Hello");
        assert!((words[0].start - 1.0).abs() < 0.001);
        assert!((words[1].start - 1.5).abs() < 0.001);
    }

    #[test]
    fn test_parse_vtt_and_render_srt() {
        let vtt = "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\n<c>Hello there</c>\n\n";
        let (words, timing) = parse_vtt(vtt);
        assert_eq!(timing, CaptionTiming::Estimated);
        assert_eq!(words.len(), 2);
        let srt = render_transcript(&words, 3.0, TranscriptFormat::Srt, "test");
        assert!(srt.contains("00:00:01,000 --> 00:00:03,000"));
        assert!(srt.contains("Hello there"));
    }
}
