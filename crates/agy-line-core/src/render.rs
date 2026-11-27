//! Two-dimensional line & widget rendering engine supporting Powerline, Unicode, and Plain styles.

use crate::config::{
    AgyLineConfig, MAX_TERMINAL_WIDTH, NarrowMode, PresetName, WidgetKind, WidgetSpec, preset_lines,
};
use crate::metrics::{
    I18nLabels, compact_path, estimate_burn_rate, format_bytes_gb, format_duration, format_effort,
    format_quota_bucket, format_tokens, format_usd, render_progress_bar,
};
use crate::sanitize::sanitize_single_line;
use crate::state::HudState;
use crate::terminal::{display_width, flex_align, truncate_styled, wrap_styled};
use crate::theme::{
    ColorSpec, GlyphSet, RenderStyle, SegmentStyle, SemanticSlot, ThemeName, ThemePalette,
};

/// Runtime overrides (typically from CLI flags like `--style`, `--theme`, `--width`, `--plain`).
#[derive(Debug, Clone, Default)]
pub struct RenderOptions {
    pub style_override: Option<RenderStyle>,
    pub theme_override: Option<ThemeName>,
    pub preset_override: Option<PresetName>,
    pub width_override: Option<u16>,
    pub plain: bool,
    pub no_color: bool,
}

/// Final rendered status output ready for printing to stdout.
#[derive(Debug, Clone)]
pub struct RenderedFrame {
    pub lines: Vec<String>,
    pub style: RenderStyle,
    pub theme: ThemeName,
}

impl RenderedFrame {
    pub fn joined(&self) -> String {
        self.lines.join("\n")
    }
}

#[derive(Debug, Clone)]
struct RenderedSegment {
    kind: WidgetKind,
    text: String,
    slot: SemanticSlot,
    custom_color: Option<ColorSpec>,
    priority: u8,
}

fn sgr_fg_bg(fg: ColorSpec, bg: ColorSpec, bold: bool) -> String {
    if bold {
        format!("\x1b[1;{};{}m", fg.fg_sgr(), bg.bg_sgr())
    } else {
        format!("\x1b[{};{}m", fg.fg_sgr(), bg.bg_sgr())
    }
}

fn sgr_fg(fg: ColorSpec, bold: bool) -> String {
    if bold {
        format!("\x1b[1;{}m", fg.fg_sgr())
    } else {
        format!("\x1b[{}m", fg.fg_sgr())
    }
}

