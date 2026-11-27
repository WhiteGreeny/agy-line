//! Tolerant `stdin` JSON payload deserialization and normalized `HudState` construction.

use crate::config::AgyLineConfig;
use crate::pricing::{estimate_cost_usd, normalize_model_key, resolve_pricing};
use crate::sanitize::{redact_email, sanitize_single_line};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// Maximum workspace `added_dirs` entries retained from stdin payload.
pub const MAX_ADDED_DIRS: usize = 5;

fn deserialize_opt_u16_flex<'de, D>(deserializer: D) -> Result<Option<u16>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    let Some(v) = val else {
        return Ok(None);
    };
    if let Some(u) = v.as_u64() {
        return Ok(Some(u.min(u16::MAX as u64) as u16));
    }
    if let Some(f) = v.as_f64()
        && f.is_finite()
        && f >= 0.0
    {
        return Ok(Some((f.round() as u64).min(u16::MAX as u64) as u16));
    }
    Ok(None)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawWorkspace {
    pub current_dir: Option<String>,
    pub project_dir: Option<String>,
    pub added_dirs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawVcs {
    #[serde(rename = "type")]
    pub vcs_type: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawModel {
    pub id: Option<String>,
    pub display_name: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawAgent {
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawSandbox {
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawCurrentUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_input_tokens: Option<u64>,
    pub cache_creation_input_tokens: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawContextWindow {
    pub used_percentage: Option<f64>,
    pub remaining_percentage: Option<f64>,
    pub context_window_size: Option<u64>,
    pub total_input_tokens: Option<u64>,
    pub total_output_tokens: Option<u64>,
    pub current_usage: Option<RawCurrentUsage>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawCost {
    pub total_usd: Option<f64>,
    pub estimated: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawQuotaBucket {
    pub remaining_fraction: Option<f64>,
    pub remaining_amount: Option<f64>,
    pub reset_time: Option<String>,
    pub reset_in_seconds: Option<i64>,
    pub disabled: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawSubagent {
    pub name: Option<String>,
    pub model: Option<String>,
    pub role: Option<String>,
    pub status: Option<String>,
    pub effort: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

/// Complete tolerant representation of `agy` statusLine stdin JSON.
/// Never uses `deny_unknown_fields` and marks every field optional.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawPayload {
    pub conversation_id: Option<String>,
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    pub transcript_path: Option<String>,
    pub workspace: Option<RawWorkspace>,
    #[serde(deserialize_with = "deserialize_opt_u16_flex")]
    pub terminal_width: Option<u16>,
    pub version: Option<String>,
    pub conversation_title: Option<String>,
    pub vcs: Option<RawVcs>,
    pub model: Option<RawModel>,
    pub agent: Option<RawAgent>,
    pub agent_state: Option<String>,
    pub cycle_mode: Option<String>,
    pub mode: Option<String>,
    pub agent_mode: Option<String>,
    pub sandbox: Option<RawSandbox>,
    pub context_window: Option<RawContextWindow>,
    pub cost: Option<RawCost>,
    pub quota: Option<BTreeMap<String, RawQuotaBucket>>,
    pub subagents: Option<Vec<RawSubagent>>,
    pub plan_tier: Option<String>,
    pub email: Option<String>,
    pub task_count: Option<u64>,
    pub artifact_count: Option<u64>,
}

impl RawPayload {
    /// Parses stdin JSON tolerantly; empty or malformed input yields `RawPayload::default()`.
    pub fn parse_tolerant(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        serde_json::from_str(trimmed).unwrap_or_default()
    }

    /// Returns a redacted clone safe for saving as `last-frame.json` or diagnostic bundles.
    pub fn redacted(&self) -> Self {
        let mut cloned = self.clone();
        cloned.email = cloned.email.as_deref().map(redact_email);
        if let Some(title) = cloned.conversation_title.as_deref() {
            let clean = sanitize_single_line(title);
            cloned.conversation_title = Some(if clean.chars().count() > 24 {
                format!("{}...", clean.chars().take(24).collect::<String>())
            } else {
                clean
            });
        }
        cloned
    }

    /// Primary session UUID (`conversation_id` preferred over `session_id`).
    pub fn primary_id(&self) -> Option<&str> {
        self.conversation_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.session_id.as_deref().filter(|s| !s.trim().is_empty()))
    }
}

/// VCS status collected by host probe.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VcsContext {
    pub kind: String,
    pub branch: String,
    pub dirty_count: usize,
    pub staged_count: usize,
    pub ahead: usize,
    pub behind: usize,
    pub stash_count: usize,
}

/// Transcript incremental statistics collected by host probe.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TranscriptContext {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub tool_calls_total: u64,
    pub active_tools: Vec<String>,
    pub completed_tools: u64,
    pub user_turns: u64,
    pub first_timestamp_ms: Option<i64>,
    pub last_timestamp_ms: Option<i64>,
    pub latest_model: Option<String>,
}

/// Hook incremental tool execution stats.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HookContext {
    pub running_tools: Vec<String>,
    pub completed_tools: u64,
    pub failed_tools: u64,
    pub skills_invoked: Vec<String>,
}

/// Rolling cost totals from `cost/summary.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CostSummaryContext {
    pub today_usd: f64,
    pub week_usd: f64,
}

/// Host memory metrics collected via `sysinfo`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemoryContext {
    pub used_bytes: u64,
    pub total_bytes: u64,
}

/// Workspace configuration counts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkspaceEnvContext {
    pub skills_count: usize,
    pub rules_count: usize,
    pub mcp_count: usize,
}

/// Aggregated host collector context passed into `agy-line-core`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CollectedContext {
    pub now_ms: i64,
    pub vcs: Option<VcsContext>,
    pub transcript: Option<TranscriptContext>,
    pub hooks: Option<HookContext>,
    pub cost_summary: Option<CostSummaryContext>,
    pub external_quota: Option<BTreeMap<String, RawQuotaBucket>>,
    pub memory: Option<MemoryContext>,
    pub env: Option<WorkspaceEnvContext>,
    pub orchestrator_effort: Option<String>,
    pub extra_cmd_output: Option<String>,
}

