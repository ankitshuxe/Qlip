use crate::time_util::{format_seconds, parse_duration_str, parse_time_to_seconds};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    Download {
        url: String,
        quality: Option<String>,
        duration: Option<Duration>,
        cookies_browser: Option<String>,
        thumbnail: bool,
        thumb_format: Option<String>,
        live_from_start: bool,
        output_dir: Option<PathBuf>,
    },
    Clip {
        url: String,
        clip_range: Option<(u64, u64)>,
        quality: Option<String>,
        fast_cut: bool,
        thumbnail: bool,
        thumb_format: Option<String>,
        cookies_browser: Option<String>,
        output_dir: Option<PathBuf>,
    },
    Thumb {
        url: String,
        format: Option<String>,
        cookies_browser: Option<String>,
        output_dir: Option<PathBuf>,
    },
    Shorts {
        url: String,
        clips: u32,
        topic: String,
        focus: Option<String>,
        layout: String,
        section: Option<String>,
        cookies_browser: Option<String>,
    },
    Compile {
        url: String,
        target_minutes: Option<u32>,
        segments: Option<u32>,
        quality: Option<String>,
        cookies_browser: Option<String>,
        output_dir: Option<PathBuf>,
    },
    Info {
        url: String,
        cookies_browser: Option<String>,
    },
    Settings,
    Doctor,
    Update,
    Menu,
    Exit,
}

impl Intent {
    /// Short, human-readable preview of what Qlip understood.
    pub fn summary(&self) -> String {
        match self {
            Intent::Download {
                quality,
                duration,
                thumbnail,
                output_dir,
                ..
            } => {
                let mut parts = vec!["Download".to_string()];
                if let Some(q) = quality {
                    parts.push(q.clone());
                } else {
                    parts.push("best quality".to_string());
                }
                if let Some(d) = duration {
                    parts.push(format!("for {:?}", d));
                }
                if *thumbnail {
                    parts.push("+ PNG thumbnail".to_string());
                }
                if let Some(dir) = output_dir {
                    parts.push(format!("-> {}", dir.display()));
                }
                parts.join(" | ")
            }
            Intent::Clip {
                clip_range,
                quality,
                fast_cut,
                output_dir,
                ..
            } => {
                let mut parts = vec!["Clip".to_string()];
                if let Some((s, e)) = clip_range {
                    parts.push(format!("{} -> {}", format_seconds(*s), format_seconds(*e)));
                } else {
                    parts.push("(will ask for start-end)".to_string());
                }
                if let Some(q) = quality {
                    parts.push(q.clone());
                }
                if *fast_cut {
                    parts.push("fast-cut".to_string());
                }
                if let Some(dir) = output_dir {
                    parts.push(format!("-> {}", dir.display()));
                }
                parts.join(" | ")
            }
            Intent::Thumb {
                format, output_dir, ..
            } => {
                let fmt = format.as_deref().unwrap_or("png").to_uppercase();
                let mut s = format!("Thumbnail ({})", fmt);
                if let Some(dir) = output_dir {
                    s.push_str(&format!(" | -> {}", dir.display()));
                }
                s
            }
            Intent::Shorts {
                clips,
                topic,
                focus,
                layout,
                section,
                ..
            } => {
                let mut parts = vec![
                    format!("Auto-Shorts ({} clips)", clips),
                    format!("layout: {}", layout),
                    format!("topic: {}", topic),
                ];
                if let Some(f) = focus {
                    parts.push(format!("focus: {}", f));
                }
                if let Some(sec) = section {
                    parts.push(format!("section: {}", sec));
                }
                parts.join(" | ")
            }
            Intent::Compile {
                target_minutes,
                segments,
                quality,
                output_dir,
                ..
            } => {
                let len_label = match target_minutes {
                    Some(m) => format!("~{} min", m),
                    None => "auto length (3h->35m, 6h->55m, 8-10h->90m)".to_string(),
                };
                let mut parts = vec![format!("Stream Compilation ({})", len_label)];
                if let Some(s) = segments {
                    parts.push(format!("{} chapters", s));
                }
                if let Some(q) = quality {
                    parts.push(q.clone());
                }
                if let Some(dir) = output_dir {
                    parts.push(format!("-> {}", dir.display()));
                }
                parts.join(" | ")
            }
            Intent::Info { .. } => "Inspect video / stream info".to_string(),
            Intent::Settings => "Open Settings (folders, quality, cookies)".to_string(),
            Intent::Doctor => "Check system setup (yt-dlp, ffmpeg, ffprobe)".to_string(),
            Intent::Update => "Update yt-dlp".to_string(),
            Intent::Menu => "Open visual menu".to_string(),
            Intent::Exit => "Exit Qlip".to_string(),
        }
    }
}

