//! Full-screen `ratatui` interactive configurator with live top status-line preview,
//! style/theme/preset/language switching, 2D `lines` widget editing, and atomic save.

use crate::commands::config_cmd::{load_config, save_config_with_undo};
use crate::commands::doctor::load_last_frame;
use crate::platform::AgyPaths;
use agy_line_core::state::{
    CollectedContext, CostSummaryContext, MemoryContext, QuotaBucketState, RawPayload, VcsContext,
};
use agy_line_core::{
    AgyLineConfig, HudState, Language, LineConfig, PresetName, RenderOptions, RenderStyle,
    ThemeName, WidgetKind, WidgetSpec, preset_lines, render_frame,
};
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph};
use std::io::{self, IsTerminal};
use std::time::Duration;

struct TuiTerminalGuard;

impl TuiTerminalGuard {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        execute!(io::stdout(), EnterAlternateScreen)?;
        Ok(Self)
    }
}

impl Drop for TuiTerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

pub fn build_preview_state(paths: &AgyPaths, cfg: &AgyLineConfig) -> HudState {
    let raw = load_last_frame(paths).unwrap_or_else(|| {
        RawPayload::parse_tolerant(
            r#"{
                "model": { "id": "gemini-4-hydrogen-xhigh", "display_name": "Gemini 4 Hydrogen", "effort": "XHigh" },
                "cwd": "workspace/agy-line",
                "terminal_width": 110,
                "version": "1.12.0",
                "plan_tier": "Ultra",
                "context_window": { "used_percentage": 38.0, "context_window_size": 1000000, "current_usage": { "input_tokens": 380000 } },
                "cost": { "total_usd": 0.48 },
                "subagents": [{ "name": "worker", "status": "running" }]
            }"#,
        )
    });
    let mut ctx = CollectedContext {
        now_ms: crate::runtime::io::now_epoch_ms(),
        vcs: Some(VcsContext {
            kind: "git".to_string(),
            branch: "main".to_string(),
            dirty_count: 1,
            staged_count: 1,
            ahead: 2,
            behind: 0,
            stash_count: 0,
        }),
        cost_summary: Some(CostSummaryContext {
            today_usd: 1.85,
            week_usd: 7.40,
        }),
        memory: Some(MemoryContext {
            used_bytes: 9 * 1024 * 1024 * 1024,
            total_bytes: 32 * 1024 * 1024 * 1024,
        }),
        ..Default::default()
    };
    let mut state = HudState::from_inputs(&raw, &ctx, cfg);
    if state.quota_buckets.is_empty() {
        state.quota_buckets.push(QuotaBucketState {
            name: "gemini-5h".to_string(),
            remaining_fraction: 0.78,
            used_fraction: 0.22,
            reset_in_seconds: Some(12_600),
            window_seconds: 18_000,
        });
    }
    if state.duration_secs.is_none() {
        ctx.transcript = None;
        state.duration_secs = Some(265);
        state.completed_tools = 14;
    }
    state
}

/// Converts an ANSI SGR styled line into `ratatui::text::Line` for live preview rendering.
fn ansi_to_ratatui_line(s: &str) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut style = Style::default();
    let mut text = String::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == 0x1B && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            if !text.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut text), style));
            }
            let mut j = i + 2;
            while j < bytes.len() && !(0x40..=0x7E).contains(&bytes[j]) {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'm' {
                let codes = &s[i + 2..j];
                style = apply_sgr_codes(style, codes);
            }
            i = (j + 1).min(bytes.len());
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        text.push(ch);
        i += ch.len_utf8();
    }
    if !text.is_empty() {
        spans.push(Span::styled(text, style));
    }
    Line::from(spans)
}

