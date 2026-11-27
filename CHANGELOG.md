# Changelog

All notable changes to `agy-line` will be documented in this file.

## [0.1.0] - 2026-11-27

### Added
- Initial Rust workspace architecture splitting `agy-line-core` (pure rendering & domain logic) from `agy-line` (CLI & cross-platform host adapters).
- Default `powerline` rendering style with explicit Nerd Font PUA column-width handling, plus one-click `unicode` and `plain` fallback modes.
- Six built-in color palettes: `default`, `nord`, `gruvbox`, `catppuccin`, `tokyo-night`, `minimal`.
- Free 2D line/widget layout engine (`lines: Vec<LineConfig>`) with `default`, `compact`, and `activity` presets and i18n (`en`, `zh-Hans`, `zh-Hant`).
- Local configuration model pricing overrides (`pricing.models`) with normalized key matching and safety bounds.
- Cross-platform hardened Git & Jujutsu VCS probing with TTL cache, `memchr`-based incremental transcript cursor, incremental hook tracking, $O(1)$ rolling cost ledger, quota burn-rate forecasting, and zero-subprocess `sysinfo` memory detection.
- Atomic `settings.json` installer (`setup` / `install` / `uninstall`) with self-healing locks, third-party `statusLine` protection, SHA-256 guarded `/agy-line` skill installer, redacted diagnostics (`doctor` / `report`), and interactive `ratatui` TUI configurator (`agy-line tui`).