/// Renders a complete multi-line HUD frame from normalized state and configuration.
pub fn render_frame(state: &HudState, cfg: &AgyLineConfig, opts: &RenderOptions) -> RenderedFrame {
    let style = if opts.plain {
        RenderStyle::Plain
    } else {
        opts.style_override.unwrap_or(cfg.style)
    };
    let theme = opts.theme_override.unwrap_or(cfg.theme);
    let color_enabled = !opts.plain && !opts.no_color && style != RenderStyle::Plain;

    let palette = ThemePalette::for_theme(theme, &cfg.colors);
    let glyphs = GlyphSet::for_style(style);
    let labels = I18nLabels::for_lang(cfg.language);

    let active_lines = match opts.preset_override {
        Some(p) => preset_lines(p),
        None => cfg.lines.clone(),
    };

    let target_width = opts
        .width_override
        .or(cfg.max_width)
        .or(state.terminal_width)
        .map(|w| w.clamp(20, MAX_TERMINAL_WIDTH) as usize);

    let mut out_lines = Vec::new();
    for line_cfg in &active_lines {
        let mut left_segs = Vec::new();
        let mut right_segs = Vec::new();
        let mut seen_spacer = false;

        for spec in &line_cfg.widgets {
            if spec.kind() == WidgetKind::FlexSpacer {
                seen_spacer = true;
                continue;
            }
            if let Some(seg) = render_widget(spec, state, cfg, style, &glyphs, &labels) {
                if seen_spacer {
                    right_segs.push(seg);
                } else {
                    left_segs.push(seg);
                }
            }
        }

        if left_segs.is_empty() && right_segs.is_empty() && line_cfg.hide_if_empty {
            continue;
        }

        let rendered_line = render_line_with_width(
            &left_segs,
            &right_segs,
            style,
            color_enabled,
            &palette,
            &glyphs,
            cfg,
            target_width,
        );

        out_lines.extend(rendered_line);
    }

    RenderedFrame {
        lines: out_lines,
        style,
        theme,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_line_with_width(
    left: &[RenderedSegment],
    right: &[RenderedSegment],
    style: RenderStyle,
    color_enabled: bool,
    palette: &ThemePalette,
    glyphs: &GlyphSet,
    cfg: &AgyLineConfig,
    target_width: Option<usize>,
) -> Vec<String> {
    let render_pair = |l: &[RenderedSegment], r: &[RenderedSegment]| -> String {
        let left_str = render_group(l, true, style, color_enabled, palette, glyphs, cfg);
        let right_str = render_group(r, false, style, color_enabled, palette, glyphs, cfg);
        match target_width {
            Some(w) if !r.is_empty() => flex_align(&left_str, &right_str, w, !color_enabled),
            _ if r.is_empty() => left_str,
            _ if l.is_empty() => right_str,
            _ => format!("{left_str}  {right_str}"),
        }
    };

    let full = render_pair(left, right);
    let Some(max_w) = target_width else {
        return vec![full];
    };

    if display_width(&full) <= max_w {
        return vec![full];
    }

    match cfg.narrow_mode {
        NarrowMode::Wrap => wrap_styled(&full, max_w),
        NarrowMode::Truncate => {
            let ellipsis = if color_enabled { "…" } else { "..." };
            vec![truncate_styled(&full, max_w, ellipsis)]
        }
        NarrowMode::Compact => {
            let mut l = left.to_vec();
            let mut r = right.to_vec();
            while display_width(&render_pair(&l, &r)) > max_w && (l.len() + r.len() > 1) {
                // Drop lowest-priority (highest priority number) segment from right first, then left.
                let right_drop = r
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, s)| s.priority)
                    .map(|(i, s)| (i, s.priority));
                let left_drop = l
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, s)| s.priority)
                    .map(|(i, s)| (i, s.priority));

                match (left_drop, right_drop) {
                    (Some((_, lp)), Some((ri, rp))) if rp >= lp => {
                        r.remove(ri);
                    }
                    (Some((li, _)), _) if l.len() > 1 || r.is_empty() => {
                        l.remove(li);
                    }
                    (_, Some((ri, _))) => {
                        r.remove(ri);
                    }
                    _ => break,
                }
            }
            let compacted = render_pair(&l, &r);
            if display_width(&compacted) > max_w {
                let ellipsis = if color_enabled { "…" } else { "..." };
                vec![truncate_styled(&compacted, max_w, ellipsis)]
            } else {
                vec![compacted]
            }
        }
    }
}

fn resolve_segment_style(seg: &RenderedSegment, palette: &ThemePalette) -> SegmentStyle {
    let mut style = palette.style_for(seg.slot);
    if let Some(custom) = seg.custom_color {
        style.bg = custom;
    }
    style
}

fn render_group(
    segs: &[RenderedSegment],
    left_aligned: bool,
    style: RenderStyle,
    color_enabled: bool,
    palette: &ThemePalette,
    glyphs: &GlyphSet,
    cfg: &AgyLineConfig,
) -> String {
    if segs.is_empty() {
        return String::new();
    }

    match style {
        RenderStyle::Powerline if color_enabled => {
            render_powerline_group(segs, left_aligned, palette, glyphs, cfg)
        }
        RenderStyle::Powerline | RenderStyle::Unicode => {
            render_unicode_group(segs, color_enabled, palette, glyphs)
        }
        RenderStyle::Plain => render_plain_group(segs, glyphs),
    }
}

