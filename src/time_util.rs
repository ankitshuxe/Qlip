use anyhow::{bail, Context, Result};
use std::time::Duration;

/// Parse `SS`, `MM:SS`, or `HH:MM:SS` into total seconds.
pub fn parse_time_to_seconds(input: &str) -> Result<u64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("Time cannot be empty");
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() > 3 {
        bail!(
            "Invalid time format '{}'. Use SS, MM:SS, or HH:MM:SS",
            input
        );
    }
    let mut total: u64 = 0;
    for (idx, part) in parts.iter().rev().enumerate() {
        let val: u64 = part
            .trim()
            .parse()
            .with_context(|| format!("Invalid number '{}' in time '{}'", part, input))?;
        if idx < 2 && parts.len() > 1 && val >= 60 {
            bail!("Minutes/seconds must be < 60 in '{}'", input);
        }
        let mult = match idx {
            0 => 1,
            1 => 60,
            2 => 3600,
            _ => unreachable!(),
        };
        total += val * mult;
    }
    Ok(total)
}

/// Format seconds as `HH:MM:SS`.
pub fn format_seconds(total: u64) -> String {
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

/// Parse a clip range like `00:01:20-00:02:45` or `1:20-2:45` into `(start_sec, end_sec)`.
pub fn parse_clip_range(range: &str) -> Result<(u64, u64)> {
    let parts: Vec<&str> = range.split('-').collect();
    if parts.len() != 2 {
        bail!(
            "Invalid clip range '{}'. Expected format: START-END (e.g. 00:01:20-00:02:45)",
            range
        );
    }
    let start = parse_time_to_seconds(parts[0])?;
    let end = parse_time_to_seconds(parts[1])?;
    if start >= end {
        bail!(
            "Start time ({}) must be strictly less than end time ({})",
            format_seconds(start),
            format_seconds(end)
        );
    }
    Ok((start, end))
}

/// Parse a human duration like `30s`, `5m`, `1h`, `1h30m`, or `120` (seconds).
pub fn parse_duration_str(input: &str) -> Result<Duration> {
    let s = input.trim().to_lowercase();
    if s.is_empty() {
        bail!("Duration cannot be empty");
    }
    if let Ok(secs) = s.parse::<u64>() {
        if secs == 0 {
            bail!("Duration must be greater than 0");
        }
        return Ok(Duration::from_secs(secs));
    }

    let mut total_secs: u64 = 0;
    let mut num_buf = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            num_buf.push(ch);
        } else {
            if num_buf.is_empty() {
                bail!("Invalid duration '{}'. Examples: 30s, 5m, 1h30m", input);
            }
            let n: u64 = num_buf.parse()?;
            num_buf.clear();
            match ch {
                'h' => total_secs += n * 3600,
                'm' => total_secs += n * 60,
                's' => total_secs += n,
                _ => bail!(
                    "Unknown duration unit '{}' in '{}'. Use h, m, or s.",
                    ch,
                    input
                ),
            }
        }
    }
    if !num_buf.is_empty() {
        total_secs += num_buf.parse::<u64>()?;
    }
    if total_secs == 0 {
        bail!("Duration must be greater than 0");
    }
    Ok(Duration::from_secs(total_secs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_time() {
        assert_eq!(parse_time_to_seconds("45").unwrap(), 45);
        assert_eq!(parse_time_to_seconds("1:30").unwrap(), 90);
        assert_eq!(parse_time_to_seconds("01:02:03").unwrap(), 3723);
        assert!(parse_time_to_seconds("1:75").is_err());
    }

    #[test]
    fn test_parse_clip_range() {
        assert_eq!(parse_clip_range("0:10-0:45").unwrap(), (10, 45));
        assert_eq!(parse_clip_range("00:01:00 - 00:02:30").unwrap(), (60, 150));
        assert!(parse_clip_range("1:00-1:00").is_err());
        assert!(parse_clip_range("2:00-1:00").is_err());
    }

    #[test]
    fn test_parse_duration() {
        assert_eq!(parse_duration_str("45").unwrap(), Duration::from_secs(45));
        assert_eq!(parse_duration_str("5m").unwrap(), Duration::from_secs(300));
        assert_eq!(
            parse_duration_str("1h30m10s").unwrap(),
            Duration::from_secs(5410)
        );
        assert!(parse_duration_str("0s").is_err());
    }
}
