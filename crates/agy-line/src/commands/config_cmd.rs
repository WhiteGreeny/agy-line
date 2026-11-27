//! Configuration commands (`init`, `show`, `check`, `path`, `set`, `undo`, `schema`)
//! plus shared config loading and manualOnly-protected JSON merging.

use crate::platform::AgyPaths;
use crate::runtime::io::{atomic_write_bytes, read_bounded_file};
use agy_line_core::{
    AgyLineConfig, ConfigDiagnostic, ConfigInspectResult, DiagnosticLevel, PresetName,
    find_manual_only_key, json_schema_string, normalize_and_inspect, validate_config,
};
use serde_json::Value;
use std::fs;

pub const MAX_CONFIG_BYTES: usize = 512 * 1024;

/// Loads `agy-line.json` tolerantly, returning default config when absent.
pub fn load_config(paths: &AgyPaths) -> ConfigInspectResult {
    match read_bounded_file(&paths.config_path, MAX_CONFIG_BYTES) {
        Ok((bytes, _)) => {
            let text = String::from_utf8_lossy(&bytes);
            normalize_and_inspect(&text)
        }
        Err(_) => ConfigInspectResult {
            config: AgyLineConfig::default(),
            diagnostics: Vec::new(),
        },
    }
}

/// Deep-merges `patch` JSON object into `target` object.
pub fn deep_merge_json(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(dst), Value::Object(src)) => {
            for (k, v) in src {
                if v.is_null() {
                    dst.remove(k);
                } else if let Some(existing) = dst.get_mut(k) {
                    deep_merge_json(existing, v);
                } else {
                    dst.insert(k.clone(), v.clone());
                }
            }
        }
        (dst, src) => *dst = src.clone(),
    }
}

/// Applies a JSON patch string to `agy-line.json`, enforcing `manualOnly` rules and writing undo history.
pub fn apply_config_patch(paths: &AgyPaths, patch_json: &str) -> Result<AgyLineConfig, String> {
    let patch: Value =
        serde_json::from_str(patch_json).map_err(|e| format!("invalid JSON patch: {e}"))?;
    if !patch.is_object() {
        return Err("config patch must be a JSON object".to_string());
    }
    if let Some(forbidden) = find_manual_only_key(&patch) {
        return Err(format!(
            "refusing to modify manualOnly setting '{forbidden}'; edit agy-line.json manually"
        ));
    }

    let prev_bytes = read_bounded_file(&paths.config_path, MAX_CONFIG_BYTES)
        .map(|(b, _)| b)
        .ok();

    let mut base_val: Value = match prev_bytes.as_deref() {
        Some(b) => serde_json::from_slice(b).unwrap_or_else(|_| {
            serde_json::to_value(AgyLineConfig::default())
                .unwrap_or(Value::Object(Default::default()))
        }),
        None => serde_json::to_value(AgyLineConfig::default())
            .map_err(|e| format!("failed to serialize defaults: {e}"))?,
    };

    deep_merge_json(&mut base_val, &patch);
    let candidate_raw = serde_json::to_string_pretty(&base_val)
        .map_err(|e| format!("failed to serialize merged config: {e}"))?;

    let inspect = normalize_and_inspect(&candidate_raw);
    let mut diags = inspect.diagnostics;
    diags.extend(validate_config(&inspect.config));
    if let Some(err) = diags.iter().find(|d| d.level == DiagnosticLevel::Error) {
        return Err(format!(
            "validation failed at '{}': {}",
            err.path, err.message
        ));
    }

    if let Some(prev) = prev_bytes {
        atomic_write_bytes(&paths.config_undo_path, &prev)
            .map_err(|e| format!("failed to write undo backup: {e}"))?;
    }

    // Preserve manualOnly fields from base_val while normalizing standard fields.
    let final_val = serde_json::to_string_pretty(&inspect.config)
        .map_err(|e| format!("failed to format config: {e}"))?;
    atomic_write_bytes(&paths.config_path, final_val.as_bytes())
        .map_err(|e| format!("failed to write config: {e}"))?;

    Ok(inspect.config)
}

