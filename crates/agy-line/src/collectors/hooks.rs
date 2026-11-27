//! Lifecycle hooks JSON generator (`agy-line hooks`), event consumer (`agy-line hook <Event>`),
//! and incremental `closed_until_step` tool scanner.
//!
//! Security guarantee: never persists user prompts, tool arguments, or emails to disk.

use crate::platform::{AgyPaths, HOOK_GROUP_NAME, format_status_line_command};
use crate::runtime::io::{atomic_write_bytes, now_epoch_ms, read_bounded_file};
use agy_line_core::sanitize::sanitize_single_line;
use agy_line_core::state::{HookContext, RawPayload};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HookStepRecord {
    step_idx: u64,
    tool_name: String,
    status: String,
    updated_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct HookSessionMeta {
    closed_until_step: u64,
    completed_tools: u64,
    failed_tools: u64,
    skills_invoked: Vec<String>,
}

/// Generates `"agy-line"` namespace hook configuration compatible with `agy`'s `hooks.json`.
pub fn generate_hooks_json(exe_path: &Path) -> Result<Value, String> {
    let base_cmd = format_status_line_command(exe_path)?;
    let hook_cmd = |event: &str| -> String { format!("{base_cmd} hook {event}") };

    Ok(json!({
        HOOK_GROUP_NAME: {
            "enabled": true,
            "SessionStart": [
                { "type": "command", "command": hook_cmd("SessionStart"), "timeout": 5 }
            ],
            "PreInvocation": [
                { "type": "command", "command": hook_cmd("PreInvocation"), "timeout": 5 }
            ],
            "PostInvocation": [
                { "type": "command", "command": hook_cmd("PostInvocation"), "timeout": 5 }
            ],
            "PreToolUse": [
                {
                    "matcher": "*",
                    "hooks": [
                        { "type": "command", "command": hook_cmd("PreToolUse"), "timeout": 5 }
                    ]
                }
            ],
            "PostToolUse": [
                {
                    "matcher": "*",
                    "hooks": [
                        { "type": "command", "command": hook_cmd("PostToolUse"), "timeout": 5 }
                    ]
                }
            ]
        }
    }))
}

/// Handles a single hook invocation from `agy` and returns the JSON response to print on stdout.
/// `PreToolUse` ALWAYS returns `{"decision":"allow"}`.
pub fn handle_hook_event(event: &str, stdin_bytes: &[u8], paths: &AgyPaths) -> Value {
    let allow_response = if event.eq_ignore_ascii_case("PreToolUse") {
        json!({ "decision": "allow" })
    } else {
        json!({})
    };

    let Ok(payload) = serde_json::from_slice::<Value>(stdin_bytes) else {
        return allow_response;
    };
    let Some(conv_id) = payload
        .get("conversationId")
        .and_then(Value::as_str)
        .and_then(|s| uuid::Uuid::parse_str(s.trim()).ok())
        .map(|u| u.to_string())
    else {
        return allow_response;
    };

    let hook_dir = paths.data_dir.join("hooks").join(&conv_id);
    let tools_dir = hook_dir.join("tools");
    let meta_path = hook_dir.join("meta.json");

    if event.eq_ignore_ascii_case("PreToolUse") || event.eq_ignore_ascii_case("PostToolUse") {
        let step_idx = payload.get("stepIdx").and_then(Value::as_u64).unwrap_or(0);
        let raw_tool_name = payload
            .get("toolCall")
            .and_then(|tc| tc.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("tool");
        let tool_name = sanitize_single_line(raw_tool_name);

        let status = if event.eq_ignore_ascii_case("PreToolUse") {
            "running"
        } else if payload
            .get("error")
            .and_then(Value::as_str)
            .is_some_and(|e| !e.is_empty())
        {
            "failed"
        } else {
            "completed"
        };

        let record = HookStepRecord {
            step_idx,
            tool_name,
            status: status.to_string(),
            updated_ms: now_epoch_ms(),
        };
        let step_path = tools_dir.join(format!("step_{step_idx:06}.json"));
        if let Ok(bytes) = serde_json::to_vec(&record) {
            let _ = atomic_write_bytes(&step_path, &bytes);
        }
    } else if event.eq_ignore_ascii_case("SessionStart") && !meta_path.exists() {
        let meta = HookSessionMeta::default();
        if let Ok(bytes) = serde_json::to_vec(&meta) {
            let _ = atomic_write_bytes(&meta_path, &bytes);
        }
    }

    allow_response
}

/// Collects hook tool metrics incrementally using `closed_until_step` cursor.
pub fn collect_hooks(raw: &RawPayload, paths: &AgyPaths) -> Option<HookContext> {
    let conv_id = raw
        .primary_id()
        .and_then(|s| uuid::Uuid::parse_str(s.trim()).ok())
        .map(|u| u.to_string())?;
    let hook_dir = paths.data_dir.join("hooks").join(&conv_id);
    let tools_dir = hook_dir.join("tools");
    if !hook_dir.exists() {
        return None;
    }

    let meta_path = hook_dir.join("meta.json");
    let mut meta = read_bounded_file(&meta_path, 256 * 1024)
        .ok()
        .and_then(|(b, _)| serde_json::from_slice::<HookSessionMeta>(&b).ok())
        .unwrap_or_default();

    let mut running_tools = Vec::new();
    let mut pending_steps: Vec<HookStepRecord> = Vec::new();

    if let Ok(entries) = fs::read_dir(&tools_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(name_str) = fname.to_str() else {
                continue;
            };
            let Some(idx) = name_str
                .strip_prefix("step_")
                .and_then(|s| s.strip_suffix(".json"))
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };
            if idx <= meta.closed_until_step {
                continue;
            }
            if let Ok((bytes, _)) = read_bounded_file(&entry.path(), 32 * 1024)
                && let Ok(rec) = serde_json::from_slice::<HookStepRecord>(&bytes)
            {
                pending_steps.push(rec);
            }
        }
    }

    pending_steps.sort_by_key(|r| r.step_idx);

    let mut newly_closed_until = meta.closed_until_step;
    let mut hit_open = false;
    let mut temp_completed = 0u64;
    let mut temp_failed = 0u64;
    let mut skills: BTreeSet<String> = meta.skills_invoked.iter().cloned().collect();

    for rec in &pending_steps {
        if rec.tool_name == "activate_skill" || rec.tool_name.contains("skill") {
            skills.insert(rec.tool_name.clone());
        }
        match rec.status.as_str() {
            "completed" => {
                if !hit_open && rec.step_idx == newly_closed_until + 1 {
                    newly_closed_until = rec.step_idx;
                    meta.completed_tools += 1;
                } else {
                    temp_completed += 1;
                }
            }
            "failed" => {
                if !hit_open && rec.step_idx == newly_closed_until + 1 {
                    newly_closed_until = rec.step_idx;
                    meta.failed_tools += 1;
                } else {
                    temp_failed += 1;
                }
            }
            _ => {
                hit_open = true;
                running_tools.push(rec.tool_name.clone());
            }
        }
    }

    if newly_closed_until > meta.closed_until_step || skills.len() != meta.skills_invoked.len() {
        meta.closed_until_step = newly_closed_until;
        meta.skills_invoked = skills.iter().cloned().collect();
        if let Ok(bytes) = serde_json::to_vec(&meta) {
            let _ = atomic_write_bytes(&meta_path, &bytes);
        }
    }

    Some(HookContext {
        running_tools,
        completed_tools: meta.completed_tools + temp_completed,
        failed_tools: meta.failed_tools + temp_failed,
        skills_invoked: meta.skills_invoked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_tool_use_always_allows_and_never_logs_args() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AgyPaths::from_home(dir.path().to_path_buf());
        let cid = "7c029633-5853-4de8-9796-87f8332bbd85";
        let stdin = format!(
            r#"{{
            "conversationId": "{cid}",
            "stepIdx": 1,
            "lastUserInput": "SUPER_SECRET_USER_PROMPT",
            "toolCall": {{ "id": "t1", "name": "run_command", "args": {{ "CommandLine": "SECRET_CMD_ARG" }} }}
        }}"#
        );
        let resp = handle_hook_event("PreToolUse", stdin.as_bytes(), &paths);
        assert_eq!(resp, json!({ "decision": "allow" }));

        let post = format!(
            r#"{{
            "conversationId": "{cid}",
            "stepIdx": 1,
            "toolCall": {{ "id": "t1", "name": "run_command", "args": {{ "CommandLine": "SECRET_CMD_ARG" }} }}
        }}"#
        );
        let post_resp = handle_hook_event("PostToolUse", post.as_bytes(), &paths);
        assert_eq!(post_resp, json!({}));

        let step_file = paths
            .data_dir
            .join("hooks")
            .join(cid)
            .join("tools")
            .join("step_000001.json");
        let content = std::fs::read_to_string(step_file).unwrap();
        assert!(!content.contains("SUPER_SECRET_USER_PROMPT"));
        assert!(!content.contains("SECRET_CMD_ARG"));
    }
}
