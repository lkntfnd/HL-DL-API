//! Aligned text tables and the terminal style.

use std::io::IsTerminal as _;

use crate::fmt::clip;

/// Whether to emit ANSI colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub color: bool,
}

impl Style {
    /// Color only when stdout is a terminal and `NO_COLOR` is unset or empty.
    #[must_use]
    pub fn detect() -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        Self {
            color: std::io::stdout().is_terminal() && !no_color,
        }
    }

    #[cfg(test)]
    pub const PLAIN: Self = Self { color: false };

    fn wrap(self, code: &str, s: &str) -> String {
        if self.color && !s.is_empty() {
            format!("\u{1b}[{code}m{s}\u{1b}[0m")
        } else {
            s.to_owned()
        }
    }

    #[must_use]
    pub fn bold(self, s: &str) -> String {
        self.wrap("1", s)
    }

    #[must_use]
    pub fn tone(self, tone: Tone, s: &str) -> String {
        match tone {
            Tone::Plain => s.to_owned(),
            Tone::Good => self.wrap("32", s),
            Tone::Bad => self.wrap("31", s),
            Tone::Dim => self.wrap("2", s),
        }
    }
}

/// Meaning of a cell, shown as color on a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
    Dim,
}

impl Tone {
    /// Green for positive, red for negative, plain for zero or unknown.
    #[must_use]
    pub fn sign(x: f64) -> Self {
        if x > 0.0 {
            Self::Good
        } else if x < 0.0 {
            Self::Bad
        } else {
            Self::Plain
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
}

#[derive(Clone, Debug)]
pub struct Cell {
    text: String,
    tone: Tone,
}

impl Cell {
    #[must_use]
    pub fn new(text: impl AsRef<str>) -> Self {
        Self {
            // Text can come from the network; keep control characters out.
            text: clip(text.as_ref(), 200),
            tone: Tone::Plain,
        }
    }

    #[must_use]
    pub fn toned(text: impl AsRef<str>, tone: Tone) -> Self {
        Self {
            tone,
            ..Self::new(text)
        }
    }
}

impl<T: AsRef<str>> From<T> for Cell {
    fn from(s: T) -> Self {
        Self::new(s)
    }
}

/// A table: headers with alignment, then rows. Columns are two spaces apart,
/// widths come from the visible text so colors never skew the alignment.
#[derive(Debug)]
pub struct Table {
    columns: Vec<(String, Align)>,
    rows: Vec<Vec<Cell>>,
}

impl Table {
    #[must_use]
    pub fn new(columns: &[(&str, Align)]) -> Self {
        Self {
            columns: columns.iter().map(|(h, a)| ((*h).to_owned(), *a)).collect(),
            rows: Vec::new(),
        }
    }

    pub fn push(&mut self, row: Vec<Cell>) {
        self.rows.push(row);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    #[must_use]
    pub fn render(&self, style: Style) -> String {
        let n = self.columns.len();
        let mut widths: Vec<usize> = self
            .columns
            .iter()
            .map(|(h, _)| h.chars().count())
            .collect();
        for row in &self.rows {
            for (i, cell) in row.iter().take(n).enumerate() {
                widths[i] = widths[i].max(cell.text.chars().count());
            }
        }
        let pad = |text: &str, width: usize, align: Align| {
            let fill = " ".repeat(width.saturating_sub(text.chars().count()));
            match align {
                Align::Left => format!("{text}{fill}"),
                Align::Right => format!("{fill}{text}"),
            }
        };
        let mut out = String::new();
        let header: Vec<String> = self
            .columns
            .iter()
            .zip(&widths)
            .map(|((h, a), w)| style.bold(&pad(h, *w, *a)))
            .collect();
        out.push_str(header.join("  ").trim_end());
        out.push('\n');
        for row in &self.rows {
            let mut cells: Vec<String> = Vec::with_capacity(n);
            for (i, ((_, align), width)) in self.columns.iter().zip(&widths).enumerate() {
                let cell = row.get(i);
                let text = cell.map_or("", |c| c.text.as_str());
                let tone = cell.map_or(Tone::Plain, |c| c.tone);
                let padded = pad(text, *width, *align);
                // Color the text only, not the padding.
                let colored = match align {
                    Align::Left => {
                        let fill = padded.len() - text.len();
                        format!("{}{}", style.tone(tone, text), " ".repeat(fill))
                    }
                    Align::Right => {
                        let fill = padded.len() - text.len();
                        format!("{}{}", " ".repeat(fill), style.tone(tone, text))
                    }
                };
                cells.push(colored);
            }
            out.push_str(cells.join("  ").trim_end());
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sample() -> Table {
        let mut t = Table::new(&[("coin", Align::Left), ("usd", Align::Right)]);
        t.push(vec![Cell::new("BTC"), Cell::toned("$1.2M", Tone::Good)]);
        t.push(vec![Cell::new("kPEPE"), Cell::new("$950")]);
        t
    }

    #[test]
    fn aligns_left_and_right() {
        let out = sample().render(Style::PLAIN);
        assert_eq!(out, "coin     usd\nBTC    $1.2M\nkPEPE   $950\n");
    }

    #[test]
    fn color_does_not_change_alignment() {
        let plain = sample().render(Style::PLAIN);
        let colored = sample().render(Style { color: true });
        assert!(colored.contains("\u{1b}[32m$1.2M\u{1b}[0m"));
        let strip = |s: &str| {
            let mut out = String::new();
            let mut skip = false;
            for c in s.chars() {
                match (skip, c) {
                    (false, '\u{1b}') => skip = true,
                    (true, 'm') => skip = false,
                    (false, _) => out.push(c),
                    _ => {}
                }
            }
            out
        };
        assert_eq!(strip(&colored), plain);
    }

    #[test]
    fn no_escape_codes_without_color() {
        assert!(!sample().render(Style::PLAIN).contains('\u{1b}'));
    }

    #[test]
    fn short_rows_and_trailing_spaces() {
        let mut t = Table::new(&[("a", Align::Left), ("b", Align::Left)]);
        t.push(vec![Cell::new("x")]);
        assert_eq!(t.render(Style::PLAIN), "a  b\nx\n");
        assert!(!t.is_empty());
    }

    #[test]
    fn wide_characters_count_by_char() {
        let mut t = Table::new(&[("name", Align::Left), ("n", Align::Right)]);
        t.push(vec![Cell::new("0x0123\u{2026}4567"), Cell::new("1")]);
        let out = t.render(Style::PLAIN);
        assert_eq!(out.lines().next().unwrap().chars().count(), 14);
        assert_eq!(out.lines().nth(1).unwrap().chars().count(), 14);
    }

    #[test]
    fn cells_drop_control_characters() {
        let c = Cell::new("evil\u{1b}[2Jname");
        let mut t = Table::new(&[("n", Align::Left)]);
        t.push(vec![c]);
        assert!(!t.render(Style::PLAIN).contains('\u{1b}'));
    }

    #[test]
    fn tone_by_sign() {
        assert_eq!(Tone::sign(1.0), Tone::Good);
        assert_eq!(Tone::sign(-1.0), Tone::Bad);
        assert_eq!(Tone::sign(0.0), Tone::Plain);
        assert_eq!(Tone::sign(f64::NAN), Tone::Plain);
    }
}
