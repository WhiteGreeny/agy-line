//! Declarative configuration schema, presets, tolerant per-field normalization,
//! validation diagnostics, and manualOnly patch guards.

use crate::theme::{ColorSpec, RenderStyle, ThemeName};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Maximum terminal columns allowed by the specification.
pub const MAX_TERMINAL_WIDTH: u16 = 1000;
/// Maximum allowed model price per 1M tokens.
pub const MAX_PRICE_PER_MILLION: f64 = 100_000.0;

/// Built-in layout presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PresetName {
    #[default]
    Default,
    Compact,
    Activity,
}

impl PresetName {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "default" => Some(Self::Default),
            "compact" => Some(Self::Compact),
            "activity" => Some(Self::Activity),
            _ => None,
        }
    }
}

/// UI localization language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
pub enum Language {
    #[default]
    #[serde(rename = "en", alias = "EN", alias = "en-US")]
    En,
    #[serde(rename = "zh-Hans", alias = "zh-hans", alias = "zh-CN", alias = "zh")]
    ZhHans,
    #[serde(
        rename = "zh-Hant",
        alias = "zh-hant",
        alias = "zh-TW",
        alias = "zh-HK"
    )]
    ZhHant,
}

impl Language {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" => Some(Self::En),
            "zh-hans" | "zh-cn" | "zh" => Some(Self::ZhHans),
            "zh-hant" | "zh-tw" | "zh-hk" => Some(Self::ZhHant),
            _ => None,
        }
    }
}

/// Narrow terminal overflow strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NarrowMode {
    #[default]
    Compact,
    Truncate,
    Wrap,
}

impl NarrowMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "compact" => Some(Self::Compact),
            "truncate" => Some(Self::Truncate),
            "wrap" => Some(Self::Wrap),
            _ => None,
        }
    }
}

/// Display format for model reasoning effort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "kebab-case")]
pub enum EffortFormat {
    /// Symbol + level text (e.g. `◕ xhigh`), default.
    #[default]
    #[serde(alias = "symbol_and_text", alias = "symbol-and-text", alias = "both")]
    Full,
    /// Symbol only (e.g. `◕`).
    Symbol,
    /// Level text only (e.g. `xhigh`).
    Text,
}

impl EffortFormat {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "full" | "symbol_and_text" | "symbol-and-text" | "both" => Some(Self::Full),
            "symbol" => Some(Self::Symbol),
            "text" => Some(Self::Text),
            _ => None,
        }
    }
}

/// Supported status line widget identifiers.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WidgetKind {
    Model,
    Project,
    Git,
    Context,
    Usage,
    Cost,
    Tools,
    Skills,
    Mcp,
    Agents,
    Tasks,
    Duration,
    Speed,
    SessionTokens,
    PromptCache,
    CacheHitRate,
    Memory,
    Environment,
    Auth,
    Version,
    SessionName,
    Extra,
    Custom,
    FlexSpacer,
}

impl WidgetKind {
    pub fn all() -> &'static [WidgetKind] {
        use WidgetKind::*;
        &[
            Model,
            Project,
            Git,
            Context,
            Usage,
            Cost,
            Tools,
            Skills,
            Mcp,
            Agents,
            Tasks,
            Duration,
            Speed,
            SessionTokens,
            PromptCache,
            CacheHitRate,
            Memory,
            Environment,
            Auth,
            Version,
            SessionName,
            Extra,
            Custom,
            FlexSpacer,
        ]
    }
}

/// Detailed widget object configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WidgetConfig {
    #[serde(rename = "type", alias = "kind", alias = "widget")]
    pub kind: WidgetKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<u16>,
}

/// Widget entry inside a line: either shorthand `"model"` or detailed `{ "type": "custom", ... }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WidgetSpec {
    Simple(WidgetKind),
    Detailed(WidgetConfig),
}

impl WidgetSpec {
    pub fn kind(&self) -> WidgetKind {
        match self {
            Self::Simple(k) => *k,
            Self::Detailed(cfg) => cfg.kind,
        }
    }

    pub fn detailed(&self) -> Option<&WidgetConfig> {
        match self {
            Self::Simple(_) => None,
            Self::Detailed(cfg) => Some(cfg),
        }
    }
}

/// A single rendered row consisting of an ordered list of widgets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct LineConfig {
    pub widgets: Vec<WidgetSpec>,
    #[serde(default = "default_true")]
    pub hide_if_empty: bool,
}

