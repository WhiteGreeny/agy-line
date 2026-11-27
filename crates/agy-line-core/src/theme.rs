//! Theme palettes, render styles, color parsing, and glyph sets for Powerline, Unicode, and Plain modes.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Visual rendering mode for the status line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RenderStyle {
    /// Rich Powerline segments with Nerd Font arrows/icons (default).
    #[default]
    Powerline,
    /// Pure standard Unicode symbols (`│`, `█░`, `⎇`), no Nerd Font required.
    Unicode,
    /// Pure ASCII fallback with no ANSI styling when desired.
    Plain,
}

impl RenderStyle {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "powerline" => Some(Self::Powerline),
            "unicode" => Some(Self::Unicode),
            "plain" | "ascii" => Some(Self::Plain),
            _ => None,
        }
    }
}

/// Built-in theme palette names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeName {
    #[default]
    Default,
    Nord,
    Gruvbox,
    Catppuccin,
    TokyoNight,
    Minimal,
}

impl ThemeName {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "default" => Some(Self::Default),
            "nord" => Some(Self::Nord),
            "gruvbox" => Some(Self::Gruvbox),
            "catppuccin" | "catppuccin-mocha" => Some(Self::Catppuccin),
            "tokyo-night" | "tokyonight" | "tokyo_night" => Some(Self::TokyoNight),
            "minimal" => Some(Self::Minimal),
            _ => None,
        }
    }
}

/// ANSI 16 standard colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ansi16 {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    BrightBlack,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightMagenta,
    BrightCyan,
    BrightWhite,
}

/// Color specification supporting TrueColor RGB, 256-color, ANSI 16, or terminal default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorSpec {
    Rgb(u8, u8, u8),
    Ansi256(u8),
    Ansi16(Ansi16),
    #[default]
    Reset,
}

impl ColorSpec {
    /// Parses `#RRGGBB`, `#RGB`, `ansi:<0..255>`, or standard ANSI color names.
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if let Some(hex) = s.strip_prefix('#') {
            if hex.len() == 6 {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                return Some(Self::Rgb(r, g, b));
            }
            if hex.len() == 3 {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                return Some(Self::Rgb(r, g, b));
            }
            return None;
        }
        if let Some(idx) = s.strip_prefix("ansi:") {
            let n = idx.trim().parse::<u8>().ok()?;
            return Some(Self::Ansi256(n));
        }
        match s.to_ascii_lowercase().as_str() {
            "default" | "reset" | "none" => Some(Self::Reset),
            "black" => Some(Self::Ansi16(Ansi16::Black)),
            "red" => Some(Self::Ansi16(Ansi16::Red)),
            "green" => Some(Self::Ansi16(Ansi16::Green)),
            "yellow" => Some(Self::Ansi16(Ansi16::Yellow)),
            "blue" => Some(Self::Ansi16(Ansi16::Blue)),
            "magenta" => Some(Self::Ansi16(Ansi16::Magenta)),
            "cyan" => Some(Self::Ansi16(Ansi16::Cyan)),
            "white" => Some(Self::Ansi16(Ansi16::White)),
            "gray" | "grey" | "bright-black" => Some(Self::Ansi16(Ansi16::BrightBlack)),
            "bright-red" => Some(Self::Ansi16(Ansi16::BrightRed)),
            "bright-green" => Some(Self::Ansi16(Ansi16::BrightGreen)),
            "bright-yellow" => Some(Self::Ansi16(Ansi16::BrightYellow)),
            "bright-blue" => Some(Self::Ansi16(Ansi16::BrightBlue)),
            "bright-magenta" => Some(Self::Ansi16(Ansi16::BrightMagenta)),
            "bright-cyan" => Some(Self::Ansi16(Ansi16::BrightCyan)),
            "bright-white" => Some(Self::Ansi16(Ansi16::BrightWhite)),
            _ => None,
        }
    }

    pub fn fg_sgr(self) -> String {
        match self {
            Self::Rgb(r, g, b) => format!("38;2;{r};{g};{b}"),
            Self::Ansi256(n) => format!("38;5;{n}"),
            Self::Ansi16(a) => match a {
                Ansi16::Black => "30",
                Ansi16::Red => "31",
                Ansi16::Green => "32",
                Ansi16::Yellow => "33",
                Ansi16::Blue => "34",
                Ansi16::Magenta => "35",
                Ansi16::Cyan => "36",
                Ansi16::White => "37",
                Ansi16::BrightBlack => "90",
                Ansi16::BrightRed => "91",
                Ansi16::BrightGreen => "92",
                Ansi16::BrightYellow => "93",
                Ansi16::BrightBlue => "94",
                Ansi16::BrightMagenta => "95",
                Ansi16::BrightCyan => "96",
                Ansi16::BrightWhite => "97",
            }
            .to_string(),
            Self::Reset => "39".to_string(),
        }
    }

    pub fn bg_sgr(self) -> String {
        match self {
            Self::Rgb(r, g, b) => format!("48;2;{r};{g};{b}"),
            Self::Ansi256(n) => format!("48;5;{n}"),
            Self::Ansi16(a) => match a {
                Ansi16::Black => "40",
                Ansi16::Red => "41",
                Ansi16::Green => "42",
                Ansi16::Yellow => "43",
                Ansi16::Blue => "44",
                Ansi16::Magenta => "45",
                Ansi16::Cyan => "46",
                Ansi16::White => "47",
                Ansi16::BrightBlack => "100",
                Ansi16::BrightRed => "101",
                Ansi16::BrightGreen => "102",
                Ansi16::BrightYellow => "103",
                Ansi16::BrightBlue => "104",
                Ansi16::BrightMagenta => "105",
                Ansi16::BrightCyan => "106",
                Ansi16::BrightWhite => "107",
            }
            .to_string(),
            Self::Reset => "49".to_string(),
        }
    }
}

