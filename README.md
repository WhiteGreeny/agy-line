# `agy-line`

English | [简体中文](README.zh-CN.md)

A fast, zero-runtime-dependency Rust status line (`statusLine`) for **Antigravity CLI (`agy`)**, supporting **Windows**, **Linux**, and **macOS** natively.

---

## Preview

### Render Styles (`powerline` / `capsule` / `unicode` / `plain`)

![Render Styles Preview](docs/images/styles-preview.png)

### Built-in Theme Palettes (`default` / `nord` / `gruvbox` / `catppuccin` / `tokyo-night` / `minimal`)

![Themes Gallery](docs/images/themes-gallery.png)

### Interactive TUI Configurator (`agy-line tui`)

![Interactive TUI Configurator](docs/images/tui-configurator.png)

---

## Key Features

- **Zero Runtime Dependencies & Fast Startup**: Single static native binary with bounded stdin reading (`1 MiB`) and short-TTL VCS caching (`1.2s`).
- **Powerline Default + Instant Unicode/Plain Fallback**: Ships with Nerd Font `powerline` segments (including rounded `capsule` mode) with explicit PUA single-column display-width guarantees, plus one-command switching to `unicode` (no Nerd Font required) or `plain` ASCII.
- **Six Themes & Three Presets**: `default`, `nord`, `gruvbox`, `catppuccin`, `tokyo-night`, `minimal` paired with `default`, `compact`, and `activity` 2D layouts (`lines: Vec<LineConfig>`).
- **24 Built-in Widgets**: `model`, `project`, `git`, `context`, `usage` (with burn-rate & ETA prediction), `cost` (with local `pricing.models` overrides & $O(1)$ rolling ledger), `tools`, `skills`, `mcp`, `agents`, `tasks`, `duration`, `speed`, `sessionTokens`, `promptCache`, `cacheHitRate`, `memory`, `environment`, `auth`, `version`, `sessionName`, `extra`, `custom`, `flexSpacer`.
- **Isolated Namespace**: Uses `~/.gemini/antigravity-cli/agy-line.json`, `~/.gemini/antigravity-cli/agy-line-data/`, `AGY_LINE_*` environment variables, and `"agy-line"` hooks. Never conflicts with other status lines.
- **Hardened Security Model**: Pure logic core (`agy-line-core` with zero fs/process/net/env dependencies), adversarial Git/JJ config neutralization, Windows PATH-only binary resolution + Job Object / Unix `killpg` timeouts (`<= 200ms`), `memchr` $O(\Delta)$ transcript cursor, third-party `statusLine` backup/replace protection, and redacted diagnostics.

---

## Installation

### Quick Start: Let `agy` Install It for You

Copy and paste the following prompt directly into `agy`:

```text
Please install and configure agy-line (https://github.com/WhiteGreeny/agy-line) for my Antigravity CLI statusLine:
1. Check my OS/architecture and prefer installing the prebuilt binary from GitHub Releases:
   - Download the matching latest release archive and `SHA256SUMS` from https://github.com/WhiteGreeny/agy-line/releases, verify the SHA-256 checksum, extract `agy-line` (`agy-line.exe` on Windows) into a directory on my `PATH` (e.g. `~/.local/bin` on Linux/macOS or `%LOCALAPPDATA%\Programs\agy-line` on Windows, adding it to User `PATH` if needed), and verify `agy-line --version`.
   - Only if no matching prebuilt binary is available for my platform (or download fails), fall back to `cargo install --git https://github.com/WhiteGreeny/agy-line --locked` if `cargo` is installed.
2. Run `agy-line setup --dry-run` to inspect `~/.gemini/antigravity-cli/settings.json`.
   - If no conflicting third-party `statusLine` exists, run `agy-line install`.
   - If an existing third-party `statusLine` is detected, stop and ask for my confirmation before running `agy-line install --replace --yes` (which backs it up first).
