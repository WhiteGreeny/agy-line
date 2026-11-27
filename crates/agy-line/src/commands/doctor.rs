//! Local diagnostics (`doctor`), redacted diagnostic report (`report`),
//! and sanitized `last-frame.json` persistence for `preview --last`.

use crate::commands::config_cmd::load_config;
use crate::commands::setup::current_exe_clean;
use crate::platform::{
    AgyPaths, ENV_ALLOW_EXTRA_CMD, ENV_DISABLE, env_flag_enabled, is_managed_status_line_command,
    is_no_color_env, resolve_exe_in_path,
};
use crate::runtime::io::{atomic_write_bytes, read_bounded_file};
use agy_line_core::RawPayload;
use serde_json::{Value, json};
use std::path::Path;

pub fn last_frame_path(paths: &AgyPaths) -> std::path::PathBuf {
    paths.data_dir.join("last-frame.json")
}

/// Persists a strictly redacted copy of the last stdin payload (redacting email and truncating title).
pub fn save_sanitized_last_frame(raw: &RawPayload, paths: &AgyPaths) {
    if raw.primary_id().is_none() && raw.model.is_none() && raw.cwd.is_none() {
        return;
    }
    let clean = raw.redacted();
    if let Ok(bytes) = serde_json::to_vec(&clean) {
        let _ = atomic_write_bytes(&last_frame_path(paths), &bytes);
    }
}

pub fn load_last_frame(paths: &AgyPaths) -> Option<RawPayload> {
    let (bytes, _) = read_bounded_file(&last_frame_path(paths), 512 * 1024).ok()?;
    serde_json::from_slice::<RawPayload>(&bytes).ok()
}

fn redact_home_path(p: &Path, home: &Path) -> String {
    let p_str = p.to_string_lossy().replace('\\', "/");
    let h_str = home.to_string_lossy().replace('\\', "/");
    let h_trimmed = h_str.trim_end_matches('/');
    if !h_trimmed.is_empty() && p_str.starts_with(h_trimmed) {
        format!("~{}", &p_str[h_trimmed.len()..])
    } else {
        p_str
    }
}

fn inspect_settings_status(paths: &AgyPaths) -> &'static str {
    let Ok((bytes, _)) = read_bounded_file(&paths.settings_path, 2 * 1024 * 1024) else {
        return "missing";
    };
    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
        return "invalid_json";
    };
    let Some(sl) = val.get("statusLine") else {
        return "not_configured";
    };
    if sl.is_null() {
        return "not_configured";
    }
    match sl.get("command").and_then(Value::as_str) {
        Some(cmd) if is_managed_status_line_command(cmd) => "managed_by_agy_line",
        Some(_) => "third_party",
        None => "invalid_entry",
    }
}

pub fn build_redacted_report(paths: &AgyPaths) -> Value {
    let inspect = load_config(paths);
    let settings_state = inspect_settings_status(paths);
    let git_found = resolve_exe_in_path("git").is_some();
    let jj_found = resolve_exe_in_path("jj").is_some();
    let exe = current_exe_clean()
        .map(|p| redact_home_path(&p, &paths.home_dir))
        .unwrap_or_else(|_| "unknown".to_string());

    let mut cfg_val = serde_json::to_value(&inspect.config).unwrap_or_else(|_| json!({}));
    if let Some(widgets) = cfg_val.get_mut("widgets").and_then(Value::as_object_mut) {
        if widgets.get("extraCmd").is_some_and(|v| !v.is_null()) {
            widgets.insert("extraCmd".to_string(), json!("<redacted>"));
        }
        if widgets.get("customValues").is_some() {
            widgets.insert("customValues".to_string(), json!("<redacted>"));
        }
    }

    let last_frame_summary = load_last_frame(paths).map(|f| {
        let red = f.redacted();
        json!({
            "hasModel": red.model.is_some(),
            "modelId": red.model.as_ref().and_then(|m| m.id.clone()),
            "terminalWidth": red.terminal_width,
            "hasQuota": red.quota.as_ref().is_some_and(|q| !q.is_empty()),
            "redactedEmail": red.email,
        })
    });

    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "executable": exe,
        "paths": {
            "config": redact_home_path(&paths.config_path, &paths.home_dir),
            "configExists": paths.config_path.exists(),
            "dataDir": redact_home_path(&paths.data_dir, &paths.home_dir),
            "dataDirExists": paths.data_dir.exists(),
            "settings": redact_home_path(&paths.settings_path, &paths.home_dir),
            "globalHooks": redact_home_path(&paths.global_hooks_path, &paths.home_dir),
            "globalHooksExists": paths.global_hooks_path.exists(),
            "skillInstalled": paths.skill_path.exists(),
        },
        "env": {
            "disabled": env_flag_enabled(ENV_DISABLE),
            "allowExtraCmd": env_flag_enabled(ENV_ALLOW_EXTRA_CMD),
            "noColor": is_no_color_env(),
        },
        "settingsStatusLine": settings_state,
        "tools": {
            "gitAvailable": git_found,
            "jjAvailable": jj_found,
        },
        "configDiagnostics": inspect.diagnostics,
        "config": cfg_val,
        "lastFrame": last_frame_summary,
    })
}

pub fn cmd_doctor(paths: &AgyPaths, json_output: bool) -> Result<(), String> {
    let report = build_redacted_report(paths);
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
        );
        return Ok(());
    }

    println!("agy-line doctor (v{})", env!("CARGO_PKG_VERSION"));
    println!(
        "  OS / Arch       : {} / {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!(
        "  Config path     : {} (exists: {})",
        paths.config_path.display(),
        paths.config_path.exists()
    );
    println!(
        "  Data directory  : {} (exists: {})",
        paths.data_dir.display(),
        paths.data_dir.exists()
    );
    println!(
        "  Settings status : {}",
        report["settingsStatusLine"].as_str().unwrap_or("unknown")
    );
    println!("  Skill installed : {}", paths.skill_path.exists());
    println!("  Git available   : {}", report["tools"]["gitAvailable"]);
    println!("  JJ available    : {}", report["tools"]["jjAvailable"]);
    println!("  NO_COLOR active : {}", is_no_color_env());
    println!(
        "  Config warnings : {}",
        report["configDiagnostics"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0)
    );
    Ok(())
}

pub fn cmd_report(paths: &AgyPaths) {
    let report = build_redacted_report(paths);
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
    );
}
