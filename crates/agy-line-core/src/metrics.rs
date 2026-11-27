//! Formatting, progress bars, Burn Rate exhaustion forecasting, and i18n strings.

use crate::config::{EffortFormat, Language};
use crate::state::QuotaBucketState;
use crate::theme::GlyphSet;

/// Localized static labels.
pub struct I18nLabels {
    pub ctx: &'static str,
    pub left: &'static str,
    pub today: &'static str,
    pub week: &'static str,
    pub agents: &'static str,
    pub tasks: &'static str,
    pub tools: &'static str,
    pub skills: &'static str,
    pub mcp: &'static str,
    pub mem: &'static str,
    pub hit: &'static str,
    pub cache: &'static str,
    pub sandbox: &'static str,
    pub stash: &'static str,
}

impl I18nLabels {
    pub fn for_lang(lang: Language) -> Self {
        match lang {
            Language::En => Self {
                ctx: "ctx",
                left: "left",
                today: "day",
                week: "wk",
                agents: "agents",
                tasks: "tasks",
                tools: "tools",
                skills: "skills",
                mcp: "mcp",
                mem: "mem",
                hit: "hit",
                cache: "cache",
                sandbox: "sbx",
                stash: "st",
            },
            Language::ZhHans => Self {
                ctx: "上下文",
                left: "剩",
                today: "日",
                week: "周",
                agents: "子代理",
                tasks: "任务",
                tools: "工具",
                skills: "技能",
                mcp: "MCP",
                mem: "内存",
                hit: "命中",
                cache: "缓存",
                sandbox: "沙箱",
                stash: "储",
            },
            Language::ZhHant => Self {
                ctx: "上下文",
                left: "剩",
                today: "日",
                week: "週",
                agents: "子代理",
                tasks: "任務",
                tools: "工具",
                skills: "技能",
                mcp: "MCP",
                mem: "記憶體",
                hit: "命中",
                cache: "快取",
                sandbox: "沙盒",
                stash: "儲",
            },
        }
    }
}

/// Formats reasoning effort using `symbol + level` by default (`○ low`, `◔ medium`,
/// `◑ high`, `◕ xhigh`, `● max`), falling back to ASCII text in `Plain` mode.
pub fn format_effort(effort: &str, format: EffortFormat, plain: bool) -> String {
    let trimmed = effort.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let (symbol, label) = match trimmed.to_ascii_lowercase().as_str() {
        "low" => ("○", "low"),
        "medium" => ("◔", "medium"),
        "high" => ("◑", "high"),
        "xhigh" | "extra high" | "extra-high" | "extra_high" | "extra" => ("◕", "xhigh"),
        "max" => ("●", "max"),
        _ => ("", trimmed),
    };
    if plain {
        return label.to_string();
    }
    match format {
        EffortFormat::Full => {
            if symbol.is_empty() {
                label.to_string()
            } else {
                format!("{symbol} {label}")
            }
        }
        EffortFormat::Symbol => {
            if symbol.is_empty() {
                label.to_string()
            } else {
                symbol.to_string()
            }
        }
        EffortFormat::Text => label.to_string(),
    }
}

/// Renders a visual progress bar (e.g. `████░░░░`).
pub fn render_progress_bar(pct: f64, width: usize, glyphs: &GlyphSet) -> String {
    let w = width.clamp(3, 24);
    let ratio = (pct / 100.0).clamp(0.0, 1.0);
    let filled = ((ratio * w as f64).round() as usize).min(w);
    let empty = w.saturating_sub(filled);
    format!(
        "{}{}",
        glyphs.bar_fill.repeat(filled),
        glyphs.bar_empty.repeat(empty)
    )
}

/// Formats token counts cleanly (`850`, `12.4k`, `1.2M`).
pub fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}k", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

/// Formats byte counts cleanly (`512M`, `8.4G`).
pub fn format_bytes_gb(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= GB {
        format!("{:.1}G", bytes as f64 / GB)
    } else {
        format!("{:.0}M", bytes as f64 / MB)
    }
}

/// Formats durations compactly (`42s`, `4m12s`, `1h05m`, `2d3h`).
pub fn format_duration(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m{:02}s", secs / 60, secs % 60)
    } else if secs < 86_400 {
        format!("{}h{:02}m", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{}d{}h", secs / 86_400, (secs % 86_400) / 3600)
    }
}

/// Formats USD currency concisely (`$0.00`, `$0.14`, `$12.3`).
pub fn format_usd(amount: f64) -> String {
    if !amount.is_finite() || amount <= 0.0 {
        "$0.00".to_string()
    } else if amount < 0.01 {
        format!("${amount:.4}")
    } else if amount < 100.0 {
        format!("${amount:.2}")
    } else {
        format!("${amount:.1}")
    }
}

/// Burn rate estimation result for a quota window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BurnRateEstimate {
    pub pct_per_hour: f64,
    pub eta_seconds: u64,
    pub will_exhaust_before_reset: bool,
}

