//! O(delta) memchr byte-stream transcript cursor with head/tail 4 KiB SHA-256 verification.

use crate::platform::{AgyPaths, has_parent_traversal};
use crate::runtime::io::{
    FileFingerprint, atomic_write_bytes, open_regular_readonly, read_bounded_file,
    read_file_from_offset,
};
use agy_line_core::state::{RawPayload, TranscriptContext};
use chrono::DateTime;
use memchr::{memchr_iter, memmem};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const CHUNK_HASH_BYTES: usize = 4096;
pub const MAX_LINE_PARSE_BYTES: usize = 256 * 1024;
pub const DELTA_CHUNK_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct TranscriptCursor {
    offset: u64,
    dev: u64,
    ino: u64,
    ctime_ns: i128,
    head_sha256: String,
    tail_sha256: String,
    stats: TranscriptContext,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

fn normalize_path_str(p: &Path) -> String {
    p.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// Resolves and strictly validates the transcript path against CLI or Desktop brain locations.
pub fn resolve_safe_transcript_path(
    raw: &RawPayload,
    paths: &AgyPaths,
) -> Option<(String, PathBuf)> {
    let mut candidate_uuid: Option<String> = raw
        .primary_id()
        .and_then(|id| uuid::Uuid::parse_str(id.trim()).ok())
        .map(|u| u.to_string());

    if let Some(raw_tp) = raw.transcript_path.as_deref() {
        let p = Path::new(raw_tp);
        if has_parent_traversal(p) {
            return None;
        }
        let norm_tp = normalize_path_str(p);
        let cli_prefix = format!("{}/brain/", normalize_path_str(&paths.cli_root));
        let desktop_prefix = format!("{}/brain/", normalize_path_str(&paths.desktop_root));
        let suffix = "/.system_generated/logs/transcript.jsonl";

        let matched_uuid = norm_tp
            .strip_prefix(&cli_prefix)
            .or_else(|| norm_tp.strip_prefix(&desktop_prefix))
            .and_then(|rest| rest.strip_suffix(suffix))
            .and_then(|u| uuid::Uuid::parse_str(u).ok())
            .map(|u| u.to_string());

        #[cfg(windows)]
        let matched_uuid = matched_uuid.or_else(|| {
            let lower_tp = norm_tp.to_ascii_lowercase();
            let lower_cli = cli_prefix.to_ascii_lowercase();
            let lower_desk = desktop_prefix.to_ascii_lowercase();
            lower_tp
                .strip_prefix(&lower_cli)
                .or_else(|| lower_tp.strip_prefix(&lower_desk))
                .and_then(|rest| rest.strip_suffix(suffix))
                .and_then(|u| uuid::Uuid::parse_str(u).ok())
                .map(|u| u.to_string())
        });

        if let Some(u) = matched_uuid {
            return Some((u, p.to_path_buf()));
        }
    }

    let uuid_str = candidate_uuid.take()?;
    let derived = paths
        .cli_root
        .join("brain")
        .join(&uuid_str)
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    Some((uuid_str, derived))
}

/// Incrementally collects transcript stats using O(delta) cursor seeks and head/tail 4KiB SHA-256 verification.
pub fn collect_transcript(raw: &RawPayload, paths: &AgyPaths) -> Option<TranscriptContext> {
    let (session_uuid, transcript_path) = resolve_safe_transcript_path(raw, paths)?;
    let cursor_path = paths
        .data_dir
        .join("cursors")
        .join(format!("{session_uuid}.json"));

    let (mut file, fp) = open_regular_readonly(&transcript_path).ok()?;
    if fp.size == 0 {
        return Some(TranscriptContext::default());
    }

    let head_len = fp.size.min(CHUNK_HASH_BYTES as u64) as usize;
    let mut head_buf = vec![0u8; head_len];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut head_buf).ok()?;
    let head_sha256 = sha256_hex(&head_buf);

    let saved_cursor = read_bounded_file(&cursor_path, 512 * 1024)
        .ok()
        .and_then(|(b, _)| serde_json::from_slice::<TranscriptCursor>(&b).ok());

    let mut cursor = match saved_cursor {
        Some(c)
            if c.offset <= fp.size
                && c.head_sha256 == head_sha256
                && fingerprint_matches(&c, &fp) =>
        {
            if c.offset == 0 {
                c
            } else {
                // Verify 4 KiB tail immediately preceding `c.offset` (<= 8 KiB total verification).
                let tail_start = c.offset.saturating_sub(CHUNK_HASH_BYTES as u64);
                let tail_len = (c.offset - tail_start) as usize;
                let mut tail_buf = vec![0u8; tail_len];
                if file.seek(SeekFrom::Start(tail_start)).is_ok()
                    && file.read_exact(&mut tail_buf).is_ok()
                    && sha256_hex(&tail_buf) == c.tail_sha256
                {
                    c
                } else {
                    TranscriptCursor::default()
                }
            }
        }
        _ => TranscriptCursor::default(),
    };

    if cursor.offset == fp.size {
        return Some(cursor.stats);
    }

    // Stream only new delta bytes from `cursor.offset` to EOF in bounded slices.
    let mut scan_offset = cursor.offset;
    let mut carry: Vec<u8> = Vec::new();
    let mut processed_up_to = cursor.offset;

    while scan_offset < fp.size {
        let to_read = ((fp.size - scan_offset) as usize).min(DELTA_CHUNK_BYTES);
        let (chunk, _) = read_file_from_offset(&transcript_path, scan_offset, to_read).ok()?;
        if chunk.is_empty() {
            break;
        }
        let chunk_len = chunk.len() as u64;
        carry.extend_from_slice(&chunk);

        let mut line_start = 0usize;
        for nl_pos in memchr_iter(b'\n', &carry) {
            let line = &carry[line_start..nl_pos];
            process_transcript_line(line, &mut cursor.stats);
            line_start = nl_pos + 1;
        }
        processed_up_to = scan_offset + chunk_len - (carry.len() - line_start) as u64;
        carry.drain(..line_start);
        scan_offset += chunk_len;
    }

    if !carry.is_empty() && processed_up_to + carry.len() as u64 == fp.size {
        // Handle trailing line without newline only if it is valid JSON.
        if carry.trim_ascii().ends_with(b"}") {
            process_transcript_line(&carry, &mut cursor.stats);
            processed_up_to = fp.size;
        }
    }

    let tail_start = processed_up_to.saturating_sub(CHUNK_HASH_BYTES as u64);
    let tail_len = (processed_up_to - tail_start) as usize;
    let tail_sha256 = if tail_len > 0 {
        let mut tail_buf = vec![0u8; tail_len];
        if file.seek(SeekFrom::Start(tail_start)).is_ok() && file.read_exact(&mut tail_buf).is_ok()
        {
            sha256_hex(&tail_buf)
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    cursor.offset = processed_up_to;
    cursor.dev = fp.dev;
    cursor.ino = fp.ino;
    cursor.ctime_ns = fp.ctime_ns;
    cursor.head_sha256 = head_sha256;
    cursor.tail_sha256 = tail_sha256;

    if let Ok(bytes) = serde_json::to_vec(&cursor) {
        let _ = atomic_write_bytes(&cursor_path, &bytes);
    }

    Some(cursor.stats)
}

fn fingerprint_matches(c: &TranscriptCursor, fp: &FileFingerprint) -> bool {
    let dev_ino_ok = !(c.dev != 0 && fp.dev != 0 && (c.dev != fp.dev || c.ino != fp.ino));
    #[cfg(windows)]
    {
        dev_ino_ok && !(c.ctime_ns != 0 && fp.ctime_ns != 0 && c.ctime_ns != fp.ctime_ns)
    }
    #[cfg(not(windows))]
    {
        dev_ino_ok
    }
}

/// Pre-filters byte line via `memchr::memmem` and skips oversized non-relevant `GENERIC` payloads.
fn process_transcript_line(line: &[u8], stats: &mut TranscriptContext) {
    let trimmed = line.trim_ascii();
    if trimmed.is_empty() {
        return;
    }

    let is_planner = memmem::find(trimmed, b"PLANNER_RESPONSE").is_some();
    let is_user = !is_planner && memmem::find(trimmed, b"USER_INPUT").is_some();
    let is_generic = !is_planner && !is_user && memmem::find(trimmed, b"GENERIC").is_some();

    if !is_planner && !is_user && !is_generic {
        return;
    }
    // Skip giant GENERIC tool stdout lines without full JSON deserialization.
    if is_generic && trimmed.len() > MAX_LINE_PARSE_BYTES {
        return;
    }
    if trimmed.len() > MAX_LINE_PARSE_BYTES * 4 {
        return;
    }

    let Ok(val) = serde_json::from_slice::<Value>(trimmed) else {
        return;
    };

    if let Some(ts_str) = val.get("created_at").and_then(Value::as_str)
        && let Ok(dt) = DateTime::parse_from_rfc3339(ts_str)
    {
        let ms = dt.timestamp_millis();
        stats.first_timestamp_ms = Some(stats.first_timestamp_ms.map_or(ms, |prev| prev.min(ms)));
        stats.last_timestamp_ms = Some(stats.last_timestamp_ms.map_or(ms, |prev| prev.max(ms)));
    }

    let ev_type = val.get("type").and_then(Value::as_str).unwrap_or("");
    match ev_type {
        "USER_INPUT" => {
            stats.user_turns += 1;
        }
        "PLANNER_RESPONSE" => {
            if let Some(m) = val.get("model").and_then(Value::as_str) {
                stats.latest_model = Some(m.to_string());
            }
            stats.input_tokens = stats
                .input_tokens
                .saturating_add(val.get("input_tokens").and_then(Value::as_u64).unwrap_or(0));
            stats.output_tokens = stats.output_tokens.saturating_add(
                val.get("output_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            );
            stats.cache_read_tokens = stats.cache_read_tokens.saturating_add(
                val.get("cache_read_tokens")
                    .or_else(|| val.get("cache_read_input_tokens"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            );
            stats.cache_write_tokens = stats.cache_write_tokens.saturating_add(
                val.get("cache_creation_input_tokens")
                    .or_else(|| val.get("cache_write_tokens"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            );
            if let Some(tcalls) = val.get("tool_calls").and_then(Value::as_array) {
                stats.tool_calls_total = stats.tool_calls_total.saturating_add(tcalls.len() as u64);
                stats.completed_tools = stats.completed_tools.saturating_add(tcalls.len() as u64);
                stats.active_tools = tcalls
                    .iter()
                    .filter_map(|tc| tc.get("name").and_then(Value::as_str).map(String::from))
                    .collect();
            } else {
                stats.active_tools.clear();
            }
        }
        "GENERIC" => {
            // If a GENERIC step represents tool completion, active_tools clears when DONE.
            if val.get("status").and_then(Value::as_str) == Some("DONE") {
                stats.active_tools.clear();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn incremental_cursor_reads_only_delta_on_large_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AgyPaths::from_home(dir.path().to_path_buf());
        let conv_id = "7c029633-5853-4de8-9796-87f8332bbd85";
        let log_path = paths
            .cli_root
            .join("brain")
            .join(conv_id)
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        std::fs::create_dir_all(log_path.parent().unwrap()).unwrap();

        {
            let mut f = std::fs::File::create(&log_path).unwrap();
            writeln!(
                f,
                r#"{{"step_index":0,"type":"USER_INPUT","created_at":"2026-11-27T00:55:32Z","content":"secret prompt"}}"#
            )
            .unwrap();
            // Pad > 16 MiB with giant GENERIC events to simulate huge session transcript.
            let filler = "x".repeat(4096);
            let big_line = format!(
                r#"{{"step_index":1,"type":"GENERIC","status":"DONE","content":"{filler}"}}"#
            );
            for _ in 0..4200 {
                writeln!(f, "{big_line}").unwrap();
            }
            writeln!(
                f,
                r#"{{"step_index":2,"type":"PLANNER_RESPONSE","created_at":"2026-11-27T00:56:00Z","model":"gemini-4-hydrogen-xhigh","input_tokens":1000,"output_tokens":200,"cache_read_tokens":400}}"#
            )
            .unwrap();
        }
        let size = std::fs::metadata(&log_path).unwrap().len();
        assert!(size > 16 * 1024 * 1024);

        let raw = RawPayload {
            conversation_id: Some(conv_id.to_string()),
            ..Default::default()
        };
        let first = collect_transcript(&raw, &paths).unwrap();
        assert_eq!(first.user_turns, 1);
        assert_eq!(first.input_tokens, 1000);
        assert_eq!(first.output_tokens, 200);
        assert_eq!(first.cache_read_tokens, 400);

        // Append one small delta line and verify incremental update.
        {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&log_path)
                .unwrap();
            writeln!(
                f,
                r#"{{"step_index":3,"type":"PLANNER_RESPONSE","created_at":"2026-11-27T00:57:00Z","model":"gemini-4-hydrogen-xhigh","input_tokens":500,"output_tokens":100,"tool_calls":[{{"name":"read_file"}}]}}"#
            )
            .unwrap();
        }
        let second = collect_transcript(&raw, &paths).unwrap();
        assert_eq!(second.input_tokens, 1500);
        assert_eq!(second.output_tokens, 300);
        assert_eq!(second.tool_calls_total, 1);
    }

    #[test]
    fn rejects_arbitrary_transcript_path_outside_brain() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AgyPaths::from_home(dir.path().to_path_buf());
        let raw = RawPayload {
            transcript_path: Some("/etc/passwd".to_string()),
            ..Default::default()
        };
        assert!(resolve_safe_transcript_path(&raw, &paths).is_none());
    }
}