3. Run `agy-line skill install` to install the `/agy-line` skill, verify with `agy-line doctor` and `agy-line preview --style powerline`, and ask whether I want to switch to `unicode` mode if my terminal does not use a Nerd Font.
```

### Option 1: Download Prebuilt Binary from GitHub Releases (Recommended)

Download the archive for your OS/architecture from the [Releases page](https://github.com/WhiteGreeny/agy-line/releases) (no Rust toolchain required; verify checksums against `SHA256SUMS`):

| Platform | Target Architecture | Archive Format |
| :--- | :--- | :--- |
| Windows (x64) | `x86_64-pc-windows-msvc` | `.zip` |
| Windows (ARM64) | `aarch64-pc-windows-msvc` | `.zip` |
| Linux (x64, static musl) | `x86_64-unknown-linux-musl` | `.tar.gz` |
| Linux (ARM64, static musl) | `aarch64-unknown-linux-musl` | `.tar.gz` |
| macOS (Apple Silicon) | `aarch64-apple-darwin` | `.tar.gz` |
| macOS (Intel) | `x86_64-apple-darwin` | `.tar.gz` |

#### Windows (PowerShell)

Extract `agy-line.exe` into a folder on your `PATH` (for example `%LOCALAPPDATA%\Programs\agy-line`):

```powershell
# Example for v0.1.0 (x64)
Invoke-WebRequest -Uri "https://github.com/WhiteGreeny/agy-line/releases/download/v0.1.0/agy-line-v0.1.0-x86_64-pc-windows-msvc.zip" -OutFile "$env:TEMP\agy-line.zip"
$dest = "$env:LOCALAPPDATA\Programs\agy-line"
Expand-Archive -Path "$env:TEMP\agy-line.zip" -DestinationPath $dest -Force
# Add $dest to User PATH if not already present, then verify:
& "$dest\agy-line.exe" --version
```

#### Linux / macOS

```bash
# Example for Linux x86_64 (replace tag & target as needed)
curl -LO "https://github.com/WhiteGreeny/agy-line/releases/download/v0.1.0/agy-line-v0.1.0-x86_64-unknown-linux-musl.tar.gz"
tar -xzf agy-line-v0.1.0-x86_64-unknown-linux-musl.tar.gz
mkdir -p ~/.local/bin
install -m 755 agy-line ~/.local/bin/agy-line
agy-line --version
```

### Option 2: Build from Source via Cargo (Optional)

If you prefer compiling from source with Rust/Cargo:

```bash
cargo install --git https://github.com/WhiteGreeny/agy-line --locked
```

Once published on `crates.io`:

```bash
cargo install agy-line --locked
```

Or from a local clone:

```bash
git clone https://github.com/WhiteGreeny/agy-line.git
cd agy-line
cargo install --path crates/agy-line --locked
```

> Make sure Cargo's binary directory (`~/.cargo/bin` on Linux/macOS or `%USERPROFILE%\.cargo\bin` on Windows) is in your `PATH`.

> **Note (Nerd Font)**: The default `powerline` style uses Nerd Font icons and Powerline arrows (e.g. `CaskaydiaMono Nerd Font` or `JetBrainsMono Nerd Font`). If your terminal does not use a Nerd Font, switch cleanly with `agy-line config set '{"style":"unicode"}'`.

---

## Setup & Binding with `agy`

### 1. Preview First (Read-Only)

Test rendering before modifying any host files:

```bash
agy-line preview --style powerline
agy-line preview --style unicode --theme tokyo-night
agy-line preview --plain
```

### 2. Bind `agy-line` into `agy` (`install` / `setup`)

`agy-line` provides two closely related commands for wiring into `~/.gemini/antigravity-cli/settings.json`:

- **`agy-line install`**: Quick bind — resolves the current executable path (`current_exe()`), initializes `agy-line.json` if missing, and writes the `statusLine` entry into `settings.json`.
- **`agy-line setup`**: Full setup — supports `--configure-only` (update `agy-line.json` without touching `settings.json`), `--preset <name>`, `--set '<json>'`, `--dry-run`, `--replace`, `--yes`, and `--json`.

#### Standard Setup Flow

```bash
# 1. Dry-run inspection (shows what would change without writing)
agy-line setup --dry-run

