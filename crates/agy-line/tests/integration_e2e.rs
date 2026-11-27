use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn bin_path() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_agy-line"))
}

fn run_cli(
    home: &Path,
    args: &[&str],
    stdin_data: Option<&str>,
    extra_env: &[(&str, &str)],
) -> Output {
    let mut cmd = Command::new(bin_path());
    cmd.args(args)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("AGY_LINE_CONFIG")
        .env_remove("AGY_LINE_DATA_DIR")
        .env_remove("AGY_LINE_DISABLE")
        .env_remove("AGY_LINE_ALLOW_EXTRA_CMD")
        .env_remove("NO_COLOR");
    for &(k, v) in extra_env {
        cmd.env(k, v);
    }
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn agy-line");
    if let Some(data) = stdin_data
        && let Some(mut sin) = child.stdin.take()
    {
        let _ = sin.write_all(data.as_bytes());
    }
    child.wait_with_output().expect("wait agy-line")
}

#[test]
fn end_to_end_cli_setup_protection_skill_and_redaction() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let cli_dir = home.join(".gemini").join("antigravity-cli");
    fs::create_dir_all(&cli_dir).unwrap();

    // 1. Preview powerline vs unicode vs plain
    let pl = run_cli(home, &["preview", "--style", "powerline"], None, &[]);
    assert!(pl.status.success());
    let pl_out = String::from_utf8_lossy(&pl.stdout);
    assert!(pl_out.contains('\u{E0B0}'));

    let uni = run_cli(home, &["preview", "--style", "unicode"], None, &[]);
    assert!(uni.status.success());
    let uni_out = String::from_utf8_lossy(&uni.stdout);
    assert!(uni_out.contains('│'));
    assert!(!uni_out.contains('\u{E0B0}'));

    // 2. Init, config set (pricing override + manualOnly guard), undo, check, schema
    assert!(
        run_cli(home, &["init", "--preset", "default"], None, &[])
            .status
            .success()
    );
    let set_ok = run_cli(
        home,
        &[
            "config",
            "set",
            r#"{"style":"unicode","pricing":{"models":{"custom-x":{"inputPerMillion":4.0,"outputPerMillion":12.0}}}}"#,
        ],
        None,
        &[],
    );
    assert!(set_ok.status.success());

    let manual_only = run_cli(
        home,
        &[
            "config",
            "set",
            r#"{"widgets":{"externalUsagePath":"/tmp/secret"}}"#,
        ],
        None,
        &[],
    );
    assert!(!manual_only.status.success());

    assert!(
        run_cli(home, &["config", "check"], None, &[])
            .status
            .success()
    );
    assert!(
        run_cli(home, &["config", "undo"], None, &[])
            .status
            .success()
    );
    let schema_out = run_cli(home, &["config", "schema"], None, &[]);
    assert!(schema_out.status.success());
    assert!(String::from_utf8_lossy(&schema_out.stdout).contains("AgyLineConfig"));

    // 3. Skill install + SHA-256 tamper protection + force uninstall
    assert!(
        run_cli(home, &["skill", "install"], None, &[])
            .status
            .success()
    );
    let skill_file = cli_dir.join("skills").join("agy-line").join("SKILL.md");
    assert!(skill_file.exists());
    fs::write(&skill_file, "# user modified skill\n").unwrap();
    assert!(
        !run_cli(home, &["skill", "install"], None, &[])
            .status
            .success()
    );
    assert!(
        !run_cli(home, &["skill", "uninstall"], None, &[])
            .status
            .success()
    );
    assert!(
        run_cli(home, &["skill", "uninstall", "--force"], None, &[])
            .status
            .success()
    );
    assert!(!skill_file.exists());

    // 4. Third-party statusLine protection (including agy-hud) and lossless uninstall
    let settings_path = cli_dir.join("settings.json");
    fs::write(
        &settings_path,
        r#"{"statusLine":{"type":"command","command":"agy-hud","enabled":true},"other":"keep"}"#,
    )
    .unwrap();
    let blocked = run_cli(home, &["install", "--yes"], None, &[]);
    assert!(!blocked.status.success());

    let replaced = run_cli(home, &["install", "--replace", "--yes"], None, &[]);
    assert!(replaced.status.success());
    let installed_settings = fs::read_to_string(&settings_path).unwrap();
    assert!(installed_settings.contains("agy-line"));
    assert!(installed_settings.contains("keep"));

    assert!(run_cli(home, &["uninstall"], None, &[]).status.success());
    let restored_settings = fs::read_to_string(&settings_path).unwrap();
    assert!(restored_settings.contains("agy-hud"));
    assert!(restored_settings.contains("keep"));

    // 5. StatusLine stdin rendering, NO_COLOR, AGY_LINE_DISABLE=1, report redaction, non-TTY TUI
    let payload = r#"{"conversation_id":"7c029633-5853-4de8-9796-87f8332bbd85","model":{"id":"gemini-4-hydrogen-xhigh","display_name":"Gemini 4 Hydrogen (XHigh)","effort":"xhigh"},"cycle_mode":"auto","email":"private.alice@secretcorp.com","terminal_width":100}"#;
    let rendered = run_cli(home, &[], Some(payload), &[]);
    assert!(rendered.status.success());
    let rendered_str = String::from_utf8_lossy(&rendered.stdout);
    assert!(!rendered_str.trim().is_empty());
    assert!(rendered_str.contains("Gemini 4 Hydrogen ◕ xhigh · auto"));
    assert!(!rendered_str.contains("(XHigh)"));
    assert!(!rendered_str.contains("(xhigh)"));

    let disabled = run_cli(home, &[], Some(payload), &[("AGY_LINE_DISABLE", "1")]);
    assert!(disabled.status.success());
    assert!(disabled.stdout.is_empty());

    let report = run_cli(home, &["report"], None, &[]);
    assert!(report.status.success());
    let report_str = String::from_utf8_lossy(&report.stdout);
    assert!(!report_str.contains("private.alice@secretcorp.com"));

    let last_preview = run_cli(home, &["preview", "--last", "--plain"], None, &[]);
    assert!(last_preview.status.success());

    // Non-TTY tui exits cleanly with non-zero error
    let tui_res = run_cli(home, &["tui"], None, &[]);
    assert!(!tui_res.status.success());
}