fn apply_sgr_codes(mut style: Style, codes_str: &str) -> Style {
    if codes_str.is_empty() {
        return Style::default();
    }
    let nums: Vec<u16> = codes_str
        .split(';')
        .filter_map(|p| p.parse::<u16>().ok())
        .collect();
    let mut idx = 0usize;
    while idx < nums.len() {
        match nums[idx] {
            0 => style = Style::default(),
            1 => style = style.add_modifier(Modifier::BOLD),
            22 => style = style.remove_modifier(Modifier::BOLD),
            30..=37 => style = style.fg(ansi16_color((nums[idx] - 30) as u8, false)),
            39 => style = style.fg(Color::Reset),
            40..=47 => style = style.bg(ansi16_color((nums[idx] - 40) as u8, false)),
            49 => style = style.bg(Color::Reset),
            90..=97 => style = style.fg(ansi16_color((nums[idx] - 90) as u8, true)),
            100..=107 => style = style.bg(ansi16_color((nums[idx] - 100) as u8, true)),
            38 if idx + 2 < nums.len() && nums[idx + 1] == 5 => {
                style = style.fg(Color::Indexed(nums[idx + 2] as u8));
                idx += 2;
            }
            48 if idx + 2 < nums.len() && nums[idx + 1] == 5 => {
                style = style.bg(Color::Indexed(nums[idx + 2] as u8));
                idx += 2;
            }
            38 if idx + 4 < nums.len() && nums[idx + 1] == 2 => {
                style = style.fg(Color::Rgb(
                    nums[idx + 2] as u8,
                    nums[idx + 3] as u8,
                    nums[idx + 4] as u8,
                ));
                idx += 4;
            }
            48 if idx + 4 < nums.len() && nums[idx + 1] == 2 => {
                style = style.bg(Color::Rgb(
                    nums[idx + 2] as u8,
                    nums[idx + 3] as u8,
                    nums[idx + 4] as u8,
                ));
                idx += 4;
            }
            _ => {}
        }
        idx += 1;
    }
    style
}

fn ansi16_color(idx: u8, bright: bool) -> Color {
    match (idx, bright) {
        (0, false) => Color::Black,
        (1, false) => Color::Red,
        (2, false) => Color::Green,
        (3, false) => Color::Yellow,
        (4, false) => Color::Blue,
        (5, false) => Color::Magenta,
        (6, false) => Color::Cyan,
        (7, false) => Color::Gray,
        (0, true) => Color::DarkGray,
        (1, true) => Color::LightRed,
        (2, true) => Color::LightGreen,
        (3, true) => Color::LightYellow,
        (4, true) => Color::LightBlue,
        (5, true) => Color::LightMagenta,
        (6, true) => Color::LightCyan,
        _ => Color::White,
    }
}

