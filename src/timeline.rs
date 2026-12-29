use crate::ass::WordTimestamp;
use crate::time_util::{format_seconds, parse_time_to_seconds};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const MIN_SEGMENT_DURATION: f64 = 0.1;
pub const MIN_REMAPPED_WORD_DURATION: f64 = 0.08;
pub const SPLICE_FADE_SECONDS: f64 = 0.03;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeWindow {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineSegment {
    pub start: f64,
    pub end: f64,
    pub duration: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

impl TimelineSegment {
    pub fn new(start: f64, end: f64, tag: Option<String>) -> Self {
        let s = round3(start);
        let e = round3(end);
        Self {
            start: s,
            end: e,
            duration: round3((e - s).max(0.0)),
            tag,
        }
    }
}

fn round3(n: f64) -> f64 {
    (n * 1000.0).round() / 1000.0
}

/// Parse a flexible timestamp string (`MM:SS`, `HH:MM:SS`, `90s`, `1m30s`, `12.5`).
pub fn parse_flex_time(input: &str) -> Result<f64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("Timestamp cannot be empty");
    }
    if trimmed.contains(':') {
        return Ok(parse_time_to_seconds(trimmed)? as f64);
    }
    if let Ok(secs) = trimmed.parse::<f64>() {
        if secs < 0.0 || !secs.is_finite() {
            bail!("Invalid timestamp '{}'", input);
        }
        return Ok(secs);
    }
    let d = crate::time_util::parse_duration_str(trimmed)?;
    Ok(d.as_secs_f64())
}

/// Parse a list of ranges like `"1:30-1:35 + 0:00-0:15 + 0:25-0:50"` or `"0:06-0:14, 1:10-1:20"`.
pub fn parse_range_list(input: &str) -> Result<Vec<TimelineSegment>> {
    let mut segs = Vec::new();
    for raw in input.split(['+', ';', ',']) {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        let (a, b) = if let Some((x, y)) = part.split_once("..") {
            (x, y)
        } else if let Some((x, y)) = part.split_once('-') {
            (x, y)
        } else {
            bail!(
                "Invalid segment '{}'. Expected START-END (e.g. 1:30-1:35).",
                part
            );
        };
        let start = parse_flex_time(a)?;
        let end = parse_flex_time(b)?;
        if end <= start {
            bail!(
                "Segment end ({}) must be after start ({})",
                format_seconds(end as u64),
                format_seconds(start as u64)
            );
        }
        segs.push(TimelineSegment::new(start, end, None));
    }
    if segs.is_empty() {
        bail!("No valid segments found in '{}'", input);
    }
    Ok(segs)
}

#[derive(Deserialize)]
struct ManifestItem {
    start: serde_json::Value,
    end: Option<serde_json::Value>,
    duration: Option<serde_json::Value>,
    tag: Option<String>,
}

fn manifest_val_to_secs(v: &serde_json::Value, label: &str) -> Result<f64> {
    if let Some(n) = v.as_f64() {
        return Ok(n);
    }
    if let Some(s) = v.as_str() {
        return parse_flex_time(s);
    }
    bail!("{} must be a timestamp string or number of seconds", label)
}

pub fn load_timeline_file(path: &Path) -> Result<Vec<TimelineSegment>> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("Failed to read timeline file {}", path.display()))?;
    let val: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .with_context(|| format!("Invalid JSON in timeline file {}", path.display()))?;
    let arr = if let Some(a) = val.as_array() {
        a.clone()
    } else if let Some(a) = val.get("segments").and_then(|s| s.as_array()) {
        a.clone()
    } else {
        bail!("Timeline file must be a JSON array of {{start, end}} objects");
    };
    let mut segs = Vec::new();
    for (i, item_val) in arr.into_iter().enumerate() {
        let item: ManifestItem = serde_json::from_value(item_val)
            .with_context(|| format!("Invalid segment #{} in {}", i + 1, path.display()))?;
        let start = manifest_val_to_secs(&item.start, "start")?;
        let end = if let Some(ref e) = item.end {
            manifest_val_to_secs(e, "end")?
        } else if let Some(ref d) = item.duration {
            start + manifest_val_to_secs(d, "duration")?
        } else {
            bail!("Segment #{} needs either 'end' or 'duration'", i + 1);
        };
        if end <= start {
            bail!("Segment #{} end must be after start", i + 1);
        }
        let tag = item
            .tag
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        segs.push(TimelineSegment::new(start, end, tag));
    }
    if segs.is_empty() {
        bail!("Timeline file {} contains no segments", path.display());
    }
    Ok(segs)
}