pub fn save_config_with_undo(paths: &AgyPaths, cfg: &AgyLineConfig) -> Result<(), String> {
    let diags = validate_config(cfg);
    if let Some(err) = diags.iter().find(|d| d.level == DiagnosticLevel::Error) {
        return Err(format!(
            "validation failed at '{}': {}",
            err.path, err.message
        ));
    }
    if let Ok((prev, _)) = read_bounded_file(&paths.config_path, MAX_CONFIG_BYTES) {
        let _ = atomic_write_bytes(&paths.config_undo_path, &prev);
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("failed to serialize config: {e}"))?;
    atomic_write_bytes(&paths.config_path, json.as_bytes())
        .map_err(|e| format!("failed to write config: {e}"))
}

pub fn cmd_init(paths: &AgyPaths, preset: Option<&str>) -> Result<(), String> {
    let chosen = match preset {
        Some(p) => PresetName::parse(p).ok_or_else(|| format!("unknown preset '{p}'"))?,
        None => PresetName::Default,
    };
    let cfg = AgyLineConfig::from_preset(chosen);
    save_config_with_undo(paths, &cfg)?;
    println!("Initialized config at {}", paths.config_path.display());
    Ok(())
}

pub fn cmd_show(paths: &AgyPaths) -> Result<(), String> {
    let res = load_config(paths);
    let out = serde_json::to_string_pretty(&res.config)
        .map_err(|e| format!("failed to format config: {e}"))?;
    println!("{out}");
    Ok(())
}

pub fn cmd_path(paths: &AgyPaths) {
    println!("{}", paths.config_path.display());
}

pub fn cmd_check(paths: &AgyPaths) -> Result<(), String> {
    if !paths.config_path.exists() {
        println!(
            "No config file at {} (defaults are valid).",
            paths.config_path.display()
        );
        return Ok(());
    }
    let (bytes, _) = read_bounded_file(&paths.config_path, MAX_CONFIG_BYTES)
        .map_err(|e| format!("unable to read {}: {e}", paths.config_path.display()))?;
    let raw = String::from_utf8_lossy(&bytes);
    let inspect = normalize_and_inspect(&raw);
    let mut diags: Vec<ConfigDiagnostic> = inspect.diagnostics;
    diags.extend(validate_config(&inspect.config));

    if diags.is_empty() {
        println!("OK: {} is valid.", paths.config_path.display());
        return Ok(());
    }

    let mut has_error = false;
    for d in &diags {
        let tag = match d.level {
            DiagnosticLevel::Warning => "WARN",
            DiagnosticLevel::Error => {
                has_error = true;
                "ERR"
            }
        };
        eprintln!("[{tag}] {}: {}", d.path, d.message);
    }

    if has_error {
        Err("configuration validation failed".to_string())
    } else {
        Ok(())
    }
}

pub fn cmd_set(paths: &AgyPaths, patch_json: &str) -> Result<(), String> {
    apply_config_patch(paths, patch_json)?;
    println!("Updated config at {}", paths.config_path.display());
    Ok(())
}

pub fn cmd_undo(paths: &AgyPaths) -> Result<(), String> {
    let (undo_bytes, _) =
        read_bounded_file(&paths.config_undo_path, MAX_CONFIG_BYTES).map_err(|_| {
            format!(
                "no undo backup found at {}",
                paths.config_undo_path.display()
            )
        })?;
    atomic_write_bytes(&paths.config_path, &undo_bytes)
        .map_err(|e| format!("failed to restore config: {e}"))?;
    let _ = fs::remove_file(&paths.config_undo_path);
    println!("Restored config at {}", paths.config_path.display());
    Ok(())
}

pub fn cmd_schema() {
    println!("{}", json_schema_string());
}