/// Extract the first HTTP(S) URL from freeform text, trimming trailing sentence punctuation.
pub fn extract_url(text: &str) -> Option<String> {
    for tok in text.split_whitespace() {
        let cleaned =
            tok.trim_matches(|c: char| matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']'));
        if cleaned.starts_with("http://") || cleaned.starts_with("https://") {
            let trimmed = cleaned.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            return Some(trimmed.to_string());
        }
    }
    None
}

fn is_timestamp_token(s: &str) -> bool {
    let clean = s.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '!' | '?' | '(' | ')'));
    if clean.is_empty() {
        return false;
    }
    if clean.contains(':') {
        let parts: Vec<&str> = clean.split(':').collect();
        parts.len() >= 2
            && parts.len() <= 3
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    } else {
        false
    }
}

/// Extract a start-end range like `55:30-55:40`, `from 1:20 to 2:45`, or `between 0:10 and 0:30`.
pub fn extract_time_range(text: &str) -> Option<(u64, u64)> {
    // Pattern 1: direct `START-END` token containing `:` (e.g. `55:30-55:40` or `00:01:20-00:02:45`)
    for tok in text.split_whitespace() {
        let clean =
            tok.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '!' | '?' | '(' | ')'));
        if clean.starts_with("http://") || clean.starts_with("https://") {
            continue;
        }
        if let Some((a, b)) = clean.split_once('-') {
            if (is_timestamp_token(a) || a.chars().all(|c| c.is_ascii_digit()))
                && (is_timestamp_token(b) || b.chars().all(|c| c.is_ascii_digit()))
                && (a.contains(':') || b.contains(':'))
            {
                if let (Ok(s), Ok(e)) = (parse_time_to_seconds(a), parse_time_to_seconds(b)) {
                    if s < e {
                        return Some((s, e));
                    }
                }
            }
        }
    }

    // Pattern 2: two timestamp tokens separated by `to`, `and`, `-`, or `until` (or just in sequence)
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '!' | '?' | '(' | ')'))
                .to_lowercase()
        })
        .collect();

    for i in 0..words.len() {
        if words[i].starts_with("http://") || words[i].starts_with("https://") {
            continue;
        }
        if is_timestamp_token(&words[i])
            && i + 2 < words.len()
            && matches!(words[i + 1].as_str(), "to" | "-" | "and" | "until" | "till")
            && is_timestamp_token(&words[i + 2])
        {
            if let (Ok(s), Ok(e)) = (
                parse_time_to_seconds(&words[i]),
                parse_time_to_seconds(&words[i + 2]),
            ) {
                if s < e {
                    return Some((s, e));
                }
            }
        }
    }

    // Pattern 3: `from 10 to 30` (plain seconds after `from`/`between`)
    for i in 0..words.len() {
        if matches!(words[i].as_str(), "from" | "between") && i + 3 < words.len() {
            let a = &words[i + 1];
            let sep = &words[i + 2];
            let b = &words[i + 3];
            if matches!(sep.as_str(), "to" | "and" | "-" | "until" | "till")
                && !a.is_empty()
                && !b.is_empty()
                && a.chars().all(|c| c.is_ascii_digit() || c == ':')
                && b.chars().all(|c| c.is_ascii_digit() || c == ':')
            {
                if let (Ok(s), Ok(e)) = (parse_time_to_seconds(a), parse_time_to_seconds(b)) {
                    if s < e {
                        return Some((s, e));
                    }
                }
            }
        }
    }

    None
}