/// Subtract skip windows from segments while preserving play order (allows overlapping/replayed hooks).
pub fn subtract_windows(
    segments: &[TimelineSegment],
    skips: &[TimeWindow],
) -> Vec<TimelineSegment> {
    let mut kept = Vec::new();
    for seg in segments {
        let mut pieces = vec![seg.clone()];
        for skip in skips {
            let mut next = Vec::new();
            for p in pieces {
                if skip.end <= p.start || skip.start >= p.end {
                    next.push(p);
                    continue;
                }
                if skip.start > p.start {
                    next.push(TimelineSegment::new(p.start, skip.start, p.tag.clone()));
                }
                if skip.end < p.end {
                    next.push(TimelineSegment::new(skip.end, p.end, p.tag.clone()));
                }
            }
            pieces = next;
        }
        kept.extend(pieces);
    }
    kept.into_iter()
        .filter(|s| s.duration >= MIN_SEGMENT_DURATION)
        .collect()
}

/// Resolve a plan against an optional media offset and duration.
pub fn resolve_timeline(
    segments: &[TimelineSegment],
    skips: &[TimeWindow],
    offset: f64,
    media_duration: Option<f64>,
) -> Result<Vec<TimelineSegment>> {
    let base: Vec<TimelineSegment> = if !segments.is_empty() {
        segments
            .iter()
            .map(|s| TimelineSegment::new(s.start - offset, s.end - offset, s.tag.clone()))
            .collect()
    } else if let Some(dur) = media_duration.filter(|d| *d > 0.0) {
        vec![TimelineSegment::new(0.0, dur, None)]
    } else {
        bail!("--skip on its own requires knowing the media duration; pass --range or --timeline as well.");
    };

    let shifted_skips: Vec<TimeWindow> = skips
        .iter()
        .map(|w| TimeWindow {
            start: w.start - offset,
            end: w.end - offset,
        })
        .collect();

    let mut out = subtract_windows(&base, &shifted_skips);
    if let Some(dur) = media_duration.filter(|d| *d > 0.0) {
        out = out
            .into_iter()
            .map(|s| TimelineSegment::new(s.start.max(0.0), s.end.min(dur), s.tag))
            .filter(|s| s.duration >= MIN_SEGMENT_DURATION)
            .collect();
    }
    if out.is_empty() {
        bail!("Nothing left to keep after applying --skip windows.");
    }
    Ok(out)
}

/// Bounding window covering every segment (earliest start to latest end).
#[allow(dead_code)]
pub fn plan_bounds(segments: &[TimelineSegment]) -> Option<(f64, f64)> {
    if segments.is_empty() {
        return None;
    }
    let start = segments
        .iter()
        .map(|s| s.start)
        .fold(f64::INFINITY, f64::min);
    let end = segments
        .iter()
        .map(|s| s.end)
        .fold(f64::NEG_INFINITY, f64::max);
    Some((start, end))
}