/// Semantic color slots shared by widgets and theme overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SemanticSlot {
    Model,
    Project,
    Git,
    Context,
    Usage,
    Cost,
    Tools,
    Skills,
    Mcp,
    Agents,
    Tasks,
    Duration,
    Speed,
    Tokens,
    Cache,
    Memory,
    Environment,
    Auth,
    Version,
    Session,
    Extra,
    Custom,
    Warning,
    Critical,
    Muted,
    Accent,
}

impl SemanticSlot {
    pub fn key(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Project => "project",
            Self::Git => "git",
            Self::Context => "context",
            Self::Usage => "usage",
            Self::Cost => "cost",
            Self::Tools => "tools",
            Self::Skills => "skills",
            Self::Mcp => "mcp",
            Self::Agents => "agents",
            Self::Tasks => "tasks",
            Self::Duration => "duration",
            Self::Speed => "speed",
            Self::Tokens => "tokens",
            Self::Cache => "cache",
            Self::Memory => "memory",
            Self::Environment => "environment",
            Self::Auth => "auth",
            Self::Version => "version",
            Self::Session => "session",
            Self::Extra => "extra",
            Self::Custom => "custom",
            Self::Warning => "warning",
            Self::Critical => "critical",
            Self::Muted => "muted",
            Self::Accent => "accent",
        }
    }
}

/// Foreground/background pair for a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentStyle {
    pub fg: ColorSpec,
    pub bg: ColorSpec,
    pub bold: bool,
}

impl SegmentStyle {
    pub const fn new(fg: ColorSpec, bg: ColorSpec, bold: bool) -> Self {
        Self { fg, bg, bold }
    }
}

/// Resolved palette for a theme + optional color overrides.
#[derive(Debug, Clone)]
pub struct ThemePalette {
    pub model: SegmentStyle,
    pub project: SegmentStyle,
    pub git: SegmentStyle,
    pub context: SegmentStyle,
    pub usage: SegmentStyle,
    pub cost: SegmentStyle,
    pub tools: SegmentStyle,
    pub agents: SegmentStyle,
    pub system: SegmentStyle,
    pub warning: SegmentStyle,
    pub critical: SegmentStyle,
    pub muted: SegmentStyle,
    pub accent: SegmentStyle,
    pub separator_fg: ColorSpec,
    pub overrides: BTreeMap<String, ColorSpec>,
}

