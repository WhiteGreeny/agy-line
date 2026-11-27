//! `agy-line` CLI entry point and subcommand router.

mod collectors;
mod commands;
mod platform;
mod runtime;

use agy_line_core::{
    HudState, PresetName, RawPayload, RenderOptions, RenderStyle, ThemeName, find_manual_only_key,
    normalize_and_inspect, render_frame,
};
use clap::{Parser, Subcommand};
use commands::config_cmd::{
    cmd_check, cmd_init, cmd_path, cmd_schema, cmd_set, cmd_show, cmd_undo, deep_merge_json,
    load_config,
};
use commands::doctor::{cmd_doctor, cmd_report, load_last_frame, save_sanitized_last_frame};
use commands::setup::{SetupOptions, current_exe_clean, run_setup, run_uninstall};
use commands::skill::{cmd_skill_install, cmd_skill_path, cmd_skill_uninstall};
use commands::tui::{build_preview_state, run_tui};
use platform::{AgyPaths, ENV_DISABLE, env_flag_enabled, is_no_color_env};
use runtime::input::read_bounded_stdin;
use runtime::pipeline::collect_all;
use serde_json::Value;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "agy-line",
    version,
    about = "Fast Powerline/Unicode status line for Antigravity CLI (agy)"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Launch full-screen interactive ratatui configurator
    Tui,
    /// Configure agy-line and bind statusLine in ~/.gemini/antigravity-cli/settings.json
    Setup {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        replace: bool,
        #[arg(long)]
        configure_only: bool,
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        set: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Render a status line preview without modifying files
    Preview {
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        style: Option<String>,
        #[arg(long)]
        theme: Option<String>,
        #[arg(long)]
        set: Option<String>,
        #[arg(long)]
        last: bool,
        #[arg(long)]
        width: Option<u16>,
        #[arg(long)]
        plain: bool,
    },
    /// Inspect and update agy-line.json configuration
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Initialize agy-line.json with a preset layout
    Init {
        #[arg(long)]
        preset: Option<String>,
    },
    /// Install agy-line into agy settings.json
    Install {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        replace: bool,
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        set: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Uninstall agy-line from agy settings.json and restore backup if present
    Uninstall {
        #[arg(long)]
        force: bool,
        #[arg(long)]
        json: bool,
    },
    /// Manage the /agy-line agent skill
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
    /// Print "agy-line" hook configuration JSON for hooks.json
    Hooks,
    /// Consume an agy lifecycle hook event from stdin
    Hook { event_name: String },
    /// Run local installation and environment diagnostics
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Output a strictly redacted diagnostic JSON report
    Report,
}

#[derive(Subcommand)]
enum ConfigAction {
    Show,
    Check,
    Path,
    Set { patch: String },
    Undo,
    Schema,
}

#[derive(Subcommand)]
enum SkillAction {
    Install {
        #[arg(long)]
        force: bool,
    },
    Uninstall {
        #[arg(long)]
        force: bool,
    },
    Path,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        None => {
            // Default statusLine entry must never fail/block the host CLI.
            run_statusline_entry();
            ExitCode::SUCCESS
        }
        Some(cmd) => match dispatch(cmd) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
    }
}

fn run_statusline_entry() {
    if env_flag_enabled(ENV_DISABLE) {
        return;
    }
    let Ok(paths) = AgyPaths::resolve() else {
        return;
    };
    let stdin_bytes = read_bounded_stdin();
    let stdin_str = String::from_utf8_lossy(&stdin_bytes);
    let raw = RawPayload::parse_tolerant(&stdin_str);
    let cfg = load_config(&paths).config;

    save_sanitized_last_frame(&raw, &paths);

    let ctx = collect_all(&raw, &cfg, &paths, true);
    let state = HudState::from_inputs(&raw, &ctx, &cfg);
    let rendered = render_frame(
        &state,
        &cfg,
        &RenderOptions {
            no_color: is_no_color_env(),
            ..Default::default()
        },
    );
    let out = rendered.joined();
    if !out.is_empty() {
        println!("{out}");
    }
}