/// Extract recording duration like `for 5 minutes`, `for 30s`, `10 min`, `1 hour`, `1h30m`.
pub fn extract_duration(text: &str) -> Option<Duration> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '!' | '?' | '(' | ')'))
                .to_lowercase()
        })
        .collect();

    for i in 0..words.len() {
        let w = &words[i];
        if w.starts_with("http://") || w.starts_with("https://") {
            continue;
        }
        // Compact form: `30s`, `5m`, `1h30m`
        if w.chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
            && !w.contains(':')
            && !w.contains('-')
            && (w.ends_with('s') || w.ends_with('m') || w.ends_with('h'))
        {
            if let Ok(d) = parse_duration_str(w) {
                return Some(d);
            }
        }
        // Spaced form: `5 minutes`, `30 secs`, `2 hours`
        if i + 1 < words.len() && !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()) {
            let n: u64 = match w.parse() {
                Ok(v) if v > 0 => v,
                _ => continue,
            };
            let next = words[i + 1].as_str();
            if matches!(next, "s" | "sec" | "secs" | "second" | "seconds") {
                return Some(Duration::from_secs(n));
            } else if matches!(next, "m" | "min" | "mins" | "minute" | "minutes") {
                return Some(Duration::from_secs(n * 60));
            } else if matches!(next, "h" | "hr" | "hrs" | "hour" | "hours") {
                return Some(Duration::from_secs(n * 3600));
            }
        }
    }
    None
}