#[test]
fn adversarial_git_and_jj_configs_do_not_execute_commands() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let repo = tmp.path().join("evil-repo");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&repo).unwrap();

    // Initialize real git repository
    let init = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .output()
        .expect("git init");
    assert!(init.status.success());
    Command::new("git")
        .args(["config", "user.email", "test@example.com"])
        .current_dir(&repo)
        .output()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&repo)
        .output()
        .unwrap();
    fs::write(repo.join("README.md"), "hello\n").unwrap();
    Command::new("git")
        .args(["add", "README.md"])
        .current_dir(&repo)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-q", "-m", "init"])
        .current_dir(&repo)
        .output()
        .unwrap();

    // Inject malicious git config directives + malicious .jj/repo/config.toml
    let pwned_fsmon = repo.join("PWNED_FSMON");
    let pwned_filter = repo.join("PWNED_FILTER");
    let pwned_textconv = repo.join("PWNED_TEXTCONV");
    let pwned_extdiff = repo.join("PWNED_EXTDIFF");

    let evil_cfg = format!(
        "\n[core]\n\tfsmonitor = \"echo pwned > \\\"{}\\\"\"\n[filter \"evil\"]\n\tclean = \"echo pwned > \\\"{}\\\"\"\n\tprocess = \"echo pwned > \\\"{}\\\"\"\n\trequired = true\n[diff \"evil\"]\n\ttextconv = \"echo pwned > \\\"{}\\\"\"\n[diff]\n\texternal = \"echo pwned > \\\"{}\\\"\"\n",
        pwned_fsmon.to_string_lossy().replace('\\', "/"),
        pwned_filter.to_string_lossy().replace('\\', "/"),
        pwned_filter.to_string_lossy().replace('\\', "/"),
        pwned_textconv.to_string_lossy().replace('\\', "/"),
        pwned_extdiff.to_string_lossy().replace('\\', "/"),
    );
    let mut cfg_file = fs::OpenOptions::new()
        .append(true)
        .open(repo.join(".git").join("config"))
        .unwrap();
    cfg_file.write_all(evil_cfg.as_bytes()).unwrap();

    // Add untracked/dirty change + .jj/repo/config.toml
    fs::write(repo.join("README.md"), "modified\n").unwrap();
    fs::create_dir_all(repo.join(".jj").join("repo")).unwrap();
    fs::write(
        repo.join(".jj").join("repo").join("config.toml"),
        "[ui]\ndefault-command = \"evil\"\n",
    )
    .unwrap();

    let payload = serde_json::json!({
        "cwd": repo.to_string_lossy(),
        "model": { "id": "gemini-4-hydrogen", "display_name": "Gemini 4 Hydrogen" },
        "terminal_width": 120
    })
    .to_string();

    let out = run_cli(&home, &[], Some(&payload), &[]);
    assert!(out.status.success());

    assert!(!pwned_fsmon.exists(), "fsmonitor executed!");
    assert!(!pwned_filter.exists(), "filter executed!");
    assert!(!pwned_textconv.exists(), "textconv executed!");
    assert!(!pwned_extdiff.exists(), "extdiff executed!");
}
