//! Cross-platform paths, namespace isolation, shell command quoting/validation,
//! PATH-safe binary lookup, and process liveness helpers.

use std::path::{Component, Path, PathBuf};

pub const ENV_CONFIG: &str = "AGY_LINE_CONFIG";
pub const ENV_DATA_DIR: &str = "AGY_LINE_DATA_DIR";
pub const ENV_DISABLE: &str = "AGY_LINE_DISABLE";
pub const ENV_ALLOW_EXTRA_CMD: &str = "AGY_LINE_ALLOW_EXTRA_CMD";
pub const ENV_NO_COLOR: &str = "NO_COLOR";

pub const HOOK_GROUP_NAME: &str = "agy-line";
pub const SETTINGS_BACKUP_FILENAME: &str = "settings.json.agy-line-backup.json";
pub const SETTINGS_LOCK_FILENAME: &str = "settings.json.agy-line.lock";

/// Resolved filesystem locations for `agy-line` and host integration files.
#[derive(Debug, Clone)]
pub struct AgyPaths {
    pub home_dir: PathBuf,
    pub cli_root: PathBuf,
    pub desktop_root: PathBuf,
    pub config_path: PathBuf,
    pub config_undo_path: PathBuf,
    pub data_dir: PathBuf,
    pub settings_path: PathBuf,
    pub settings_backup_path: PathBuf,
    pub settings_lock_path: PathBuf,
    pub skill_path: PathBuf,
    pub skill_manifest_path: PathBuf,
    pub global_hooks_path: PathBuf,
}

/// Resolves the active user home directory, honoring `USERPROFILE` / `HOME` overrides
/// (essential for isolated tests on Windows and POSIX alike).
pub fn effective_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(p) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(p));
        }
        if let Some(p) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(p));
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(p) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(p));
        }
    }
    dirs::home_dir()
}

impl AgyPaths {
    pub fn resolve() -> Result<Self, String> {
        let home_dir =
            effective_home_dir().ok_or_else(|| "unable to determine home directory".to_string())?;
        Ok(Self::from_home(home_dir))
    }

    pub fn from_home(home_dir: PathBuf) -> Self {
        let cli_root = home_dir.join(".gemini").join("antigravity-cli");
        let desktop_root = home_dir.join(".gemini").join("antigravity");

        let config_path = std::env::var_os(ENV_CONFIG)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| cli_root.join("agy-line.json"));

        let config_undo_path = {
            let mut p = config_path.clone();
            let fname = config_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("agy-line.json");
            p.set_file_name(format!("{fname}.undo.json"));
            p
        };

        let data_dir = std::env::var_os(ENV_DATA_DIR)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| cli_root.join("agy-line-data"));

        let settings_path = cli_root.join("settings.json");
        let settings_backup_path = cli_root.join(SETTINGS_BACKUP_FILENAME);
        let settings_lock_path = cli_root.join(SETTINGS_LOCK_FILENAME);
        let skill_path = cli_root.join("skills").join("agy-line").join("SKILL.md");
        let skill_manifest_path = data_dir.join("skill-manifest.json");
        let global_hooks_path = home_dir.join(".gemini").join("config").join("hooks.json");

        Self {
            home_dir,
            cli_root,
            desktop_root,
            config_path,
            config_undo_path,
            data_dir,
            settings_path,
            settings_backup_path,
            settings_lock_path,
            skill_path,
            skill_manifest_path,
            global_hooks_path,
        }
    }
}

pub fn env_flag_enabled(name: &str) -> bool {
    matches!(
        std::env::var(name).ok().as_deref().map(str::trim),
        Some("1") | Some("true") | Some("TRUE") | Some("yes")
    )
}

pub fn is_no_color_env() -> bool {
    std::env::var_os(ENV_NO_COLOR)
        .map(|v| !v.is_empty() && v != "0")
        .unwrap_or(false)
}

/// Checks if a string contains dangerous `cmd.exe` shell metacharacters.
pub fn contains_windows_cmd_metachars(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            '&' | '|' | '<' | '>' | '^' | '%' | '!' | '\r' | '\n' | '\0'
        )
    })
}

/// Formats an executable path as a POSIX `sh -c` single-quoted command.
#[allow(dead_code)]
pub fn format_posix_command(exe_path: &Path) -> Result<String, String> {
    let raw = exe_path
        .to_str()
        .ok_or_else(|| "executable path is not valid UTF-8".to_string())?;
    if raw.contains('\0') || raw.contains('\n') || raw.contains('\r') {
        return Err("executable path contains invalid control characters".to_string());
    }
    let escaped = raw.replace('\'', "'\\''");
    Ok(format!("'{escaped}'"))
}

