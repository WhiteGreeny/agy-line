//! Adversarial-hardened Git and Jujutsu (JJ) repository probing with short-TTL caching.

use crate::platform::{has_parent_traversal, resolve_exe_in_path};
use crate::runtime::cmd::run_command_with_timeout;
use crate::runtime::io::{atomic_write_bytes, read_bounded_file};
use agy_line_core::sanitize::sanitize_single_line;
use agy_line_core::state::VcsContext;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

pub const VCS_PROBE_TIMEOUT_MS: u64 = 200;
pub const VCS_CACHE_TTL_MS: i64 = 1200;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedVcsEntry {
    cached_at_ms: i64,
    head_mtime_ns: i128,
    index_mtime_ns: i128,
    vcs: Option<VcsContext>,
}

fn path_mtime_ns(path: &Path) -> i128 {
    fs::symlink_metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i128)
        .unwrap_or(0)
}

fn find_ancestor_marker(start: &Path, marker: &str) -> Option<(PathBuf, PathBuf)> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        let cand = dir.join(marker);
        if fs::symlink_metadata(&cand).is_ok() {
            return Some((dir.to_path_buf(), cand));
        }
        cur = dir.parent();
    }
    None
}

/// Validates a Git `filter.<name>` identifier (`^[\w.-]+$`).
pub fn is_valid_git_filter_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Parses `git config --null --name-only --get-regexp '^filter\.'` output into filter names.
/// Returns `Err(())` (fail-closed) if any filter name contains unexpected/unsafe characters.
pub fn parse_and_validate_filter_names(raw_nul: &[u8]) -> Result<Vec<String>, ()> {
    let mut names = BTreeSet::new();
    for entry in raw_nul.split(|&b| b == 0) {
        if entry.is_empty() {
            continue;
        }
        let Ok(key_line) = std::str::from_utf8(entry) else {
            return Err(());
        };
        let key = key_line.split('\n').next().unwrap_or(key_line).trim();
        let Some(after_prefix) = key.strip_prefix("filter.") else {
            continue;
        };
        let Some(dot_idx) = after_prefix.rfind('.') else {
            return Err(());
        };
        let filter_name = &after_prefix[..dot_idx];
        if !is_valid_git_filter_name(filter_name) {
            return Err(());
        }
        names.insert(filter_name.to_string());
    }
    Ok(names.into_iter().collect())
}

/// Checks if a `.jj` repo contains config files that could execute untrusted hooks/commands.
pub fn jj_has_repo_config(jj_root: &Path) -> bool {
    let user_repo_cfg = jj_root.join(".jj").join("config.toml");
    let internal_repo_cfg = jj_root.join(".jj").join("repo").join("config.toml");
    fs::symlink_metadata(&user_repo_cfg).is_ok() || fs::symlink_metadata(&internal_repo_cfg).is_ok()
}

/// Collects VCS status safely (checking `.jj` first with config guard, then `.git` with
/// adversarial config neutralization and short-TTL cache).
pub fn collect_vcs(cwd: &Path, data_dir: &Path, now_ms: i64) -> Option<VcsContext> {
    if has_parent_traversal(cwd) {
        return None;
    }

    if let Some((jj_root, _)) = find_ancestor_marker(cwd, ".jj") {
        if !jj_has_repo_config(&jj_root)
            && let Some(jj_ctx) = probe_jj(&jj_root)
        {
            return Some(jj_ctx);
        }
        // If .jj/config.toml or .jj/repo/config.toml exists (or jj probe failed), fall back to sibling .git.
    }

    let (git_root, git_marker) = find_ancestor_marker(cwd, ".git")?;
    probe_git_cached(&git_root, &git_marker, data_dir, now_ms)
}