impl Default for LineConfig {
    fn default() -> Self {
        Self {
            widgets: Vec::new(),
            hide_if_empty: true,
        }
    }
}

/// Per-model token pricing configuration (USD per 1M tokens).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricingConfig {
    pub input_per_million: f64,
    pub output_per_million: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_per_million: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_per_million: Option<f64>,
}

impl ModelPricingConfig {
    pub fn validate(&self) -> Result<(), String> {
        validate_rate("inputPerMillion", self.input_per_million)?;
        validate_rate("outputPerMillion", self.output_per_million)?;
        if let Some(v) = self.cache_read_per_million {
            validate_rate("cacheReadPerMillion", v)?;
        }
        if let Some(v) = self.cache_write_per_million {
            validate_rate("cacheWritePerMillion", v)?;
        }
        Ok(())
    }
}

fn validate_rate(field: &str, v: f64) -> Result<(), String> {
    if !v.is_finite() || v < 0.0 || v > MAX_PRICE_PER_MILLION {
        return Err(format!(
            "{field} must be a finite number in 0.0..={MAX_PRICE_PER_MILLION}, got {v}"
        ));
    }
    Ok(())
}

/// Pricing overrides section in `agy-line.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PricingConfig {
    pub models: BTreeMap<String, ModelPricingConfig>,
}

/// Powerline appearance customization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct PowerlineConfig {
    pub capsule: bool,
    pub show_icons: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thin_separator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_separator: Option<String>,
}

impl Default for PowerlineConfig {
    fn default() -> Self {
        Self {
            capsule: false,
            show_icons: true,
            separator: None,
            thin_separator: None,
            right_separator: None,
        }
    }
}

/// Widget behavioral thresholds and external options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct WidgetOptions {
    #[serde(default = "default_true")]
    pub show_effort_level: bool,
    pub effort_format: EffortFormat,
    pub context_warn_pct: f64,
    pub context_critical_pct: f64,
    pub context_bar_width: usize,
    pub usage_warn_pct: f64,
    pub usage_critical_pct: f64,
    pub show_burn_rate: bool,
    pub max_usage_buckets: usize,
    pub git_show_dirty: bool,
    pub git_show_ahead_behind: bool,
    pub git_show_stash: bool,
    pub project_max_segments: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_cmd: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_values: BTreeMap<String, String>,
    /// Manual-only external usage read path (blocked from `config set` / `setup --set`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_usage_path: Option<String>,
    /// Manual-only external usage write path (blocked from `config set` / `setup --set`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_usage_write_path: Option<String>,
}

impl Default for WidgetOptions {
    fn default() -> Self {
        Self {
            show_effort_level: true,
            effort_format: EffortFormat::Full,
            context_warn_pct: 70.0,
            context_critical_pct: 88.0,
            context_bar_width: 8,
            usage_warn_pct: 75.0,
            usage_critical_pct: 90.0,
            show_burn_rate: true,
            max_usage_buckets: 2,
            git_show_dirty: true,
            git_show_ahead_behind: true,
            git_show_stash: true,
            project_max_segments: 2,
            extra_cmd: None,
            custom_values: BTreeMap::new(),
            external_usage_path: None,
            external_usage_write_path: None,
        }
    }
}

/// Top-level `agy-line.json` configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct AgyLineConfig {
    pub style: RenderStyle,
    pub theme: ThemeName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<PresetName>,
    pub language: Language,
    pub narrow_mode: NarrowMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<u16>,
    pub lines: Vec<LineConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, String>,
    pub powerline: PowerlineConfig,
    pub pricing: PricingConfig,
    pub widgets: WidgetOptions,
}

impl Default for AgyLineConfig {
    fn default() -> Self {
        Self::from_preset(PresetName::Default)
    }
}

impl AgyLineConfig {
    /// Generates a complete default configuration for the chosen preset.
    pub fn from_preset(preset: PresetName) -> Self {
        Self {
            style: RenderStyle::Powerline,
            theme: ThemeName::Default,
            preset: Some(preset),
            language: Language::En,
            narrow_mode: NarrowMode::Compact,
            max_width: None,
            lines: preset_lines(preset),
            colors: BTreeMap::new(),
            powerline: PowerlineConfig::default(),
            pricing: PricingConfig::default(),
            widgets: WidgetOptions::default(),
        }
    }
}

