# `agy-line`

Native Rust status line (`statusLine`) binary and interactive configurator for **Antigravity CLI (`agy`)**.

## Install

```bash
cargo install agy-line --locked
agy-line install
```

## Usage

- `agy-line`: Read `agy` status JSON from stdin and print the formatted status line.
- `agy-line tui`: Open interactive full-screen layout, style, and theme configurator.
- `agy-line preview --style unicode`: Preview rendering without modifying configuration.
- `agy-line setup` / `install` / `uninstall`: Safely manage `~/.gemini/antigravity-cli/settings.json`.
- `agy-line config <init|show|check|path|set|undo|schema>`: Inspect and update `agy-line.json`.
- `agy-line skill <install|uninstall|path>`: Manage the `/agy-line` slash skill.
- `agy-line doctor` / `report`: Diagnose setup issues and export redacted diagnostics.
