//! Number formatting and per-channel message rendering.
//!
//! A [`Message`] is plain text. Each channel renderer escapes every line in
//! full, so no dynamic value reaches Telegram HTML or Discord markdown raw.

use hldl_core::{Address, Tags};

/// Telegram rejects messages above 4,096 characters.
pub(crate) const TELEGRAM_MAX_CHARS: usize = 4_000;
/// Discord rejects `content` above 2,000 characters.
pub(crate) const DISCORD_MAX_CHARS: usize = 1_900;
/// Longest single line (Polymarket titles and labels can be long).
const MAX_LINE_CHARS: usize = 300;
/// Longest wallet label shown.
const MAX_LABEL_CHARS: usize = 48;

/// Plain-text alert: a title and detail lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Message {
    pub title: String,
    pub lines: Vec<String>,
}

impl Message {
    /// Title and lines joined with newlines, each line capped.
    pub fn plain(&self) -> String {
        std::iter::once(truncate(&self.title, MAX_LINE_CHARS))
            .chain(self.lines.iter().map(|l| truncate(l, MAX_LINE_CHARS)))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Insert `,` every three digits of an unsigned integer string.
fn group(int: &str) -> String {
    let n = int.len();
    let mut out = String::with_capacity(n + n / 3);
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `|x|` with `decimals` places and grouped thousands, plus whether the
/// rounded value is negative (so `-0.001` at 2 places has no minus sign).
fn fixed(x: f64, decimals: usize) -> (bool, String) {
    let s = format!("{:.*}", decimals, x.abs());
    let negative = x < 0.0 && s.bytes().any(|b| matches!(b, b'1'..=b'9'));
    let out = match s.split_once('.') {
        Some((int, frac)) => format!("{}.{frac}", group(int)),
        None => group(&s),
    };
    (negative, out)
}

fn trim_zeros(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

const NA: &str = "n/a";

/// `$1,234,567` (whole dollars from $1,000), `$12.34` below, `-$5.00`.
pub(crate) fn usd(x: f64) -> String {
    if !x.is_finite() {
        return NA.to_owned();
    }
    let decimals = if x.abs() >= 1_000.0 { 0 } else { 2 };
    let (neg, s) = fixed(x, decimals);
    format!("{}${s}", if neg { "-" } else { "" })
}

/// [`usd`] with an explicit `+` for positive values.
pub(crate) fn usd_signed(x: f64) -> String {
    let s = usd(x);
    if x.is_finite() && !s.starts_with('-') && x != 0.0 {
        format!("+{s}")
    } else {
        s
    }
}

/// Decimal places for a price: five significant digits from 1, at least
/// four significant digits below 1, whole numbers from 10,000.
fn price_decimals(x: f64) -> usize {
    let a = x.abs();
    if a >= 10_000.0 || a == 0.0 {
        0
    } else if a >= 1.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let digits = a.log10().floor() as usize + 1;
        5usize.saturating_sub(digits).min(4)
    } else {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let zeros = (-a.log10()).floor().max(0.0) as usize;
        (zeros + 4).min(10)
    }
}

/// `$98,765`, `$3,456.7`, `$1.2345`, `$0.0001234`.
pub(crate) fn price(x: f64) -> String {
    if !x.is_finite() {
        return NA.to_owned();
    }
    let (neg, s) = fixed(x, price_decimals(x));
    format!("{}${s}", if neg { "-" } else { "" })
}

/// Coin size: up to four decimals, trailing zeros trimmed, grouped thousands.
pub(crate) fn size(x: f64) -> String {
    if !x.is_finite() {
        return NA.to_owned();
    }
    let (neg, s) = fixed(x, 4);
    format!("{}{}", if neg { "-" } else { "" }, trim_zeros(&s))
}

/// `12.35%`.
pub(crate) fn pct(x: f64, decimals: usize) -> String {
    if !x.is_finite() {
        return NA.to_owned();
    }
    let (neg, s) = fixed(x, decimals);
    format!("{}{s}%", if neg { "-" } else { "" })
}

/// `+12.35%` / `-3.10%`.
pub(crate) fn pct_signed(x: f64, decimals: usize) -> String {
    let s = pct(x, decimals);
    if x.is_finite() && !s.starts_with('-') && x != 0.0 {
        format!("+{s}")
    } else {
        s
    }
}

/// `0x1234…abcd`.
pub(crate) fn short_addr(a: &Address) -> String {
    let full = a.to_string();
    format!("{}…{}", &full[..6], &full[full.len() - 4..])
}

/// `0x1234…abcd (Label) [whale, smart]`; label and tags only when known.
pub(crate) fn wallet(a: &Address, label: Option<&str>, tags: Tags) -> String {
    let mut out = short_addr(a);
    if let Some(l) = label.map(str::trim).filter(|l| !l.is_empty()) {
        out.push_str(" (");
        out.push_str(&truncate(l, MAX_LABEL_CHARS));
        out.push(')');
    }
    let names = tags.names();
    if !names.is_empty() {
        out.push_str(" [");
        out.push_str(&names.join(", "));
        out.push(']');
    }
    out
}

pub(crate) fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Backslash-escape Discord markdown and break `@` mentions with a
/// zero-width space. The request also sets `allowed_mentions.parse = []`.
pub(crate) fn escape_discord(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '*' | '_' | '~' | '`' | '|' | '>' | '<' | '#' | '[' | ']' => {
                out.push('\\');
                out.push(c);
            }
            '@' => out.push_str("@\u{200B}"),
            c => out.push(c),
        }
    }
    out
}

/// Join whole lines up to `max` characters; a line that does not fit is
/// dropped with the rest, so markup is never cut in half.
fn join_capped(lines: Vec<String>, max: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for (i, line) in lines.into_iter().enumerate() {
        let add = line.chars().count() + usize::from(i > 0);
        if used + add > max {
            if i == 0 {
                out = truncate(&line, max);
            }
            break;
        }
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&line);
        used += add;
    }
    out
}