/// Extract clip count for auto-shorts (e.g. `20 shorts`, `best 10 clips`, `5 funny shorts`).
pub fn extract_clip_count(text: &str) -> Option<u32> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '!' | '?' | '(' | ')'))
                .to_lowercase()
        })
        .collect();

    for i in 0..words.len() {
        if let Ok(n) = words[i].parse::<u32>() {
            if n == 0 || n > 100 {
                continue;
            }
            let window_end = (i + 3).min(words.len());
            for word in words.iter().take(window_end).skip(i + 1) {
                if matches!(
                    word.as_str(),
                    "short"
                        | "shorts"
                        | "clip"
                        | "clips"
                        | "moment"
                        | "moments"
                        | "reel"
                        | "reels"
                        | "tiktok"
                        | "tiktoks"
                ) {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn extract_quality(lower: &str) -> Option<String> {
    if lower.contains("mp3")
        || lower.contains("audio")
        || lower.contains("sound only")
        || lower.contains("only sound")
        || lower.contains("music")
        || lower.contains("song")
    {
        return Some("mp3".to_string());
    }
    if lower.contains("2160p") || lower.contains("4k") || lower.contains("uhd") {
        return Some("2160p".to_string());
    }
    if lower.contains("1440p") || lower.contains("2k") || lower.contains("qhd") {
        return Some("1440p".to_string());
    }
    if lower.contains("1080p")
        || lower.contains("full hd")
        || lower.contains("fhd")
        || lower.contains("1080")
    {
        return Some("1080p".to_string());
    }
    if lower.contains("720p") || lower.contains("720") {
        return Some("720p".to_string());
    }
    if lower.contains("480p") || lower.contains("480") {
        return Some("480p".to_string());
    }
    if lower.contains("360p") || lower.contains("360") {
        return Some("360p".to_string());
    }
    if lower.contains("best") || lower.contains("highest") || lower.contains("max") {
        return Some("best".to_string());
    }
    None
}

fn extract_thumb_format(lower: &str) -> Option<String> {
    if lower.contains("png") {
        Some("png".to_string())
    } else if lower.contains("jpg") || lower.contains("jpeg") {
        Some("jpg".to_string())
    } else if lower.contains("webp") {
        Some("webp".to_string())
    } else {
        None
    }
}

fn extract_cookies_browser(lower: &str) -> Option<String> {
    for b in ["firefox", "chrome", "edge", "brave"] {
        if lower.contains(b) {
            return Some(b.to_string());
        }
    }
    None
}

/// Detect a Windows (`D:\youtube`) or Unix (`/Users/name/Videos`, `~/Clips`, `./out`) directory path.
fn extract_output_dir(text: &str) -> Option<PathBuf> {
    for tok in text.split_whitespace() {
        let clean = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | '.'));
        if clean.starts_with("http://") || clean.starts_with("https://") {
            continue;
        }
        // Windows drive path: C:\... or D:/...
        if clean.len() >= 3
            && clean
                .chars()
                .next()
                .map(|c| c.is_ascii_alphabetic())
                .unwrap_or(false)
            && clean.as_bytes().get(1) == Some(&b':')
            && (clean.as_bytes().get(2) == Some(&b'\\') || clean.as_bytes().get(2) == Some(&b'/'))
        {
            return Some(PathBuf::from(clean));
        }
        // Unix absolute/home/relative path: /..., ~/..., ./...
        if clean.len() >= 2
            && (clean.starts_with("~/")
                || clean.starts_with("./")
                || (clean.starts_with('/') && !clean.starts_with("//") && clean.contains('/')))
        {
            return Some(PathBuf::from(clean));
        }
    }
    None
}

fn extract_focus_keywords(lower: &str) -> Option<String> {
    let tags = [
        ("funny", "funny moments"),
        ("humor", "funny moments"),
        ("humour", "funny moments"),
        ("hilarious", "funny moments"),
        ("comedy", "funny moments"),
        ("laugh", "laughing and funny moments"),
        ("rage", "rage moments"),
        ("angry", "rage moments"),
        ("fail", "fails"),
        ("clutch", "clutch plays"),
        ("epic", "epic moments"),
        ("viral", "viral highlights"),
        ("reaction", "big reactions"),
        ("coding", "coding and building"),
        ("build", "building cool stuff"),
        ("bug", "bugs and fails"),
        ("tip", "useful tips"),
        ("story", "stories"),
    ];
    let mut found = Vec::new();
    for (kw, label) in tags {
        if lower.contains(kw) && !found.contains(&label) {
            found.push(label);
        }
    }
    if found.is_empty() {
        None
    } else {
        Some(found.join(", "))
    }
}

fn has_any(lower: &str, words: &[&str]) -> bool {
    words.iter().any(|w| lower.contains(w))
}

/// Parse a flexible plain-English user prompt into a structured Qlip `Intent`.
/// Returns `None` if the prompt doesn't clearly map to any action.
pub fn parse_prompt(raw: &str) -> Option<Intent> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();

    // Non-URL commands first
    let url = extract_url(trimmed);
    if url.is_none() {
        if has_any(&lower, &["exit", "quit", "bye", "close"]) {
            return Some(Intent::Exit);
        }
        if has_any(&lower, &["menu", "options", "wizard", "help"]) {
            return Some(Intent::Menu);
        }
        if has_any(&lower, &["update", "upgrade"]) {
            return Some(Intent::Update);
        }
        if has_any(
            &lower,
            &[
                "doctor",
                "check setup",
                "check system",
                "diagnose",
                "installed",
            ],
        ) {
            return Some(Intent::Doctor);
        }
        if has_any(
            &lower,
            &[
                "setting",
                "config",
                "folder",
                "directory",
                "save location",
                "default",
            ],
        ) {
            return Some(Intent::Settings);
        }
        return None;
    }

    let url = url?;
    let time_range = extract_time_range(trimmed);
    let duration = extract_duration(trimmed);
    let clip_count = extract_clip_count(trimmed);
    let quality = extract_quality(&lower);
    let thumb_fmt = extract_thumb_format(&lower);
    let cookies_browser = extract_cookies_browser(&lower);
    let output_dir = extract_output_dir(trimmed);
    let fast_cut = has_any(
        &lower,
        &["fast", "quick", "instant", "no re-encode", "no reencode"],
    );
    let live_from_start = has_any(
        &lower,
        &["from start", "from the start", "from beginning", "dvr"],
    );
    let wants_thumb_word = has_any(
        &lower,
        &["thumbnail", "thumb", "cover", "poster", "banner", "picture"],
    );
    let wants_video_word = has_any(
        &lower,
        &[
            "video", "mp4", "mp3", "audio", "stream", "live", "vod", "song", "music",
        ],
    );

    // 0. Stream Compilation intent (e.g. "compile this stream", "give me a compilation video of ...")
    let is_compile = has_any(
        &lower,
        &[
            "compil",
            "compile",
            "recap",
            "digest",
            "single video",
            "one video",
            "best parts",
            "highlight video",
            "summary video",
            "summarize",
            "condense",
        ],
    );
    if is_compile {
        let target_minutes = duration.map(|d| (d.as_secs() / 60).clamp(5, 180) as u32);
        let words: Vec<String> = lower
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '!' | '?')))
            .map(|w| w.to_string())
            .collect();
        let mut segments: Option<u32> = None;
        for i in 0..words.len() {
            if let Ok(n) = words[i].parse::<u32>() {
                if (1..=8).contains(&n) {
                    let end = (i + 2).min(words.len());
                    if words[i + 1..end].iter().any(|w| {
                        matches!(
                            w.as_str(),
                            "part"
                                | "parts"
                                | "segment"
                                | "segments"
                                | "chapter"
                                | "chapters"
                                | "section"
                                | "sections"
                                | "cut"
                                | "cuts"
                        )
                    }) {
                        segments = Some(n);
                        break;
                    }
                }
            }
        }
        return Some(Intent::Compile {
            url,
            target_minutes,
            segments,
            quality,
            cookies_browser,
            output_dir,
        });
    }

    // 1. Auto-Shorts intent (e.g. "give me 20 funny shorts from this stream", "make vertical tiktoks")
    let is_shorts = has_any(
        &lower,
        &[
            "short",
            "tiktok",
            "vertical",
            "auto clip",
            "auto-clip",
            "autoclip",
            "best moments",
            "top moments",
        ],
    ) || (clip_count.is_some() && !wants_thumb_word);
    if is_shorts && time_range.is_none() {
        let clips = clip_count.unwrap_or(20);
        let focus = extract_focus_keywords(&lower);
        let topic = if has_any(&lower, &["coding", "code", "build", "game dev", "vibe"]) {
            "coding"
        } else if has_any(&lower, &["funny", "humor", "humour", "comedy", "laugh"]) {
            "funny moments"
        } else if has_any(&lower, &["gta"]) {
            "GTA"
        } else if has_any(&lower, &["valorant"]) {
            "Valorant"
        } else if has_any(&lower, &["minecraft"]) {
            "Minecraft"
        } else if has_any(&lower, &["fortnite"]) {
            "Fortnite"
        } else if has_any(&lower, &["podcast"]) {
            "podcast"
        } else {
            "highlights"
        }
        .to_string();
        let layout = if lower.contains("crop") {
            "crop"
        } else if lower.contains("blur") {
            "blur"
        } else {
            "stack"
        }
        .to_string();
        return Some(Intent::Shorts {
            url,
            clips,
            topic,
            focus,
            layout,
            section: None,
            cookies_browser,
        });
    }

    // 2. Explicit thumbnail-only intent
    if wants_thumb_word
        && !has_any(
            &lower,
            &["with thumb", "and thumb", "plus thumb", "+ thumb"],
        )
        && (time_range.is_none() && duration.is_none())
        && (!wants_video_word || lower.contains("only thumb") || lower.contains("thumbnail of"))
    {
        return Some(Intent::Thumb {
            url,
            format: thumb_fmt.or_else(|| Some("png".to_string())),
            cookies_browser,
            output_dir,
        });
    }

    // 3. Info intent
    if has_any(
        &lower,
        &[
            "info",
            "details",
            "metadata",
            "qualities",
            "how long",
            "what is this",
        ],
    ) {
        return Some(Intent::Info {
            url,
            cookies_browser,
        });
    }

    // 4. Clip intent (explicit time range OR clip/cut/trim keyword without auto-shorts)
    if time_range.is_some()
        || has_any(
            &lower,
            &["clip this", "clip from", "cut this", "cut from", "trim "],
        )
    {
        return Some(Intent::Clip {
            url,
            clip_range: time_range,
            quality,
            fast_cut,
            thumbnail: wants_thumb_word,
            thumb_format: thumb_fmt,
            cookies_browser,
            output_dir,
        });
    }

    // 5. Default: Download / record intent (even for a bare URL or "i want you to download me this ...")
    Some(Intent::Download {
        url,
        quality,
        duration,
        cookies_browser,
        thumbnail: wants_thumb_word,
        thumb_format: thumb_fmt,
        live_from_start,
        output_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_download_variations() {
        for phrase in [
            "download this https://www.youtube.com/watch?v=jNQXAC9IVRw",
            "I want you to download me this https://www.youtube.com/watch?v=jNQXAC9IVRw",
            "can you give me mp4 of https://www.youtube.com/watch?v=jNQXAC9IVRw in 1080p",
            "https://www.youtube.com/watch?v=jNQXAC9IVRw",
        ] {
            let intent = parse_prompt(phrase).expect(phrase);
            assert!(
                matches!(intent, Intent::Download { .. }),
                "failed for: {phrase}"
            );
        }
    }

    #[test]
    fn test_audio_mp3() {
        let intent = parse_prompt("grab me the mp3 audio of https://youtu.be/jNQXAC9IVRw").unwrap();
        match intent {
            Intent::Download { quality, .. } => assert_eq!(quality.as_deref(), Some("mp3")),
            _ => panic!("expected Download mp3"),
        }
    }

    #[test]
    fn test_clip_natural_ranges() {
        for phrase in [
            "clip this stream https://www.twitch.tv/videos/123 from 55:30 to 55:40",
            "cut between 1:20 and 2:45 https://www.youtube.com/watch?v=jNQXAC9IVRw fast",
            "clip 00:01:00-00:01:30 https://youtu.be/jNQXAC9IVRw 720p",
        ] {
            let intent = parse_prompt(phrase).expect(phrase);
            assert!(
                matches!(
                    intent,
                    Intent::Clip {
                        clip_range: Some(_),
                        ..
                    }
                ),
                "failed: {phrase}"
            );
        }
    }

    #[test]
    fn test_shorts_natural() {
        let intent = parse_prompt(
            "give me 20 funny shorts from this stream https://www.twitch.tv/videos/123",
        )
        .unwrap();
        match intent {
            Intent::Shorts {
                clips,
                focus,
                layout,
                ..
            } => {
                assert_eq!(clips, 20);
                assert!(focus.unwrap().contains("funny"));
                assert_eq!(layout, "stack");
            }
            _ => panic!("expected Shorts"),
        }
    }

    #[test]
    fn test_thumb_and_duration() {
        let t = parse_prompt("give me the png thumbnail of https://youtu.be/jNQXAC9IVRw").unwrap();
        assert!(matches!(t, Intent::Thumb { format: Some(ref f), .. } if f == "png"));

        let d =
            parse_prompt("record this live https://www.twitch.tv/lofigirl for 5 minutes").unwrap();
        match d {
            Intent::Download { duration, .. } => {
                assert_eq!(duration, Some(Duration::from_secs(300)))
            }
            _ => panic!("expected Download with duration"),
        }
    }

    #[test]
    fn test_compile_natural() {
        for phrase in [
            "compile this stream https://www.twitch.tv/videos/123",
            "I want a compilation video for this stream https://www.twitch.tv/videos/123",
            "give me a compilation video of https://www.youtube.com/watch?v=jNQXAC9IVRw for 35 minutes with 5 parts",
        ] {
            let intent = parse_prompt(phrase).expect(phrase);
            assert!(matches!(intent, Intent::Compile { .. }), "failed: {phrase}");
        }
    }

    #[test]
    fn test_non_url_commands() {
        assert_eq!(parse_prompt("change my folder"), Some(Intent::Settings));
        assert_eq!(parse_prompt("open settings"), Some(Intent::Settings));
        assert_eq!(
            parse_prompt("check if everything is installed"),
            Some(Intent::Doctor)
        );
        assert_eq!(parse_prompt("update yt-dlp"), Some(Intent::Update));
        assert_eq!(parse_prompt("menu"), Some(Intent::Menu));
    }
}