/// Formats an executable path for Windows `cmd /c` execution without outer quotes.
///
/// Go/Win32 `exec.Command("cmd", "/c", cmd)` escapes embedded `"` into `\"`, which
/// breaks `cmd.exe` path resolution. Unquoted paths work both without spaces and
/// with spaces (via CreateProcess outer quoting), while rejecting any `cmd.exe`
/// metacharacters or embedded quotes.
#[allow(dead_code)]
pub fn format_windows_command(exe_path: &Path) -> Result<String, String> {
    let raw = exe_path
        .to_str()
        .ok_or_else(|| "executable path is not valid UTF-8".to_string())?;
    if raw.contains('"') || contains_windows_cmd_metachars(raw) {
        return Err("executable path contains unsafe cmd.exe metacharacters or quotes".to_string());
    }
    Ok(raw.to_string())
}

/// Formats the host `settings.json` `statusLine.command` for the current platform.
pub fn format_status_line_command(exe_path: &Path) -> Result<String, String> {
    #[cfg(windows)]
    {
        format_windows_command(exe_path)
    }
    #[cfg(not(windows))]
    {
        format_posix_command(exe_path)
    }
}

fn is_agy_line_exe_path(raw_path: &str, windows_rules: bool) -> bool {
    if raw_path.trim().is_empty() {
        return false;
    }
    if windows_rules {
        // Parse Windows separators explicitly so cross-platform unit tests on Unix
        // extract the basename accurately even though std::path::Path only splits on '/'.
        let Some(file_name) = raw_path.rsplit(['\\', '/']).next() else {
            return false;
        };
        let lower = file_name.to_ascii_lowercase();
        lower == "agy-line.exe" || lower == "agy-line"
    } else {
        let Some(file_name) = raw_path.rsplit('/').next() else {
            return false;
        };
        file_name == "agy-line"
    }
}

/// Validates whether a `statusLine.command` string is a safely-quoted `agy-line` binding
/// under POSIX `sh -c` rules.
#[allow(dead_code)]
pub fn is_managed_posix_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2 {
        // Parse strictly single-quoted POSIX token with '\'' escape sequences only.
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut unescaped = String::with_capacity(inner.len());
        let mut rest = inner;
        while let Some(pos) = rest.find('\'') {
            unescaped.push_str(&rest[..pos]);
            let after = &rest[pos..];
            if let Some(stripped) = after.strip_prefix("'\\''") {
                unescaped.push('\'');
                rest = stripped;
            } else {
                // Unescaped quote inside command -> potential shell injection
                return false;
            }
        }
        unescaped.push_str(rest);
        return is_agy_line_exe_path(&unescaped, false);
    }

    // Bare path with zero shell operators/spaces
    if trimmed.chars().any(|c| {
        matches!(
            c,
            ' ' | '\t'
                | ';'
                | '&'
                | '|'
                | '$'
                | '`'
                | '>'
                | '<'
                | '('
                | ')'
                | '\n'
                | '\r'
                | '\''
                | '"'
        )
    }) {
        return false;
    }
    is_agy_line_exe_path(trimmed, false)
}

/// Validates whether a `statusLine.command` string is a safely-quoted `agy-line` binding
/// under Windows `cmd /c` rules. Rejects unescaped `cmd.exe` metacharacters (`&|<>^%!`).
#[allow(dead_code)]
pub fn is_managed_windows_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() || contains_windows_cmd_metachars(trimmed) {
        return false;
    }
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let inner = &trimmed[1..trimmed.len() - 1];
        if inner.contains('"') {
            return false;
        }
        return is_agy_line_exe_path(inner, true);
    }
    if trimmed.contains('"') || trimmed.contains('\'') || trimmed.contains('\t') {
        return false;
    }
    if trimmed.contains(' ') {
        let lower = trimmed.to_ascii_lowercase();
        let looks_like_drive_or_unc = (trimmed.len() >= 3
            && trimmed.as_bytes()[0].is_ascii_alphabetic()
            && trimmed.as_bytes()[1] == b':'
            && matches!(trimmed.as_bytes()[2], b'\\' | b'/'))
            || trimmed.starts_with(r"\\");
        let has_prior_command_break = [".exe ", ".cmd ", ".bat ", ".com ", ".ps1 "]
            .iter()
            .any(|ext| lower.contains(ext));
        if !looks_like_drive_or_unc || has_prior_command_break {
            return false;
        }
    }
    is_agy_line_exe_path(trimmed, true)
}