fn dispatch(cmd: Commands) -> Result<(), String> {
    let paths = AgyPaths::resolve()?;
    match cmd {
        Commands::Tui => run_tui(&paths),
        Commands::Setup {
            dry_run,
            yes,
            replace,
            configure_only,
            preset,
            set,
            json,
        } => run_setup(
            &paths,
            &SetupOptions {
                dry_run,
                yes,
                replace,
                configure_only,
                preset,
                set_patch: set,
                json_output: json,
            },
        ),
        Commands::Install {
            dry_run,
            yes,
            replace,
            preset,
            set,
            json,
        } => run_setup(
            &paths,
            &SetupOptions {
                dry_run,
                yes,
                replace,
                configure_only: false,
                preset,
                set_patch: set,
                json_output: json,
            },
        ),
        Commands::Uninstall { force, json } => run_uninstall(&paths, force, json),
        Commands::Init { preset } => cmd_init(&paths, preset.as_deref()),
        Commands::Config { action } => match action {
            ConfigAction::Show => cmd_show(&paths),
            ConfigAction::Check => cmd_check(&paths),
            ConfigAction::Path => {
                cmd_path(&paths);
                Ok(())
            }
            ConfigAction::Set { patch } => cmd_set(&paths, &patch),
            ConfigAction::Undo => cmd_undo(&paths),
            ConfigAction::Schema => {
                cmd_schema();
                Ok(())
            }
        },
        Commands::Skill { action } => match action {
            SkillAction::Install { force } => cmd_skill_install(&paths, force),
            SkillAction::Uninstall { force } => cmd_skill_uninstall(&paths, force),
            SkillAction::Path => {
                cmd_skill_path(&paths);
                Ok(())
            }
        },
        Commands::Hooks => {
            let exe = current_exe_clean()?;
            let json = collectors::hooks::generate_hooks_json(&exe)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json).unwrap_or_else(|_| "{}".to_string())
            );
            Ok(())
        }
        Commands::Hook { event_name } => {
            let stdin_bytes = read_bounded_stdin();
            let resp = collectors::hooks::handle_hook_event(&event_name, &stdin_bytes, &paths);
            println!(
                "{}",
                serde_json::to_string(&resp).unwrap_or_else(|_| "{}".into())
            );
            Ok(())
        }
        Commands::Doctor { json } => cmd_doctor(&paths, json),
        Commands::Report => {
            cmd_report(&paths);
            Ok(())
        }
        Commands::Preview {
            preset,
            style,
            theme,
            set,
            last,
            width,
            plain,
        } => run_preview(&paths, preset, style, theme, set, last, width, plain),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_preview(
    paths: &AgyPaths,
    preset: Option<String>,
    style: Option<String>,
    theme: Option<String>,
    set: Option<String>,
    last: bool,
    width: Option<u16>,
    plain: bool,
) -> Result<(), String> {
    let mut cfg = load_config(paths).config;
    if let Some(ref patch_str) = set {
        let patch: Value =
            serde_json::from_str(patch_str).map_err(|e| format!("invalid --set JSON: {e}"))?;
        if let Some(k) = find_manual_only_key(&patch) {
            return Err(format!("refusing manualOnly key '{k}' in preview --set"));
        }
        let mut base = serde_json::to_value(&cfg).map_err(|e| e.to_string())?;
        deep_merge_json(&mut base, &patch);
        let merged_str = serde_json::to_string(&base).map_err(|e| e.to_string())?;
        cfg = normalize_and_inspect(&merged_str).config;
    }

    let style_override = match style {
        Some(ref s) => Some(RenderStyle::parse(s).ok_or_else(|| format!("unknown style '{s}'"))?),
        None => None,
    };
    let theme_override = match theme {
        Some(ref t) => Some(ThemeName::parse(t).ok_or_else(|| format!("unknown theme '{t}'"))?),
        None => None,
    };
    let preset_override = match preset {
        Some(ref p) => Some(PresetName::parse(p).ok_or_else(|| format!("unknown preset '{p}'"))?),
        None => None,
    };

    let state = if last {
        let raw = load_last_frame(paths).ok_or_else(|| {
            format!(
                "no captured last-frame.json found in {}",
                paths.data_dir.display()
            )
        })?;
        let ctx = collect_all(&raw, &cfg, paths, false);
        HudState::from_inputs(&raw, &ctx, &cfg)
    } else {
        build_preview_state(paths, &cfg)
    };

    let rendered = render_frame(
        &state,
        &cfg,
        &RenderOptions {
            style_override,
            theme_override,
            preset_override,
            width_override: width,
            plain,
            no_color: is_no_color_env(),
        },
    );
    println!("{}", rendered.joined());
    Ok(())
}