impl ThemePalette {
    pub fn for_theme(theme: ThemeName, raw_overrides: &BTreeMap<String, String>) -> Self {
        const fn rgb(r: u8, g: u8, b: u8) -> ColorSpec {
            ColorSpec::Rgb(r, g, b)
        }
        let mut palette = match theme {
            ThemeName::Default => Self {
                model: SegmentStyle::new(rgb(255, 255, 255), rgb(59, 130, 246), true),
                project: SegmentStyle::new(rgb(248, 250, 252), rgb(51, 65, 85), false),
                git: SegmentStyle::new(rgb(15, 23, 42), rgb(16, 185, 129), true),
                context: SegmentStyle::new(rgb(241, 245, 249), rgb(30, 41, 59), false),
                usage: SegmentStyle::new(rgb(15, 23, 42), rgb(56, 189, 248), false),
                cost: SegmentStyle::new(rgb(15, 23, 42), rgb(250, 204, 21), false),
                tools: SegmentStyle::new(rgb(241, 245, 249), rgb(71, 85, 105), false),
                agents: SegmentStyle::new(rgb(255, 255, 255), rgb(139, 92, 246), false),
                system: SegmentStyle::new(rgb(226, 232, 240), rgb(39, 39, 42), false),
                warning: SegmentStyle::new(rgb(23, 23, 23), rgb(245, 158, 11), true),
                critical: SegmentStyle::new(rgb(255, 255, 255), rgb(239, 68, 68), true),
                muted: SegmentStyle::new(rgb(148, 163, 184), rgb(30, 41, 59), false),
                accent: SegmentStyle::new(rgb(15, 23, 42), rgb(45, 212, 191), true),
                separator_fg: rgb(100, 116, 139),
                overrides: BTreeMap::new(),
            },
            ThemeName::Nord => Self {
                model: SegmentStyle::new(rgb(46, 52, 64), rgb(136, 192, 208), true),
                project: SegmentStyle::new(rgb(236, 239, 244), rgb(67, 76, 94), false),
                git: SegmentStyle::new(rgb(46, 52, 64), rgb(163, 190, 140), true),
                context: SegmentStyle::new(rgb(229, 233, 240), rgb(59, 66, 82), false),
                usage: SegmentStyle::new(rgb(46, 52, 64), rgb(129, 161, 193), false),
                cost: SegmentStyle::new(rgb(46, 52, 64), rgb(235, 203, 139), false),
                tools: SegmentStyle::new(rgb(229, 233, 240), rgb(76, 86, 106), false),
                agents: SegmentStyle::new(rgb(46, 52, 64), rgb(180, 142, 173), false),
                system: SegmentStyle::new(rgb(216, 222, 233), rgb(59, 66, 82), false),
                warning: SegmentStyle::new(rgb(46, 52, 64), rgb(208, 135, 112), true),
                critical: SegmentStyle::new(rgb(236, 239, 244), rgb(191, 97, 106), true),
                muted: SegmentStyle::new(rgb(143, 156, 179), rgb(59, 66, 82), false),
                accent: SegmentStyle::new(rgb(46, 52, 64), rgb(143, 188, 187), true),
                separator_fg: rgb(76, 86, 106),
                overrides: BTreeMap::new(),
            },
            ThemeName::Gruvbox => Self {
                model: SegmentStyle::new(rgb(40, 40, 40), rgb(215, 153, 33), true),
                project: SegmentStyle::new(rgb(235, 219, 178), rgb(80, 73, 69), false),
                git: SegmentStyle::new(rgb(40, 40, 40), rgb(152, 151, 26), true),
                context: SegmentStyle::new(rgb(235, 219, 178), rgb(60, 56, 54), false),
                usage: SegmentStyle::new(rgb(40, 40, 40), rgb(104, 157, 106), false),
                cost: SegmentStyle::new(rgb(40, 40, 40), rgb(250, 189, 47), false),
                tools: SegmentStyle::new(rgb(235, 219, 178), rgb(102, 92, 84), false),
                agents: SegmentStyle::new(rgb(40, 40, 40), rgb(211, 134, 155), false),
                system: SegmentStyle::new(rgb(213, 196, 161), rgb(60, 56, 54), false),
                warning: SegmentStyle::new(rgb(40, 40, 40), rgb(254, 128, 25), true),
                critical: SegmentStyle::new(rgb(251, 241, 199), rgb(204, 36, 29), true),
                muted: SegmentStyle::new(rgb(168, 153, 132), rgb(60, 56, 54), false),
                accent: SegmentStyle::new(rgb(40, 40, 40), rgb(142, 192, 124), true),
                separator_fg: rgb(146, 131, 116),
                overrides: BTreeMap::new(),
            },
            ThemeName::Catppuccin => Self {
                model: SegmentStyle::new(rgb(30, 30, 46), rgb(137, 180, 250), true),
                project: SegmentStyle::new(rgb(205, 214, 244), rgb(69, 71, 90), false),
                git: SegmentStyle::new(rgb(30, 30, 46), rgb(166, 227, 161), true),
                context: SegmentStyle::new(rgb(205, 214, 244), rgb(49, 50, 68), false),
                usage: SegmentStyle::new(rgb(30, 30, 46), rgb(148, 226, 213), false),
                cost: SegmentStyle::new(rgb(30, 30, 46), rgb(249, 226, 175), false),
                tools: SegmentStyle::new(rgb(205, 214, 244), rgb(88, 91, 112), false),
                agents: SegmentStyle::new(rgb(30, 30, 46), rgb(203, 166, 247), false),
                system: SegmentStyle::new(rgb(186, 194, 222), rgb(49, 50, 68), false),
                warning: SegmentStyle::new(rgb(30, 30, 46), rgb(250, 179, 135), true),
                critical: SegmentStyle::new(rgb(30, 30, 46), rgb(243, 139, 168), true),
                muted: SegmentStyle::new(rgb(166, 173, 200), rgb(49, 50, 68), false),
                accent: SegmentStyle::new(rgb(30, 30, 46), rgb(116, 199, 236), true),
                separator_fg: rgb(108, 112, 134),
                overrides: BTreeMap::new(),
            },
            ThemeName::TokyoNight => Self {
                model: SegmentStyle::new(rgb(26, 27, 38), rgb(122, 162, 247), true),
                project: SegmentStyle::new(rgb(192, 202, 245), rgb(59, 66, 97), false),
                git: SegmentStyle::new(rgb(26, 27, 38), rgb(158, 206, 106), true),
                context: SegmentStyle::new(rgb(192, 202, 245), rgb(36, 40, 59), false),
                usage: SegmentStyle::new(rgb(26, 27, 38), rgb(125, 207, 255), false),
                cost: SegmentStyle::new(rgb(26, 27, 38), rgb(224, 175, 104), false),
                tools: SegmentStyle::new(rgb(192, 202, 245), rgb(65, 72, 104), false),
                agents: SegmentStyle::new(rgb(26, 27, 38), rgb(187, 154, 247), false),
                system: SegmentStyle::new(rgb(169, 177, 214), rgb(36, 40, 59), false),
                warning: SegmentStyle::new(rgb(26, 27, 38), rgb(255, 158, 100), true),
                critical: SegmentStyle::new(rgb(255, 255, 255), rgb(247, 118, 142), true),
                muted: SegmentStyle::new(rgb(86, 95, 137), rgb(36, 40, 59), false),
                accent: SegmentStyle::new(rgb(26, 27, 38), rgb(115, 218, 202), true),
                separator_fg: rgb(86, 95, 137),
                overrides: BTreeMap::new(),
            },
            ThemeName::Minimal => Self {
                model: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::BrightWhite),
                    ColorSpec::Ansi16(Ansi16::Black),
                    true,
                ),
                project: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::White),
                    ColorSpec::Ansi16(Ansi16::BrightBlack),
                    false,
                ),
                git: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::BrightGreen),
                    ColorSpec::Ansi16(Ansi16::Black),
                    false,
                ),
                context: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::White),
                    ColorSpec::Ansi16(Ansi16::Black),
                    false,
                ),
                usage: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::Cyan),
                    ColorSpec::Ansi16(Ansi16::Black),
                    false,
                ),
                cost: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::Yellow),
                    ColorSpec::Ansi16(Ansi16::Black),
                    false,
                ),
                tools: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::White),
                    ColorSpec::Ansi16(Ansi16::BrightBlack),
                    false,
                ),
                agents: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::Magenta),
                    ColorSpec::Ansi16(Ansi16::Black),
                    false,
                ),
                system: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::BrightBlack),
                    ColorSpec::Ansi16(Ansi16::Black),
                    false,
                ),
                warning: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::Black),
                    ColorSpec::Ansi16(Ansi16::Yellow),
                    true,
                ),
                critical: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::BrightWhite),
                    ColorSpec::Ansi16(Ansi16::Red),
                    true,
                ),
                muted: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::BrightBlack),
                    ColorSpec::Ansi16(Ansi16::Black),
                    false,
                ),
                accent: SegmentStyle::new(
                    ColorSpec::Ansi16(Ansi16::BrightCyan),
                    ColorSpec::Ansi16(Ansi16::Black),
                    true,
                ),
                separator_fg: ColorSpec::Ansi16(Ansi16::BrightBlack),
                overrides: BTreeMap::new(),
            },
        };

        for (k, v) in raw_overrides {
            if let Some(parsed) = ColorSpec::parse(v) {
                palette.overrides.insert(k.to_ascii_lowercase(), parsed);
            }
        }
        palette
    }

    pub fn style_for(&self, slot: SemanticSlot) -> SegmentStyle {
        let mut base = match slot {
            SemanticSlot::Model => self.model,
            SemanticSlot::Project => self.project,
            SemanticSlot::Git => self.git,
            SemanticSlot::Context => self.context,
            SemanticSlot::Usage => self.usage,
            SemanticSlot::Cost => self.cost,
            SemanticSlot::Tools | SemanticSlot::Skills | SemanticSlot::Mcp => self.tools,
            SemanticSlot::Agents | SemanticSlot::Tasks => self.agents,
            SemanticSlot::Duration
            | SemanticSlot::Speed
            | SemanticSlot::Tokens
            | SemanticSlot::Cache
            | SemanticSlot::Memory
            | SemanticSlot::Environment
            | SemanticSlot::Auth
            | SemanticSlot::Version
            | SemanticSlot::Session
            | SemanticSlot::Extra => self.system,
            SemanticSlot::Custom => self.accent,
            SemanticSlot::Warning => self.warning,
            SemanticSlot::Critical => self.critical,
            SemanticSlot::Muted => self.muted,
            SemanticSlot::Accent => self.accent,
        };
        if let Some(&override_bg) = self.overrides.get(slot.key()) {
            base.bg = override_bg;
        }
        if let Some(&override_fg) = self.overrides.get(&format!("{}fg", slot.key())) {
            base.fg = override_fg;
        }
        base
    }

    /// Foreground color used in non-boxed Unicode mode for high readability on dark/light terminals.
    pub fn unicode_fg_for(&self, slot: SemanticSlot) -> ColorSpec {
        let seg = self.style_for(slot);
        if let Some(&override_color) = self.overrides.get(slot.key()) {
            return override_color;
        }
        // If background is bright/accented and fg is dark, use bg as the foreground accent in unicode mode.
        match slot {
            SemanticSlot::Model
            | SemanticSlot::Git
            | SemanticSlot::Usage
            | SemanticSlot::Cost
            | SemanticSlot::Agents
            | SemanticSlot::Tasks
            | SemanticSlot::Warning
            | SemanticSlot::Critical
            | SemanticSlot::Accent => seg.bg,
            _ => seg.fg,
        }
    }
}

