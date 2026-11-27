//! Grapheme-aware and ANSI/OSC-8 state-machine terminal width & truncation engine.
//! Explicitly assigns width 1 to Powerline and Nerd Font PUA glyphs so right-alignment
//! and narrow-terminal folding never misalign.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Returns true when `c` lies inside the Powerline / Nerd Font PUA whitelist that renders
/// in a single terminal cell.
#[inline]
pub fn is_pua_single_width(c: char) -> bool {
    let cp = c as u32;
    matches!(
        cp,
        0xE0A0..=0xE0D7
            | 0xE200..=0xE3FF
            | 0xE5FA..=0xE7FF
            | 0xEA60..=0xEFCE
            | 0xF000..=0xF533
            | 0xF0000..=0xFFFFD
            | 0x100000..=0x10FFFD
    )
}

/// Computes the terminal column width of a single Unicode grapheme cluster.
pub fn grapheme_display_width(grapheme: &str) -> usize {
    if grapheme.is_empty() {
        return 0;
    }

    let mut has_pua = false;
    let mut has_zwj = false;
    let mut has_vs16 = false;
    let mut has_skin_tone = false;
    let mut regional_count = 0usize;

    for c in grapheme.chars() {
        if is_pua_single_width(c) {
            has_pua = true;
        }
        if c == '\u{200D}' {
            has_zwj = true;
        }
        if c == '\u{FE0F}' {
            has_vs16 = true;
        }
        if ('\u{1F3FB}'..='\u{1F3FF}').contains(&c) {
            has_skin_tone = true;
        }
        if ('\u{1F1E6}'..='\u{1F1FF}').contains(&c) {
            regional_count += 1;
        }
    }

    if has_pua {
        return 1;
    }
    if has_zwj || has_skin_tone || regional_count >= 2 || has_vs16 {
        return 2;
    }

    UnicodeWidthStr::width(grapheme)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    Text(&'a str),
    Csi(&'a str),
    Osc(&'a str),
    Esc(&'a str),
}

fn tokenize_ansi(input: &str) -> Vec<Token<'_>> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let mut text_start = 0usize;

    while i < bytes.len() {
        if bytes[i] == 0x1B {
            if i > text_start {
                tokens.push(Token::Text(&input[text_start..i]));
            }
            if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                let mut j = i + 2;
                while j < bytes.len() && !(0x40..=0x7E).contains(&bytes[j]) {
                    j += 1;
                }
                let end = if j < bytes.len() { j + 1 } else { bytes.len() };
                tokens.push(Token::Csi(&input[i..end]));
                i = end;
                text_start = i;
                continue;
            } else if i + 1 < bytes.len() && bytes[i + 1] == b']' {
                let mut j = i + 2;
                let mut end = bytes.len();
                while j < bytes.len() {
                    if bytes[j] == 0x07 {
                        end = j + 1;
                        break;
                    }
                    if bytes[j] == 0x1B && j + 1 < bytes.len() && bytes[j + 1] == b'\\' {
                        end = j + 2;
                        break;
                    }
                    j += 1;
                }
                tokens.push(Token::Osc(&input[i..end]));
                i = end;
                text_start = i;
                continue;
            } else {
                let end = (i + 2).min(bytes.len());
                tokens.push(Token::Esc(&input[i..end]));
                i = end;
                text_start = i;
                continue;
            }
        }
        i += 1;
    }

    if text_start < input.len() {
        tokens.push(Token::Text(&input[text_start..]));
    }
    tokens
}

fn is_sgr_reset(csi: &str) -> bool {
    csi == "\x1b[0m" || csi == "\x1b[m"
}

fn is_osc8_sequence(osc: &str) -> bool {
    osc.starts_with("\x1b]8;")
}

fn is_osc8_close(osc: &str) -> bool {
    osc == "\x1b]8;;\x1b\\" || osc == "\x1b]8;;\x07" || osc.starts_with("\x1b]8;;\x1b")
}

/// Calculates visible terminal display columns, ignoring ANSI SGR/OSC8 escapes and
/// clamping PUA icons to width 1.
pub fn display_width(input: &str) -> usize {
    let mut width = 0usize;
    for tok in tokenize_ansi(input) {
        if let Token::Text(txt) = tok {
            for g in txt.graphemes(true) {
                width += grapheme_display_width(g);
            }
        }
    }
    width
}

/// Removes all ANSI/OSC escape sequences, returning visible text only.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for tok in tokenize_ansi(input) {
        if let Token::Text(txt) = tok {
            out.push_str(txt);
        }
    }
    out
}

