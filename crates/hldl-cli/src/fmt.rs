//! Number, time and wallet formatting. Pure functions, no terminal state.

use hldl_client::types::{Address, Tags};

/// Placeholder for a missing or non-finite value.
pub const NONE: &str = "-";

/// Splits `x` into a mantissa and a suffix: `1_234_000.0` is `(1.2, "M")`.
/// A mantissa that rounds to 1000 moves to the next unit.
fn compact_parts(x: f64) -> (f64, &'static str) {
    const UNITS: [(f64, &str); 4] = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")];
    let a = x.abs();
    for (i, (scale, suffix)) in UNITS.iter().enumerate() {
        if a >= *scale {
            let m = (x / scale * 10.0).round() / 10.0;
            if m.abs() >= 1000.0
                && let Some((_, up)) = i.checked_sub(1).and_then(|j| UNITS.get(j))
            {
                return (m / 1000.0, up);
            }
            return (m, suffix);
        }
    }
    (x, "")
}

fn trim_zero(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// `1_234_000.0` as `1.2M`, `950.0` as `950`, `12.5` as `12.5`.
#[must_use]
pub fn compact(x: f64) -> String {
    if !x.is_finite() {
        return NONE.to_owned();
    }
    let (m, suffix) = compact_parts(x);
    if suffix.is_empty() {
        let s = if m.abs() >= 100.0 {
            format!("{m:.0}")
        } else {
            trim_zero(format!("{m:.2}"))
        };
        return if s == "-0" { "0".to_owned() } else { s };
    }
    format!("{}{suffix}", trim_zero(format!("{m:.1}")))
}

/// USD amount: `$1.2M`, `-$350K`, `$42`.
#[must_use]
pub fn usd(x: f64) -> String {
    if !x.is_finite() {
        return NONE.to_owned();
    }
    let c = compact(x);
    match c.strip_prefix('-') {
        Some(rest) => format!("-${rest}"),
        None => format!("${c}"),
    }
}

/// USD amount with an explicit sign: `+$1.2M`, `-$350K`, `$0`.
#[must_use]
pub fn signed_usd(x: f64) -> String {
    let s = usd(x);
    if x.is_finite() && x > 0.0 && !s.starts_with('-') {
        format!("+{s}")
    } else {
        s
    }
}

/// Price with about five significant digits and no trailing zeros.
#[must_use]
pub fn px(x: f64) -> String {
    if !x.is_finite() {
        return NONE.to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    let magnitude = x.abs().log10().floor();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let decimals = (4.0 - magnitude).clamp(0.0, 8.0) as usize;
    trim_zero(format!("{x:.decimals$}"))
}

/// Percent with two decimals and a sign: `+2.40%`.
#[must_use]
pub fn pct(x: f64) -> String {
    if x.is_finite() {
        format!("{x:+.2}%")
    } else {
        NONE.to_owned()
    }
}

/// Percent without a sign: `2.4%`.
#[must_use]
pub fn pct_plain(x: f64) -> String {
    if x.is_finite() {
        format!("{}%", trim_zero(format!("{x:.2}")))
    } else {
        NONE.to_owned()
    }
}

/// An hourly funding fraction as percent: `0.0013%`.
#[must_use]
pub fn funding_hourly(f: f64) -> String {
    if f.is_finite() {
        format!("{:+.4}%", f * 100.0)
    } else {
        NONE.to_owned()
    }
}

/// A fraction as a signed percent: `0.25` is `+25.0%`.
#[must_use]
pub fn ratio_pct(f: f64) -> String {
    if f.is_finite() {
        format!("{:+.1}%", f * 100.0)
    } else {
        NONE.to_owned()
    }
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn parts(ms: i64) -> (i64, u32, u32, i64, i64, i64) {
    let secs = ms.div_euclid(1_000);
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    (y, m, d, rem / 3_600, rem % 3_600 / 60, rem % 60)
}

/// `HH:MM:SS` in UTC.
#[must_use]
pub fn clock(ms: i64) -> String {
    let (_, _, _, h, mi, s) = parts(ms);
    format!("{h:02}:{mi:02}:{s:02}")
}

/// `MM-DD HH:MM:SS` in UTC.
#[must_use]
pub fn datetime(ms: i64) -> String {
    let (_, mo, d, h, mi, s) = parts(ms);
    format!("{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

/// `YYYY-MM-DD HH:MM:SS` in UTC.
#[must_use]
pub fn full_datetime(ms: i64) -> String {
    let (y, mo, d, h, mi, s) = parts(ms);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
}

/// Age of `ms` at `now`: `5s`, `3m`, `2h`, `1d`; `now` for a time in the future.
#[must_use]
pub fn ago(ms: i64, now: i64) -> String {
    let s = (now - ms).max(0) / 1_000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3_599 => format!("{}m", s / 60),
        3_600..=86_399 => format!("{}h", s / 3_600),
        _ => format!("{}d", s / 86_400),
    }
}

/// Uptime: `3d 4h`, `2h 5m`, `45s`.
#[must_use]
pub fn uptime(secs: i64) -> String {
    let s = secs.max(0);
    let (d, h, m) = (s / 86_400, s % 86_400 / 3_600, s % 3_600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {}s", s % 60)
    } else {
        format!("{s}s")
    }
}

/// `0x0123…4567`.
#[must_use]
pub fn short_addr(a: &Address) -> String {
    let s = a.to_string();
    format!("{}…{}", &s[..6], &s[s.len() - 4..])
}

/// The label when there is one, else the short address.
#[must_use]
pub fn who(label: Option<&str>, a: &Address) -> String {
    match label {
        Some(l) if !l.is_empty() => l.to_owned(),
        _ => short_addr(a),
    }
}

/// Tags joined by commas, `-` when empty.
#[must_use]
pub fn tags(t: &Tags) -> String {
    let names = t.names();
    if names.is_empty() {
        NONE.to_owned()
    } else {
        names.join(",")
    }
}

/// Cuts `s` to `max` characters, ending in `…` when cut. Control
/// characters are removed first: names come from the network.
#[must_use]
pub fn clip(s: &str, max: usize) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).collect();
    if clean.chars().count() <= max {
        return clean;
    }
    let mut out: String = clean.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn usd_is_compact() {
        for (x, want) in [
            (0.0, "$0"),
            (7.0, "$7"),
            (12.5, "$12.5"),
            (950.0, "$950"),
            (1_000.0, "$1K"),
            (1_234.0, "$1.2K"),
            (150_000.0, "$150K"),
            (999_949.0, "$999.9K"),
            (999_960.0, "$1M"),
            (1_200_000.0, "$1.2M"),
            (45_300_000.0, "$45.3M"),
            (2.0e9, "$2B"),
            (3.15e12, "$3.2T"),
            (-350_000.0, "-$350K"),
            (-1_250_000.0, "-$1.3M"),
            (-0.001, "$0"),
        ] {
            assert_eq!(usd(x), want, "{x}");
        }
        assert_eq!(usd(f64::NAN), "-");
        assert_eq!(usd(f64::INFINITY), "-");
    }

    #[test]
    fn signed_usd_marks_gains() {
        assert_eq!(signed_usd(1_200_000.0), "+$1.2M");
        assert_eq!(signed_usd(-300_000.0), "-$300K");
        assert_eq!(signed_usd(0.0), "$0");
    }

    #[test]
    fn compact_numbers() {
        assert_eq!(compact(1_500.0), "1.5K");
        assert_eq!(compact(0.5), "0.5");
        assert_eq!(compact(123.456), "123");
        assert_eq!(compact(f64::NAN), "-");
    }

    #[test]
    fn prices_keep_five_significant_digits() {
        for (x, want) in [
            (100_000.0, "100000"),
            (100_000.4, "100000"),
            (4_000.123_4, "4000.1"),
            (250.0, "250"),
            (18.435, "18.435"),
            (0.41, "0.41"),
            (0.080_23, "0.08023"),
            (0.000_012_345_6, "0.00001235"),
            (0.0, "0"),
        ] {
            assert_eq!(px(x), want, "{x}");
        }
        assert_eq!(px(f64::NAN), "-");
    }

    #[test]
    fn percents() {
        assert_eq!(pct(2.4), "+2.40%");
        assert_eq!(pct(-0.126), "-0.13%");
        assert_eq!(pct_plain(2.4), "2.4%");
        assert_eq!(pct_plain(5.0), "5%");
        assert_eq!(funding_hourly(0.000_012_5), "+0.0013%");
        assert_eq!(funding_hourly(-0.0001), "-0.0100%");
        assert_eq!(ratio_pct(0.0909), "+9.1%");
        assert_eq!(pct(f64::NAN), "-");
    }

    #[test]
    fn times_are_utc() {
        // 2025-12-16 13:20:00 UTC
        let ms = 1_765_891_200_000 + 123;
        assert_eq!(clock(ms), "13:20:00");
        assert_eq!(datetime(ms), "12-16 13:20:00");
        assert_eq!(full_datetime(ms), "2025-12-16 13:20:00");
        assert_eq!(full_datetime(0), "1970-01-01 00:00:00");
        // Leap day and the day after.
        assert_eq!(full_datetime(1_709_164_800_000), "2024-02-29 00:00:00");
        assert_eq!(full_datetime(1_709_251_200_000), "2024-03-01 00:00:00");
        assert_eq!(full_datetime(-1_000), "1969-12-31 23:59:59");
    }

    #[test]
    fn ages_and_uptime() {
        let now = 10_000_000;
        assert_eq!(ago(now - 5_000, now), "5s");
        assert_eq!(ago(now - 180_000, now), "3m");
        assert_eq!(ago(now - 7_300_000, now), "2h");
        assert_eq!(ago(now - 200_000_000, now), "2d");
        assert_eq!(ago(now + 5_000, now), "0s");
        assert_eq!(uptime(45), "45s");
        assert_eq!(uptime(125), "2m 5s");
        assert_eq!(uptime(7_500), "2h 5m");
        assert_eq!(uptime(3 * 86_400 + 4 * 3_600), "3d 4h");
    }

    #[test]
    fn wallets() {
        let a: Address = "0x0123456789abcdef0123456789abcdef01234567"
            .parse()
            .unwrap();
        assert_eq!(short_addr(&a), "0x0123…4567");
        assert_eq!(who(Some("Desk One"), &a), "Desk One");
        assert_eq!(who(Some(""), &a), "0x0123…4567");
        assert_eq!(who(None, &a), "0x0123…4567");
    }

    #[test]
    fn clip_removes_controls_and_cuts() {
        assert_eq!(clip("abc", 5), "abc");
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("a\u{1b}[31mb\n", 10), "a[31mb");
        assert_eq!(clip("h\u{e9}llo w\u{f6}rld", 5), "h\u{e9}ll…");
    }
}
