use crate::config::QlipConfig;
use anyhow::{bail, Context, Result};
use console::style;
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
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
    pub language: String,
}

#[derive(Debug, Clone)]
pub(crate) struct AiEndpoint {
    pub(crate) name: &'static str,
    pub(crate) url: String,
    pub(crate) model: String,
    pub(crate) api_key: Option<String>,
}

/// Resolve the AI provider chain: user's saved key/provider -> env vars -> free no-key fallback.
pub(crate) fn resolve_ai_chain(cfg: &QlipConfig) -> Vec<AiEndpoint> {
    let mut chain = Vec::new();
    let pref = cfg
        .ai_provider
        .as_deref()
        .unwrap_or("auto")
        .trim()
        .to_lowercase();
    let custom_key = cfg.ai_api_key.as_deref().filter(|k| !k.trim().is_empty());
    let custom_model = cfg.ai_model.as_deref().filter(|m| !m.trim().is_empty());
    let custom_url = cfg.ai_base_url.as_deref().filter(|u| !u.trim().is_empty());

    // 1. Explicit user-configured provider
    match pref.as_str() {
        "custom" => {
            if let Some(url) = custom_url {
                chain.push(AiEndpoint {
                    name: "Custom API",
                    url: url.to_string(),
                    model: custom_model.unwrap_or("gpt-4o-mini").to_string(),
                    api_key: custom_key.map(|s| s.to_string()),
                });
            }
        }
        "groq" => {
            let key = custom_key
                .map(|s| s.to_string())
                .or_else(|| env::var("GROQ_API_KEY").ok());
            if let Some(k) = key {
                chain.push(AiEndpoint {
                    name: "Groq",
                    url: "https://api.groq.com/openai/v1/chat/completions".into(),
                    model: custom_model
                        .unwrap_or("llama-3.3-70b-versatile")
                        .to_string(),
                    api_key: Some(k),
                });
            }
        }
        "gemini" => {
            let key = custom_key
                .map(|s| s.to_string())
                .or_else(|| env::var("GEMINI_API_KEY").ok());
            if let Some(k) = key {
                chain.push(AiEndpoint {
                    name: "Google Gemini",
                    url: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
                        .into(),
                    model: custom_model.unwrap_or("gemini-2.0-flash").to_string(),
                    api_key: Some(k),
                });
            }
        }
        "openrouter" => {
            let key = custom_key
                .map(|s| s.to_string())
                .or_else(|| env::var("OPENROUTER_API_KEY").ok());
            if let Some(k) = key {
                chain.push(AiEndpoint {
                    name: "OpenRouter",
                    url: "https://openrouter.ai/api/v1/chat/completions".into(),
                    model: custom_model
                        .unwrap_or("meta-llama/llama-3.3-70b-instruct:free")
                        .to_string(),
                    api_key: Some(k),
                });
            }
        }
        _ => {
            // Auto mode: check env vars for free-tier APIs first.
            if let Some(k) = custom_key {
                let url = custom_url
                    .unwrap_or("https://api.groq.com/openai/v1/chat/completions")
                    .to_string();
                let model = custom_model
                    .unwrap_or("llama-3.3-70b-versatile")
                    .to_string();
                chain.push(AiEndpoint {
                    name: "Saved API Key",
                    url,
                    model,
                    api_key: Some(k.to_string()),
                });
            }
            if let Ok(k) = env::var("GROQ_API_KEY") {
                if !k.trim().is_empty() {
                    chain.push(AiEndpoint {
                        name: "Groq",
                        url: "https://api.groq.com/openai/v1/chat/completions".into(),
                        model: "llama-3.3-70b-versatile".into(),
                        api_key: Some(k),
                    });
                }
            }
            if let Ok(k) = env::var("GEMINI_API_KEY") {
                if !k.trim().is_empty() {
                    chain.push(AiEndpoint {
                        name: "Google Gemini",
                        url: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions".into(),
                        model: "gemini-2.0-flash".into(),
                        api_key: Some(k),
                    });
                }
            }
            if let Ok(k) = env::var("OPENROUTER_API_KEY") {
                if !k.trim().is_empty() {
                    chain.push(AiEndpoint {
                        name: "OpenRouter",
                        url: "https://openrouter.ai/api/v1/chat/completions".into(),
                        model: "meta-llama/llama-3.3-70b-instruct:free".into(),
                        api_key: Some(k),
                    });
                }
            }
        }
    }

    // Always append free zero-API-key fallback (Pollinations.ai OpenAI-compatible endpoint).
    chain.push(AiEndpoint {
        name: "Pollinations.ai (free, no key)",
        url: "https://text.pollinations.ai/openai".into(),
        model: if pref == "pollinations" {
            custom_model.unwrap_or("openai").to_string()
        } else {
            "openai".into()
        },
        api_key: None,
    });

    chain
}

