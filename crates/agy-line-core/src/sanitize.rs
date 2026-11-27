//! Text sanitization helpers that defend terminal output and persistent reports
//! against ANSI escape injection, C0/C1 control characters, and Unicode Bidi attacks.

/// Returns true if `c` is a Unicode Bidirectional control character that can spoof visual order.
#[inline]
pub fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
    )
}

/// Strips ANSI escape sequences (CSI, OSC, DCS/APC/PM/SOS, 2-byte ESC), C0/C1 controls,
/// and Unicode Bidi control characters from untrusted text.
/// Preserves safe printable text, Emoji ZWJ (`\u{200D}`), variation selectors, and `\n` when
/// `collapse_newlines` is false.
pub fn sanitize_with_options(input: &str, collapse_newlines: bool) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '\x1B' {
            match chars.peek().copied() {
                // CSI: ESC [ ... final byte (0x40..=0x7E)
                Some('[') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if ('\x40'..='\x7E').contains(&n) {
                            break;
                        }
                    }
                }
                // OSC / DCS / SOS / PM / APC: terminated by BEL (\x07) or ST (ESC \)
                Some(']') | Some('P') | Some('X') | Some('^') | Some('_') => {
                    chars.next();
                    while let Some(n) = chars.next() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1B' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                // Other 2-byte escape sequence
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
            continue;
        }

        if is_bidi_control(c) {
            continue;
        }

        // C0 / DEL / C1 controls
        let code = c as u32;
        if code <= 0x1F || code == 0x7F || (0x80..=0x9F).contains(&code) {
            if matches!(c, '\n' | '\r' | '\t') {
                if collapse_newlines {
                    if !out.ends_with(' ') {
                        out.push(' ');
                    }
                } else if c == '\n' {
                    out.push('\n');
                } else if c == '\t' {
                    out.push(' ');
                }
            }
            continue;
        }

        out.push(c);
    }

    out
}

/// Sanitizes untrusted text for single-line status bar rendering.
pub fn sanitize_single_line(input: &str) -> String {
    sanitize_with_options(input, true).trim().to_string()
}

/// Sanitizes untrusted text while allowing safe newlines.
pub fn sanitize_text(input: &str) -> String {
    sanitize_with_options(input, false)
}

/// Redacts an email address so plaintext emails are never exposed in logs or reports.
pub fn redact_email(email: &str) -> String {
    let clean = sanitize_single_line(email);
    if clean.is_empty() {
        return String::new();
    }
    if let Some((local, domain)) = clean.split_once('@') {
        let prefix: String = local.chars().take(2).collect();
        let domain_label = domain.split('.').next().unwrap_or("***");
        let dom_prefix: String = domain_label.chars().take(2).collect();
        let tld = domain.rsplit('.').next().unwrap_or("*");
        if domain.contains('.') {
            format!("{prefix}***@{dom_prefix}***.{tld}")
        } else {
            format!("{prefix}***@***")
        }
    } else {
        "***".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_osc8_and_bidi() {
        let payload = "\x1b[31mfeat\x1b[0m/\x1b]8;;https://evil.test\x07click\x1b]8;;\x1b\\\u{202E}txt.exe\u{202C}\n\r\t";
        assert_eq!(sanitize_single_line(payload), "feat/clicktxt.exe");
    }

    #[test]
    fn preserves_zwj_emoji_and_cjk() {
        let s = "开发👩🏻‍💻分支";
        assert_eq!(sanitize_single_line(s), "开发👩🏻‍💻分支");
    }

    #[test]
    fn redacts_email() {
        assert_eq!(redact_email("alice@example.com"), "al***@ex***.com");
    }
}