/// Quota pool family derived from active model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelPool {
    Gemini,
    Argon,
    ThirdParty,
}

/// Normalized quota bucket ready for rendering and burn-rate analysis.
#[derive(Debug, Clone)]
pub struct QuotaBucketState {
    pub name: String,
    pub remaining_fraction: f64,
    pub used_fraction: f64,
    pub reset_in_seconds: Option<i64>,
    pub window_seconds: i64,
}

/// Normalized HUD view model computed purely from inputs.
#[derive(Debug, Clone)]
pub struct HudState {
    pub now_ms: i64,
    pub session_id: String,
    pub session_name: String,
    pub model_name: String,
    pub model_id: String,
    pub model_effort: Option<String>,
    pub model_pool: ModelPool,
    pub agent_name: Option<String>,
    pub agent_state: Option<String>,
    pub execution_mode: Option<String>,
    pub sandbox_enabled: bool,
    pub project_dir: String,
    pub added_dirs_count: usize,
    pub terminal_width: Option<u16>,
    pub version: Option<String>,
    pub plan_tier: Option<String>,
    pub redacted_email: Option<String>,
    pub context_used_pct: Option<f64>,
    pub context_tokens: u64,
    pub context_window_size: u64,
    pub session_input_tokens: u64,
    pub session_output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub session_cost_usd: Option<f64>,
    pub session_cost_estimated: bool,
    pub today_cost_usd: f64,
    pub week_cost_usd: f64,
    pub quota_buckets: Vec<QuotaBucketState>,
    pub vcs: Option<VcsContext>,
    pub running_subagents: usize,
    pub completed_subagents: usize,
    pub active_tools: Vec<String>,
    pub completed_tools: u64,
    pub failed_tools: u64,
    pub skills_count: usize,
    pub mcp_count: usize,
    pub rules_count: usize,
    pub task_count: u64,
    pub artifact_count: u64,
    pub duration_secs: Option<u64>,
    pub tokens_per_sec: Option<f64>,
    pub memory_used_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    pub extra_output: Option<String>,
}