fn render_powerline_group(
    segs: &[RenderedSegment],
    left_aligned: bool,
    palette: &ThemePalette,
    glyphs: &GlyphSet,
    cfg: &AgyLineConfig,
) -> String {
    let sep_right = cfg
        .powerline
        .separator
        .as_deref()
        .unwrap_or(glyphs.sep_right);
    let sep_left = cfg
        .powerline
        .right_separator
        .as_deref()
        .unwrap_or(glyphs.sep_left);

    let mut out = String::new();
    if cfg.powerline.capsule {
        for (i, seg) in segs.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            let st = resolve_segment_style(seg, palette);
            out.push_str(&format!(
                "\x1b[{}m{}\x1b[0m{} {} \x1b[0m\x1b[{}m{}\x1b[0m",
                st.bg.fg_sgr(),
                glyphs.cap_left,
                sgr_fg_bg(st.fg, st.bg, st.bold),
                seg.text,
                st.bg.fg_sgr(),
                glyphs.cap_right
            ));
        }
        return out;
    }

    if left_aligned {
        for (i, seg) in segs.iter().enumerate() {
            let st = resolve_segment_style(seg, palette);
            out.push_str(&format!(
                "{} {} ",
                sgr_fg_bg(st.fg, st.bg, st.bold),
                seg.text
            ));
            if i + 1 < segs.len() {
                let next_st = resolve_segment_style(&segs[i + 1], palette);
                out.push_str(&format!(
                    "\x1b[0m{}{}",
                    sgr_fg_bg(st.bg, next_st.bg, false),
                    sep_right
                ));
            } else {
                out.push_str(&format!(
                    "\x1b[0m\x1b[{}m{}\x1b[0m",
                    st.bg.fg_sgr(),
                    sep_right
                ));
            }
        }
    } else {
        for (i, seg) in segs.iter().enumerate() {
            let st = resolve_segment_style(seg, palette);
            if i == 0 {
                out.push_str(&format!("\x1b[{}m{}\x1b[0m", st.bg.fg_sgr(), sep_left));
            } else {
                let prev_st = resolve_segment_style(&segs[i - 1], palette);
                out.push_str(&format!(
                    "\x1b[0m{}{}",
                    sgr_fg_bg(st.bg, prev_st.bg, false),
                    sep_left
                ));
            }
            out.push_str(&format!(
                "{} {} ",
                sgr_fg_bg(st.fg, st.bg, st.bold),
                seg.text
            ));
        }
        out.push_str("\x1b[0m");
    }

    out
}

fn render_unicode_group(
    segs: &[RenderedSegment],
    color_enabled: bool,
    palette: &ThemePalette,
    glyphs: &GlyphSet,
) -> String {
    let mut parts = Vec::with_capacity(segs.len());
    for seg in segs {
        if color_enabled {
            let fg = seg
                .custom_color
                .unwrap_or_else(|| palette.unicode_fg_for(seg.slot));
            let bold = matches!(seg.slot, SemanticSlot::Model | SemanticSlot::Critical);
            parts.push(format!("{}{}\x1b[0m", sgr_fg(fg, bold), seg.text));
        } else {
            parts.push(seg.text.clone());
        }
    }
    let sep = if color_enabled {
        format!(
            "\x1b[{}m{}\x1b[0m",
            palette.separator_fg.fg_sgr(),
            glyphs.pipe_sep
        )
    } else {
        glyphs.pipe_sep.to_string()
    };
    parts.join(&sep)
}

fn render_plain_group(segs: &[RenderedSegment], glyphs: &GlyphSet) -> String {
    segs.iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join(glyphs.pipe_sep)
}

fn icon_prefix(show_icons: bool, icon: &str, text: String) -> String {
    if show_icons && !icon.is_empty() {
        if icon.ends_with(':') {
            format!("{icon}{text}")
        } else {
            format!("{icon} {text}")
        }
    } else {
        text
    }
}

