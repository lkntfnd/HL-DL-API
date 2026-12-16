//! A Server-Sent Events line parser.
//!
//! Follows the WHATWG rules: lines end in `\n`, `\r\n` or `\r`; a blank line
//! dispatches the event; lines starting with `:` are comments (the server's
//! keep-alives); one space after the field colon is dropped; several `data`
//! lines are joined with `\n`. Input arrives in arbitrary chunks, so a line,
//! a CRLF pair or a multi-byte character may be split between calls.

/// Longest line or event body accepted before the stream counts as broken.
pub const MAX_BYTES: usize = 1 << 20;

/// One dispatched event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SseMessage {
    /// The `event:` name, `None` for the default `message`.
    pub event: Option<String>,
    /// The `data:` lines joined with `\n`.
    pub data: String,
    /// The last `id:` seen on the stream.
    pub id: Option<String>,
    /// The last `retry:` value in milliseconds seen on the stream.
    pub retry: Option<u64>,
}

/// A protocol violation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SseError {
    /// A line or an event body is longer than [`MAX_BYTES`].
    #[error("SSE line or event longer than {MAX_BYTES} bytes")]
    TooLong,
    /// A line is not UTF-8.
    #[error("SSE line is not valid UTF-8")]
    InvalidUtf8,
}

/// Incremental parser. Feed it chunks, collect the events they complete.
#[derive(Debug, Default)]
pub struct SseParser {
    line: Vec<u8>,
    data: String,
    has_data: bool,
    event: Option<String>,
    last_id: Option<String>,
    retry: Option<u64>,
    /// The previous chunk ended in `\r`: a `\n` first in this one belongs to it.
    skip_lf: bool,
    started: bool,
}