impl HudState {
    pub fn from_inputs(raw: &RawPayload, ctx: &CollectedContext, cfg: &AgyLineConfig) -> Self {
        let now_ms = ctx.now_ms;
        let session_id = raw
            .primary_id()
            .map(sanitize_single_line)
            .unwrap_or_default();
        let session_name = raw
            .conversation_title
            .as_deref()
            .map(sanitize_single_line)
            .unwrap_or_default();

        let raw_model_id = raw
            .model
            .as_ref()
            .and_then(|m| m.id.as_deref())
            .map(sanitize_single_line)
            .or_else(|| {
                ctx.transcript
                    .as_ref()
                    .and_then(|t| t.latest_model.as_deref())
                    .map(sanitize_single_line)
            })
            .unwrap_or_default();

        let raw_model_display = raw
            .model
            .as_ref()
            .and_then(|m| m.display_name.as_deref())
            .map(sanitize_single_line)
            .unwrap_or_default();

        let (cleaned_display, extracted_effort) = split_trailing_effort(&raw_model_display);

        let model_name = if !cleaned_display.is_empty() {
            cleaned_display
        } else if !raw_model_display.is_empty() {
            raw_model_display.clone()
        } else if !raw_model_id.is_empty() {
            raw_model_id.clone()
        } else {
            "unknown".to_string()
        };

        let mut model_effort = raw
            .model
            .as_ref()
            .and_then(|m| m.effort.as_deref())
            .map(sanitize_single_line)
            .filter(|s| !s.is_empty())
            .map(|s| normalize_effort_label(&s));

        if model_effort.is_none()
            && is_orchestrator_model(&raw_model_id, &model_name)
            && let Some(ref fallback) = ctx.orchestrator_effort
        {
            let clean = sanitize_single_line(fallback);
            if !clean.is_empty() {
                model_effort = Some(normalize_effort_label(&clean));
            }
        }

        if model_effort.is_none() {
            model_effort = extracted_effort;
        }

        let model_pool = classify_pool(&raw_model_id, &model_name);

        let project_raw = raw
            .workspace
            .as_ref()
            .and_then(|w| w.current_dir.as_deref().or(w.project_dir.as_deref()))
            .or(raw.cwd.as_deref())
            .map(sanitize_single_line)
            .unwrap_or_default();
        let added_dirs_count = raw
            .workspace
            .as_ref()
            .and_then(|w| w.added_dirs.as_ref())
            .map(|d| d.len().min(MAX_ADDED_DIRS))
            .unwrap_or(0);

        let execution_mode = raw
            .cycle_mode
            .as_deref()
            .or(raw.mode.as_deref())
            .or(raw.agent_mode.as_deref())
            .map(sanitize_single_line)
            .filter(|s| !s.is_empty());

        let cw = raw.context_window.as_ref();
        let context_window_size = cw.and_then(|c| c.context_window_size).unwrap_or(0);

        let current_input = cw
            .and_then(|c| c.current_usage.as_ref())
            .and_then(|u| u.input_tokens)
            .unwrap_or(0);
        let current_cache_read = cw
            .and_then(|c| c.current_usage.as_ref())
            .and_then(|u| u.cache_read_input_tokens)
            .unwrap_or(0);
        let current_cache_write = cw
            .and_then(|c| c.current_usage.as_ref())
            .and_then(|u| u.cache_creation_input_tokens)
            .unwrap_or(0);

        let current_total = current_input
            .saturating_add(current_cache_read)
            .saturating_add(current_cache_write);

        let context_used_pct = cw
            .and_then(|c| {
                c.used_percentage
                    .filter(|p| p.is_finite() && *p >= 0.0)
                    .or_else(|| {
                        c.remaining_percentage
                            .filter(|p| p.is_finite())
                            .map(|rem| (100.0 - rem).clamp(0.0, 100.0))
                    })
            })
            .or_else(|| {
                if context_window_size > 0 && current_total > 0 {
                    Some(
                        ((current_total as f64 / context_window_size as f64) * 100.0)
                            .clamp(0.0, 100.0),
                    )
                } else {
                    None
                }
            });

        let transcript_in = ctx.transcript.as_ref().map(|t| t.input_tokens).unwrap_or(0);
        let transcript_out = ctx
            .transcript
            .as_ref()
            .map(|t| t.output_tokens)
            .unwrap_or(0);
        let transcript_cr = ctx
            .transcript
            .as_ref()
            .map(|t| t.cache_read_tokens)
            .unwrap_or(0);
        let transcript_cw = ctx
            .transcript
            .as_ref()
            .map(|t| t.cache_write_tokens)
            .unwrap_or(0);

        let session_input_tokens = cw
            .and_then(|c| c.total_input_tokens)
            .filter(|v| *v > 0)
            .unwrap_or(transcript_in.max(current_input));
        let session_output_tokens = cw
            .and_then(|c| c.total_output_tokens)
            .filter(|v| *v > 0)
            .unwrap_or(transcript_out);
        let cache_read_tokens = transcript_cr.max(current_cache_read);
        let cache_write_tokens = transcript_cw.max(current_cache_write);

        let (session_cost_usd, session_cost_estimated) = match raw.cost.as_ref() {
            Some(c) if c.total_usd.is_some_and(|v| v.is_finite() && v >= 0.0) => {
                (c.total_usd, c.estimated.unwrap_or(false))
            }
            _ => {
                if (session_input_tokens > 0 || session_output_tokens > 0 || cache_read_tokens > 0)
                    && let Some(rate) = resolve_pricing(
                        Some(&raw_model_id),
                        Some(&raw_model_display),
                        &cfg.pricing.models,
                        now_ms,
                    )
                {
                    let est = estimate_cost_usd(
                        &rate,
                        session_input_tokens,
                        session_output_tokens,
                        cache_read_tokens,
                        cache_write_tokens,
                    );
                    (Some(est), true)
                } else {
                    (None, false)
                }
            }
        };

        let merged_quota = raw.quota.as_ref().or(ctx.external_quota.as_ref());
        let quota_buckets = normalize_quota_buckets(merged_quota, model_pool, now_ms);

        let mut running_subagents = 0usize;
        let mut completed_subagents = 0usize;
        if let Some(subs) = &raw.subagents {
            for s in subs {
                match s.status.as_deref() {
                    Some("running") => running_subagents += 1,
                    Some("completed") => completed_subagents += 1,
                    _ => {}
                }
            }
        }

        let mut active_tools = Vec::new();
        let mut completed_tools = 0u64;
        let mut failed_tools = 0u64;
        if let Some(h) = &ctx.hooks {
            active_tools.extend(h.running_tools.iter().map(|s| sanitize_single_line(s)));
            completed_tools = h.completed_tools;
            failed_tools = h.failed_tools;
        } else if let Some(t) = &ctx.transcript {
            active_tools.extend(t.active_tools.iter().map(|s| sanitize_single_line(s)));
            completed_tools = t.completed_tools.max(t.tool_calls_total);
        }

        let duration_secs = ctx.transcript.as_ref().and_then(|t| {
            let start = t.first_timestamp_ms?;
            let end = t.last_timestamp_ms.unwrap_or(now_ms).max(start);
            Some(((end - start) / 1000) as u64)
        });

        let tokens_per_sec = duration_secs.and_then(|secs| {
            if secs > 0 && session_output_tokens > 0 {
                Some(session_output_tokens as f64 / secs as f64)
            } else {
                None
            }
        });

        let env = ctx.env.as_ref();
        let skills_count = env.map(|e| e.skills_count).unwrap_or(0)
            + ctx
                .hooks
                .as_ref()
                .map(|h| h.skills_invoked.len())
                .unwrap_or(0);

        Self {
            now_ms,
            session_id,
            session_name,
            model_name,
            model_id: raw_model_id,
            model_effort,
            model_pool,
            agent_name: raw
                .agent
                .as_ref()
                .and_then(|a| a.name.as_deref())
                .map(sanitize_single_line)
                .filter(|s| !s.is_empty()),
            agent_state: raw
                .agent_state
                .as_deref()
                .map(sanitize_single_line)
                .filter(|s| !s.is_empty()),
            execution_mode,
            sandbox_enabled: raw
                .sandbox
                .as_ref()
                .and_then(|s| s.enabled)
                .unwrap_or(false),
            project_dir: project_raw,
            added_dirs_count,
            terminal_width: raw.terminal_width,
            version: raw
                .version
                .as_deref()
                .map(sanitize_single_line)
                .filter(|s| !s.is_empty()),
            plan_tier: raw
                .plan_tier
                .as_deref()
                .map(sanitize_single_line)
                .filter(|s| !s.is_empty()),
            redacted_email: raw
                .email
                .as_deref()
                .map(redact_email)
                .filter(|s| !s.is_empty()),
            context_used_pct,
            context_tokens: current_total,
            context_window_size,
            session_input_tokens,
            session_output_tokens,
            cache_read_tokens,
            cache_write_tokens,
            session_cost_usd,
            session_cost_estimated,
            today_cost_usd: ctx
                .cost_summary
                .as_ref()
                .map(|c| c.today_usd)
                .unwrap_or(0.0),
            week_cost_usd: ctx.cost_summary.as_ref().map(|c| c.week_usd).unwrap_or(0.0),
            quota_buckets,
            vcs: ctx.vcs.clone(),
            running_subagents,
            completed_subagents,
            active_tools,
            completed_tools,
            failed_tools,
            skills_count,
            mcp_count: env.map(|e| e.mcp_count).unwrap_or(0),
            rules_count: env.map(|e| e.rules_count).unwrap_or(0),
            task_count: raw.task_count.unwrap_or(0),
            artifact_count: raw.artifact_count.unwrap_or(0),
            duration_secs,
            tokens_per_sec,
            memory_used_bytes: ctx.memory.as_ref().map(|m| m.used_bytes),
            memory_total_bytes: ctx.memory.as_ref().map(|m| m.total_bytes),
            extra_output: ctx
                .extra_cmd_output
                .as_deref()
                .map(sanitize_single_line)
                .filter(|s| !s.is_empty()),
        }
    }
}

