use std::collections::HashMap;
use std::fmt::Write as _;

use crate::checks::CheckResult;
use crate::config::Secret;

/// Telegram rejects messages above 4096 characters; stay below that.
pub const MAX_MESSAGE_CHARS: usize = 4000;

/// Endpoint path to "last pass was ok".
pub type State = HashMap<String, bool>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alert {
    Summary {
        total: usize,
        passed: usize,
        failures: Vec<CheckResult>,
    },
    Failed(CheckResult),
    Recovered(CheckResult),
}

/// Pure transition: previous state (None on the first pass) plus results gives new state and alerts.
pub fn transition(prev: Option<&State>, results: &[CheckResult]) -> (State, Vec<Alert>) {
    let state: State = results.iter().map(|r| (r.path.clone(), r.ok)).collect();
    let alerts = match prev {
        None => {
            let failures: Vec<CheckResult> = results.iter().filter(|r| !r.ok).cloned().collect();
            vec![Alert::Summary {
                total: results.len(),
                passed: results.len() - failures.len(),
                failures,
            }]
        }
        Some(prev) => results
            .iter()
            .filter_map(|r| {
                // An endpoint unseen before counts as previously passing.
                let was_ok = prev.get(&r.path).copied().unwrap_or(true);
                match (was_ok, r.ok) {
                    (true, false) => Some(Alert::Failed(r.clone())),
                    (false, true) => Some(Alert::Recovered(r.clone())),
                    _ => None,
                }
            })
            .collect(),
    };
    (state, alerts)
}

pub fn escape_html(s: &str) -> String {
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

fn failure_line(r: &CheckResult) -> String {
    let status = r
        .status
        .map_or_else(|| "no response".to_owned(), |s| s.to_string());
    format!(
        "<code>{}</code>: {} ({}), {} ms",
        escape_html(&r.path),
        escape_html(&r.detail),
        escape_html(&status),
        r.latency_ms
    )
}

/// Joins whole lines until the limit; never cuts inside a tag or entity.
pub fn join_capped(lines: &[String], max_chars: usize) -> String {
    let total: usize = lines.iter().map(|l| l.chars().count() + 1).sum();
    if total <= max_chars + 1 {
        return lines.join("\n");
    }
    let mut out = String::new();
    let mut used = 0;
    let mut kept = 0;
    for line in lines {
        let footer = format!("\n... and {} more", lines.len() - kept - 1);
        let next = used + line.chars().count() + usize::from(kept > 0);
        if next + footer.chars().count() > max_chars {
            break;
        }
        if kept > 0 {
            out.push('\n');
        }
        out.push_str(line);
        used = next;
        kept += 1;
    }
    let _ = write!(out, "\n... and {} more", lines.len() - kept);
    out
}

impl Alert {
    pub fn html(&self, base_url: &str) -> String {
        let host = escape_html(base_url);
        let mut lines = Vec::new();
        match self {
            Self::Summary {
                total,
                passed,
                failures,
            } => {
                lines.push(format!("<b>Monitor started</b> for {host}"));
                lines.push(format!("{passed} of {total} checks passed"));
                lines.extend(failures.iter().map(failure_line));
            }
            Self::Failed(r) => {
                lines.push(format!("<b>FAILED</b> on {host}"));
                lines.push(failure_line(r));
            }
            Self::Recovered(r) => {
                lines.push(format!("<b>RECOVERED</b> on {host}"));
                lines.push(format!(
                    "<code>{}</code> ({} ms)",
                    escape_html(&r.path),
                    r.latency_ms
                ));
            }
        }
        join_capped(&lines, MAX_MESSAGE_CHARS)
    }

    pub fn plain(&self) -> String {
        match self {
            Self::Summary {
                total,
                passed,
                failures,
            } => {
                let paths: Vec<&str> = failures.iter().map(|r| r.path.as_str()).collect();
                format!(
                    "first pass: {passed}/{total} passed, failing: [{}]",
                    paths.join(", ")
                )
            }
            Self::Failed(r) => format!("failed: {} {} ({} ms)", r.path, r.detail, r.latency_ms),
            Self::Recovered(r) => format!("recovered: {} ({} ms)", r.path, r.latency_ms),
        }
    }
}

pub struct Telegram {
    client: reqwest::Client,
    token: Secret,
    chat_id: String,
}

impl std::fmt::Debug for Telegram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Telegram")
            .field("token", &self.token)
            .field("chat_id", &self.chat_id)
            .finish()
    }
}