fn probe_jj(jj_root: &Path) -> Option<VcsContext> {
    let jj_exe = resolve_exe_in_path("jj")?;
    let out = run_command_with_timeout(
        &jj_exe,
        &[
            "log",
            "-r",
            "@",
            "-n",
            "1",
            "--no-graph",
            "--ignore-working-copy",
            "-T",
            "bookmarks ++ \"\\n\" ++ change_id.shortest(6) ++ \"\\n\" ++ empty",
        ],
        Some(jj_root),
        &[],
        Duration::from_millis(VCS_PROBE_TIMEOUT_MS),
    )
    .ok()?;
    if out.timed_out || out.status_code != 0 {
        return None;
    }
    let txt = String::from_utf8_lossy(&out.stdout);
    let mut lines = txt.lines();
    let bookmarks = sanitize_single_line(lines.next().unwrap_or(""));
    let change_id = sanitize_single_line(lines.next().unwrap_or(""));
    let is_empty = lines.next().unwrap_or("true").trim() == "true";

    let branch = if !bookmarks.is_empty() {
        bookmarks
    } else if !change_id.is_empty() {
        change_id
    } else {
        "jj@".to_string()
    };

    Some(VcsContext {
        kind: "jj".to_string(),
        branch,
        dirty_count: usize::from(!is_empty),
        staged_count: 0,
        ahead: 0,
        behind: 0,
        stash_count: 0,
    })
}

fn cache_file_for_root(data_dir: &Path, root: &Path) -> PathBuf {
    let canon = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(canon.to_string_lossy().as_bytes());
    let hex_key = hex::encode(hasher.finalize());
    data_dir.join("vcs-cache").join(format!("{hex_key}.json"))
}

fn probe_git_cached(
    git_root: &Path,
    git_marker: &Path,
    data_dir: &Path,
    now_ms: i64,
) -> Option<VcsContext> {
    let (head_mtime_ns, index_mtime_ns) = if git_marker.is_dir() {
        (
            path_mtime_ns(&git_marker.join("HEAD")),
            path_mtime_ns(&git_marker.join("index")),
        )
    } else {
        let m = path_mtime_ns(git_marker);
        (m, m)
    };

    let cache_path = cache_file_for_root(data_dir, git_root);
    if let Ok((bytes, _)) = read_bounded_file(&cache_path, 16 * 1024)
        && let Ok(entry) = serde_json::from_slice::<CachedVcsEntry>(&bytes)
        && now_ms.saturating_sub(entry.cached_at_ms) <= VCS_CACHE_TTL_MS
        && entry.head_mtime_ns == head_mtime_ns
        && entry.index_mtime_ns == index_mtime_ns
    {
        return entry.vcs;
    }

    let fresh = probe_git_hardened(git_root);
    let cache_entry = CachedVcsEntry {
        cached_at_ms: now_ms,
        head_mtime_ns,
        index_mtime_ns,
        vcs: fresh.clone(),
    };
    if let Ok(bytes) = serde_json::to_vec(&cache_entry) {
        let _ = atomic_write_bytes(&cache_path, &bytes);
    }
    fresh
}