/// Extract a clean JSON array `[...]` from an LLM response.
/// Handles markdown fences, single arrays, multiple line-separated `[...]` arrays
/// (common with free models like Pollinations/Nemotron), and bare `{...}` objects.
pub fn extract_json_array(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```JSON")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if v.is_array() {
            return Some(trimmed.to_string());
        }
        if v.is_object() {
            return serde_json::to_string(&Value::Array(vec![v])).ok();
        }
    }

    // Try merging multiple line-separated JSON arrays or objects.
    let mut merged: Vec<Value> = Vec::new();
    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with("```") {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(l) {
            match v {
                Value::Array(items) => merged.extend(items),
                Value::Object(_) => merged.push(v),
                _ => {}
            }
        }
    }
    if !merged.is_empty() || trimmed.contains("[]") {
        return serde_json::to_string(&Value::Array(merged)).ok();
    }

    let start = trimmed.find('[')?;
    let end = trimmed.rfind(']')?;
    if end > start {
        let slice = &trimmed[start..=end];
        if let Ok(v) = serde_json::from_str::<Value>(slice) {
            if v.is_array() {
                return Some(slice.to_string());
            }
        }
    }
    None
}

/// Parse `(prompt_path, answer_path)` pairs printed by streamclips agent mode.
pub fn parse_prompt_pairs(output: &str) -> Vec<(PathBuf, PathBuf)> {
    let mut pairs = Vec::new();
    let lines: Vec<&str> = output.lines().collect();
    for i in 0..lines.len() {
        let line = lines[i].trim();
        if line.ends_with(".prompt.txt") {
            let prompt_path = PathBuf::from(line);
            if i + 1 < lines.len() {
                let next = lines[i + 1].trim();
                if let Some(ans) = next.strip_prefix("->") {
                    let ans_path = PathBuf::from(ans.trim());
                    if ans_path.to_string_lossy().ends_with(".answer.json") {
                        pairs.push((prompt_path, ans_path));
                    }
                }
            }
        }
    }
    pairs
}

pub(crate) fn call_openai_compatible(endpoint: &AiEndpoint, prompt_text: &str) -> Result<String> {
    let payload = json!({
        "model": endpoint.model,
        "messages": [
            {
                "role": "system",
                "content": "You are an expert short-form video editor. Reply with ONLY a valid JSON array matching the requested schema. No markdown fences, no commentary."
            },
            {
                "role": "user",
                "content": prompt_text
            }
        ],
        "temperature": 0.4
    });

    let tmp_req = env::temp_dir().join(format!("qlip_ai_req_{}.json", std::process::id()));
    let tmp_res = env::temp_dir().join(format!("qlip_ai_res_{}.json", std::process::id()));
    fs::write(&tmp_req, payload.to_string())?;

    let mut cmd = Command::new(crate::runner::curl_bin());
    cmd.args([
        "-sS",
        "--max-time",
        "90",
        "-X",
        "POST",
        &endpoint.url,
        "-H",
        "Content-Type: application/json",
    ]);
    if let Some(ref key) = endpoint.api_key {
        cmd.args(["-H", &format!("Authorization: Bearer {}", key.trim())]);
    }
    cmd.args([
        "--data-binary",
        &format!("@{}", tmp_req.to_string_lossy()),
        "-o",
        &tmp_res.to_string_lossy(),
    ]);

    let status = cmd
        .status()
        .context("Failed to execute curl for AI request")?;
    let _ = fs::remove_file(&tmp_req);

    if !status.success() {
        let _ = fs::remove_file(&tmp_res);
        bail!("HTTP request failed for {}", endpoint.name);
    }

    let body = fs::read_to_string(&tmp_res).unwrap_or_default();
    let _ = fs::remove_file(&tmp_res);

    let parsed: Value = serde_json::from_str(&body)
        .with_context(|| format!("Invalid JSON from {}", endpoint.name))?;

    if let Some(err_msg) = parsed.pointer("/error/message").and_then(|v| v.as_str()) {
        bail!("{} API error: {}", endpoint.name, err_msg);
    }

    let content = parsed
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .context("Missing message content in AI response")?;

    extract_json_array(content)
        .with_context(|| format!("{} did not return a valid JSON array", endpoint.name))
}