/// Builds the 2D `LineConfig` layout for a built-in preset.
pub fn preset_lines(preset: PresetName) -> Vec<LineConfig> {
    use WidgetKind::*;
    let line = |widgets: &[WidgetKind]| LineConfig {
        widgets: widgets.iter().copied().map(WidgetSpec::Simple).collect(),
        hide_if_empty: true,
    };
    match preset {
        PresetName::Default => vec![
            line(&[Model, Project, Git, FlexSpacer, Context, Usage, Cost]),
            line(&[
                Tools,
                Agents,
                Tasks,
                Duration,
                Memory,
                Environment,
                FlexSpacer,
                Version,
            ]),
        ],
        PresetName::Compact => vec![line(&[
            Model, Project, Git, FlexSpacer, Context, Usage, Cost,
        ])],
        PresetName::Activity => vec![
            line(&[Model, Project, Git, FlexSpacer, Context, Usage, Cost]),
            line(&[
                Tools,
                Skills,
                Mcp,
                Agents,
                Tasks,
                Duration,
                Speed,
                SessionTokens,
                CacheHitRate,
                Memory,
            ]),
        ],
    }
}

const fn default_true() -> bool {
    true
}

/// Keys that are strictly manual-only and rejected by automated patch commands.
pub const MANUAL_ONLY_KEYS: &[&str] = &["externalUsagePath", "externalUsageWritePath"];

/// Checks whether a JSON patch attempts to touch a `manualOnly` setting.
pub fn find_manual_only_key(value: &Value) -> Option<&'static str> {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                for &forbidden in MANUAL_ONLY_KEYS {
                    if k.eq_ignore_ascii_case(forbidden) {
                        return Some(forbidden);
                    }
                }
                if let Some(hit) = find_manual_only_key(v) {
                    return Some(hit);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(find_manual_only_key),
        _ => None,
    }
}

/// Severity of a config diagnostic finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticLevel {
    Warning,
    Error,
}

/// Single diagnostic produced during tolerant normalization or strict validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigDiagnostic {
    pub level: DiagnosticLevel,
    pub path: String,
    pub message: String,
}

/// Result of parsing and normalizing a raw `agy-line.json` string.
#[derive(Debug, Clone)]
pub struct ConfigInspectResult {
    pub config: AgyLineConfig,
    pub diagnostics: Vec<ConfigDiagnostic>,
}