impl SseParser {
    /// A parser at the start of a stream.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Consumes `chunk` and returns the events it completed, in order.
    ///
    /// # Errors
    /// [`SseError`]; the parser should be dropped after an error.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<SseMessage>, SseError> {
        let mut out = Vec::new();
        for &b in chunk {
            if self.skip_lf {
                self.skip_lf = false;
                if b == b'\n' {
                    continue;
                }
            }
            match b {
                b'\n' | b'\r' => {
                    self.skip_lf = b == b'\r';
                    self.end_line(&mut out)?;
                }
                _ => {
                    if self.line.len() >= MAX_BYTES {
                        return Err(SseError::TooLong);
                    }
                    self.line.push(b);
                }
            }
        }
        Ok(out)
    }

    fn end_line(&mut self, out: &mut Vec<SseMessage>) -> Result<(), SseError> {
        let raw = std::mem::take(&mut self.line);
        let mut line = std::str::from_utf8(&raw).map_err(|_| SseError::InvalidUtf8)?;
        if !self.started {
            self.started = true;
            line = line.strip_prefix('\u{feff}').unwrap_or(line);
        }
        if line.is_empty() {
            self.dispatch(out);
            return Ok(());
        }
        if line.starts_with(':') {
            return Ok(());
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_owned()),
            "data" => {
                if self.data.len() + value.len() + 1 > MAX_BYTES {
                    return Err(SseError::TooLong);
                }
                self.data.push_str(value);
                self.data.push('\n');
                self.has_data = true;
            }
            "id" if !value.contains('\0') => self.last_id = Some(value.to_owned()),
            "retry" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                self.retry = value.parse().ok();
            }
            _ => {}
        }
        Ok(())
    }

    fn dispatch(&mut self, out: &mut Vec<SseMessage>) {
        let event = self.event.take();
        if !self.has_data {
            self.data.clear();
            return;
        }
        self.has_data = false;
        let mut data = std::mem::take(&mut self.data);
        data.pop(); // the newline added after the last data line
        out.push(SseMessage {
            event,
            data,
            id: self.last_id.clone(),
            retry: self.retry,
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn parse_all(chunks: &[&[u8]]) -> Vec<SseMessage> {
        let mut p = SseParser::new();
        let mut out = Vec::new();
        for c in chunks {
            out.extend(p.feed(c).unwrap());
        }
        out
    }

    fn msg(event: &str, data: &str) -> SseMessage {
        SseMessage {
            event: Some(event.to_owned()),
            data: data.to_owned(),
            ..SseMessage::default()
        }
    }

    const SAMPLE: &[u8] = b"event: liquidation\ndata: {\"coin\":\"BTC\"}\n\n\
        : keep-alive\n\n\
        event: lagged\ndata: {\"skipped\":12}\n\n";

    #[test]
    fn two_events_and_a_comment() {
        let got = parse_all(&[SAMPLE]);
        assert_eq!(
            got,
            [
                msg("liquidation", r#"{"coin":"BTC"}"#),
                msg("lagged", r#"{"skipped":12}"#)
            ]
        );
    }

    #[test]
    fn every_split_point_gives_the_same_events() {
        let whole = parse_all(&[SAMPLE]);
        for cut in 0..=SAMPLE.len() {
            let (a, b) = SAMPLE.split_at(cut);
            assert_eq!(parse_all(&[a, b]), whole, "cut at {cut}");
        }
    }

    #[test]
    fn byte_by_byte() {
        let chunks: Vec<&[u8]> = SAMPLE.chunks(1).collect();
        assert_eq!(parse_all(&chunks), parse_all(&[SAMPLE]));
    }

    #[test]
    fn multi_line_data_is_joined_with_newlines() {
        let got = parse_all(&[b"data: a\ndata: b\ndata:\ndata: c\n\n"]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].data, "a\nb\n\nc");
        assert_eq!(got[0].event, None);
    }

    #[test]
    fn comments_and_keep_alives_dispatch_nothing() {
        assert!(parse_all(&[b": ping\n\n: ping\n\n"]).is_empty());
        assert!(parse_all(&[b":\n:\n\n"]).is_empty());
    }

    #[test]
    fn comment_inside_an_event_is_skipped() {
        let got = parse_all(&[b"event: x\n: note\ndata: 1\n\n"]);
        assert_eq!(got, [msg("x", "1")]);
    }

    #[test]
    fn crlf_cr_and_lf_line_ends() {
        for sep in ["\r\n", "\r", "\n"] {
            let text = format!("event: e{sep}data: 1{sep}{sep}");
            assert_eq!(parse_all(&[text.as_bytes()]), [msg("e", "1")], "{sep:?}");
        }
    }

    #[test]
    fn crlf_split_between_chunks() {
        let got = parse_all(&[b"event: e\r", b"\ndata: 1\r\n\r", b"\n"]);
        assert_eq!(got, [msg("e", "1")]);
    }

    #[test]
    fn lone_cr_then_text_is_a_line_end() {
        let got = parse_all(&[b"data: 1\r", b"data: 2\r\r"]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].data, "1\n2");
    }

    #[test]
    fn event_without_data_is_not_dispatched_and_resets_the_name() {
        let got = parse_all(&[b"event: orphan\n\ndata: 1\n\n"]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].event, None);
    }

    #[test]
    fn empty_data_field_still_dispatches() {
        let got = parse_all(&[b"event: e\ndata\n\n"]);
        assert_eq!(got, [msg("e", "")]);
    }

    #[test]
    fn value_keeps_all_but_one_leading_space() {
        let got = parse_all(&[b"data:  two\n\ndata:none\n\n"]);
        assert_eq!(got[0].data, " two");
        assert_eq!(got[1].data, "none");
    }

    #[test]
    fn colon_inside_the_value_is_kept() {
        let got = parse_all(&[b"data: {\"a\":1}\n\n"]);
        assert_eq!(got[0].data, r#"{"a":1}"#);
    }

    #[test]
    fn id_and_retry_persist() {
        let got = parse_all(&[b"id: 7\nretry: 3000\ndata: a\n\ndata: b\n\n"]);
        assert_eq!(got[0].id.as_deref(), Some("7"));
        assert_eq!(got[0].retry, Some(3000));
        assert_eq!(got[1].id.as_deref(), Some("7"));
        let bad = parse_all(&[b"retry: soon\nid: a\0b\ndata: x\n\n"]);
        assert_eq!(bad[0].retry, None);
        assert_eq!(bad[0].id, None);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let got = parse_all(&[b"foo: bar\ndata: 1\n\n"]);
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn bom_is_dropped_at_the_start_only() {
        let got = parse_all(&[b"\xEF\xBB\xBFdata: 1\n\n"]);
        assert_eq!(got[0].data, "1");
        let got = parse_all(&[b"data: 1\n\n", b"\xEF\xBB\xBFdata: 2\n\n"]);
        assert_eq!(got.len(), 1, "a BOM later makes the field name unknown");
    }

    #[test]
    fn multibyte_characters_split_across_chunks() {
        let text = "data: h\u{e9}llo \u{1F600}\n\n".as_bytes();
        for cut in 0..=text.len() {
            let (a, b) = text.split_at(cut);
            let got = parse_all(&[a, b]);
            assert_eq!(got[0].data, "h\u{e9}llo \u{1F600}", "cut {cut}");
        }
    }

    #[test]
    fn invalid_utf8_is_an_error() {
        let mut p = SseParser::new();
        assert_eq!(p.feed(b"data: \xFF\xFE\n\n"), Err(SseError::InvalidUtf8));
    }

    #[test]
    fn overlong_line_is_an_error() {
        let mut p = SseParser::new();
        let big = vec![b'a'; MAX_BYTES + 1];
        assert_eq!(p.feed(&big), Err(SseError::TooLong));
    }

    #[test]
    fn overlong_event_body_is_an_error() {
        let mut p = SseParser::new();
        let line = format!("data: {}\n", "a".repeat(MAX_BYTES / 4));
        let mut result = Ok(Vec::new());
        for _ in 0..6 {
            result = p.feed(line.as_bytes());
            if result.is_err() {
                break;
            }
        }
        assert_eq!(result, Err(SseError::TooLong));
    }

    #[test]
    fn blank_lines_between_events_are_harmless() {
        let got = parse_all(&[b"\n\n\ndata: 1\n\n\n\ndata: 2\n\n"]);
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn incomplete_event_waits_for_its_blank_line() {
        let mut p = SseParser::new();
        assert!(p.feed(b"event: e\ndata: 1\n").unwrap().is_empty());
        assert_eq!(p.feed(b"\n").unwrap(), [msg("e", "1")]);
    }
}