fn auto_answer_prompts(pairs: &[(PathBuf, PathBuf)], cfg: &QlipConfig) -> usize {
    let chain = resolve_ai_chain(cfg);
    if chain.is_empty() {
        return 0;
    }

    println!(
        "{} Auto-picking best moments using {} (with free fallbacks)...",
        style("🤖").bold(),
        style(chain[0].name).green().bold()
    );

    let mut answered = 0usize;
    for (idx, (prompt_path, answer_path)) in pairs.iter().enumerate() {
        if answer_path.is_file() {
            continue;
        }
        let prompt_text = match fs::read_to_string(prompt_path) {
            Ok(t) => t,
            Err(_) => continue,
        };

        let mut ok = false;
        for ep in &chain {
            match call_openai_compatible(ep, &prompt_text) {
                Ok(json_arr) => {
                    if let Some(parent) = answer_path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    if fs::write(answer_path, format!("{}\n", json_arr)).is_ok() {
                        answered += 1;
                        ok = true;
                        println!(
                            "  {} Part {}/{} picked by {}",
                            style("✓").green().bold(),
                            idx + 1,
                            pairs.len(),
                            ep.name
                        );
                        break;
                    }
                }
                Err(e) => {
                    eprintln!(
                        "  {} {} failed on part {}: {} — trying next...",
                        style("!").yellow().bold(),
                        ep.name,
                        idx + 1,
                        e
                    );
                }
            }
        }
        if !ok {
            // Write empty array only if all providers failed? Better to leave unanswered so user can retry.
            eprintln!(
                "  {} Could not auto-pick part {}/{}. Add a free Groq/Gemini key in `qlip settings`.",
                style("✗").red().bold(),
                idx + 1,
                pairs.len()
            );
        }
    }
    answered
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
    let candidates = if cfg!(windows) {
        ["python", "py", "python3"]
    } else {
        ["python3", "python", "py"]
    };
    candidates.into_iter().find(|&bin| {
        Command::new(bin)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

pub fn build_shorts_args(script: &Path, opts: &ShortsOptions) -> Vec<String> {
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
    if !opts.language.trim().is_empty() {
        args.push("--language".into());
        args.push(opts.language.clone());
    }
    args
}

fn run_streamclips_once(python: &str, args: &[String]) -> Result<(Option<i32>, String)> {
    let mut child = Command::new(python)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| format!("Failed to run {}", python))?;

    let stdout = child.stdout.take().expect("stdout piped");
    let reader = BufReader::new(stdout);
    let mut captured = String::new();
    for line in reader.lines().map_while(Result::ok) {
        println!("{}", line);
        captured.push_str(&line);
        captured.push('\n');
    }
    let status = child.wait()?;
    Ok((status.code(), captured))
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

    let ai_chain = resolve_ai_chain(cfg);
    let ai_label = ai_chain.first().map(|e| e.name).unwrap_or("none");

    println!(
        "{}",
        style("╭─ Qlip Auto-Shorts Clipper (9:16 • Helvetica) ──────────────╮").cyan()
    );
    println!("  Stream   : {}", style(&effective_opts.url).bold());
    println!(
        "  Topic    : {}  |  Target: {} Shorts  |  Layout: {}",
        style(&effective_opts.topic).green(),
        style(effective_opts.clips).green(),
        style(&effective_opts.layout).green()
    );
    println!("  AI Picker: {}", style(ai_label).cyan());
    if let Some(ref f) = effective_opts.focus {
        println!("  Focus    : {}", f);
    }
    if let Some(ref s) = effective_opts.section {
        println!("  Section  : {}", s);
    }
    println!(
        "{}",
        style("╰────────────────────────────────────────────────────────────╯").cyan()
    );
    println!();

    let args = build_shorts_args(&script, &effective_opts);
    let (code, output) = run_streamclips_once(python, &args)?;

    match code {
        Some(0) => {
            // Check if streamclips actually printed agent prompt pairs despite exit 0.
            let pairs = parse_prompt_pairs(&output);
            if !pairs.is_empty() {
                let answered = auto_answer_prompts(&pairs, cfg);
                if answered > 0 {
                    println!(
                        "{} All moments picked! Rendering vertical 9:16 Shorts now...",
                        style("==>").cyan().bold()
                    );
                    let (code2, _) = run_streamclips_once(python, &args)?;
                    if code2 == Some(0) {
                        println!(
                            "\n{} Auto-Shorts finished! Check the output folder and `POSTING.md`.",
                            style("✓").green().bold()
                        );
                        return Ok(());
                    }
                    bail!("streamclips exited with code {:?}", code2);
                }
            }
            println!(
                "\n{} Auto-Shorts finished! Check the output folder and `POSTING.md` for captions.",
                style("✓").green().bold()
            );
            Ok(())
        }
        Some(3) => {
            let pairs = parse_prompt_pairs(&output);
            if !pairs.is_empty() {
                let answered = auto_answer_prompts(&pairs, cfg);
                if answered > 0 {
                    println!(
                        "{} Rendering vertical 9:16 Shorts now...",
                        style("==>").cyan().bold()
                    );
                    let (code2, _) = run_streamclips_once(python, &args)?;
                    if code2 == Some(0) {
                        println!(
                            "\n{} Auto-Shorts finished! Check the output folder and `POSTING.md`.",
                            style("✓").green().bold()
                        );
                        return Ok(());
                    }
                    bail!("streamclips exited with code {:?}", code2);
                }
            }
            println!();
            println!(
                "{}",
                style("╭─ AI Key Needed (or Free Provider Busy) ──────────────────╮").yellow()
            );
            println!("  Transcripts are ready & cached! Add a free API key once:");
            println!("    qlip settings  →  🤖 AI Model & Custom API Key");
            println!("  Supports Groq (free), Gemini (free), OpenRouter & Custom.");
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
            language: "en".into(),
        };
        let args = build_shorts_args(&script, &opts);
        assert!(args.contains(&"--clips".to_string()));
        assert!(args.contains(&"20".to_string()));
        assert!(args.contains(&"--layout".to_string()));
        assert!(args.contains(&"stack".to_string()));
        assert!(args.contains(&"--focus".to_string()));
        assert!(args.contains(&"--fast".to_string()));
        assert!(args.contains(&"--language".to_string()));
        assert!(args.contains(&"en".to_string()));
    }

    #[test]
    fn test_extract_json_array_with_fence() {
        let raw = "```json\n[{\"start\": 1.0, \"end\": 20.0, \"score\": 80}]\n```";
        let got = extract_json_array(raw).unwrap();
        assert!(got.starts_with('[') && got.ends_with(']'));
    }

    #[test]
    fn test_extract_json_array_multi_line_arrays() {
        let raw = "[{\"start\": 1.0, \"end\": 20.0}]\n[{\"start\": 30.0, \"end\": 50.0}]\n[]";
        let got = extract_json_array(raw).unwrap();
        let parsed: Value = serde_json::from_str(&got).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 2);
    }

    #[test]
    fn test_parse_prompt_pairs() {
        let txt =
            "  C:\\cache\\part_000000.prompt.txt\n    -> C:\\cache\\part_000000.answer.json\n";
        let pairs = parse_prompt_pairs(txt);
        assert_eq!(pairs.len(), 1);
        assert!(pairs[0]
            .0
            .to_string_lossy()
            .ends_with("part_000000.prompt.txt"));
        assert!(pairs[0]
            .1
            .to_string_lossy()
            .ends_with("part_000000.answer.json"));
    }
}
