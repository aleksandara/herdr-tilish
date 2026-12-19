use crate::layout::LayoutKind;
use serde_json::Value;
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub default_layout: LayoutKind,
    pub main_ratio: f64,
    pub auto_tile: bool,
    pub skip_commands: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_layout: LayoutKind::MainVertical,
            main_ratio: 0.5,
            auto_tile: true,
            skip_commands: Vec::new(),
        }
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quote == Some('"') {
            escaped = true;
            continue;
        }
        if ch == '"' || ch == '\'' {
            match in_quote {
                None => in_quote = Some(ch),
                Some(q) if q == ch => in_quote = None,
                _ => {}
            }
        } else if ch == '#' && in_quote.is_none() {
            return &line[..idx];
        }
    }
    line
}

fn unquote(s: &str) -> Option<&str> {
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        Some(&s[1..s.len() - 1])
    } else {
        None
    }
}

pub fn parse_simple_toml(text: &str) -> Config {
    let mut cfg = Config::default();
    let mut in_section = false;
    for raw_line in text.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            in_section = true;
            continue;
        }
        if in_section {
            continue;
        }
        let Some((k, raw_v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = raw_v.trim();
        match key {
            "default_layout" => {
                if let Some(s) = unquote(val) {
                    if let Ok(kind) = s.parse::<LayoutKind>() {
                        cfg.default_layout = kind;
                    }
                }
            }
            "main_ratio" => {
                if let Ok(r) = val.parse::<f64>() {
                    if r.is_finite() {
                        cfg.main_ratio = r.clamp(0.15, 0.85);
                    }
                }
            }
            "auto_tile" => {
                if val == "true" {
                    cfg.auto_tile = true;
                } else if val == "false" {
                    cfg.auto_tile = false;
                }
            }
            "skip_commands" if val.starts_with('[') && val.ends_with(']') => {
                let inner = val[1..val.len() - 1].trim();
                if !inner.is_empty() {
                    cfg.skip_commands = inner
                        .split(',')
                        .filter_map(|p| unquote(p.trim()).map(str::to_string))
                        .filter(|s| !s.trim().is_empty())
                        .collect();
                }
            }
            _ => {}
        }
    }
    cfg
}

pub fn load_config() -> Config {
    let Ok(dir) = env::var("HERDR_PLUGIN_CONFIG_DIR") else {
        return Config::default();
    };
    if dir.is_empty() {
        return Config::default();
    }
    let cfg_path = Path::new(&dir).join("config.toml");
    match fs::read_to_string(cfg_path) {
        Ok(text) => parse_simple_toml(&text),
        Err(_) => Config::default(),
    }
}

pub fn should_skip_pane(process_info: &Value, skip_commands: &[String]) -> bool {
    if skip_commands.is_empty() {
        return false;
    }
    let mut haystacks = Vec::new();
    if let Some(procs) = process_info
        .get("foreground_processes")
        .and_then(Value::as_array)
    {
        for proc in procs {
            for key in ["name", "cmdline"] {
                if let Some(s) = proc.get(key).and_then(Value::as_str) {
                    haystacks.push(s.to_string());
                }
            }
            if let Some(argv) = proc.get("argv").and_then(Value::as_array) {
                let joined: Vec<&str> = argv.iter().filter_map(Value::as_str).collect();
                if !joined.is_empty() {
                    haystacks.push(joined.join(" "));
                }
            }
        }
    }
    let joined = haystacks.join("\n").to_lowercase();
    skip_commands
        .iter()
        .any(|pat| !pat.trim().is_empty() && joined.contains(&pat.to_lowercase()))
}