/// Re-time word timestamps from the source video clock onto a spliced timeline clip.
/// Tags each word with its `segment` index so captions never span across a cut.
pub fn remap_timeline_word_timestamps(
    words: &[WordTimestamp],
    timeline: &[TimelineSegment],
) -> Vec<WordTimestamp> {
    let mut result = Vec::new();
    let mut accumulated = 0.0;

    for (seg_idx, seg) in timeline.iter().enumerate() {
        let len = seg.end - seg.start;
        for w in words {
            if !(w.end > seg.start && w.start < seg.end) {
                continue;
            }
            let rel_start = (w.start - seg.start).max(0.0);
            let rel_end = (w.end - seg.start).min(len);
            result.push(WordTimestamp {
                word: w.word.clone(),
                start: round3(accumulated + rel_start),
                end: round3(accumulated + rel_end.max(rel_start + MIN_REMAPPED_WORD_DURATION)),
                probability: w.probability,
                segment: Some(seg_idx),
            });
        }
        accumulated += len;
    }

    result.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    result
}

/// Tag words already on a spliced clip's clock with the segment each falls in.
#[allow(dead_code)]
pub fn assign_timeline_segments(
    words: &[WordTimestamp],
    timeline: &[TimelineSegment],
) -> Vec<WordTimestamp> {
    if timeline.len() < 2 {
        return words.to_vec();
    }
    let mut ends = Vec::with_capacity(timeline.len());
    let mut at = 0.0;
    for seg in timeline {
        at += seg.end - seg.start;
        ends.push(at);
    }
    words
        .iter()
        .map(|w| {
            let mid = (w.start + w.end) / 2.0;
            let idx = ends
                .iter()
                .position(|&e| mid < e)
                .unwrap_or(timeline.len() - 1);
            let mut cloned = w.clone();
            cloned.segment = Some(idx);
            cloned
        })
        .collect()
}

pub fn timeline_suffix(segments: &[TimelineSegment]) -> String {
    if segments.is_empty() {
        return String::new();
    }
    let shown: Vec<String> = segments
        .iter()
        .take(3)
        .map(|s| format!("{}s-{}s", s.start.round() as i64, s.end.round() as i64))
        .collect();
    let rest = segments.len().saturating_sub(3);
    if rest > 0 {
        format!("_{}+{}more", shown.join("+"), rest)
    } else {
        format!("_{}", shown.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_range_list_and_skip() {
        let segs = parse_range_list("1:30-1:35 + 0:00-0:20").unwrap();
        assert_eq!(segs.len(), 2);
        assert!((segs[0].start - 90.0).abs() < 0.001);
        assert!((segs[1].end - 20.0).abs() < 0.001);

        let kept = subtract_windows(
            &segs,
            &[TimeWindow {
                start: 5.0,
                end: 10.0,
            }],
        );
        assert_eq!(kept.len(), 3);
        assert!((kept[0].start - 90.0).abs() < 0.001);
        assert!((kept[1].start - 0.0).abs() < 0.001 && (kept[1].end - 5.0).abs() < 0.001);
        assert!((kept[2].start - 10.0).abs() < 0.001 && (kept[2].end - 20.0).abs() < 0.001);
    }

    #[test]
    fn test_remap_words_across_hook_first_timeline() {
        let words = vec![
            WordTimestamp {
                word: "setup".into(),
                start: 2.0,
                end: 3.0,
                probability: None,
                segment: None,
            },
            WordTimestamp {
                word: "bumper".into(),
                start: 7.0,
                end: 8.0,
                probability: None,
                segment: None,
            },
            WordTimestamp {
                word: "hook".into(),
                start: 91.0,
                end: 92.0,
                probability: None,
                segment: None,
            },
        ];
        let tl = vec![
            TimelineSegment::new(90.0, 95.0, Some("hook".into())),
            TimelineSegment::new(0.0, 5.0, Some("setup".into())),
        ];
        let remapped = remap_timeline_word_timestamps(&words, &tl);
        assert_eq!(remapped.len(), 2);
        assert_eq!(remapped[0].word, "hook");
        assert!((remapped[0].start - 1.0).abs() < 0.001);
        assert_eq!(remapped[0].segment, Some(0));
        assert_eq!(remapped[1].word, "setup");
        assert!((remapped[1].start - 7.0).abs() < 0.001);
        assert_eq!(remapped[1].segment, Some(1));
    }
}