/// Telegram `parse_mode = HTML` text.
pub(crate) fn telegram_html(rule: &str, m: &Message) -> String {
    let mut lines = Vec::with_capacity(m.lines.len() + 2);
    lines.push(format!(
        "<b>{}</b>",
        escape_html(&truncate(&m.title, MAX_LINE_CHARS))
    ));
    lines.extend(
        m.lines
            .iter()
            .map(|l| escape_html(&truncate(l, MAX_LINE_CHARS))),
    );
    lines.push(format!("<i>rule: {}</i>", escape_html(rule)));
    join_capped(lines, TELEGRAM_MAX_CHARS)
}

/// Discord webhook `content`.
pub(crate) fn discord_text(rule: &str, m: &Message) -> String {
    let mut lines = Vec::with_capacity(m.lines.len() + 2);
    lines.push(format!(
        "**{}**",
        escape_discord(&truncate(&m.title, MAX_LINE_CHARS))
    ));
    lines.extend(
        m.lines
            .iter()
            .map(|l| escape_discord(&truncate(l, MAX_LINE_CHARS))),
    );
    lines.push(format!("rule: {}", escape_discord(rule)));
    join_capped(lines, DISCORD_MAX_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usd_formats() {
        assert_eq!(usd(1_234_567.89), "$1,234,568");
        assert_eq!(usd(1_000.0), "$1,000");
        assert_eq!(usd(999.5), "$999.50");
        assert_eq!(usd(12.0), "$12.00");
        assert_eq!(usd(0.0), "$0.00");
        assert_eq!(usd(-2_500_000.0), "-$2,500,000");
        assert_eq!(usd(-0.001), "$0.00");
        assert_eq!(usd(f64::NAN), "n/a");
        assert_eq!(usd_signed(1_500.0), "+$1,500");
        assert_eq!(usd_signed(-1_500.0), "-$1,500");
        assert_eq!(usd_signed(0.0), "$0.00");
    }

    #[test]
    fn price_precision() {
        assert_eq!(price(98_765.43), "$98,765");
        assert_eq!(price(3_456.78), "$3,456.8");
        assert_eq!(price(123.456), "$123.46");
        assert_eq!(price(12.3456), "$12.346");
        assert_eq!(price(1.23456), "$1.2346");
        assert_eq!(price(0.5), "$0.5000");
        assert_eq!(price(0.000_123_46), "$0.0001235");
        assert_eq!(price(0.0), "$0");
        assert_eq!(price(f64::INFINITY), "n/a");
    }

    #[test]
    fn size_and_pct() {
        assert_eq!(size(12.5), "12.5");
        assert_eq!(size(1_234_567.0), "1,234,567");
        assert_eq!(size(0.000_01), "0");
        assert_eq!(size(-3.25), "-3.25");
        assert_eq!(pct(12.345, 2), "12.35%");
        assert_eq!(pct_signed(5.0, 1), "+5.0%");
        assert_eq!(pct_signed(-5.0, 1), "-5.0%");
    }

    #[test]
    fn wallet_shortened_with_label_and_tags() {
        let a: Address = "0x1234567890abcdef1234567890abcdef1234abcd"
            .parse()
            .unwrap_or(Address([0; 20]));
        assert_eq!(short_addr(&a), "0x1234…abcd");
        assert_eq!(wallet(&a, None, Tags::empty()), "0x1234…abcd");
        assert_eq!(
            wallet(&a, Some("Big Fish"), Tags::WHALE.union(Tags::SMART)),
            "0x1234…abcd (Big Fish) [whale, smart]"
        );
        let long = "x".repeat(100);
        assert!(wallet(&a, Some(&long), Tags::empty()).chars().count() < 70);
    }

    #[test]
    fn telegram_html_escapes_every_dynamic_value() {
        let m = Message {
            title: "Liquidation: <b>evil</b> & co".to_owned(),
            lines: vec!["label \"<script>alert(1)</script>\"".to_owned()],
        };
        let html = telegram_html("r<1>", &m);
        assert!(html.starts_with("<b>Liquidation: &lt;b&gt;evil&lt;/b&gt; &amp; co</b>\n"));
        assert!(html.contains("&quot;&lt;script&gt;alert(1)&lt;/script&gt;&quot;"));
        assert!(html.ends_with("<i>rule: r&lt;1&gt;</i>"));
        assert!(!html.contains("<script>"));
        // Only our own tags remain.
        let tags: Vec<&str> = html
            .match_indices('<')
            .map(|(i, _)| &html[i..i + 3])
            .collect();
        assert!(
            tags.iter()
                .all(|t| ["<b>", "</b", "<i>", "</i"].contains(t)),
            "{tags:?}"
        );
    }

    #[test]
    fn discord_breaks_mentions_and_markdown() {
        let m = Message {
            title: "Whale @everyone".to_owned(),
            lines: vec!["label **bold** <@123> [x](https://e.vil) `code`".to_owned()],
        };
        let text = discord_text("rule_1", &m);
        assert!(!text.contains("@everyone"));
        assert!(text.contains("@\u{200B}everyone"));
        assert!(!text.contains("<@123>"));
        assert!(text.contains("\\*\\*bold\\*\\*"));
        assert!(text.contains("\\[x\\](https://e.vil)"));
        assert!(text.contains("\\`code\\`"));
        assert!(text.ends_with("rule: rule\\_1"));
        assert!(text.starts_with("**Whale @\u{200B}everyone**"));
    }

    #[test]
    fn long_messages_are_capped_on_line_boundaries() {
        let m = Message {
            title: "t".to_owned(),
            lines: (0..500).map(|i| format!("line {i} <&>")).collect(),
        };
        let html = telegram_html("r", &m);
        assert!(html.chars().count() <= TELEGRAM_MAX_CHARS);
        assert!(!html.ends_with('&') && !html.contains("&am\n"));
        let d = discord_text("r", &m);
        assert!(d.chars().count() <= DISCORD_MAX_CHARS);
        let huge = Message {
            title: "y".repeat(10_000),
            lines: vec![],
        };
        assert!(huge.plain().chars().count() <= MAX_LINE_CHARS);
    }
}
