//! Bounded stdin reader capped at 1 MiB to guarantee O(1) memory footprint.

use std::io::{IsTerminal, Read};

pub const MAX_STDIN_BYTES: usize = 1024 * 1024;

/// Reads stdin up to `MAX_STDIN_BYTES` (returns empty if stdin is a TTY or EOF).
pub fn read_bounded_stdin() -> Vec<u8> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Vec::new();
    }
    let mut handle = stdin.lock().take((MAX_STDIN_BYTES + 1) as u64);
    let mut buf = Vec::with_capacity(4096);
    if handle.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    if buf.len() > MAX_STDIN_BYTES {
        buf.truncate(MAX_STDIN_BYTES);
    }
    buf
}