/// Estimates quota burn rate (`%/h`) and time-to-exhaustion from used fraction and reset countdown.
pub fn estimate_burn_rate(bucket: &QuotaBucketState) -> Option<BurnRateEstimate> {
    let reset_secs = bucket.reset_in_seconds?;
    if reset_secs <= 0 || reset_secs >= bucket.window_seconds {
        return None;
    }
    let elapsed_secs = (bucket.window_seconds - reset_secs).max(1);
    // Require at least 2 minutes elapsed and >1% usage to avoid noisy division spikes.
    if elapsed_secs < 120 || bucket.used_fraction <= 0.01 || bucket.remaining_fraction <= 0.0 {
        return None;
    }

    let elapsed_hours = elapsed_secs as f64 / 3600.0;
    let pct_per_hour = (bucket.used_fraction * 100.0) / elapsed_hours;
    if !pct_per_hour.is_finite() || pct_per_hour <= 0.1 {
        return None;
    }

    let remaining_pct = bucket.remaining_fraction * 100.0;
    let eta_hours = remaining_pct / pct_per_hour;
    let eta_seconds = (eta_hours * 3600.0).round().max(0.0) as u64;
    let will_exhaust_before_reset = eta_seconds < reset_secs as u64;

    Some(BurnRateEstimate {
        pct_per_hour,
        eta_seconds,
        will_exhaust_before_reset,
    })
}

/// Formats short bucket label (`gemini-5h` -> `5h`, `3p-weekly` -> `3p·wk`).
pub fn short_bucket_name(name: &str) -> String {
    if name.contains("argon") {
        "argon".to_string()
    } else if name == "gemini-5h" {
        "5h".to_string()
    } else if name == "gemini-weekly" {
        "wk".to_string()
    } else if name == "3p-5h" {
        "3p·5h".to_string()
    } else if name == "3p-weekly" {
        "3p·wk".to_string()
    } else {
        name.to_string()
    }
}

/// Formats quota summary with optional burn rate ETA and localized labels.
pub fn format_quota_bucket(
    bucket: &QuotaBucketState,
    show_burn_rate: bool,
    labels: &I18nLabels,
    approx: &str,
) -> String {
    let rem_pct = (bucket.remaining_fraction * 100.0).round() as u32;
    let label = short_bucket_name(&bucket.name);
    let mut text = format!("{label} {rem_pct}%");
    if show_burn_rate && let Some(burn) = estimate_burn_rate(bucket) {
        if burn.will_exhaust_before_reset {
            text.push_str(&format!(
                " ({:.0}%/h {approx}{} {})",
                burn.pct_per_hour,
                format_duration(burn.eta_seconds),
                labels.left
            ));
        } else if let Some(reset_secs) = bucket.reset_in_seconds {
            text.push_str(&format!(" ({})", format_duration(reset_secs as u64)));
        }
    } else if let Some(reset_secs) = bucket.reset_in_seconds {
        text.push_str(&format!(" ({})", format_duration(reset_secs as u64)));
    }
    text
}

/// Truncates a directory path to at most `max_segments` trailing components.
pub fn compact_path(path: &str, max_segments: usize) -> String {
    let clean = path.trim();
    if clean.is_empty() {
        return String::new();
    }
    let parts: Vec<&str> = clean.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return clean.to_string();
    }
    let keep = max_segments.max(1);
    if parts.len() <= keep {
        parts.join("/")
    } else {
        parts[parts.len() - keep..].join("/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_burn_rate_and_eta() {
        // 5h window = 18000s. Elapsed = 3600s (1h), used = 50%, remaining = 50% -> 50%/h, ETA 1h.
        let bucket = QuotaBucketState {
            name: "gemini-5h".to_string(),
            remaining_fraction: 0.50,
            used_fraction: 0.50,
            reset_in_seconds: Some(14_400),
            window_seconds: 18_000,
        };
        let burn = estimate_burn_rate(&bucket).expect("burn rate");
        assert!((burn.pct_per_hour - 50.0).abs() < 0.5);
        assert!(burn.will_exhaust_before_reset);
        assert_eq!(burn.eta_seconds, 3600);
    }

    #[test]
    fn formats_effort_symbol_and_level() {
        assert_eq!(format_effort("low", EffortFormat::Full, false), "○ low");
        assert_eq!(
            format_effort("medium", EffortFormat::Full, false),
            "◔ medium"
        );
        assert_eq!(format_effort("high", EffortFormat::Full, false), "◑ high");
        assert_eq!(
            format_effort("Extra High", EffortFormat::Full, false),
            "◕ xhigh"
        );
        assert_eq!(format_effort("max", EffortFormat::Full, false), "● max");
        assert_eq!(format_effort("xhigh", EffortFormat::Symbol, false), "◕");
        assert_eq!(format_effort("xhigh", EffortFormat::Text, false), "xhigh");
        assert_eq!(format_effort("xhigh", EffortFormat::Full, true), "xhigh");
    }
}