impl Telegram {
    pub fn new(client: reqwest::Client, token: Secret, chat_id: String) -> Self {
        Self {
            client,
            token,
            chat_id,
        }
    }

    /// Errors never include the request URL, which contains the bot token.
    pub async fn send(&self, text: &str) -> Result<(), String> {
        let url = format!(
            "https://api.telegram.org/bot{}/sendMessage",
            self.token.expose()
        );
        let body = serde_json::json!({
            "chat_id": self.chat_id,
            "text": text,
            "parse_mode": "HTML",
            "disable_web_page_preview": true,
        });
        let resp = self
            .client
            .post(url)
            .json(&body)
            .send()
            .await
            .map_err(|e| e.without_url().to_string())?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(format!("telegram returned HTTP {}", resp.status().as_u16()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res(path: &str, ok: bool) -> CheckResult {
        CheckResult {
            path: path.to_owned(),
            ok,
            status: if ok { Some(200) } else { Some(500) },
            latency_ms: 12,
            detail: if ok {
                String::new()
            } else {
                "HTTP 500".to_owned()
            },
            warning: None,
        }
    }

    #[test]
    fn first_pass_sends_one_summary() {
        let (state, alerts) =
            transition(None, &[res("/a", true), res("/b", false), res("/c", false)]);
        assert_eq!(alerts.len(), 1);
        match &alerts[0] {
            Alert::Summary {
                total,
                passed,
                failures,
            } => {
                assert_eq!((*total, *passed, failures.len()), (3, 1, 2));
            }
            other => panic!("unexpected alert {other:?}"),
        }
        assert_eq!(state.get("/b"), Some(&false));
    }

    #[test]
    fn pass_to_fail_alerts_once_then_stays_quiet() {
        let (s1, _) = transition(None, &[res("/a", true)]);
        let (s2, a2) = transition(Some(&s1), &[res("/a", false)]);
        assert_eq!(a2, vec![Alert::Failed(res("/a", false))]);
        let (_, a3) = transition(Some(&s2), &[res("/a", false)]);
        assert!(a3.is_empty());
    }

    #[test]
    fn fail_to_pass_alerts_recovery() {
        let (s1, _) = transition(None, &[res("/a", false)]);
        let (s2, a2) = transition(Some(&s1), &[res("/a", true)]);
        assert_eq!(a2, vec![Alert::Recovered(res("/a", true))]);
        let (_, a3) = transition(Some(&s2), &[res("/a", true)]);
        assert!(a3.is_empty());
    }

    #[test]
    fn first_pass_failure_then_recovery_is_reported() {
        let (s1, a1) = transition(None, &[res("/a", false)]);
        assert_eq!(a1.len(), 1);
        let (_, a2) = transition(Some(&s1), &[res("/a", true)]);
        assert_eq!(a2.len(), 1);
    }

    #[test]
    fn html_is_escaped() {
        assert_eq!(
            escape_html("<b>&\"x\"</b>"),
            "&lt;b&gt;&amp;&quot;x&quot;&lt;/b&gt;"
        );
        let mut r = res("/a?x=<1>&y=2", false);
        r.detail = "<script>alert(1)</script>".to_owned();
        let html = Alert::Failed(r).html("http://h/<x>");
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("http://h/&lt;x&gt;"));
        assert!(html.contains("<code>/a?x=&lt;1&gt;&amp;y=2</code>"));
    }

    #[test]
    fn long_messages_are_capped_on_line_boundaries() {
        let failures: Vec<CheckResult> = (0..500)
            .map(|i| res(&format!("/api/endpoint/{i}"), false))
            .collect();
        let html = Alert::Summary {
            total: 500,
            passed: 0,
            failures,
        }
        .html("http://127.0.0.1:8080");
        assert!(html.chars().count() <= MAX_MESSAGE_CHARS);
        assert!(html.contains("more"));
        // Every opened tag is closed: no line was cut in the middle.
        assert_eq!(
            html.matches("<code>").count(),
            html.matches("</code>").count()
        );
    }

    #[test]
    fn short_messages_are_unchanged() {
        let lines = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(join_capped(&lines, MAX_MESSAGE_CHARS), "a\nb");
    }

    #[test]
    fn telegram_debug_hides_token() {
        let t = Telegram::new(
            reqwest::Client::new(),
            Secret::new("123:token-abc"),
            "42".to_owned(),
        );
        assert!(!format!("{t:?}").contains("token-abc"));
    }
}
