//! Built-in model token pricing catalog and local `pricing.models` override resolution.

use crate::config::ModelPricingConfig;
use std::collections::BTreeMap;

/// Resolved token pricing rates (USD per 1M tokens).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedPricing {
    pub input_per_million: f64,
    pub output_per_million: f64,
    pub cache_read_per_million: f64,
    pub cache_write_per_million: f64,
    pub from_local_override: bool,
}

#[derive(Debug, Clone, Copy)]
struct BuiltinRate {
    key: &'static str,
    input: f64,
    output: f64,
    cache_read: f64,
    cache_write: f64,
    promo_until_ms: Option<i64>,
    promo_factor: f64,
}

const BUILTIN_RATES: &[BuiltinRate] = &[
    BuiltinRate {
        key: "gemini-4-hydrogen",
        input: 2.50,
        output: 15.00,
        cache_read: 0.25,
        cache_write: 3.125,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gemini-4-helium",
        input: 1.25,
        output: 7.50,
        cache_read: 0.125,
        cache_write: 1.56,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gemini-4-neon",
        input: 0.30,
        output: 2.50,
        cache_read: 0.03,
        cache_write: 0.375,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gemini-3-5-pro",
        input: 1.25,
        output: 10.00,
        cache_read: 0.125,
        cache_write: 1.56,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gemini-3-pro",
        input: 2.00,
        output: 12.00,
        cache_read: 0.20,
        cache_write: 2.50,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gemini-3-flash",
        input: 0.50,
        output: 3.00,
        cache_read: 0.05,
        cache_write: 0.625,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gemini-2-5-pro",
        input: 1.25,
        output: 10.00,
        cache_read: 0.31,
        cache_write: 1.56,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gemini-2-5-flash",
        input: 0.30,
        output: 2.50,
        cache_read: 0.075,
        cache_write: 0.375,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gemini-2-5-flash-lite",
        input: 0.10,
        output: 0.40,
        cache_read: 0.025,
        cache_write: 0.125,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "claude-sonnet-4",
        input: 3.00,
        output: 15.00,
        cache_read: 0.30,
        cache_write: 3.75,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "claude-sonnet-4-5",
        input: 3.00,
        output: 15.00,
        cache_read: 0.30,
        cache_write: 3.75,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "claude-opus-4",
        input: 15.00,
        output: 75.00,
        cache_read: 1.50,
        cache_write: 18.75,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "claude-haiku-3-5",
        input: 0.80,
        output: 4.00,
        cache_read: 0.08,
        cache_write: 1.00,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gpt-4o",
        input: 2.50,
        output: 10.00,
        cache_read: 1.25,
        cache_write: 2.50,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "gpt-4-1",
        input: 2.00,
        output: 8.00,
        cache_read: 0.50,
        cache_write: 2.00,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
    BuiltinRate {
        key: "o3",
        input: 2.00,
        output: 8.00,
        cache_read: 0.50,
        cache_write: 2.00,
        promo_until_ms: None,
        promo_factor: 1.0,
    },
];

/// Normalizes a model ID or display name for matching across local overrides and built-in tables.
///
/// Rules:
/// - Lowercases and trims
/// - Strips leading `models/`
/// - Replaces `.`, spaces, and `_` with `-`
/// - Strips trailing effort/thinking suffixes (`(low)`, `(medium)`, `(high)`, `(extra high)`,
///   `(xhigh)`, `(max)`, `-low`, `-medium`, `-high`, `-extra-high`, `-xhigh`, `-max`, `-thinking`)
/// - Collapses repeated dashes
pub fn normalize_model_key(raw: &str) -> String {
    let mut s = raw.trim().to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("models/") {
        s = rest.to_string();
    }

    // Strip parenthetical suffix at end like " (xhigh)" or " (extra high)"
    loop {
        let trimmed = s.trim_end();
        if trimmed.ends_with(')')
            && let Some(idx) = trimmed.rfind('(')
        {
            let inner = trimmed[idx + 1..trimmed.len() - 1].trim();
            if matches!(
                inner,
                "low" | "medium" | "high" | "extra high" | "xhigh" | "max" | "thinking"
            ) {
                s = trimmed[..idx].trim().to_string();
                continue;
            }
        }
        break;
    }

    let mut normalized = String::with_capacity(s.len());
    let mut last_dash = false;
    for ch in s.chars() {
        let mapped = match ch {
            '.' | ' ' | '_' | '/' | '-' => '-',
            c if c.is_ascii_alphanumeric() => c,
            _ => continue,
        };
        if mapped == '-' {
            if !last_dash && !normalized.is_empty() {
                normalized.push('-');
                last_dash = true;
            }
        } else {
            normalized.push(mapped);
            last_dash = false;
        }
    }
    while normalized.ends_with('-') {
        normalized.pop();
    }

    const EFFORT_SUFFIXES: &[&str] = &[
        "-extra-high",
        "-thinking",
        "-medium",
        "-xhigh",
        "-high",
        "-low",
        "-max",
    ];
    loop {
        let mut stripped = false;
        for suffix in EFFORT_SUFFIXES {
            if let Some(prefix) = normalized.strip_suffix(suffix)
                && !prefix.is_empty()
            {
                normalized = prefix.to_string();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }

    normalized
}

fn resolve_custom_entry(
    key: &str,
    custom_models: &BTreeMap<String, ModelPricingConfig>,
) -> Option<ResolvedPricing> {
    if key.is_empty() {
        return None;
    }
    for (raw_name, cfg) in custom_models {
        if normalize_model_key(raw_name) == key && cfg.validate().is_ok() {
            return Some(ResolvedPricing {
                input_per_million: cfg.input_per_million,
                output_per_million: cfg.output_per_million,
                cache_read_per_million: cfg.cache_read_per_million.unwrap_or(cfg.input_per_million),
                cache_write_per_million: cfg
                    .cache_write_per_million
                    .unwrap_or(cfg.input_per_million),
                from_local_override: true,
            });
        }
    }
    None
}

fn resolve_builtin_entry(key: &str, now_ms: i64) -> Option<ResolvedPricing> {
    if key.is_empty() {
        return None;
    }
    // Exact normalized match first, then longest prefix match (e.g. date-stamped variants).
    let exact = BUILTIN_RATES.iter().find(|r| r.key == key);
    let found = exact.or_else(|| {
        BUILTIN_RATES
            .iter()
            .filter(|r| key.starts_with(r.key))
            .max_by_key(|r| r.key.len())
    })?;

    let factor = match found.promo_until_ms {
        Some(until) if now_ms <= until => found.promo_factor,
        _ => 1.0,
    };

    Some(ResolvedPricing {
        input_per_million: found.input * factor,
        output_per_million: found.output * factor,
        cache_read_per_million: found.cache_read * factor,
        cache_write_per_million: found.cache_write * factor,
        from_local_override: false,
    })
}

/// Resolves token pricing with precedence:
/// 1. Local `pricing.models` matching `model.id`
/// 2. Local `pricing.models` matching `model.display_name`
/// 3. Built-in table matching `model.id`
/// 4. Built-in table matching `model.display_name`
pub fn resolve_pricing(
    model_id: Option<&str>,
    display_name: Option<&str>,
    custom_models: &BTreeMap<String, ModelPricingConfig>,
    now_ms: i64,
) -> Option<ResolvedPricing> {
    let id_key = model_id.map(normalize_model_key).unwrap_or_default();
    let disp_key = display_name.map(normalize_model_key).unwrap_or_default();

    if let Some(hit) = resolve_custom_entry(&id_key, custom_models) {
        return Some(hit);
    }
    if let Some(hit) = resolve_custom_entry(&disp_key, custom_models) {
        return Some(hit);
    }
    if let Some(hit) = resolve_builtin_entry(&id_key, now_ms) {
        return Some(hit);
    }
    resolve_builtin_entry(&disp_key, now_ms)
}

/// Estimates USD cost from token counts and resolved rates.
pub fn estimate_cost_usd(
    rate: &ResolvedPricing,
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
) -> f64 {
    const PER_M: f64 = 1_000_000.0;
    let total = (input_tokens as f64 / PER_M) * rate.input_per_million
        + (output_tokens as f64 / PER_M) * rate.output_per_million
        + (cache_read_tokens as f64 / PER_M) * rate.cache_read_per_million
        + (cache_write_tokens as f64 / PER_M) * rate.cache_write_per_million;
    if total.is_finite() && total >= 0.0 {
        total
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_effort_and_prefix() {
        assert_eq!(
            normalize_model_key("models/Gemini 4 Hydrogen (Extra High)"),
            "gemini-4-hydrogen"
        );
        assert_eq!(
            normalize_model_key("gemini-4-neon-xhigh-thinking"),
            "gemini-4-neon"
        );
        assert_eq!(
            normalize_model_key("claude-sonnet-4.5"),
            "claude-sonnet-4-5"
        );
    }

    #[test]
    fn local_override_beats_builtin() {
        let mut custom = BTreeMap::new();
        custom.insert(
            "gemini-4-neon".to_string(),
            ModelPricingConfig {
                input_per_million: 9.0,
                output_per_million: 18.0,
                cache_read_per_million: Some(0.9),
                cache_write_per_million: None,
            },
        );
        let rate = resolve_pricing(
            Some("models/gemini-4-neon-high"),
            Some("Gemini 4 Neon"),
            &custom,
            0,
        )
        .unwrap();
        assert!(rate.from_local_override);
        assert!((rate.input_per_million - 9.0).abs() < f64::EPSILON);
        assert!((rate.cache_read_per_million - 0.9).abs() < f64::EPSILON);

        let fallback = resolve_pricing(Some("gemini-4-hydrogen"), None, &custom, 0).unwrap();
        assert!(!fallback.from_local_override);
        assert!((fallback.input_per_million - 2.50).abs() < f64::EPSILON);
    }
}