pub fn run_tui(paths: &AgyPaths) -> Result<(), String> {
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        return Err(
            "agy-line tui requires an interactive terminal (TTY); use `agy-line preview` or `agy-line config` in non-interactive environments"
                .to_string(),
        );
    }

    let _guard = TuiTerminalGuard::enter()
        .map_err(|e| format!("failed to initialize interactive terminal: {e}"))?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal =
        Terminal::new(backend).map_err(|e| format!("failed to create terminal: {e}"))?;

    let mut cfg = load_config(paths).config;
    if cfg.lines.is_empty() {
        cfg.lines = preset_lines(PresetName::Default);
    }
    let preview_state = build_preview_state(paths, &cfg);

    let mut line_idx: usize = 0;
    let mut widget_idx: usize = 0;
    let mut add_cursor: usize = 0;
    let mut status_msg = String::from("Ready. Edit layout/theme and press [w] to save.");

    loop {
        let size = terminal.size().map_err(|e| e.to_string())?;
        let preview_cols = size.width.saturating_sub(4).clamp(30, 1000);
        let frame = render_frame(
            &preview_state,
            &cfg,
            &RenderOptions {
                width_override: Some(preview_cols),
                ..Default::default()
            },
        );

        terminal
            .draw(|f| {
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length((frame.lines.len() as u16 + 2).clamp(4, 7)),
                        Constraint::Length(4),
                        Constraint::Min(8),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let preview_lines: Vec<Line<'static>> =
                    frame.lines.iter().map(|l| ansi_to_ratatui_line(l)).collect();
                let preview = Paragraph::new(preview_lines).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Live Preview "),
                );
                f.render_widget(preview, chunks[0]);

                let settings_line = format!(
                    "Style [s]: {:?}   Theme [t]: {:?}   Preset [p]: {:?}   Lang [l]: {:?}   Capsule [c]: {}",
                    cfg.style, cfg.theme, cfg.preset, cfg.language, cfg.powerline.capsule
                );
                let settings_box = Paragraph::new(settings_line).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Appearance "),
                );
                f.render_widget(settings_box, chunks[1]);

                let body_chunks = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Percentage(65), Constraint::Percentage(35)])
                    .split(chunks[2]);

                let mut items: Vec<ListItem> = Vec::new();
                for (li, l) in cfg.lines.iter().enumerate() {
                    let names: Vec<String> = l
                        .widgets
                        .iter()
                        .enumerate()
                        .map(|(wi, w)| {
                            let label = serde_json::to_string(&w.kind())
                                .unwrap_or_default()
                                .trim_matches('"')
                                .to_string();
                            if li == line_idx && wi == widget_idx {
                                format!("[{label}]")
                            } else {
                                label
                            }
                        })
                        .collect();
                    let prefix = if li == line_idx { ">" } else { " " };
                    items.push(ListItem::new(format!(
                        "{prefix} Line {}: {}",
                        li + 1,
                        names.join("  ")
                    )));
                }
                let mut lstate = ListState::default();
                lstate.select(Some(line_idx.min(cfg.lines.len().saturating_sub(1))));
                let layout_list = List::new(items)
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .title(" 2D Lines & Widgets (Up/Down Line, Left/Right Widget) "),
                    )
                    .highlight_style(Style::default().add_modifier(Modifier::BOLD));
                f.render_stateful_widget(layout_list, body_chunks[0], &mut lstate);

                let all_kinds = WidgetKind::all();
                let next_kind = serde_json::to_string(&all_kinds[add_cursor % all_kinds.len()])
                    .unwrap_or_default()
                    .trim_matches('"')
                    .to_string();
                let help_text = format!(
                    "Controls:\n [s] Style  [t] Theme\n [p] Preset [l] Language\n [c] Toggle capsule\n [,] / [.] Move widget\n [TAB] Next add widget ({next_kind})\n [a] Add widget  [d] Del widget\n [n] Add line    [D] Del line\n [w] Save  [q] Quit"
                );
                let help_box = Paragraph::new(help_text)
                    .block(Block::default().borders(Borders::ALL).title(" Keys "));
                f.render_widget(help_box, body_chunks[1]);

                let footer = Paragraph::new(status_msg.clone())
                    .block(Block::default().borders(Borders::ALL).title(" Status "));
                f.render_widget(footer, chunks[3]);
            })
            .map_err(|e| e.to_string())?;

        if !event::poll(Duration::from_millis(200)).map_err(|e| e.to_string())? {
            continue;
        }
        let Event::Key(key) = event::read().map_err(|e| e.to_string())? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => break,
            KeyCode::Char('s') => {
                cfg.style = match cfg.style {
                    RenderStyle::Powerline => RenderStyle::Unicode,
                    RenderStyle::Unicode => RenderStyle::Plain,
                    RenderStyle::Plain => RenderStyle::Powerline,
                };
                status_msg = format!("Switched style to {:?}", cfg.style);
            }
            KeyCode::Char('t') => {
                cfg.theme = match cfg.theme {
                    ThemeName::Default => ThemeName::Nord,
                    ThemeName::Nord => ThemeName::Gruvbox,
                    ThemeName::Gruvbox => ThemeName::Catppuccin,
                    ThemeName::Catppuccin => ThemeName::TokyoNight,
                    ThemeName::TokyoNight => ThemeName::Minimal,
                    ThemeName::Minimal => ThemeName::Default,
                };
                status_msg = format!("Switched theme to {:?}", cfg.theme);
            }
            KeyCode::Char('p') => {
                let next = match cfg.preset.unwrap_or(PresetName::Default) {
                    PresetName::Default => PresetName::Compact,
                    PresetName::Compact => PresetName::Activity,
                    PresetName::Activity => PresetName::Default,
                };
                cfg.preset = Some(next);
                cfg.lines = preset_lines(next);
                line_idx = 0;
                widget_idx = 0;
                status_msg = format!("Applied preset {:?}", next);
            }
            KeyCode::Char('l') => {
                cfg.language = match cfg.language {
                    Language::En => Language::ZhHans,
                    Language::ZhHans => Language::ZhHant,
                    Language::ZhHant => Language::En,
                };
                status_msg = format!("Switched language to {:?}", cfg.language);
            }
            KeyCode::Char('c') => {
                cfg.powerline.capsule = !cfg.powerline.capsule;
                status_msg = format!("Capsule mode: {}", cfg.powerline.capsule);
            }
            KeyCode::Up => {
                if line_idx > 0 {
                    line_idx -= 1;
                    widget_idx =
                        widget_idx.min(cfg.lines[line_idx].widgets.len().saturating_sub(1));
                }
            }
            KeyCode::Down => {
                if line_idx + 1 < cfg.lines.len() {
                    line_idx += 1;
                    widget_idx =
                        widget_idx.min(cfg.lines[line_idx].widgets.len().saturating_sub(1));
                }
            }
            KeyCode::Left => {
                widget_idx = widget_idx.saturating_sub(1);
            }
            KeyCode::Right => {
                let len = cfg
                    .lines
                    .get(line_idx)
                    .map(|l| l.widgets.len())
                    .unwrap_or(0);
                if widget_idx + 1 < len {
                    widget_idx += 1;
                }
            }
            KeyCode::Char(',') => {
                if let Some(line) = cfg.lines.get_mut(line_idx)
                    && widget_idx > 0
                    && widget_idx < line.widgets.len()
                {
                    line.widgets.swap(widget_idx, widget_idx - 1);
                    widget_idx -= 1;
                }
            }
            KeyCode::Char('.') => {
                if let Some(line) = cfg.lines.get_mut(line_idx)
                    && widget_idx + 1 < line.widgets.len()
                {
                    line.widgets.swap(widget_idx, widget_idx + 1);
                    widget_idx += 1;
                }
            }
            KeyCode::Tab => {
                add_cursor = (add_cursor + 1) % WidgetKind::all().len();
            }
            KeyCode::Char('a') => {
                let kind = WidgetKind::all()[add_cursor % WidgetKind::all().len()];
                if let Some(line) = cfg.lines.get_mut(line_idx) {
                    let insert_at = (widget_idx + 1).min(line.widgets.len());
                    line.widgets.insert(insert_at, WidgetSpec::Simple(kind));
                    widget_idx = insert_at;
                    status_msg = format!("Added widget {:?}", kind);
                }
            }
            KeyCode::Char('d') | KeyCode::Backspace => {
                if let Some(line) = cfg.lines.get_mut(line_idx)
                    && !line.widgets.is_empty()
                    && widget_idx < line.widgets.len()
                {
                    line.widgets.remove(widget_idx);
                    if widget_idx >= line.widgets.len() && widget_idx > 0 {
                        widget_idx -= 1;
                    }
                    status_msg = "Removed widget".to_string();
                }
            }
            KeyCode::Char('n') => {
                cfg.lines.push(LineConfig {
                    widgets: vec![WidgetSpec::Simple(WidgetKind::Version)],
                    hide_if_empty: true,
                });
                line_idx = cfg.lines.len() - 1;
                widget_idx = 0;
                status_msg = "Added new line".to_string();
            }
            KeyCode::Char('D') => {
                if cfg.lines.len() > 1 {
                    cfg.lines.remove(line_idx);
                    if line_idx >= cfg.lines.len() {
                        line_idx = cfg.lines.len() - 1;
                    }
                    widget_idx = 0;
                    status_msg = "Deleted line".to_string();
                }
            }
            KeyCode::Char('w') => match save_config_with_undo(paths, &cfg) {
                Ok(()) => status_msg = format!("Saved to {}", paths.config_path.display()),
                Err(e) => status_msg = format!("Save error: {e}"),
            },
            _ => {}
        }
    }

    Ok(())
}
