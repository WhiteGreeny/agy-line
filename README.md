# `agy-line`

High-speed, zero-runtime-dependency Rust status line (`statusLine`) for **Antigravity CLI (`agy`)**, supporting Windows, Linux, and macOS natively.

## Highlights

- **Sub-15ms cold start**: Compiled native static binary with bounded stdin reading and short-TTL VCS caching.
- **Powerline by default + Unicode fallback**: Ships with rich `powerline` segments (Nerd Font icons & arrows with explicit PUA display-width guarantees) and one-click `unicode` / `plain` fallback modes.
- **Isolated namespace**: Uses `~/.gemini/antigravity-cli/agy-line.json`, `~/.gemini/antigravity-cli/agy-line-data/`, `AGY_LINE_*` environment variables, and `"agy-line"` hooks. Never conflicts with other status lines.
- **Pure core architecture**: `agy-line-core` has zero `std::fs`, `std::process`, `std::net`, or environment dependencies and compiles cleanly to `wasm32-unknown-unknown`.
- **Hardened host collectors**: Safe Git/JJ repository probing, `memchr` $O(\Delta)$ transcript cursor, $O(1)$ cost summary ledger, quota burn-rate prediction, and zero-popup Windows Job Object / POSIX process-group timeouts.
- **Interactive TUI & CLI**: Full-screen `ratatui` configurator (`agy-line tui`), atomic `settings.json` installer, JSON Schema export, and redacted diagnostic reporting.

## Installation

```bash
cargo install agy-line --locked
agy-line install
```

## Quick Commands

```bash
agy-line preview --style powerline
agy-line preview --style unicode --theme tokyo-night
agy-line tui
agy-line setup --dry-run
agy-line config schema
agy-line skill install
agy-line doctor
```