/// Maps a known reasoning effort token/alias to its canonical lowercase form.
pub fn parse_known_effort(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" | "extra high" | "extra-high" | "extra_high" | "extra" => Some("xhigh"),
        "max" => Some("max"),
        _ => None,
    }
}

/// Normalizes known effort labels (e.g. `"Extra High"` -> `"xhigh"`) while keeping unknown non-empty values intact.
pub fn normalize_effort_label(raw: &str) -> String {
    let trimmed = raw.trim();
    parse_known_effort(trimmed)
        .map(str::to_string)
        .unwrap_or_else(|| trimmed.to_string())
}

/// Strips trailing known effort parentheses (e.g. `"(XHigh)"`, `"(Extra High)"`) from a model
/// display name and returns `(cleaned_name, extracted_effort)`.
/// Preserves non-effort suffixes such as `Orchestrator (Neon)` or `Claude Sonnet 4.5 (Thinking)`.
pub fn split_trailing_effort(name: &str) -> (String, Option<String>) {
    let mut current = name.trim().to_string();
    let mut extracted = None;
    loop {
        let trimmed = current.trim_end();
        if !trimmed.ends_with(')') {
            break;
        }
        let Some(idx) = trimmed.rfind('(') else {
            break;
        };
        let inner = trimmed[idx + 1..trimmed.len() - 1].trim();
        let Some(canonical) = parse_known_effort(inner) else {
            break;
        };
        let prefix = trimmed[..idx].trim_end();
        if prefix.is_empty() {
            break;
        }
        extracted.get_or_insert_with(|| canonical.to_string());
        current = prefix.to_string();
    }
    (current, extracted)
}

