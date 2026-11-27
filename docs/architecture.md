# Architecture Overview

`agy-line` is a native Rust status line (`statusLine`) for **Antigravity CLI (`agy`)**, split into a pure rendering kernel and a hardened cross-platform host adapter.

## Workspace Layout

```text
crates/
├── agy-line-core/   # Pure logic & rendering kernel (zero fs/process/net/env I/O)
└── agy-line/        # CLI binary, host collectors, installer, and ratatui TUI
```

### 1. Pure Core (`crates/agy-line-core`)

`agy-line-core` contains no filesystem, subprocess, network, or environment access and is verified against `wasm32-unknown-unknown` in CI:

- **`config`**: Declarative `AgyLineConfig` (`lines: Vec<LineConfig>`, presets, color overrides, `pricing.models`, `manualOnly` path guards), tolerant per-field normalization (`normalize_and_inspect`), validation, and JSON Schema export (`schemars`).
- **`theme`**: `powerline` (default Nerd Font segments), `unicode` (standard Unicode fallback without PUA icons), and `plain` (ASCII) styles across six palettes (`default`, `nord`, `gruvbox`, `catppuccin`, `tokyo-night`, `minimal`).
- **`terminal`**: Grapheme-aware column width and ANSI/OSC 8 state-machine truncation/wrapping (`unicode-segmentation` + `unicode-width`), pinning Powerline/Nerd Font PUA glyphs to width `1` so right-alignment and narrow folding stay aligned.
- **`sanitize`**: Strips ANSI/CSI/OSC escapes, C0/C1 controls, and Unicode Bidi override/isolate characters; provides email redaction for diagnostics.
- **`pricing`**: Normalized model key matching (`model.id` then `model.display_name`) with `pricing.models` taking precedence over built-in rates.
- **`state` / `metrics` / `render`**: All-optional `RawPayload` deserialization, `HudState` normalization, quota burn-rate forecasting, localization (`en`, `zh-Hans`, `zh-Hant`), and 2D line/widget rendering across 24 widget kinds.

### 2. Host Runtime & Collectors (`crates/agy-line`)

- **`platform`**: Cross-platform path resolution (`~/.gemini/antigravity-cli/agy-line.json` and `agy-line-data/`), shell command quoting/validation (`sh -c` single quotes on POSIX, metacharacter-safe unquoted paths on Windows to avoid `cmd /c` quote double-escaping), PATH-only executable lookup, and process liveness checks.
- **`runtime`**:
  - `input`: Bounded stdin reader capped at 1 MiB.
  - `io`: Symlink/FIFO-safe regular file reads (`O_NONBLOCK | O_NOFOLLOW` on Unix; `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` + file-index fingerprinting on Windows), atomic writes, and self-healing directory locks (`{ pid, created_at_ms }`).
  - `cmd`: Subprocess timeout runner (`<= 200ms`) with Unix `killpg` and Windows `CREATE_NO_WINDOW` + Job Object (`KILL_ON_JOB_CLOSE`) cleanup.
  - `pipeline`: Concurrent `std::thread::scope` collector execution under a 300ms global budget.
- **`collectors`**:
  - `vcs`: Hardened Git (`GIT_NO_LAZY_FETCH=1`, `core.fsmonitor=false`, `protocol.allow=never`, dynamic `filter.*` neutralization, `--no-ext-diff --no-textconv --ignore-submodules=all`) and Jujutsu (refuses `.jj/config.toml` / `.jj/repo/config.toml`) probing with a short-TTL cache.
  - `transcript`: `memchr` $O(\Delta)$ byte-stream cursor with head/tail 4 KiB SHA-256 verification under validated `brain/<UUID>` paths.
  - `hooks`: Incremental `closed_until_step` hook state (`PreToolUse` always allows; never logs prompts, command arguments, or emails).
  - `cost`: Positive-delta official billing ledger with an $O(1)$ rolling `cost/summary.json` index (local estimates never pollute ledgers).
  - `quota_sync` & `system`: Cross-process quota snapshots, `sysinfo` native RAM probing, workspace config counts, and read-only `orchestrator.planner` effort fallback.
- **`commands`**: `setup`/`install`/`uninstall` (with backup and third-party `statusLine` protection), `config`, `skill` (SHA-256 tamper protection), `doctor`/`report` (redacted diagnostics), `preview`, and the full-screen `ratatui` configurator (`tui`).