fn probe_git_hardened(git_root: &Path) -> Option<VcsContext> {
    let git_exe = resolve_exe_in_path("git")?;
    let env = [
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_ALLOW_PROTOCOL", ""),
        ("GIT_TERMINAL_PROMPT", "0"),
    ];
    let timeout = Duration::from_millis(VCS_PROBE_TIMEOUT_MS);

    // Step 1: Discover all filter.* drivers safely and fail-closed on invalid names/errors.
    let filter_out = run_command_with_timeout(
        &git_exe,
        &[
            "-c",
            "core.fsmonitor=false",
            "-c",
            "protocol.allow=never",
            "--no-optional-locks",
            "--no-pager",
            "config",
            "--null",
            "--name-only",
            "--get-regexp",
            r"^filter\.",
        ],
        Some(git_root),
        &env,
        timeout,
    )
    .ok()?;

    if filter_out.timed_out || !matches!(filter_out.status_code, 0 | 1) {
        return None;
    }
    let filter_names = parse_and_validate_filter_names(&filter_out.stdout).ok()?;

    let mut base_owned: Vec<String> = vec![
        "-c".into(),
        "core.fsmonitor=false".into(),
        "-c".into(),
        "protocol.allow=never".into(),
        "-c".into(),
        "diff.external=".into(),
    ];
    for name in &filter_names {
        base_owned.push("-c".into());
        base_owned.push(format!("filter.{name}.clean="));
        base_owned.push("-c".into());
        base_owned.push(format!("filter.{name}.process="));
        base_owned.push("-c".into());
        base_owned.push(format!("filter.{name}.required=false"));
    }
    base_owned.push("--no-optional-locks".into());
    base_owned.push("--no-pager".into());

    // Step 2: Query branch + ahead/behind + working tree status with neutralized filters.
    let mut status_args: Vec<&str> = base_owned.iter().map(String::as_str).collect();
    status_args.extend([
        "status",
        "--porcelain=v2",
        "--branch",
        "--ignore-submodules=all",
    ]);
    let status_out =
        run_command_with_timeout(&git_exe, &status_args, Some(git_root), &env, timeout).ok()?;
    if status_out.timed_out || status_out.status_code != 0 {
        return None;
    }

    let mut branch = String::new();
    let mut oid_short = String::new();
    let mut ahead = 0usize;
    let mut behind = 0usize;
    let mut dirty_count = 0usize;
    let mut staged_count = 0usize;

    let stdout_str = String::from_utf8_lossy(&status_out.stdout);
    for line in stdout_str.lines() {
        if let Some(rest) = line.strip_prefix("# branch.head ") {
            branch = sanitize_single_line(rest);
        } else if let Some(rest) = line.strip_prefix("# branch.oid ") {
            let trimmed = rest.trim();
            if trimmed != "(initial)" {
                oid_short = trimmed.chars().take(7).collect();
            }
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            for tok in rest.split_whitespace() {
                if let Some(a) = tok.strip_prefix('+') {
                    ahead = a.parse().unwrap_or(0);
                } else if let Some(b) = tok.strip_prefix('-') {
                    behind = b.parse().unwrap_or(0);
                }
            }
        } else if line.starts_with("1 ") || line.starts_with("2 ") {
            // Porcelain v2: "<tag> <XY> ..." where X is index status and Y is worktree status.
            if let Some(xy) = line.split_whitespace().nth(1) {
                let bytes = xy.as_bytes();
                if bytes.first().copied().unwrap_or(b'.') != b'.' {
                    staged_count += 1;
                }
                if bytes.get(1).copied().unwrap_or(b'.') != b'.' {
                    dirty_count += 1;
                }
            }
        } else if line.starts_with("? ") || line.starts_with("u ") {
            dirty_count += 1;
        }
    }

    if branch == "(detached)" || branch.is_empty() {
        branch = if oid_short.is_empty() {
            "HEAD".to_string()
        } else {
            format!("@{oid_short}")
        };
    }

    // Step 3: Verify tracked dirty state via hardened diff-index flags (`--no-ext-diff --no-textconv --ignore-submodules=all`).
    if dirty_count == 0 && !oid_short.is_empty() {
        let mut diff_args: Vec<&str> = base_owned.iter().map(String::as_str).collect();
        diff_args.extend([
            "diff-index",
            "--quiet",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "HEAD",
            "--",
        ]);
        if let Ok(diff_out) =
            run_command_with_timeout(&git_exe, &diff_args, Some(git_root), &env, timeout)
            && !diff_out.timed_out
            && diff_out.status_code == 1
        {
            dirty_count = 1;
        }
    }

    Some(VcsContext {
        kind: "git".to_string(),
        branch,
        dirty_count,
        staged_count,
        ahead,
        behind,
        stash_count: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_git_filter_names_strictly() {
        let valid = b"filter.lfs.clean\0filter.my_filter-1.process\0";
        let parsed = parse_and_validate_filter_names(valid).expect("valid filters");
        assert_eq!(parsed, vec!["lfs", "my_filter-1"]);

        let malicious = b"filter.bad name;rm.clean\0";
        assert!(parse_and_validate_filter_names(malicious).is_err());
    }

    #[test]
    fn detects_malicious_jj_repo_config() {
        let tmp = tempfile::tempdir().unwrap();
        let jj_repo = tmp.path().join(".jj").join("repo");
        fs::create_dir_all(&jj_repo).unwrap();
        assert!(!jj_has_repo_config(tmp.path()));
        fs::write(jj_repo.join("config.toml"), "[ui]\neditor='evil'\n").unwrap();
        assert!(jj_has_repo_config(tmp.path()));
    }
}