# 2. Bind agy-line into ~/.gemini/antigravity-cli/settings.json
agy-line install
```

Or initialize with a specific preset/theme in one step:

```bash
agy-line setup --preset activity --set '{"style":"powerline","theme":"tokyo-night"}'
```

#### Protecting Existing Third-Party `statusLine` Entries

If `~/.gemini/antigravity-cli/settings.json` already contains another `statusLine` (such as `agy-hud` or a custom script), `install` and `setup` refuse to overwrite it silently. Pass `--replace` (or confirm interactively in a TTY) to back up the original entry to `settings.json.agy-line-backup.json` before replacing:

```bash
agy-line install --replace --yes
```

#### Generated `settings.json` Entry

- **Linux / macOS** (single-quoted for `sh -c`):
  ```json
  {
    "statusLine": {
      "type": "command",
      "command": "'/home/user/.cargo/bin/agy-line'",
      "enabled": true,
      "padding": 0,
      "stack_with_default": false
    }
  }
  ```
- **Windows** (unquoted metacharacter-safe path so `cmd /c` does not double-escape quotes):
  ```json
  {
    "statusLine": {
      "type": "command",
      "command": "C:\\Users\\name\\.cargo\\bin\\agy-line.exe",
      "enabled": true,
      "padding": 0,
      "stack_with_default": false
    }
  }
  ```

#### Uninstall & Lossless Restore

Restores your backed-up previous `statusLine` (or removes `statusLine` if none existed before):

```bash
agy-line uninstall
```

---

## Configuration & Commands

### Interactive TUI Configurator

```bash
agy-line tui
```

Switch styles (`s`), themes (`t`), presets (`p`), languages (`l`), capsule pills (`c`), reorder/add/remove widgets across rows, and save atomically (`w`).

### CLI Configuration (`agy-line config`)

Config file location: `~/.gemini/antigravity-cli/agy-line.json` (Windows: `%USERPROFILE%\.gemini\antigravity-cli\agy-line.json`; override via `AGY_LINE_CONFIG`).

```bash
agy-line init --preset default
agy-line config path
agy-line config show
agy-line config check
agy-line config schema
agy-line config set '{"style":"unicode","language":"zh-Hans","theme":"nord"}'
agy-line config undo
```

#### Custom Model Pricing Overrides (`pricing.models`)

Override or add custom model token pricing (USD per 1M tokens) without waiting for a release:

```bash
agy-line config set '{
  "pricing": {
    "models": {
      "gemini-4-neon": {
        "inputPerMillion": 0.30,
        "outputPerMillion": 2.50,
        "cacheReadPerMillion": 0.03
      }
    }
  }
}'
```

### Agent Skill (`/agy-line`) & Lifecycle Hooks

```bash
# Install the /agy-line slash skill (~/.gemini/antigravity-cli/skills/agy-line/SKILL.md)
agy-line skill install

# Print hook configuration under the "agy-line" namespace for .agents/hooks.json
agy-line hooks
```

### Diagnostics & Environment Variables

```bash
agy-line doctor          # Local installation & toolchain diagnostics
agy-line report          # Strictly redacted diagnostic JSON (no emails/prompts/args)
agy-line preview --last  # Preview using last sanitized stdin frame
```

| Environment Variable | Purpose |
| :--- | :--- |
| `AGY_LINE_CONFIG` | Override path to `agy-line.json` |
| `AGY_LINE_DATA_DIR` | Override path to `agy-line-data/` |
| `AGY_LINE_DISABLE=1` | Suppress status line output cleanly |
| `AGY_LINE_ALLOW_EXTRA_CMD=1` | Allow running `widgets.extraCmd` probe |
| `NO_COLOR=1` | Disable ANSI colors |

---

## Architecture & Development

See [docs/architecture.md](docs/architecture.md) for workspace separation (`agy-line-core` vs `agy-line`), security boundaries, and testing details.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## License

[MIT](LICENSE)