/// Checks whether a `statusLine.command` belongs to `agy-line` on the current platform.
pub fn is_managed_status_line_command(cmd: &str) -> bool {
    #[cfg(windows)]
    {
        is_managed_windows_command(cmd)
    }
    #[cfg(not(windows))]
    {
        is_managed_posix_command(cmd)
    }
}

/// Resolves an external executable from absolute directories in `PATH`,
/// preventing CWD hijacking (especially critical on Windows).
pub fn resolve_exe_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        if !dir.is_absolute() {
            continue;
        }
        #[cfg(windows)]
        {
            let candidates: Vec<PathBuf> = if name.to_ascii_lowercase().ends_with(".exe") {
                vec![dir.join(name)]
            } else {
                vec![dir.join(format!("{name}.exe")), dir.join(name)]
            };
            for cand in candidates {
                if let Ok(meta) = std::fs::symlink_metadata(&cand)
                    && meta.is_file()
                {
                    return Some(cand);
                }
            }
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let cand = dir.join(name);
            if let Ok(meta) = std::fs::metadata(&cand)
                && meta.is_file()
                && (meta.permissions().mode() & 0o111 != 0)
            {
                return Some(cand);
            }
        }
    }
    None
}

/// Returns true if a path contains `..` parent traversal components.
pub fn has_parent_traversal(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

/// Checks if a process with `pid` is currently alive on the host OS.
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        let res = unsafe { libc::kill(pid as libc::pid_t, 0) };
        if res == 0 {
            return true;
        }
        let err = std::io::Error::last_os_error();
        err.raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return false;
            }
            let mut exit_code: u32 = 0;
            let ok = GetExitCodeProcess(handle, &mut exit_code);
            CloseHandle(handle);
            ok != 0 && exit_code == STILL_ACTIVE as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_command_quotes_and_rejects_metachars() {
        let ok_cmd = format_windows_command(Path::new(r"C:\Users\alice\.cargo\bin\agy-line.exe"))
            .expect("valid path");
        assert_eq!(ok_cmd, r"C:\Users\alice\.cargo\bin\agy-line.exe");
        assert!(is_managed_windows_command(&ok_cmd));

        let ok_space =
            format_windows_command(Path::new(r"C:\Users\John Doe\.cargo\bin\agy-line.exe"))
                .expect("valid path with space");
        assert_eq!(ok_space, r"C:\Users\John Doe\.cargo\bin\agy-line.exe");
        assert!(is_managed_windows_command(&ok_space));

        // Legacy quoted form remains recognized for safe uninstall/update
        assert!(is_managed_windows_command(
            r#""C:\Users\alice\.cargo\bin\agy-line.exe""#
        ));

        assert!(!is_managed_windows_command(
            r#"cmd.exe C:\Users\alice\agy-line.exe"#
        ));
        assert!(!is_managed_windows_command(
            r#""C:\Users\alice\agy-line.exe" & calc.exe"#
        ));
        assert!(!is_managed_windows_command(
            r#""C:\Users\alice\%TEMP%\agy-line.exe""#
        ));
        assert!(!is_managed_windows_command(
            r#""C:\Users\alice\agy-hud.exe""#
        ));
        assert!(format_windows_command(Path::new(r"C:\bad&path\agy-line.exe")).is_err());
    }

    #[test]
    fn posix_command_quotes_and_rejects_injection() {
        let ok_cmd = format_posix_command(Path::new("/home/o'malley/.cargo/bin/agy-line"))
            .expect("valid posix path");
        assert_eq!(ok_cmd, "'/home/o'\\''malley/.cargo/bin/agy-line'");
        assert!(is_managed_posix_command(&ok_cmd));

        assert!(!is_managed_posix_command("'/tmp/agy-line'; id"));
        assert!(!is_managed_posix_command("'/tmp/agy-hud'"));
        assert!(!is_managed_posix_command("agy-line && id"));
    }

    #[test]
    fn resolve_git_from_absolute_path_only() {
        if let Some(git) = resolve_exe_in_path("git") {
            assert!(git.is_absolute());
        }
    }
}
