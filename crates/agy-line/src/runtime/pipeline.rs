//! Concurrent host data collector pipeline bounded by a 300ms global budget.

use crate::collectors::{cost, hooks, quota_sync, system, transcript, vcs};
use crate::platform::{AgyPaths, ENV_ALLOW_EXTRA_CMD, env_flag_enabled, resolve_exe_in_path};
use crate::runtime::cmd::run_command_with_timeout;
use crate::runtime::io::now_epoch_ms;
use agy_line_core::{AgyLineConfig, CollectedContext, RawPayload};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const GLOBAL_PIPELINE_BUDGET_MS: u64 = 300;
pub const EXTRA_CMD_TIMEOUT_MS: u64 = 200;

fn recv_with_budget<T>(rx: mpsc::Receiver<T>, deadline: Instant) -> Option<T> {
    let rem = deadline.saturating_duration_since(Instant::now());
    if rem.is_zero() {
        rx.try_recv().ok()
    } else {
        rx.recv_timeout(rem).ok()
    }
}

/// Runs all enabled collectors concurrently via `std::thread::scope` and degrades gracefully
/// if any probe fails or exceeds the global 300ms collection budget.
pub fn collect_all(
    raw: &RawPayload,
    cfg: &AgyLineConfig,
    paths: &AgyPaths,
    record_cost: bool,
) -> CollectedContext {
    let now_ms = now_epoch_ms();
    let cwd = raw
        .workspace
        .as_ref()
        .and_then(|w| w.current_dir.as_deref().or(w.project_dir.as_deref()))
        .or(raw.cwd.as_deref())
        .map(PathBuf::from);

    let mut ctx = CollectedContext {
        now_ms,
        ..Default::default()
    };

    let (tx_vcs, rx_vcs) = mpsc::channel();
    let (tx_tx, rx_tx) = mpsc::channel();
    let (tx_hooks, rx_hooks) = mpsc::channel();
    let (tx_cost, rx_cost) = mpsc::channel();
    let (tx_quota, rx_quota) = mpsc::channel();
    let (tx_sys, rx_sys) = mpsc::channel();
    let (tx_extra, rx_extra) = mpsc::channel();

    let deadline = Instant::now() + Duration::from_millis(GLOBAL_PIPELINE_BUDGET_MS);

    std::thread::scope(|s| {
        if let Some(dir) = cwd.as_deref() {
            s.spawn(move || {
                let res = vcs::collect_vcs(dir, &paths.data_dir, now_ms);
                let _ = tx_vcs.send(res);
            });
        }

        s.spawn(move || {
            let res = transcript::collect_transcript(raw, paths);
            let _ = tx_tx.send(res);
        });

        s.spawn(move || {
            let res = hooks::collect_hooks(raw, paths);
            let _ = tx_hooks.send(res);
        });

        s.spawn(move || {
            let res = cost::sync_and_read_summary(raw, paths, now_ms, record_cost);
            let _ = tx_cost.send(res);
        });

        s.spawn(move || {
            let res = quota_sync::sync_quota(raw, cfg, paths, now_ms);
            let _ = tx_quota.send(res);
        });

        let cwd_sys = cwd.as_deref();
        s.spawn(move || {
            let mem = system::collect_memory();
            let env = cwd_sys.map(|d| system::collect_workspace_counts(d, paths));
            let orch = system::collect_orchestrator_effort(raw, paths);
            let _ = tx_sys.send((mem, env, orch));
        });

        if env_flag_enabled(ENV_ALLOW_EXTRA_CMD)
            && let Some(cmd_str) = cfg.widgets.extra_cmd.as_deref()
            && !cmd_str.trim().is_empty()
        {
            let cwd_extra = cwd.as_deref();
            s.spawn(move || {
                let res = run_extra_cmd(cmd_str, cwd_extra);
                let _ = tx_extra.send(res);
            });
        }

        if let Some(v) = recv_with_budget(rx_sys, deadline) {
            ctx.memory = v.0;
            ctx.env = v.1;
            ctx.orchestrator_effort = v.2;
        }
        if let Some(v) = recv_with_budget(rx_cost, deadline) {
            ctx.cost_summary = v;
        }
        if let Some(v) = recv_with_budget(rx_quota, deadline) {
            ctx.external_quota = v;
        }
        if let Some(v) = recv_with_budget(rx_hooks, deadline) {
            ctx.hooks = v;
        }
        if let Some(v) = recv_with_budget(rx_tx, deadline) {
            ctx.transcript = v;
        }
        if let Some(v) = recv_with_budget(rx_vcs, deadline) {
            ctx.vcs = v;
        }
        if let Some(v) = recv_with_budget(rx_extra, deadline) {
            ctx.extra_cmd_output = v;
        }
    });

    ctx
}

fn run_extra_cmd(raw_cmd: &str, cwd: Option<&Path>) -> Option<String> {
    // Execute single command resolved strictly via PATH (no arbitrary shell chaining).
    let mut parts = raw_cmd.split_whitespace();
    let exe_name = parts.next()?;
    let args: Vec<&str> = parts.collect();
    let exe_path = if Path::new(exe_name).is_absolute() {
        PathBuf::from(exe_name)
    } else {
        resolve_exe_in_path(exe_name)?
    };
    let out = run_command_with_timeout(
        &exe_path,
        &args,
        cwd,
        &[],
        Duration::from_millis(EXTRA_CMD_TIMEOUT_MS),
    )
    .ok()?;
    if out.timed_out || out.status_code != 0 {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}