/// Icon and delimiter glyphs for a rendering style.
#[derive(Debug, Clone)]
pub struct GlyphSet {
    pub sep_right: &'static str,
    pub sep_right_thin: &'static str,
    pub sep_left: &'static str,
    pub cap_left: &'static str,
    pub cap_right: &'static str,
    pub pipe_sep: &'static str,
    pub model: &'static str,
    pub folder: &'static str,
    pub branch: &'static str,
    pub context: &'static str,
    pub usage: &'static str,
    pub cost: &'static str,
    pub tools: &'static str,
    pub skills: &'static str,
    pub mcp: &'static str,
    pub agents: &'static str,
    pub tasks: &'static str,
    pub duration: &'static str,
    pub speed: &'static str,
    pub tokens: &'static str,
    pub cache: &'static str,
    pub memory: &'static str,
    pub env: &'static str,
    pub auth: &'static str,
    pub version: &'static str,
    pub session: &'static str,
    pub warn: &'static str,
    pub ok: &'static str,
    pub up: &'static str,
    pub down: &'static str,
    pub approx: &'static str,
    pub bar_fill: &'static str,
    pub bar_empty: &'static str,
}

impl GlyphSet {
    pub fn for_style(style: RenderStyle) -> Self {
        match style {
            RenderStyle::Powerline => Self {
                sep_right: "\u{E0B0}",
                sep_right_thin: "\u{E0B1}",
                sep_left: "\u{E0B2}",
                cap_left: "\u{E0B6}",
                cap_right: "\u{E0B4}",
                pipe_sep: " \u{E0B1} ",
                model: "\u{F121}",
                folder: "\u{F07C}",
                branch: "\u{E0A0}",
                context: "\u{F080}",
                usage: "\u{F0E7}",
                cost: "\u{F155}",
                tools: "\u{F0AD}",
                skills: "\u{F085}",
                mcp: "\u{F1E6}",
                agents: "\u{F0C0}",
                tasks: "\u{F0AE}",
                duration: "\u{F017}",
                speed: "\u{F0E7}",
                tokens: "\u{F1C0}",
                cache: "\u{F021}",
                memory: "\u{F2DB}",
                env: "\u{F120}",
                auth: "\u{F023}",
                version: "\u{F02B}",
                session: "\u{F075}",
                warn: "\u{F071}",
                ok: "\u{F00C}",
                up: "\u{F062}",
                down: "\u{F063}",
                approx: "≈",
                bar_fill: "█",
                bar_empty: "░",
            },
            RenderStyle::Unicode => Self {
                sep_right: "",
                sep_right_thin: "│",
                sep_left: "",
                cap_left: "",
                cap_right: "",
                pipe_sep: " │ ",
                model: "◆",
                folder: "⌂",
                branch: "⎇",
                context: "◐",
                usage: "◔",
                cost: "",
                tools: "⚒",
                skills: "✦",
                mcp: "⚡",
                agents: "◈",
                tasks: "☑",
                duration: "⏱",
                speed: "»",
                tokens: "∑",
                cache: "↻",
                memory: "▦",
                env: "▣",
                auth: "◎",
                version: "",
                session: "§",
                warn: "⚠",
                ok: "✓",
                up: "↑",
                down: "↓",
                approx: "≈",
                bar_fill: "█",
                bar_empty: "░",
            },
            RenderStyle::Plain => Self {
                sep_right: "",
                sep_right_thin: "|",
                sep_left: "",
                cap_left: "[",
                cap_right: "]",
                pipe_sep: " | ",
                model: "",
                folder: "",
                branch: "",
                context: "",
                usage: "",
                cost: "",
                tools: "",
                skills: "",
                mcp: "",
                agents: "",
                tasks: "",
                duration: "",
                speed: "",
                tokens: "",
                cache: "",
                memory: "",
                env: "",
                auth: "",
                version: "",
                session: "",
                warn: "!",
                ok: "+",
                up: "^",
                down: "v",
                approx: "~",
                bar_fill: "#",
                bar_empty: "-",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_named_colors() {
        assert_eq!(
            ColorSpec::parse("#7aa2f7"),
            Some(ColorSpec::Rgb(0x7a, 0xa2, 0xf7))
        );
        assert_eq!(
            ColorSpec::parse("#abc"),
            Some(ColorSpec::Rgb(0xaa, 0xbb, 0xcc))
        );
        assert_eq!(ColorSpec::parse("ansi:42"), Some(ColorSpec::Ansi256(42)));
        assert_eq!(
            ColorSpec::parse("cyan"),
            Some(ColorSpec::Ansi16(Ansi16::Cyan))
        );
    }
}
