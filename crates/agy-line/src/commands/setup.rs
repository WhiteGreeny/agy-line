//! Atomic `settings.json` statusLine installer/uninstaller with self-healing locks,
//! third-party statusLine protection (including `agy-hud`), and lossless backup restoration.

use crate::commands::config_cmd::{apply_config_patch, cmd_init};
use crate::platform::{AgyPaths, format_status_line_command, is_managed_status_line_command};
use crate::runtime::io::{LockGuard, atomic_write_bytes, now_epoch_ms, read_bounded_file};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct SetupOptions {
    pub dry_run: bool,
    pub yes: bool,
    pub replace: bool,
    pub configure_only: bool,
    pub preset: Option<String>,
    pub set_patch: Option<String>,
    pub json_output: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsBackup {
    backed_up_at_ms: i64,
    had_status_line: bool,
    previous_status_line: Option<Value>,
}

/// Resolves the canonical executable path without Windows `\\?\` verbatim prefixes.
pub fn current_exe_clean() -> Result<PathBuf, String> {
    let exe =
        std::env::current_exe().map_err(|e| format!("unable to locate current executable: {e}"))?;
    let canon = fs::canonicalize(&exe).unwrap_or(exe);
    Ok(strip_windows_verbatim_prefix(canon))
}

fn strip_windows_verbatim_prefix(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(s) = p.to_str()
            && let Some(stripped) = s.strip_prefix(r"\\?\")
            && stripped.chars().nth(1) == Some(':')
        {
            return PathBuf::from(stripped);
        }
    }
    p
}

fn read_settings_object(path: &Path) -> Result<Map<String, Value>, String> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let (bytes, _) = read_bounded_file(path, 2 * 1024 * 1024)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let val: Value = serde_json::from_str(&text)
        .map_err(|e| format!("invalid JSON in {}: {e}", path.display()))?;
    match val {
        Value::Object(map) => Ok(map),
        _ => Err(format!("{} root must be a JSON object", path.display())),
    }
}

fn status_line_is_managed(sl: &Value) -> bool {
    sl.get("command")
        .and_then(Value::as_str)
        .is_some_and(is_managed_status_line_command)
}

fn confirm_replace_interactive(existing_cmd: &str) -> bool {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return false;
    }
    eprint!(
        "Existing third-party statusLine detected ({existing_cmd}). Backup and replace? [y/N]: "
    );
    let _ = io::stderr().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

pub fn run_setup(paths: &AgyPaths, opts: &SetupOptions) -> Result<(), String> {
    if let Some(ref preset) = opts.preset
        && !opts.dry_run
    {
        cmd_init(paths, Some(preset))?;
    }
    if let Some(ref patch) = opts.set_patch {
        if opts.dry_run {
            // Validate manualOnly before dry-run success.
            let val: Value = serde_json::from_str(patch)
                .map_err(|e| format!("invalid --set JSON patch: {e}"))?;
            if let Some(k) = agy_line_core::find_manual_only_key(&val) {
                return Err(format!("refusing to modify manualOnly setting '{k}'"));
            }
        } else {
            apply_config_patch(paths, patch)?;
        }
    } else if !paths.config_path.exists() && !opts.dry_run {
        let _ = cmd_init(paths, None);
    }

    if opts.configure_only {
        if opts.json_output {
            println!(
                "{}",
                json!({ "status": "configured", "settingsModified": false })
            );
        } else {
            println!("Configuration updated (settings.json untouched due to --configure-only).");
        }
        return Ok(());
    }

    let exe = current_exe_clean()?;
    let cmd_str = format_status_line_command(&exe)?;

    let _lock = LockGuard::acquire(&paths.settings_lock_path, Duration::from_secs(5))
        .map_err(|e| format!("failed to acquire settings lock: {e}"))?;

    let mut settings = read_settings_object(&paths.settings_path)?;
    let existing = settings.get("statusLine").cloned();

    let mut action = "installed";
    if let Some(ref sl) = existing
        && !sl.is_null()
    {
        if status_line_is_managed(sl) {
            action = "updated";
        } else {
            let existing_cmd = sl
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("<custom>");
            let allowed = if opts.replace {
                true
            } else if opts.yes || !io::stdin().is_terminal() {
                false
            } else {
                confirm_replace_interactive(existing_cmd)
            };

            if !allowed {
                return Err(format!(
                    "existing non-agy-line statusLine detected ({existing_cmd}); re-run with --replace to backup and replace"
                ));
            }
            action = "replaced";
        }
    }

    let new_status_line = json!({
        "type": "command",
        "command": cmd_str,
        "enabled": true,
        "padding": 0,
        "stack_with_default": false
    });

    if opts.dry_run {
        if opts.json_output {
            println!(
                "{}",
                json!({
                    "dryRun": true,
                    "action": action,
                    "settingsPath": paths.settings_path,
                    "backupPath": paths.settings_backup_path,
                    "statusLine": new_status_line,
                })
            );
        } else {
            println!(
                "[dry-run] Would {action} statusLine in {} -> {}",
                paths.settings_path.display(),
                cmd_str
            );
        }
        return Ok(());
    }

    // Write backup only when installing over absent/third-party (don't clobber existing backup during idempotent update).
    if action != "updated" && !paths.settings_backup_path.exists() {
        let backup = SettingsBackup {
            backed_up_at_ms: now_epoch_ms(),
            had_status_line: existing.as_ref().is_some_and(|v| !v.is_null()),
            previous_status_line: existing,
        };
        let b_bytes = serde_json::to_vec_pretty(&backup)
            .map_err(|e| format!("failed to serialize backup: {e}"))?;
        atomic_write_bytes(&paths.settings_backup_path, &b_bytes)
            .map_err(|e| format!("failed to write settings backup: {e}"))?;
    }

    settings.insert("statusLine".to_string(), new_status_line.clone());
    let out_bytes = serde_json::to_vec_pretty(&Value::Object(settings))
        .map_err(|e| format!("failed to serialize settings.json: {e}"))?;
    atomic_write_bytes(&paths.settings_path, &out_bytes)
        .map_err(|e| format!("failed to write {}: {e}", paths.settings_path.display()))?;

    if opts.json_output {
        println!(
            "{}",
            json!({
                "status": action,
                "settingsPath": paths.settings_path,
                "backupPath": paths.settings_backup_path,
                "statusLine": new_status_line,
            })
        );
    } else {
        println!(
            "Successfully {action} agy-line statusLine in {}",
            paths.settings_path.display()
        );
    }

    Ok(())
}