/// Truncates a styled ANSI/OSC8 string to `max_cols`, preserving grapheme clusters and
/// automatically closing any open OSC 8 hyperlink (`\x1b]8;;\x1b\\`) and SGR (`\x1b[0m`).
pub fn truncate_styled(input: &str, max_cols: usize, ellipsis: &str) -> String {
    if display_width(input) <= max_cols {
        return input.to_string();
    }

    let ellipsis_w = display_width(ellipsis);
    let (budget, eff_ellipsis) = if max_cols >= ellipsis_w {
        (max_cols - ellipsis_w, ellipsis)
    } else {
        (max_cols, "")
    };

    let mut out = String::with_capacity(input.len().min(max_cols * 4 + 16));
    let mut used = 0usize;
    let mut sgr_open = false;
    let mut osc8_open = false;
    let mut truncated = false;

    'outer: for tok in tokenize_ansi(input) {
        match tok {
            Token::Csi(seq) => {
                out.push_str(seq);
                if seq.ends_with('m') {
                    sgr_open = !is_sgr_reset(seq);
                }
            }
            Token::Osc(seq) => {
                out.push_str(seq);
                if is_osc8_sequence(seq) {
                    osc8_open = !is_osc8_close(seq);
                }
            }
            Token::Esc(seq) => {
                out.push_str(seq);
            }
            Token::Text(txt) => {
                for g in txt.graphemes(true) {
                    let gw = grapheme_display_width(g);
                    if used + gw > budget {
                        truncated = true;
                        break 'outer;
                    }
                    out.push_str(g);
                    used += gw;
                }
            }
        }
    }

    if truncated && !eff_ellipsis.is_empty() {
        out.push_str(eff_ellipsis);
    }
    if osc8_open {
        out.push_str("\x1b]8;;\x1b\\");
    }
    if sgr_open {
        out.push_str("\x1b[0m");
    }
    out
}

/// Wraps a styled string into lines of at most `max_cols` visible columns,
/// closing and reopening SGR styles cleanly across line breaks.
pub fn wrap_styled(input: &str, max_cols: usize) -> Vec<String> {
    let width = max_cols.max(1);
    if display_width(input) <= width {
        return vec![input.to_string()];
    }

    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    let mut active_sgr: Option<String> = None;
    let mut active_osc8: Option<String> = None;

    for tok in tokenize_ansi(input) {
        match tok {
            Token::Csi(seq) => {
                current.push_str(seq);
                if seq.ends_with('m') {
                    if is_sgr_reset(seq) {
                        active_sgr = None;
                    } else {
                        active_sgr = Some(seq.to_string());
                    }
                }
            }
            Token::Osc(seq) => {
                current.push_str(seq);
                if is_osc8_sequence(seq) {
                    if is_osc8_close(seq) {
                        active_osc8 = None;
                    } else {
                        active_osc8 = Some(seq.to_string());
                    }
                }
            }
            Token::Esc(seq) => current.push_str(seq),
            Token::Text(txt) => {
                for g in txt.graphemes(true) {
                    let gw = grapheme_display_width(g);
                    if used + gw > width && used > 0 {
                        if active_osc8.is_some() {
                            current.push_str("\x1b]8;;\x1b\\");
                        }
                        if active_sgr.is_some() {
                            current.push_str("\x1b[0m");
                        }
                        lines.push(current);
                        current = String::new();
                        used = 0;
                        if let Some(ref sgr) = active_sgr {
                            current.push_str(sgr);
                        }
                        if let Some(ref osc) = active_osc8 {
                            current.push_str(osc);
                        }
                    }
                    if gw <= width {
                        current.push_str(g);
                        used += gw;
                    }
                }
            }
        }
    }

    if !current.is_empty() {
        if active_osc8.is_some() {
            current.push_str("\x1b]8;;\x1b\\");
        }
        if active_sgr.is_some() {
            current.push_str("\x1b[0m");
        }
        lines.push(current);
    }

    lines
}

/// Aligns a left section and right section within `max_cols`.
pub fn flex_align(left: &str, right: &str, max_cols: usize, plain: bool) -> String {
    if right.is_empty() {
        return truncate_styled(left, max_cols, if plain { "..." } else { "…" });
    }
    if left.is_empty() {
        let rw = display_width(right);
        if rw >= max_cols {
            return truncate_styled(right, max_cols, if plain { "..." } else { "…" });
        }
        return format!("{}{}", " ".repeat(max_cols - rw), right);
    }

    let lw = display_width(left);
    let rw = display_width(right);
    if lw + 1 + rw <= max_cols {
        let pad = max_cols - lw - rw;
        format!("{left}{}{right}", " ".repeat(pad))
    } else {
        let combined = format!("{left} {right}");
        truncate_styled(&combined, max_cols, if plain { "..." } else { "…" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pua_powerline_glyphs_have_width_one() {
        assert_eq!(display_width("\u{E0B0}\u{E0A0}\u{F121}"), 3);
        assert_eq!(display_width(" \u{E0B0} \x1b[32m\u{E0A0} main\x1b[0m"), 9);
    }

    #[test]
    fn zwj_emoji_and_cjk_widths() {
        assert_eq!(display_width("👩🏻‍💻"), 2);
        assert_eq!(display_width("中文"), 4);
    }

    #[test]
    fn truncate_closes_sgr_and_osc8() {
        let linked = "\x1b]8;;https://example.com\x1b\\\x1b[38;2;120;200;255mHello World\x1b[0m\x1b]8;;\x1b\\";
        let out = truncate_styled(linked, 6, "…");
        assert!(display_width(&out) <= 6);
        assert!(out.ends_with("\x1b]8;;\x1b\\\x1b[0m"));
        assert_eq!(strip_ansi(&out), "Hello…");
    }
}
