use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordTimestamp {
    pub word: String,
    pub start: f64,
    pub end: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probability: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechInterval {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone)]
pub struct SubtitleStyleConfig {
    pub font_name: &'static str,
    pub font_size: u32,
    pub primary_color: String,
    pub highlight_color: String,
    pub outline_color: &'static str,
    pub back_color: &'static str,
    pub bold: i32,
    pub italic: i32,
    pub outline: u32,
    pub shadow: u32,
    pub spacing: u32,
    pub uppercase: bool,
    pub scale_factor: u32,
    pub margin_v: u32,
}

impl SubtitleStyleConfig {
    pub fn preset(name: &str) -> Self {
        match name.trim().to_lowercase().as_str() {
            "hormozi" => Self {
                font_name: "Arial Black",
                font_size: 70,
                primary_color: "&H00FFFFFF".into(),
                highlight_color: "&H0000FF00".into(), // Neon green
                outline_color: "&H00000000",
                back_color: "&HB0000000",
                bold: -1,
                italic: 0,
                outline: 6,
                shadow: 3,
                spacing: 2,
                uppercase: true,
                scale_factor: 118,
                margin_v: 380,
            },
            "storyteller" => Self {
                font_name: "Arial",
                font_size: 54,
                primary_color: "&H00F5F5F5".into(),
                highlight_color: "&H0050E3C2".into(), // Soft cyan
                outline_color: "&H00101010",
                back_color: "&H60000000",
                bold: 0,
                italic: 0,
                outline: 3,
                shadow: 1,
                spacing: 1,
                uppercase: false,
                scale_factor: 108,
                margin_v: 340,
            },
            "cinematic" => Self {
                font_name: "Trebuchet MS",
                font_size: 58,
                primary_color: "&H00FFFFFF".into(),
                highlight_color: "&H0000A5FF".into(), // Golden amber
                outline_color: "&H00000000",
                back_color: "&HA0000000",
                bold: -1,
                italic: 0,
                outline: 4,
                shadow: 2,
                spacing: 4,
                uppercase: true,
                scale_factor: 110,
                margin_v: 360,
            },
            "standard" => Self {
                font_name: "Arial",
                font_size: 50,
                primary_color: "&H0000FFFF".into(),
                highlight_color: "&H0000FFFF".into(),
                outline_color: "&H00000000",
                back_color: "&H80000000",
                bold: -1,
                italic: 0,
                outline: 4,
                shadow: 2,
                spacing: 1,
                uppercase: false,
                scale_factor: 100,
                margin_v: 320,
            },
            _ => Self {
                font_name: "Arial Black",
                font_size: 62,
                primary_color: "&H00FFFFFF".into(),
                highlight_color: "&H0000FFFF".into(), // Classic yellow
                outline_color: "&H00000000",
                back_color: "&H80000000",
                bold: -1,
                italic: 0,
                outline: 5,
                shadow: 2,
                spacing: 2,
                uppercase: true,
                scale_factor: 112,
                margin_v: 360,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct KineticAssOptions {
    pub style: String,
    pub font_size: Option<u32>,
    pub primary_color: Option<String>,
    pub highlight_color: Option<String>,
    pub words_per_group: usize,
    pub max_word_duration: f64,
    pub gap_threshold: f64,
    pub no_scale: bool,
}

impl Default for KineticAssOptions {
    fn default() -> Self {
        Self {
            style: "default".into(),
            font_size: None,
            primary_color: None,
            highlight_color: None,
            words_per_group: 2,
            max_word_duration: 1.0,
            gap_threshold: 0.4,
            no_scale: false,
        }
    }
}

fn is_punct_only(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| {
            matches!(
                c,
                '.' | ','
                    | '?'
                    | '!'
                    | ';'
                    | ':'
                    | '—'
                    | '–'
                    | '…'
                    | '"'
                    | '\''
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
            )
        })
}

/// Drop empty/invalid words and merge standalone punctuation tokens into the preceding word.
pub fn sanitize_words(words: &[WordTimestamp]) -> Vec<WordTimestamp> {
    let mut merged: Vec<WordTimestamp> = Vec::new();
    for item in words {
        let text = item.word.trim();
        if text.is_empty() || !item.start.is_finite() || !item.end.is_finite() {
            continue;
        }
        if is_punct_only(text) {
            if let Some(prev) = merged.last_mut() {
                prev.word.push_str(text);
                if item.end > prev.end {
                    prev.end = item.end;
                }
            }
            continue;
        }
        let cleaned = text.trim_start_matches([',', '.', '?', '!', ';', ':', '—', '–', '…']);
        if cleaned.is_empty() {
            continue;
        }
        merged.push(WordTimestamp {
            word: if text.starts_with(',') || text.starts_with('.') {
                cleaned.to_string()
            } else {
                text.to_string()
            },
            start: item.start,
            end: item.end,
            probability: item.probability,
            segment: item.segment,
        });
    }
    merged
}

pub fn format_ass_time(seconds: f64) -> String {
    let total = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let total_cs = (total * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{}:{:02}:{:02}.{:02}", h, m, s, cs)
}

fn build_header(style: &SubtitleStyleConfig) -> String {
    format!(
        "[Script Info]\n\
         ScriptType: v4.00+\n\
         PlayResX: 1080\n\
         PlayResY: 1920\n\
         ScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\n\
         Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: KineticTitle, {}, {}, {}, &H000000FF, {}, {}, {}, {}, 0, 0, 100, 100, {}, 0, 1, {}, {}, 2, 50, 50, {}, 1\n\n\
         [Events]\n\
         Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        style.font_name,
        style.font_size,
        style.primary_color,
        style.outline_color,
        style.back_color,
        style.bold,
        style.italic,
        style.spacing,
        style.outline,
        style.shadow,
        style.margin_v
    )
}

fn resolve_style(opts: &KineticAssOptions) -> SubtitleStyleConfig {
    let mut s = SubtitleStyleConfig::preset(&opts.style);
    if let Some(fs) = opts.font_size {
        s.font_size = fs;
    }
    if let Some(ref c) = opts.primary_color {
        s.primary_color = c.clone();
    }
    if let Some(ref c) = opts.highlight_color {
        s.highlight_color = c.clone();
    }
    s
}

/// Group words respecting max group size, silence gaps, sentence boundaries, and spliced cuts.
pub fn group_words_kinetic(
    words: &[WordTimestamp],
    group_size: usize,
    gap_threshold: f64,
) -> Vec<Vec<&WordTimestamp>> {
    let mut groups = Vec::new();
    let mut i = 0;
    let max_size = group_size.max(1);
    while i < words.len() {
        let mut group = vec![&words[i]];
        let mut next = i + 1;
        while next < words.len() && group.len() < max_size {
            let prev = group[group.len() - 1];
            let cand = &words[next];
            if cand.start - prev.end > gap_threshold {
                break;
            }
            if prev.word.trim().ends_with(['.', '?', '!', ':']) {
                break;
            }
            if cand.segment != prev.segment {
                break;
            }
            group.push(cand);
            next += 1;
        }
        groups.push(group);
        i = next;
    }
    groups
}

pub fn generate_standard_ass(words: &[WordTimestamp], opts: &KineticAssOptions) -> String {
    let mut std_opts = opts.clone();
    std_opts.style = "standard".into();
    let style = resolve_style(&std_opts);
    let clean = sanitize_words(words);
    let mut out = build_header(&style);
    if clean.is_empty() {
        return out;
    }

    let mut groups: Vec<Vec<&WordTimestamp>> = Vec::new();
    let mut cur: Vec<&WordTimestamp> = Vec::new();
    let mut cur_chars = 0usize;

    for w in &clean {
        if let Some(prev) = cur.last() {
            let pause = w.start - prev.end > 0.5;
            let term = prev.word.ends_with(['.', '?', '!', ':']);
            let comma = prev.word.ends_with([',', ';']) && cur_chars >= 30;
            let too_long = cur_chars + w.word.len() > 56;
            let cut = w.segment != prev.segment;
            if pause || term || comma || too_long || cut {
                groups.push(cur);
                cur = Vec::new();
                cur_chars = 0;
            }
        }
        cur_chars += w.word.len() + 1;
        cur.push(w);
    }
    if !cur.is_empty() {
        groups.push(cur);
    }

    for g in groups {
        let start = g[0].start;
        let mut end = g[g.len() - 1].end;
        if end <= start {
            end = start + 1.5;
        } else if end - start < 1.0 {
            end = start + 1.0;
        }
        let tokens: Vec<String> = g
            .iter()
            .map(|w| w.word.trim().replace(['{', '}'], ""))
            .collect();
        let joined = tokens.join(" ");
        let mut text = if joined.len() > 28 && tokens.len() >= 3 {
            let mut best_diff = usize::MAX;
            let mut split = tokens.len() / 2;
            for k in 1..tokens.len() {
                let l1 = tokens[..k].join(" ").len();
                let l2 = tokens[k..].join(" ").len();
                let diff = l1.abs_diff(l2);
                if diff < best_diff {
                    best_diff = diff;
                    split = k;
                }
            }
            format!(
                "{}\\N{}",
                tokens[..split].join(" "),
                tokens[split..].join(" ")
            )
        } else {
            joined
        };
        if style.uppercase {
            text = text.to_uppercase();
        }
        out.push_str(&format!(
            "Dialogue: 0,{},{},KineticTitle,,0,0,0,,{}\n",
            format_ass_time(start),
            format_ass_time(end),
            text
        ));
    }
    out
}

pub fn generate_kinetic_ass(words: &[WordTimestamp], opts: &KineticAssOptions) -> String {
    if opts.style.eq_ignore_ascii_case("standard") {
        return generate_standard_ass(words, opts);
    }
    let style = resolve_style(opts);
    let clean = sanitize_words(words);
    let mut out = build_header(&style);

    for group in group_words_kinetic(&clean, opts.words_per_group, opts.gap_threshold) {
        for j in 0..group.len() {
            let active = group[j];
            let start = active.start;
            let mut end = if j + 1 < group.len() {
                group[j + 1].start
            } else {
                active.end.min(start + opts.max_word_duration)
            };
            if end <= start {
                end = start + 0.3;
            }
            let parts: Vec<String> = group
                .iter()
                .enumerate()
                .map(|(idx, w)| {
                    let raw = w.word.trim().replace(['{', '}'], "");
                    let fmt = if style.uppercase {
                        raw.to_uppercase()
                    } else {
                        raw
                    };
                    if idx == j {
                        if style.scale_factor > 100 && !opts.no_scale {
                            format!(
                                "{{\\c{}\\t(0,80,\\fscx{}\\fscy{})\\t(80,160,\\fscx100\\fscy100)}}{}{{\\r}}",
                                style.highlight_color, style.scale_factor, style.scale_factor, fmt
                            )
                        } else {
                            format!("{{\\c{}}}{}{{\\r}}", style.highlight_color, fmt)
                        }
                    } else {
                        format!("{{\\c{}}}{}{{\\r}}", style.primary_color, fmt)
                    }
                })
                .collect();
            out.push_str(&format!(
                "Dialogue: 0,{},{},KineticTitle,,0,0,0,,{}\n",
                format_ass_time(start),
                format_ass_time(end),
                parts.join(" ")
            ));
        }
    }
    out
}

/// Detect non-silent speech intervals by collapsing pauses longer than `max_gap`.
#[allow(dead_code)]
pub fn find_speech_intervals(
    words: &[WordTimestamp],
    max_gap: f64,
    pad: f64,
    total_duration: Option<f64>,
) -> Vec<SpeechInterval> {
    if words.is_empty() {
        return total_duration
            .filter(|d| *d > 0.0)
            .map(|d| vec![SpeechInterval { start: 0.0, end: d }])
            .unwrap_or_default();
    }
    let total = total_duration.unwrap_or(words[words.len() - 1].end + pad);
    let mut intervals = Vec::new();
    let mut cur_start = (words[0].start - pad).max(0.0);
    let mut cur_end = words[0].end + pad;

    for pair in words.windows(2) {
        let gap = pair[1].start - pair[0].end;
        if gap > max_gap {
            intervals.push(SpeechInterval {
                start: (cur_start * 1000.0).round() / 1000.0,
                end: (cur_end.min(total) * 1000.0).round() / 1000.0,
            });
            cur_start = (pair[1].start - pad).max(0.0);
            cur_end = pair[1].end + pad;
        } else {
            cur_end = pair[1].end + pad;
        }
    }
    intervals.push(SpeechInterval {
        start: (cur_start * 1000.0).round() / 1000.0,
        end: (cur_end.min(total) * 1000.0).round() / 1000.0,
    });
    intervals.into_iter().filter(|i| i.end > i.start).collect()
}

/// Re-time word timestamps after silence intervals are excised.
#[allow(dead_code)]
pub fn shift_word_timestamps(
    words: &[WordTimestamp],
    intervals: &[SpeechInterval],
) -> Vec<WordTimestamp> {
    if intervals.is_empty() {
        return vec![];
    }
    let mut out = Vec::with_capacity(words.len());
    for w in words {
        let mut acc = 0.0;
        let mut placed = false;
        for int in intervals {
            if w.end >= int.start && w.start <= int.end {
                let rs = (w.start - int.start).max(0.0);
                let re = (w.end - int.start).max(rs + 0.1);
                out.push(WordTimestamp {
                    word: w.word.clone(),
                    start: ((acc + rs) * 1000.0).round() / 1000.0,
                    end: ((acc + re) * 1000.0).round() / 1000.0,
                    probability: w.probability,
                    segment: w.segment,
                });
                placed = true;
                break;
            }
            acc += int.end - int.start;
        }
        if !placed {
            out.push(w.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_merges_floating_punctuation() {
        let words = vec![
            WordTimestamp {
                word: "Hello".into(),
                start: 0.0,
                end: 0.5,
                probability: None,
                segment: None,
            },
            WordTimestamp {
                word: ",".into(),
                start: 0.5,
                end: 0.6,
                probability: None,
                segment: None,
            },
            WordTimestamp {
                word: "world".into(),
                start: 0.6,
                end: 1.0,
                probability: None,
                segment: None,
            },
        ];
        let clean = sanitize_words(&words);
        assert_eq!(clean.len(), 2);
        assert_eq!(clean[0].word, "Hello,");
    }

    #[test]
    fn test_hormozi_and_no_scale() {
        let words = vec![
            WordTimestamp {
                word: "big".into(),
                start: 0.0,
                end: 0.4,
                probability: None,
                segment: None,
            },
            WordTimestamp {
                word: "win".into(),
                start: 0.4,
                end: 0.8,
                probability: None,
                segment: None,
            },
        ];
        let scaled = generate_kinetic_ass(
            &words,
            &KineticAssOptions {
                style: "hormozi".into(),
                ..Default::default()
            },
        );
        assert!(scaled.contains("&H0000FF00"));
        assert!(scaled.contains("\\fscx118"));

        let flat = generate_kinetic_ass(
            &words,
            &KineticAssOptions {
                style: "hormozi".into(),
                no_scale: true,
                ..Default::default()
            },
        );
        assert!(!flat.contains("\\fscx"));
    }

    #[test]
    fn test_silence_intervals_and_shift() {
        let words = vec![
            WordTimestamp {
                word: "hi".into(),
                start: 0.5,
                end: 1.0,
                probability: None,
                segment: None,
            },
            WordTimestamp {
                word: "there".into(),
                start: 3.0,
                end: 3.5,
                probability: None,
                segment: None,
            },
        ];
        let ints = find_speech_intervals(&words, 0.6, 0.1, Some(5.0));
        assert_eq!(ints.len(), 2);
        let shifted = shift_word_timestamps(&words, &ints);
        assert!((shifted[1].start - 0.8).abs() < 0.05);
    }
}
