//! Zero-subprocess system memory probing (`sysinfo`), workspace config counting,
//! and read-only `orchestrator.planner` reasoning effort fallback.

use crate::platform::AgyPaths;
use crate::runtime::io::read_bounded_file;
use agy_line_core::state::{MemoryContext, RawPayload, WorkspaceEnvContext, is_orchestrator_model};
use serde_json::Value;
use std::fs;
use std::path::Path;
use sysinfo::{MemoryRefreshKind, RefreshKind, System};

/// Collects total & used host RAM natively via `sysinfo` without spawning external processes.
pub fn collect_memory() -> Option<MemoryContext> {
    let sys = System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::everything()),
    );
    let total = sys.total_memory();
    let used = sys.used_memory();
    if total == 0 {
        return None;
    }
    Some(MemoryContext {
        used_bytes: used,
        total_bytes: total,
    })
}

/// Counts skills, rules, and MCP server entries in workspace/global customization dirs.
pub fn collect_workspace_counts(cwd: &Path, paths: &AgyPaths) -> WorkspaceEnvContext {
    let mut ctx = WorkspaceEnvContext::default();

    let agents_dir = find_workspace_agents_dir(cwd);
    if let Some(ref dir) = agents_dir {
        ctx.skills_count += count_subdirs_with_file(&dir.join("skills"), "SKILL.md");
        ctx.rules_count += count_files_with_ext(&dir.join("rules"), "md");
        ctx.mcp_count += count_mcp_servers(&dir.join("mcp_config.json"));
    }

    let global_cfg = paths.home_dir.join(".gemini").join("config");
    ctx.skills_count += count_subdirs_with_file(&global_cfg.join("skills"), "SKILL.md");
    ctx.rules_count += count_files_with_ext(&global_cfg.join("rules"), "md");
    ctx.mcp_count += count_mcp_servers(&global_cfg.join("mcp_config.json"));

    ctx
}

fn find_workspace_agents_dir(start: &Path) -> Option<std::path::PathBuf> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        for name in [".agents", ".agent"] {
            let cand = dir.join(name);
            if cand.is_dir() {
                return Some(cand);
            }
        }
        if dir.join(".git").exists() {
            break;
        }
        cur = dir.parent();
    }
    None
}

fn count_subdirs_with_file(dir: &Path, file_name: &str) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| e.path().is_dir() && e.path().join(file_name).is_file())
        .count()
}

fn count_files_with_ext(dir: &Path, ext: &str) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            e.path().is_file()
                && e.path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(ext))
        })
        .count()
}

fn count_mcp_servers(path: &Path) -> usize {
    let Ok((bytes, _)) = read_bounded_file(path, 256 * 1024) else {
        return 0;
    };
    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
        return 0;
    };
    val.get("mcpServers")
        .and_then(Value::as_object)
        .map(|m| m.len())
        .unwrap_or(0)
}

/// Extracts trailing effort tag `(Low)` / `(Medium)` / `(High)` / `(Extra High)` / `(Max)`
/// from host `settings.json` `orchestrator.planner` when `model` is orchestrator and `effort` is absent.
pub fn collect_orchestrator_effort(raw: &RawPayload, paths: &AgyPaths) -> Option<String> {
    let model_id = raw
        .model
        .as_ref()
        .and_then(|m| m.id.as_deref())
        .unwrap_or("");
    let model_name = raw
        .model
        .as_ref()
        .and_then(|m| m.display_name.as_deref())
        .unwrap_or("");
    let has_effort = raw
        .model
        .as_ref()
        .and_then(|m| m.effort.as_deref())
        .is_some_and(|e| !e.trim().is_empty());

    if has_effort || !is_orchestrator_model(model_id, model_name) {
        return None;
    }

    let (bytes, _) = read_bounded_file(&paths.settings_path, 512 * 1024).ok()?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
    let planner = val
        .get("orchestrator")
        .and_then(|o| o.get("planner"))
        .and_then(Value::as_str)?;
    extract_trailing_effort(planner)
}

pub fn extract_trailing_effort(planner: &str) -> Option<String> {
    let trimmed = planner.trim();
    if !trimmed.ends_with(')') {
        return None;
    }
    let idx = trimmed.rfind('(')?;
    let inner = trimmed[idx + 1..trimmed.len() - 1].trim();
    match inner.to_ascii_lowercase().as_str() {
        "low" => Some("Low".to_string()),
        "medium" => Some("Medium".to_string()),
        "high" => Some("High".to_string()),
        "extra high" | "xhigh" => Some("Extra High".to_string()),
        "max" => Some("Max".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_orchestrator_planner_effort_suffix() {
        assert_eq!(
            extract_trailing_effort("Gemini 4 Hydrogen (Extra High)"),
            Some("Extra High".to_string())
        );
        assert_eq!(
            extract_trailing_effort("models/foo (High)"),
            Some("High".to_string())
        );
        assert_eq!(extract_trailing_effort("Gemini 4 (Beta)"), None);
    }
}
