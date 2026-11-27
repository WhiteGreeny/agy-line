---
name: agy-line
description: >-
  Manage and customize the agy-line status line for Antigravity CLI (agy).
  Use when the user asks to configure, preview, troubleshoot, switch styles
  (powerline/unicode/plain), change themes, adjust pricing overrides, or
  install/uninstall the agy-line statusLine.
---

# agy-line Status Line Skill

Use the `agy-line` CLI to inspect, preview, configure, and diagnose the `agy` status line.

## Common Workflows

1. **Preview Styles & Themes**:
   - Powerline (default): `agy-line preview --style powerline`
   - Unicode fallback (no Nerd Font needed): `agy-line preview --style unicode`
   - Preview with last captured frame: `agy-line preview --last`
2. **Switch Style or Theme**:
   - Switch to Unicode: `agy-line config set '{"style":"unicode"}'`
   - Switch theme: `agy-line config set '{"theme":"tokyo-night"}'`
   - Undo last config edit: `agy-line config undo`
3. **Interactive TUI Configurator**:
   - Launch in a terminal: `agy-line tui`
4. **Install / Uninstall in `settings.json`**:
   - Dry-run check: `agy-line setup --dry-run`
   - Install or update binding: `agy-line install`
   - Replace an existing third-party statusLine (after user confirmation): `agy-line setup --replace --yes`
   - Restore previous binding: `agy-line uninstall`
5. **Diagnostics**:
   - Local check: `agy-line doctor`
   - Redacted report: `agy-line report`
   - Validate config: `agy-line config check`
