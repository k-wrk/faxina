use std::path::PathBuf;
use std::time::SystemTime;

use chrono::{DateTime, Local};

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut idx = 0usize;
    while value >= 1024.0 && idx < UNITS.len() - 1 {
        value /= 1024.0;
        idx += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[idx])
    } else {
        format!("{value:.1} {}", UNITS[idx])
    }
}

pub fn format_age(modified: Option<SystemTime>, now: SystemTime) -> String {
    let Some(modified) = modified else {
        return "-".to_string();
    };
    let secs = now
        .duration_since(modified)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    const MIN: u64 = 60;
    const HOUR: u64 = 60 * MIN;
    const DAY: u64 = 24 * HOUR;
    if secs < MIN {
        "now".to_string()
    } else if secs < HOUR {
        format!("{}min", secs / MIN)
    } else if secs < DAY {
        format!("{}h", secs / HOUR)
    } else if secs < 30 * DAY {
        format!("{}d", secs / DAY)
    } else if secs < 365 * DAY {
        format!("{}mo", secs / (30 * DAY))
    } else {
        format!("{}y", secs / (365 * DAY))
    }
}

pub fn format_age_phrase(modified: Option<SystemTime>, now: SystemTime) -> String {
    let Some(modified) = modified else {
        return "unknown".to_string();
    };
    let secs = now
        .duration_since(modified)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if secs < 60 {
        "just now".to_string()
    } else {
        format!("{} ago", format_age(Some(modified), now))
    }
}

pub fn format_datetime(time: SystemTime) -> String {
    let dt: DateTime<Local> = time.into();
    dt.format("%d/%m/%Y %H:%M").to_string()
}

pub fn timestamp() -> String {
    Local::now().format("%Y%m%d-%H%M%S").to_string()
}

pub fn timestamp_iso() -> String {
    Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn faxina_home() -> PathBuf {
    if let Ok(custom) = std::env::var("FAXINA_HOME") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".faxina")
}

pub fn reports_dir() -> PathBuf {
    faxina_home().join("reports")
}

pub fn audit_log_path() -> PathBuf {
    faxina_home().join("audit.jsonl")
}

pub fn shell_quote(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

pub fn short_sha(sha: &str) -> String {
    sha.chars().take(8).collect()
}