/// Parses raw JSON into `AgyLineConfig` using per-field fallback so one invalid field
/// never invalidates the entire user configuration.
pub fn normalize_and_inspect(raw: &str) -> ConfigInspectResult {
    let mut diagnostics = Vec::new();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ConfigInspectResult {
            config: AgyLineConfig::default(),
            diagnostics,
        };
    }

    let root: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(err) => {
            diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Error,
                path: "$".to_string(),
                message: format!("invalid JSON: {err}"),
            });
            return ConfigInspectResult {
                config: AgyLineConfig::default(),
                diagnostics,
            };
        }
    };

    let Some(obj) = root.as_object() else {
        diagnostics.push(ConfigDiagnostic {
            level: DiagnosticLevel::Error,
            path: "$".to_string(),
            message: "root value must be a JSON object".to_string(),
        });
        return ConfigInspectResult {
            config: AgyLineConfig::default(),
            diagnostics,
        };
    };

    let known_root = [
        "style",
        "theme",
        "preset",
        "language",
        "narrowMode",
        "maxWidth",
        "lines",
        "colors",
        "powerline",
        "pricing",
        "widgets",
        "externalUsagePath",
        "externalUsageWritePath",
    ];
    for key in obj.keys() {
        if !known_root.contains(&key.as_str()) {
            diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: key.clone(),
                message: format!("unknown configuration key '{key}' ignored"),
            });
        }
    }

    let preset =
        obj.get("preset")
            .and_then(|v| match serde_json::from_value::<PresetName>(v.clone()) {
                Ok(p) => Some(p),
                Err(_) => {
                    diagnostics.push(ConfigDiagnostic {
                        level: DiagnosticLevel::Warning,
                        path: "preset".to_string(),
                        message: "invalid preset; using default".to_string(),
                    });
                    None
                }
            });

    let mut cfg = AgyLineConfig::from_preset(preset.unwrap_or(PresetName::Default));
    cfg.preset = preset;

    if let Some(v) = obj.get("style") {
        match serde_json::from_value::<RenderStyle>(v.clone()) {
            Ok(s) => cfg.style = s,
            Err(_) => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "style".to_string(),
                message: "invalid style; expected powerline | unicode | plain".to_string(),
            }),
        }
    }

    if let Some(v) = obj.get("theme") {
        match serde_json::from_value::<ThemeName>(v.clone()) {
            Ok(t) => cfg.theme = t,
            Err(_) => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "theme".to_string(),
                message: "invalid theme name; falling back to default".to_string(),
            }),
        }
    }

    if let Some(v) = obj.get("language") {
        match serde_json::from_value::<Language>(v.clone()) {
            Ok(l) => cfg.language = l,
            Err(_) => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "language".to_string(),
                message: "invalid language; expected en | zh-Hans | zh-Hant".to_string(),
            }),
        }
    }

    if let Some(v) = obj.get("narrowMode") {
        match serde_json::from_value::<NarrowMode>(v.clone()) {
            Ok(m) => cfg.narrow_mode = m,
            Err(_) => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "narrowMode".to_string(),
                message: "invalid narrowMode; expected compact | truncate | wrap".to_string(),
            }),
        }
    }

    if let Some(v) = obj.get("maxWidth")
        && !v.is_null()
    {
        match v.as_u64() {
            Some(w) if w > 0 => {
                if w > MAX_TERMINAL_WIDTH as u64 {
                    diagnostics.push(ConfigDiagnostic {
                        level: DiagnosticLevel::Warning,
                        path: "maxWidth".to_string(),
                        message: format!("maxWidth {w} clamped to {MAX_TERMINAL_WIDTH}"),
                    });
                    cfg.max_width = Some(MAX_TERMINAL_WIDTH);
                } else {
                    cfg.max_width = Some(w as u16);
                }
            }
            _ => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "maxWidth".to_string(),
                message: "invalid maxWidth; expected positive integer <= 1000".to_string(),
            }),
        }
    }

    if let Some(v) = obj.get("lines") {
        match serde_json::from_value::<Vec<LineConfig>>(v.clone()) {
            Ok(lines) if !lines.is_empty() => cfg.lines = lines,
            Ok(_) => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "lines".to_string(),
                message: "empty lines array; keeping preset layout".to_string(),
            }),
            Err(err) => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "lines".to_string(),
                message: format!("invalid lines layout ({err}); keeping preset layout"),
            }),
        }
    }

    if let Some(v) = obj.get("colors") {
        if let Some(map) = v.as_object() {
            for (slot, val) in map {
                if let Some(color_str) = val.as_str() {
                    if ColorSpec::parse(color_str).is_some() {
                        cfg.colors.insert(slot.clone(), color_str.to_string());
                    } else {
                        diagnostics.push(ConfigDiagnostic {
                            level: DiagnosticLevel::Warning,
                            path: format!("colors.{slot}"),
                            message: format!("invalid color '{color_str}' ignored"),
                        });
                    }
                } else {
                    diagnostics.push(ConfigDiagnostic {
                        level: DiagnosticLevel::Warning,
                        path: format!("colors.{slot}"),
                        message: "color value must be a string".to_string(),
                    });
                }
            }
        } else {
            diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "colors".to_string(),
                message: "colors must be an object".to_string(),
            });
        }
    }

    if let Some(v) = obj.get("powerline") {
        match serde_json::from_value::<PowerlineConfig>(v.clone()) {
            Ok(pl) => cfg.powerline = pl,
            Err(err) => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "powerline".to_string(),
                message: format!("invalid powerline section ({err}); using defaults"),
            }),
        }
    }

    if let Some(v) = obj.get("pricing") {
        if let Some(p_obj) = v.as_object()
            && let Some(models_val) = p_obj.get("models")
        {
            if let Some(models_map) = models_val.as_object() {
                for (name, rate_val) in models_map {
                    match serde_json::from_value::<ModelPricingConfig>(rate_val.clone()) {
                        Ok(rate) => match rate.validate() {
                            Ok(()) => {
                                cfg.pricing.models.insert(name.clone(), rate);
                            }
                            Err(msg) => diagnostics.push(ConfigDiagnostic {
                                level: DiagnosticLevel::Error,
                                path: format!("pricing.models.{name}"),
                                message: msg,
                            }),
                        },
                        Err(err) => diagnostics.push(ConfigDiagnostic {
                            level: DiagnosticLevel::Error,
                            path: format!("pricing.models.{name}"),
                            message: format!("invalid model pricing: {err}"),
                        }),
                    }
                }
            } else {
                diagnostics.push(ConfigDiagnostic {
                    level: DiagnosticLevel::Error,
                    path: "pricing.models".to_string(),
                    message: "pricing.models must be an object".to_string(),
                });
            }
        }
    }

    if let Some(v) = obj.get("widgets") {
        match serde_json::from_value::<WidgetOptions>(v.clone()) {
            Ok(w) => cfg.widgets = w,
            Err(err) => diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warning,
                path: "widgets".to_string(),
                message: format!("invalid widgets section ({err}); using defaults"),
            }),
        }
    }

    // Also accept top-level manualOnly aliases if present in hand-edited JSON.
    if cfg.widgets.external_usage_path.is_none()
        && let Some(p) = obj.get("externalUsagePath").and_then(|v| v.as_str())
    {
        cfg.widgets.external_usage_path = Some(p.to_string());
    }
    if cfg.widgets.external_usage_write_path.is_none()
        && let Some(p) = obj.get("externalUsageWritePath").and_then(|v| v.as_str())
    {
        cfg.widgets.external_usage_write_path = Some(p.to_string());
    }

    ConfigInspectResult {
        config: cfg,
        diagnostics,
    }
}