pub fn run_uninstall(paths: &AgyPaths, force: bool, json_output: bool) -> Result<(), String> {
    if !paths.settings_path.exists() {
        if json_output {
            println!("{}", json!({ "status": "not_installed" }));
        } else {
            println!("No settings.json found; nothing to uninstall.");
        }
        return Ok(());
    }

    let _lock = LockGuard::acquire(&paths.settings_lock_path, Duration::from_secs(5))
        .map_err(|e| format!("failed to acquire settings lock: {e}"))?;

    let mut settings = read_settings_object(&paths.settings_path)?;
    if let Some(sl) = settings.get("statusLine")
        && !sl.is_null()
        && !status_line_is_managed(sl)
        && !force
    {
        return Err(
            "current statusLine is not managed by agy-line; pass --force to remove anyway"
                .to_string(),
        );
    }

    let mut restored_previous = false;
    if paths.settings_backup_path.exists() {
        let (b_bytes, _) = read_bounded_file(&paths.settings_backup_path, 2 * 1024 * 1024)
            .map_err(|e| format!("failed to read backup file: {e}"))?;
        let backup: SettingsBackup =
            serde_json::from_slice(&b_bytes).map_err(|e| format!("corrupt backup file: {e}"))?;
        if backup.had_status_line {
            if let Some(prev) = backup.previous_status_line {
                settings.insert("statusLine".to_string(), prev);
                restored_previous = true;
            } else {
                settings.remove("statusLine");
            }
        } else {
            settings.remove("statusLine");
        }
    } else {
        settings.remove("statusLine");
    }

    let out_bytes = serde_json::to_vec_pretty(&Value::Object(settings))
        .map_err(|e| format!("failed to serialize settings.json: {e}"))?;
    atomic_write_bytes(&paths.settings_path, &out_bytes)
        .map_err(|e| format!("failed to update settings.json: {e}"))?;

    if paths.settings_backup_path.exists() {
        let _ = fs::remove_file(&paths.settings_backup_path);
    }

    if json_output {
        println!(
            "{}",
            json!({
                "status": "uninstalled",
                "restoredPrevious": restored_previous,
                "settingsPath": paths.settings_path,
            })
        );
    } else if restored_previous {
        println!(
            "Uninstalled agy-line and restored previous statusLine in {}",
            paths.settings_path.display()
        );
    } else {
        println!(
            "Uninstalled agy-line statusLine from {}",
            paths.settings_path.display()
        );
    }

    Ok(())
}