/// Checks if a model ID/display name starts with `orchestrator` word boundary.
pub fn is_orchestrator_model(model_id: &str, display_name: &str) -> bool {
    let check = |s: &str| {
        let lower = s.trim().to_ascii_lowercase();
        lower == "orchestrator"
            || lower.starts_with("orchestrator-")
            || lower.starts_with("orchestrator ")
            || lower.starts_with("orchestrator(")
            || lower.starts_with("models/orchestrator")
    };
    check(model_id) || check(display_name)
}

fn classify_pool(model_id: &str, display_name: &str) -> ModelPool {
    let key = normalize_model_key(if !model_id.is_empty() {
        model_id
    } else {
        display_name
    });
    if key.contains("argon") {
        ModelPool::Argon
    } else if key.starts_with("gemini") || key.is_empty() || key.starts_with("orchestrator") {
        ModelPool::Gemini
    } else {
        ModelPool::ThirdParty
    }
}

fn normalize_quota_buckets(
    raw: Option<&BTreeMap<String, RawQuotaBucket>>,
    pool: ModelPool,
    now_ms: i64,
) -> Vec<QuotaBucketState> {
    let Some(map) = raw else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, bucket) in map {
        if bucket.disabled == Some(true) {
            continue;
        }
        let reset_in_seconds = bucket.reset_in_seconds.or_else(|| {
            bucket.reset_time.as_deref().and_then(|iso| {
                DateTime::parse_from_rfc3339(iso)
                    .ok()
                    .map(|dt| (dt.with_timezone(&Utc).timestamp_millis() - now_ms) / 1000)
            })
        });
        // Skip clearly stale buckets that expired > 5 minutes ago without refresh.
        if let Some(rem_secs) = reset_in_seconds
            && rem_secs < -300
        {
            continue;
        }
        let Some(frac) = bucket.remaining_fraction.filter(|f| f.is_finite()) else {
            continue;
        };
        let remaining_fraction = frac.clamp(0.0, 1.0);
        let window_seconds = if name.contains("weekly") {
            604_800
        } else {
            18_000
        };
        out.push(QuotaBucketState {
            name: sanitize_single_line(name),
            remaining_fraction,
            used_fraction: (1.0 - remaining_fraction).clamp(0.0, 1.0),
            reset_in_seconds: reset_in_seconds.map(|s| s.max(0)),
            window_seconds,
        });
    }

    // Prioritize buckets belonging to the active model pool.
    out.sort_by_key(|b| {
        let priority = match pool {
            ModelPool::Argon => {
                if b.name.contains("argon") {
                    0
                } else {
                    1
                }
            }
            ModelPool::Gemini => {
                if b.name.starts_with("gemini-") && !b.name.contains("argon") {
                    0
                } else {
                    1
                }
            }
            ModelPool::ThirdParty => {
                if b.name.starts_with("3p-") {
                    0
                } else {
                    1
                }
            }
        };
        let window_order = if b.name.contains("5h") { 0 } else { 1 };
        (priority, window_order, b.name.clone())
    });

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_float_terminal_width_and_unknown_fields() {
        let json = r#"{
            "terminal_width": 132.0,
            "future_host_field": { "nested": true },
            "subagents": [
                { "name": "s1", "status": "running" },
                { "name": "s2", "status": "completed" },
                { "name": "s3", "status": "unknown_future_state" }
            ],
            "context_window": {
                "context_window_size": 1000000,
                "current_usage": {
                    "input_tokens": 120000,
                    "cache_read_input_tokens": 80000
                }
            }
        }"#;
        let payload = RawPayload::parse_tolerant(json);
        let state = HudState::from_inputs(
            &payload,
            &CollectedContext::default(),
            &AgyLineConfig::default(),
        );
        assert_eq!(state.terminal_width, Some(132));
        assert_eq!(state.running_subagents, 1);
        assert_eq!(state.completed_subagents, 1);
        assert!((state.context_used_pct.unwrap() - 20.0).abs() < 0.01);
    }

    #[test]
    fn deduplicates_trailing_effort_suffix_and_preserves_non_effort_parens() {
        let raw = RawPayload::parse_tolerant(
            r#"{
                "model": { "id": "gemini-4-hydrogen-xhigh", "display_name": "Gemini 4 Hydrogen (XHigh)", "effort": "xhigh" }
            }"#,
        );
        let state = HudState::from_inputs(
            &raw,
            &CollectedContext::default(),
            &AgyLineConfig::default(),
        );
        assert_eq!(state.model_name, "Gemini 4 Hydrogen");
        assert_eq!(state.model_effort.as_deref(), Some("xhigh"));

        let alias = RawPayload::parse_tolerant(
            r#"{
                "model": { "display_name": "Gemini 4 Neon (Extra High)" }
            }"#,
        );
        let alias_state = HudState::from_inputs(
            &alias,
            &CollectedContext::default(),
            &AgyLineConfig::default(),
        );
        assert_eq!(alias_state.model_name, "Gemini 4 Neon");
        assert_eq!(alias_state.model_effort.as_deref(), Some("xhigh"));

        let orch = RawPayload::parse_tolerant(
            r#"{
                "model": { "id": "orchestrator-neon", "display_name": "Orchestrator (Neon)" }
            }"#,
        );
        let orch_ctx = CollectedContext {
            orchestrator_effort: Some("Extra High".to_string()),
            ..Default::default()
        };
        let orch_state = HudState::from_inputs(&orch, &orch_ctx, &AgyLineConfig::default());
        assert_eq!(orch_state.model_name, "Orchestrator (Neon)");
        assert_eq!(orch_state.model_effort.as_deref(), Some("xhigh"));

        let thinking = RawPayload::parse_tolerant(
            r#"{
                "model": { "display_name": "Claude Sonnet 4.5 (Thinking)" }
            }"#,
        );
        let thinking_state = HudState::from_inputs(
            &thinking,
            &CollectedContext::default(),
            &AgyLineConfig::default(),
        );
        assert_eq!(thinking_state.model_name, "Claude Sonnet 4.5 (Thinking)");
        assert_eq!(thinking_state.model_effort, None);
    }
}