/// Validates a config instance strictly (for `config check` and pre-write validation).
pub fn validate_config(cfg: &AgyLineConfig) -> Vec<ConfigDiagnostic> {
    let mut diags = Vec::new();
    if let Some(w) = cfg.max_width
        && (w == 0 || w > MAX_TERMINAL_WIDTH)
    {
        diags.push(ConfigDiagnostic {
            level: DiagnosticLevel::Error,
            path: "maxWidth".to_string(),
            message: format!("maxWidth must be in 1..={MAX_TERMINAL_WIDTH}"),
        });
    }
    for (name, rate) in &cfg.pricing.models {
        if let Err(msg) = rate.validate() {
            diags.push(ConfigDiagnostic {
                level: DiagnosticLevel::Error,
                path: format!("pricing.models.{name}"),
                message: msg,
            });
        }
    }
    for (slot, val) in &cfg.colors {
        if ColorSpec::parse(val).is_none() {
            diags.push(ConfigDiagnostic {
                level: DiagnosticLevel::Error,
                path: format!("colors.{slot}"),
                message: format!("invalid color '{val}'"),
            });
        }
    }
    diags
}

/// Generates the JSON Schema for `AgyLineConfig`.
pub fn json_schema_string() -> String {
    let schema = schemars::schema_for!(AgyLineConfig);
    serde_json::to_string_pretty(&schema).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tolerant_parse_keeps_valid_fields_when_one_fails() {
        let raw = r#"{
            "style": "unicode",
            "theme": "invalid-theme-xyz",
            "pricing": {
                "models": {
                    "bad-model": { "inputPerMillion": -5.0, "outputPerMillion": 10.0 },
                    "good-model": { "inputPerMillion": 1.5, "outputPerMillion": 6.0 }
                }
            }
        }"#;
        let res = normalize_and_inspect(raw);
        assert_eq!(res.config.style, RenderStyle::Unicode);
        assert_eq!(res.config.theme, ThemeName::Default);
        assert!(res.config.pricing.models.contains_key("good-model"));
        assert!(!res.config.pricing.models.contains_key("bad-model"));
        assert!(res.diagnostics.len() >= 2);
    }

    #[test]
    fn detects_manual_only_patch_keys() {
        let patch = serde_json::json!({ "widgets": { "externalUsagePath": "/tmp/x" } });
        assert_eq!(find_manual_only_key(&patch), Some("externalUsagePath"));
        let top_patch = serde_json::json!({ "externalUsageWritePath": "/tmp/y" });
        assert_eq!(
            find_manual_only_key(&top_patch),
            Some("externalUsageWritePath")
        );
    }

    #[test]
    fn effort_format_defaults_and_parses_variants() {
        let def = AgyLineConfig::default();
        assert!(def.widgets.show_effort_level);
        assert_eq!(def.widgets.effort_format, EffortFormat::Full);

        let parsed = normalize_and_inspect(
            r#"{"widgets":{"showEffortLevel":false,"effortFormat":"symbol"}}"#,
        );
        assert!(parsed.diagnostics.is_empty());
        assert!(!parsed.config.widgets.show_effort_level);
        assert_eq!(parsed.config.widgets.effort_format, EffortFormat::Symbol);
        assert_eq!(EffortFormat::parse("both"), Some(EffortFormat::Full));
        assert_eq!(EffortFormat::parse("text"), Some(EffortFormat::Text));
    }
}