fn render_widget(
    spec: &WidgetSpec,
    state: &HudState,
    cfg: &AgyLineConfig,
    style: RenderStyle,
    glyphs: &GlyphSet,
    labels: &I18nLabels,
) -> Option<RenderedSegment> {
    let show_icons = cfg.powerline.show_icons;
    let detail = spec.detailed();
    let custom_color = detail
        .and_then(|d| d.color.as_deref())
        .and_then(ColorSpec::parse);
    let label_override = detail.and_then(|d| d.label.as_deref());

    let mut seg = match spec.kind() {
        WidgetKind::FlexSpacer => return None,
        WidgetKind::Model => {
            let mut text = state.model_name.clone();
            if cfg.widgets.show_effort_level
                && let Some(ref eff) = state.model_effort
            {
                let formatted =
                    format_effort(eff, cfg.widgets.effort_format, style == RenderStyle::Plain);
                if !formatted.is_empty() {
                    text.push(' ');
                    text.push_str(&formatted);
                }
            }
            if let Some(ref mode) = state.execution_mode {
                text.push_str(&format!(" · {mode}"));
            }
            RenderedSegment {
                kind: WidgetKind::Model,
                text: icon_prefix(show_icons, glyphs.model, text),
                slot: SemanticSlot::Model,
                custom_color,
                priority: 1,
            }
        }
        WidgetKind::Project => {
            if state.project_dir.is_empty() {
                return None;
            }
            let mut text = compact_path(&state.project_dir, cfg.widgets.project_max_segments);
            if state.added_dirs_count > 0 {
                text.push_str(&format!(" (+{})", state.added_dirs_count));
            }
            RenderedSegment {
                kind: WidgetKind::Project,
                text: icon_prefix(show_icons, glyphs.folder, text),
                slot: SemanticSlot::Project,
                custom_color,
                priority: 2,
            }
        }
        WidgetKind::Git => {
            let vcs = state.vcs.as_ref()?;
            if vcs.branch.is_empty() {
                return None;
            }
            let mut parts = vec![vcs.branch.clone()];
            if cfg.widgets.git_show_dirty && (vcs.dirty_count > 0 || vcs.staged_count > 0) {
                let mut d = String::new();
                if vcs.staged_count > 0 {
                    d.push_str(&format!("+{}", vcs.staged_count));
                }
                if vcs.dirty_count > 0 {
                    d.push_str(&format!("*{}", vcs.dirty_count));
                }
                parts.push(d);
            }
            if cfg.widgets.git_show_ahead_behind {
                if vcs.ahead > 0 {
                    parts.push(format!("{}{}", glyphs.up, vcs.ahead));
                }
                if vcs.behind > 0 {
                    parts.push(format!("{}{}", glyphs.down, vcs.behind));
                }
            }
            if cfg.widgets.git_show_stash && vcs.stash_count > 0 {
                parts.push(format!("{}:{}", labels.stash, vcs.stash_count));
            }
            let slot = if vcs.dirty_count > 0 {
                SemanticSlot::Warning
            } else {
                SemanticSlot::Git
            };
            RenderedSegment {
                kind: WidgetKind::Git,
                text: icon_prefix(show_icons, glyphs.branch, parts.join(" ")),
                slot,
                custom_color,
                priority: 2,
            }
        }
        WidgetKind::Context => {
            let pct = state.context_used_pct?;
            let bar = render_progress_bar(pct, cfg.widgets.context_bar_width, glyphs);
            let text = if state.context_window_size > 0 && state.context_tokens > 0 {
                format!(
                    "{} {:.0}% ({}/{})",
                    bar,
                    pct,
                    format_tokens(state.context_tokens),
                    format_tokens(state.context_window_size)
                )
            } else {
                format!("{bar} {pct:.0}%")
            };
            let slot = if pct >= cfg.widgets.context_critical_pct {
                SemanticSlot::Critical
            } else if pct >= cfg.widgets.context_warn_pct {
                SemanticSlot::Warning
            } else {
                SemanticSlot::Context
            };
            RenderedSegment {
                kind: WidgetKind::Context,
                text: icon_prefix(show_icons, glyphs.context, format!("{} {text}", labels.ctx)),
                slot,
                custom_color,
                priority: 3,
            }
        }
        WidgetKind::Usage => {
            if state.quota_buckets.is_empty() {
                return None;
            }
            let mut max_used_pct: f64 = 0.0;
            let mut high_burn = false;
            let mut items = Vec::new();
            for b in state
                .quota_buckets
                .iter()
                .take(cfg.widgets.max_usage_buckets.max(1))
            {
                max_used_pct = max_used_pct.max(b.used_fraction * 100.0);
                if cfg.widgets.show_burn_rate
                    && estimate_burn_rate(b).is_some_and(|est| est.will_exhaust_before_reset)
                {
                    high_burn = true;
                }
                items.push(format_quota_bucket(
                    b,
                    cfg.widgets.show_burn_rate,
                    labels,
                    glyphs.approx,
                ));
            }
            let slot = if max_used_pct >= cfg.widgets.usage_critical_pct {
                SemanticSlot::Critical
            } else if max_used_pct >= cfg.widgets.usage_warn_pct || high_burn {
                SemanticSlot::Warning
            } else {
                SemanticSlot::Usage
            };
            RenderedSegment {
                kind: WidgetKind::Usage,
                text: icon_prefix(show_icons, glyphs.usage, items.join(" ")),
                slot,
                custom_color,
                priority: 3,
            }
        }
        WidgetKind::Cost => {
            let cost = state.session_cost_usd?;
            let prefix = if state.session_cost_estimated {
                glyphs.approx
            } else {
                ""
            };
            let mut text = format!("{prefix}{}", format_usd(cost));
            if state.today_cost_usd > 0.0 {
                text.push_str(&format!(
                    " {}{}",
                    labels.today,
                    format_usd(state.today_cost_usd)
                ));
            }
            if state.week_cost_usd > 0.0 && state.week_cost_usd > state.today_cost_usd {
                text.push_str(&format!(
                    " {}{}",
                    labels.week,
                    format_usd(state.week_cost_usd)
                ));
            }
            RenderedSegment {
                kind: WidgetKind::Cost,
                text: icon_prefix(show_icons, glyphs.cost, text),
                slot: SemanticSlot::Cost,
                custom_color,
                priority: 4,
            }
        }
        WidgetKind::Tools => {
            if state.active_tools.is_empty()
                && state.completed_tools == 0
                && state.failed_tools == 0
            {
                return None;
            }
            let text = if !state.active_tools.is_empty() {
                let preview = state
                    .active_tools
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(",");
                format!("{} ({preview})", state.completed_tools)
            } else if state.failed_tools > 0 {
                format!(
                    "{} {} !{}",
                    labels.tools, state.completed_tools, state.failed_tools
                )
            } else {
                format!("{} {}", labels.tools, state.completed_tools)
            };
            RenderedSegment {
                kind: WidgetKind::Tools,
                text: icon_prefix(show_icons, glyphs.tools, text),
                slot: if state.failed_tools > 0 {
                    SemanticSlot::Warning
                } else {
                    SemanticSlot::Tools
                },
                custom_color,
                priority: 5,
            }
        }
        WidgetKind::Skills => {
            if state.skills_count == 0 {
                return None;
            }
            RenderedSegment {
                kind: WidgetKind::Skills,
                text: icon_prefix(
                    show_icons,
                    glyphs.skills,
                    format!("{} {}", labels.skills, state.skills_count),
                ),
                slot: SemanticSlot::Skills,
                custom_color,
                priority: 7,
            }
        }
        WidgetKind::Mcp => {
            if state.mcp_count == 0 {
                return None;
            }
            RenderedSegment {
                kind: WidgetKind::Mcp,
                text: icon_prefix(
                    show_icons,
                    glyphs.mcp,
                    format!("{} {}", labels.mcp, state.mcp_count),
                ),
                slot: SemanticSlot::Mcp,
                custom_color,
                priority: 7,
            }
        }
        WidgetKind::Agents => {
            if state.running_subagents == 0 && state.completed_subagents == 0 {
                return None;
            }
            let text = if state.running_subagents > 0 {
                format!(
                    "{} {}/{}",
                    labels.agents,
                    state.running_subagents,
                    state.running_subagents + state.completed_subagents
                )
            } else {
                format!("{} {}", labels.agents, state.completed_subagents)
            };
            RenderedSegment {
                kind: WidgetKind::Agents,
                text: icon_prefix(show_icons, glyphs.agents, text),
                slot: SemanticSlot::Agents,
                custom_color,
                priority: 4,
            }
        }
        WidgetKind::Tasks => {
            if state.task_count == 0 && state.artifact_count == 0 {
                return None;
            }
            let text = if state.artifact_count > 0 {
                format!(
                    "{} {} · {}a",
                    labels.tasks, state.task_count, state.artifact_count
                )
            } else {
                format!("{} {}", labels.tasks, state.task_count)
            };
            RenderedSegment {
                kind: WidgetKind::Tasks,
                text: icon_prefix(show_icons, glyphs.tasks, text),
                slot: SemanticSlot::Tasks,
                custom_color,
                priority: 6,
            }
        }
        WidgetKind::Duration => {
            let secs = state.duration_secs?;
            RenderedSegment {
                kind: WidgetKind::Duration,
                text: icon_prefix(show_icons, glyphs.duration, format_duration(secs)),
                slot: SemanticSlot::Duration,
                custom_color,
                priority: 5,
            }
        }
        WidgetKind::Speed => {
            let tps = state.tokens_per_sec?;
            RenderedSegment {
                kind: WidgetKind::Speed,
                text: icon_prefix(show_icons, glyphs.speed, format!("{tps:.1} tok/s")),
                slot: SemanticSlot::Speed,
                custom_color,
                priority: 8,
            }
        }
        WidgetKind::SessionTokens => {
            if state.session_input_tokens == 0 && state.session_output_tokens == 0 {
                return None;
            }
            let text = format!(
                "{}{} {}{}",
                glyphs.up,
                format_tokens(state.session_input_tokens),
                glyphs.down,
                format_tokens(state.session_output_tokens)
            );
            RenderedSegment {
                kind: WidgetKind::SessionTokens,
                text: icon_prefix(show_icons, glyphs.tokens, text),
                slot: SemanticSlot::Tokens,
                custom_color,
                priority: 6,
            }
        }
        WidgetKind::PromptCache => {
            if state.cache_read_tokens == 0 && state.cache_write_tokens == 0 {
                return None;
            }
            let text = format!(
                "{} r:{} w:{}",
                labels.cache,
                format_tokens(state.cache_read_tokens),
                format_tokens(state.cache_write_tokens)
            );
            RenderedSegment {
                kind: WidgetKind::PromptCache,
                text: icon_prefix(show_icons, glyphs.cache, text),
                slot: SemanticSlot::Cache,
                custom_color,
                priority: 8,
            }
        }
        WidgetKind::CacheHitRate => {
            let denom = state.session_input_tokens + state.cache_read_tokens;
            if denom == 0 || state.cache_read_tokens == 0 {
                return None;
            }
            let hit_pct = (state.cache_read_tokens as f64 / denom as f64) * 100.0;
            RenderedSegment {
                kind: WidgetKind::CacheHitRate,
                text: icon_prefix(
                    show_icons,
                    glyphs.cache,
                    format!("{} {hit_pct:.0}%", labels.hit),
                ),
                slot: SemanticSlot::Cache,
                custom_color,
                priority: 7,
            }
        }
        WidgetKind::Memory => {
            let (used, total) = (state.memory_used_bytes?, state.memory_total_bytes?);
            if total == 0 {
                return None;
            }
            RenderedSegment {
                kind: WidgetKind::Memory,
                text: icon_prefix(
                    show_icons,
                    glyphs.memory,
                    format!(
                        "{} {}/{}",
                        labels.mem,
                        format_bytes_gb(used),
                        format_bytes_gb(total)
                    ),
                ),
                slot: SemanticSlot::Memory,
                custom_color,
                priority: 7,
            }
        }
        WidgetKind::Environment => {
            if !state.sandbox_enabled && state.rules_count == 0 && state.mcp_count == 0 {
                return None;
            }
            let mut parts = Vec::new();
            if state.sandbox_enabled {
                parts.push(labels.sandbox.to_string());
            }
            if state.rules_count > 0 {
                parts.push(format!("{}r", state.rules_count));
            }
            if state.mcp_count > 0 {
                parts.push(format!("{}m", state.mcp_count));
            }
            RenderedSegment {
                kind: WidgetKind::Environment,
                text: icon_prefix(show_icons, glyphs.env, parts.join(" ")),
                slot: SemanticSlot::Environment,
                custom_color,
                priority: 8,
            }
        }
        WidgetKind::Auth => {
            let tier = state.plan_tier.as_deref()?;
            RenderedSegment {
                kind: WidgetKind::Auth,
                text: icon_prefix(show_icons, glyphs.auth, tier.to_string()),
                slot: SemanticSlot::Auth,
                custom_color,
                priority: 9,
            }
        }
        WidgetKind::Version => {
            let ver = state.version.as_deref()?;
            let clean = ver.strip_prefix('v').unwrap_or(ver);
            RenderedSegment {
                kind: WidgetKind::Version,
                text: icon_prefix(show_icons, glyphs.version, format!("v{clean}")),
                slot: SemanticSlot::Version,
                custom_color,
                priority: 9,
            }
        }
        WidgetKind::SessionName => {
            if state.session_name.is_empty() {
                return None;
            }
            RenderedSegment {
                kind: WidgetKind::SessionName,
                text: icon_prefix(show_icons, glyphs.session, state.session_name.clone()),
                slot: SemanticSlot::Session,
                custom_color,
                priority: 6,
            }
        }
        WidgetKind::Extra => {
            let extra = state.extra_output.as_deref()?;
            RenderedSegment {
                kind: WidgetKind::Extra,
                text: extra.to_string(),
                slot: SemanticSlot::Extra,
                custom_color,
                priority: 8,
            }
        }
        WidgetKind::Custom => {
            let key = detail.and_then(|d| d.key.as_deref())?;
            let val = cfg.widgets.custom_values.get(key)?;
            let clean = sanitize_single_line(val);
            if clean.is_empty() {
                return None;
            }
            RenderedSegment {
                kind: WidgetKind::Custom,
                text: clean,
                slot: SemanticSlot::Custom,
                custom_color,
                priority: 8,
            }
        }
    };

    if let Some(lbl) = label_override {
        let clean_lbl = sanitize_single_line(lbl);
        if !clean_lbl.is_empty() {
            seg.text = format!("{clean_lbl} {}", seg.text);
        }
    }
    if let Some(mw) = detail.and_then(|d| d.max_width)
        && mw > 0
    {
        seg.text = truncate_styled(&seg.text, mw as usize, "…");
    }

    let _ = seg.kind;
    Some(seg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        CollectedContext, CostSummaryContext, MemoryContext, QuotaBucketState, RawPayload,
        VcsContext,
    };

    fn sample_state() -> HudState {
        let raw = RawPayload::parse_tolerant(
            r#"{
                "model": { "id": "gemini-4-hydrogen-xhigh", "display_name": "Gemini 4 Hydrogen", "effort": "XHigh" },
                "cwd": "D:/work/agy-line",
                "terminal_width": 120,
                "version": "1.12.0",
                "context_window": { "used_percentage": 42.0, "context_window_size": 1000000, "current_usage": { "input_tokens": 420000 } },
                "cost": { "total_usd": 0.42 }
            }"#,
        );
        let ctx = CollectedContext {
            now_ms: 1_700_000_000_000,
            vcs: Some(VcsContext {
                kind: "git".to_string(),
                branch: "main".to_string(),
                dirty_count: 2,
                staged_count: 1,
                ahead: 1,
                behind: 0,
                stash_count: 0,
            }),
            cost_summary: Some(CostSummaryContext {
                today_usd: 1.25,
                week_usd: 4.50,
            }),
            memory: Some(MemoryContext {
                used_bytes: 8 * 1024 * 1024 * 1024,
                total_bytes: 32 * 1024 * 1024 * 1024,
            }),
            ..Default::default()
        };
        let mut st = HudState::from_inputs(&raw, &ctx, &AgyLineConfig::default());
        st.quota_buckets.push(QuotaBucketState {
            name: "gemini-5h".to_string(),
            remaining_fraction: 0.72,
            used_fraction: 0.28,
            reset_in_seconds: Some(10_800),
            window_seconds: 18_000,
        });
        st
    }

    #[test]
    fn renders_powerline_and_unicode_styles() {
        let state = sample_state();
        let cfg = AgyLineConfig::default();

        let pl = render_frame(&state, &cfg, &RenderOptions::default());
        assert!(!pl.lines.is_empty());
        assert!(pl.joined().contains('\u{E0B0}'));

        let uni = render_frame(
            &state,
            &cfg,
            &RenderOptions {
                style_override: Some(RenderStyle::Unicode),
                ..Default::default()
            },
        );
        assert!(!uni.joined().contains('\u{E0B0}'));
        assert!(uni.joined().contains('│'));
    }

    #[test]
    fn narrow_terminal_compact_never_exceeds_width() {
        let state = sample_state();
        let cfg = AgyLineConfig::default();
        let out = render_frame(
            &state,
            &cfg,
            &RenderOptions {
                width_override: Some(45),
                ..Default::default()
            },
        );
        for line in &out.lines {
            assert!(
                display_width(line) <= 45,
                "line width {} exceeded 45: {:?}",
                display_width(line),
                line
            );
        }
    }

    #[test]
    fn model_widget_deduplicates_effort_and_uses_symbol_plus_level() {
        let raw = RawPayload::parse_tolerant(
            r#"{
                "model": { "id": "gemini-4-hydrogen-xhigh", "display_name": "Gemini 4 Hydrogen (XHigh)", "effort": "xhigh" },
                "cycle_mode": "auto"
            }"#,
        );
        let cfg = AgyLineConfig::default();
        let state = HudState::from_inputs(&raw, &CollectedContext::default(), &cfg);

        let uni = render_frame(
            &state,
            &cfg,
            &RenderOptions {
                style_override: Some(RenderStyle::Unicode),
                ..Default::default()
            },
        )
        .joined();
        assert!(
            uni.contains("Gemini 4 Hydrogen ◕ xhigh · auto"),
            "got: {uni}"
        );
        assert!(!uni.contains("(XHigh)"));
        assert!(!uni.contains("(xhigh)"));

        let mut sym_cfg = cfg.clone();
        sym_cfg.widgets.effort_format = crate::config::EffortFormat::Symbol;
        let sym = render_frame(
            &state,
            &sym_cfg,
            &RenderOptions {
                style_override: Some(RenderStyle::Unicode),
                ..Default::default()
            },
        )
        .joined();
        assert!(sym.contains("Gemini 4 Hydrogen ◕ · auto"), "got: {sym}");

        let plain = render_frame(
            &state,
            &cfg,
            &RenderOptions {
                plain: true,
                ..Default::default()
            },
        )
        .joined();
        assert!(
            plain.contains("Gemini 4 Hydrogen xhigh · auto"),
            "got: {plain}"
        );

        let mut hidden_cfg = cfg;
        hidden_cfg.widgets.show_effort_level = false;
        let hidden = render_frame(
            &state,
            &hidden_cfg,
            &RenderOptions {
                style_override: Some(RenderStyle::Unicode),
                ..Default::default()
            },
        )
        .joined();
        assert!(hidden.contains("Gemini 4 Hydrogen · auto"), "got: {hidden}");
    }
}
