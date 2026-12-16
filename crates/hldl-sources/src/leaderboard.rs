//! Smart and dumb money from the public Hyperliquid leaderboard.
//!
//! The Hyperliquid app reads [`URL`], a static JSON document
//! `{"leaderboardRows":[{ethAddress, accountValue, displayName, prize,
//! windowPerformances:[["day",{pnl,roi,vlm}],["week",..],["month",..],
//! ["allTime",..]]}, ...]}` with numbers as decimal strings (checked live).
//! It is not part of the info API weight budget.
//!
//! Measured live: about 48 000 rows, 39.6 MB, served by S3/CloudFront
//! without compression even when gzip is requested, with an `ETag` that is
//! honoured by `If-None-Match` (HTTP 304). The body is therefore decoded as a
//! stream, one row at a time, capped at [`MAX_BODY`], within a [`TIMEOUT`],
//! and fetched at most every [`POLL_EVERY`] with `If-None-Match`.
//!
//! Cohorts ([`select_cohorts`]): candidates have `accountValue >=`
//! [`MIN_ACCOUNT_VALUE`] and a 30-day volume above 0. `smart` = the
//! `top_n` candidates with the highest positive 30-day PnL, `dumb` = the
//! `top_n` with the most negative 30-day PnL. Ties break by account value
//! (higher first), then address.

use std::{collections::HashSet, sync::Arc, time::Duration};

use hldl_core::{Address, SmartRankings, Store, TraderStats};
use reqwest::header::{CONTENT_LENGTH, ETAG, HeaderValue, IF_NONE_MATCH};
use serde::Deserialize;
use tokio::sync::watch;

use crate::{
    SourceError,
    backoff::Backoff,
    config::{Kind, validate_url},
    hl_poll::PollHealth,
    info::map_reqwest_err,
    parse::{Num, clean_text, parse_address},
    shutdown::{shutdown_signal, sleep_or_shutdown},
};

pub(crate) const FEED: &str = "hyperliquid_leaderboard";
pub(crate) const URL: &str = "https://stats-data.hyperliquid.xyz/Mainnet/leaderboard";
pub(crate) const POLL_EVERY: Duration = Duration::from_secs(15 * 60);
/// Whole request including the body.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(60);
/// Largest accepted body: about 3x the measured 39.6 MB.
pub(crate) const MAX_BODY: usize = 128 << 20;
/// Largest accepted row (live rows are about 600 bytes).
const MAX_ROW: usize = 16 << 10;
/// Deepest JSON nesting accepted.
const MAX_DEPTH: u32 = 32;
pub(crate) const MIN_ACCOUNT_VALUE: f64 = 50_000.0;
const MAX_NAME_CHARS: usize = 64;
const MAX_ETAG_LEN: usize = 256;

/// Splits `{"leaderboardRows":[{...},{...}]}` into row objects while the
/// bytes arrive: every object directly inside an array that is directly
/// inside the top-level object. Strings (and braces inside them) are skipped
/// correctly; only one row is buffered at a time.
#[derive(Debug, Default)]
pub(crate) struct RowSplitter {
    depth: u32,
    in_str: bool,
    esc: bool,
    capturing: bool,
    oversized: bool,
    malformed: bool,
    row: Vec<u8>,
}

/// One split-out row; `None` when it was larger than the row cap.
pub(crate) type RowBytes<'a> = Option<&'a [u8]>;

impl RowSplitter {
    pub(crate) fn feed(&mut self, chunk: &[u8], on_row: &mut impl FnMut(RowBytes<'_>)) {
        for &b in chunk {
            if self.malformed {
                return;
            }
            if self.capturing {
                if self.row.len() < MAX_ROW {
                    self.row.push(b);
                } else {
                    self.oversized = true;
                }
            }
            if self.in_str {
                if self.esc {
                    self.esc = false;
                } else if b == b'\\' {
                    self.esc = true;
                } else if b == b'"' {
                    self.in_str = false;
                }
                continue;
            }
            match b {
                b'"' => self.in_str = true,
                b'{' | b'[' => {
                    if self.depth == 2 && b == b'{' {
                        self.capturing = true;
                        self.oversized = false;
                        self.row.clear();
                        self.row.push(b);
                    }
                    self.depth += 1;
                    if self.depth > MAX_DEPTH {
                        self.malformed = true;
                    }
                }
                b'}' | b']' => {
                    if self.depth == 0 {
                        self.malformed = true;
                        return;
                    }
                    self.depth -= 1;
                    if self.capturing && self.depth == 2 {
                        self.capturing = false;
                        if self.oversized {
                            on_row(None);
                        } else {
                            on_row(Some(&self.row));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// `true` once a complete, balanced document has been seen.
    pub(crate) fn complete(&self) -> bool {
        !self.malformed && self.depth == 0 && !self.in_str
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRow {
    eth_address: String,
    account_value: Num,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    window_performances: Vec<(String, RawPerf)>,
}

#[derive(Default, Deserialize)]
struct RawPerf {
    #[serde(default)]
    pnl: Option<Num>,
    #[serde(default)]
    roi: Option<Num>,
    #[serde(default)]
    vlm: Option<Num>,
}

/// One leaderboard row. Requires a valid address, a finite account value
/// and a `month` window with finite PnL and volume; other numbers default
/// to 0 when missing or not finite.
pub(crate) fn parse_row(bytes: &[u8]) -> Option<TraderStats> {
    let r: RawRow = serde_json::from_slice(bytes).ok()?;
    let address = parse_address(&r.eth_address)?;
    let account_value = r.account_value.finite()?;
    let win = |name: &str| {
        r.window_performances
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p)
    };
    let f = |v: Option<Num>| v.and_then(Num::finite).unwrap_or(0.0);
    let month = win("month")?;
    let pnl_month = month.pnl.and_then(Num::finite)?;
    let volume_month = month.vlm.and_then(Num::finite)?;
    let day = win("day");
    let week = win("week");
    let all = win("allTime");
    Some(TraderStats {
        address,
        display_name: r
            .display_name
            .as_deref()
            .and_then(|n| clean_text(n, MAX_NAME_CHARS)),
        account_value,
        pnl_day: f(day.and_then(|p| p.pnl)),
        pnl_week: f(week.and_then(|p| p.pnl)),
        pnl_month,
        pnl_all_time: f(all.and_then(|p| p.pnl)),
        roi_day: f(day.and_then(|p| p.roi)),
        roi_week: f(week.and_then(|p| p.roi)),
        roi_month: f(month.roi),
        roi_all_time: f(all.and_then(|p| p.roi)),
        volume_month,
    })
}

/// Account value of at least [`MIN_ACCOUNT_VALUE`] and some 30-day volume.
pub(crate) fn is_candidate(t: &TraderStats) -> bool {
    t.account_value >= MIN_ACCOUNT_VALUE && t.volume_month > 0.0
}

fn tie_break(a: &TraderStats, b: &TraderStats) -> std::cmp::Ordering {
    b.account_value
        .total_cmp(&a.account_value)
        .then_with(|| a.address.cmp(&b.address))
}

/// `(smart, dumb)` from candidate rows (see the module docs). Rows that are
/// not candidates are ignored; a repeated address keeps its first row.
pub(crate) fn select_cohorts(
    rows: Vec<TraderStats>,
    top_n: usize,
) -> (Vec<TraderStats>, Vec<TraderStats>) {
    let mut seen: HashSet<Address> = HashSet::new();
    let mut smart = Vec::new();
    let mut dumb = Vec::new();
    for t in rows {
        if !is_candidate(&t) || !seen.insert(t.address) {
            continue;
        }
        if t.pnl_month > 0.0 {
            smart.push(t);
        } else if t.pnl_month < 0.0 {
            dumb.push(t);
        }
    }
    smart.sort_by(|a, b| {
        b.pnl_month
            .total_cmp(&a.pnl_month)
            .then_with(|| tie_break(a, b))
    });
    dumb.sort_by(|a, b| {
        a.pnl_month
            .total_cmp(&b.pnl_month)
            .then_with(|| tie_break(a, b))
    });
    smart.truncate(top_n);
    dumb.truncate(top_n);
    (smart, dumb)
}

/// Rows of one download.
#[derive(Debug, Default)]
pub(crate) struct Parsed {
    /// Candidate rows only (see [`is_candidate`]).
    pub(crate) candidates: Vec<TraderStats>,
    pub(crate) rows: usize,
    pub(crate) bad: u64,
}

/// Streaming decoder state: splitter plus the rows kept so far.
#[derive(Debug, Default)]
pub(crate) struct Decoder {
    splitter: RowSplitter,
    parsed: Parsed,
    bytes: usize,
}

impl Decoder {
    /// Feed the next body chunk. `Err` once the body exceeds [`MAX_BODY`].
    pub(crate) fn feed(&mut self, chunk: &[u8]) -> Result<(), SourceError> {
        self.bytes = self.bytes.saturating_add(chunk.len());
        if self.bytes > MAX_BODY {
            return Err(SourceError::Decode);
        }
        let parsed = &mut self.parsed;
        self.splitter
            .feed(chunk, &mut |row| match row.and_then(parse_row) {
                Some(t) => {
                    parsed.rows += 1;
                    if is_candidate(&t) {
                        parsed.candidates.push(t);
                    }
                }
                None => parsed.bad += 1,
            });
        Ok(())
    }

    /// The rows, if the document was complete and had at least one valid row.
    pub(crate) fn finish(self) -> Result<Parsed, SourceError> {
        if !self.splitter.complete() || self.parsed.rows == 0 {
            return Err(SourceError::Decode);
        }
        Ok(self.parsed)
    }
}

#[derive(Debug)]
enum Fetched {
    NotModified,
    Rows(Parsed, Option<String>),
}

async fn fetch(
    http: &reqwest::Client,
    url: &reqwest::Url,
    etag: Option<&str>,
) -> Result<Fetched, SourceError> {
    let mut req = http.get(url.clone()).timeout(TIMEOUT);
    if let Some(v) = etag.and_then(|e| HeaderValue::from_str(e).ok()) {
        req = req.header(IF_NONE_MATCH, v);
    }
    let mut resp = req.send().await.map_err(|e| map_reqwest_err(&e))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Fetched::NotModified);
    }
    if status != reqwest::StatusCode::OK {
        return Err(SourceError::Status(status.as_u16()));
    }
    let declared = resp
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > u64::try_from(MAX_BODY).unwrap_or(u64::MAX)) {
        return Err(SourceError::Decode);
    }
    let new_etag = resp
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= MAX_ETAG_LEN)
        .map(str::to_owned);
    let mut dec = Decoder::default();
    while let Some(chunk) = resp.chunk().await.map_err(|e| map_reqwest_err(&e))? {
        dec.feed(&chunk)?;
    }
    Ok(Fetched::Rows(dec.finish()?, new_etag))
}

/// Delay after a failed download: 1, 2, 4, 8 then 15 minutes (plus jitter).
fn failure_delay(backoff: &mut Backoff) -> Duration {
    backoff
        .next_delay(Duration::ZERO)
        .saturating_mul(60)
        .min(POLL_EVERY)
}

/// Download the leaderboard every [`POLL_EVERY`] and publish the cohorts.
pub(crate) async fn run(
    store: Arc<Store>,
    http: reqwest::Client,
    url: String,
    top_n: usize,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut health = PollHealth::new(FEED);
    let url = match validate_url(&url, "leaderboard_url", Kind::Http) {
        Ok(u) => u,
        Err(e) => {
            tracing::error!(feed = FEED, error = %e, "leaderboard not started");
            store.feeds.error(FEED, &e.to_string());
            return;
        }
    };
    let mut backoff = Backoff::new();
    let mut etag: Option<String> = None;
    loop {
        let result = tokio::select! {
            r = fetch(&http, &url, etag.as_deref()) => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        let delay = match result {
            Ok(Fetched::NotModified) => {
                health.ok(&store);
                backoff.reset();
                POLL_EVERY
            }
            Ok(Fetched::Rows(parsed, new_etag)) => {
                tracing::debug!(
                    feed = FEED,
                    rows = parsed.rows,
                    skipped = parsed.bad,
                    candidates = parsed.candidates.len(),
                    "leaderboard downloaded"
                );
                let (smart, dumb) = select_cohorts(parsed.candidates, top_n);
                store.set_smart_rankings(SmartRankings {
                    smart,
                    dumb,
                    updated: hldl_core::now_ms(),
                });
                etag = new_etag;
                health.ok(&store);
                backoff.reset();
                POLL_EVERY
            }
            Err(e) => {
                tracing::debug!(feed = FEED, error = %e, "leaderboard download failed");
                health.fail(&store, &e);
                failure_delay(&mut backoff)
            }
        };
        if sleep_or_shutdown(delay, &mut shutdown).await {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::tests::addr;

    // Live rows: a large winner, a loser, a closed account (value 0), an
    // account without 30-day volume, and a named account (name replaced).
    const LIVE: &str = r#"{"leaderboardRows":[
      {"ethAddress":"0x85ecf584f25db6f146718b86d493e33c5af72052","accountValue":"57796862.9763759971","windowPerformances":[["day",{"pnl":"101529.42554","roi":"0.0017281339","vlm":"934519898.6299999952"}],["week",{"pnl":"948456.6585159999","roi":"0.0171529577","vlm":"6123066166.0500001907"}],["month",{"pnl":"6435316.2967299987","roi":"0.0956046993","vlm":"50269085850.1799850464"}],["allTime",{"pnl":"6340343.2424440011","roi":"0.0475867007","vlm":"329312798035.9598999023"}]],"prize":0,"displayName":null},
      {"ethAddress":"0x1f250df59a777d61cb8bd043c12970f3afe4f925","accountValue":"1392734.669578","windowPerformances":[["day",{"pnl":"-959787.1023039999","roi":"-0.4079822383","vlm":"351542278.1600000262"}],["week",{"pnl":"-605282.731","roi":"-0.3029416715","vlm":"1393515821.4300000668"}],["month",{"pnl":"-1965695.3577340001","roi":"-0.3017809297","vlm":"8666591510.3400001526"}],["allTime",{"pnl":"-34883009.8604220003","roi":"-0.8351080575","vlm":"24444685532.6800003052"}]],"prize":0,"displayName":null},
      {"ethAddress":"0xcefb139ff6e06ab96dbf361c80fd27510b3b912b","accountValue":"0.0","windowPerformances":[["day",{"pnl":"0.0","roi":"0.0","vlm":"0.0"}],["week",{"pnl":"-1077489.048644","roi":"-0.4156093733","vlm":"51805213.950000003"}],["month",{"pnl":"-6768915.0599999996","roi":"-0.8171092176","vlm":"1916648339.0599999428"}],["allTime",{"pnl":"-6768915.0599999996","roi":"-0.8171092176","vlm":"1916648339.0599999428"}]],"prize":0,"displayName":null},
      {"ethAddress":"0x0000000000000f25a072efa232d8efc0b5ce2436","accountValue":"123488.121425","windowPerformances":[["day",{"pnl":"7471.298689","roi":"0.064398408","vlm":"0.0"}],["week",{"pnl":"9404.947706","roi":"0.082439394","vlm":"0.0"}],["month",{"pnl":"0.0","roi":"0.0","vlm":"0.0"}],["allTime",{"pnl":"55498.541425","roi":"0.7084275664","vlm":"95770.53"}]],"prize":0,"displayName":null},
      {"ethAddress":"0x5c9b84105d63f0c8ed35fd62f66d9b8c6800ce01","accountValue":"14557217.8782780003","windowPerformances":[["day",{"pnl":"430105.518364","roi":"0.0304453952","vlm":"242246074.0600000024"}],["week",{"pnl":"592811.345236","roi":"0.0424515961","vlm":"1236614220.8299999237"}],["month",{"pnl":"753562.576286","roi":"0.1038029574","vlm":"6753353423.6899995804"}],["allTime",{"pnl":"1005447.736382","roi":"0.1434783216","vlm":"11649068356.3799991608"}]],"prize":0,"displayName":"Brace } [ \" name"}
    ]}"#;

    fn decode_in_chunks(body: &[u8], size: usize) -> Result<Parsed, SourceError> {
        let mut d = Decoder::default();
        for c in body.chunks(size) {
            d.feed(c)?;
        }
        d.finish()
    }

    #[test]
    fn live_rows_parse_whatever_the_chunking() {
        for size in [1, 7, 64, 4096] {
            let p = decode_in_chunks(LIVE.as_bytes(), size).expect("decode");
            assert_eq!(p.rows, 5, "chunk {size}");
            assert_eq!(p.bad, 0);
            // The closed account and the one without volume are not candidates.
            assert_eq!(p.candidates.len(), 3);
        }
        let p = decode_in_chunks(LIVE.as_bytes(), 4096).expect("decode");
        let top = &p.candidates[0];
        assert_eq!(
            top.address,
            addr("0x85ecf584f25db6f146718b86d493e33c5af72052")
        );
        assert!((top.pnl_month - 6_435_316.296_73).abs() < 1e-3);
        assert!((top.roi_week - 0.017_152_957_7).abs() < 1e-12);
        assert!((top.volume_month - 50_269_085_850.18).abs() < 1.0);
        assert!((top.pnl_all_time - 6_340_343.242_444).abs() < 1e-3);
        assert_eq!(top.display_name, None);
        assert_eq!(
            p.candidates[2].display_name.as_deref(),
            Some("Brace } [ \" name")
        );
    }

    #[test]
    fn cohorts_from_live_rows() {
        let p = decode_in_chunks(LIVE.as_bytes(), 4096).expect("decode");
        let (smart, dumb) = select_cohorts(p.candidates, 100);
        let s: Vec<Address> = smart.iter().map(|t| t.address).collect();
        assert_eq!(
            s,
            [
                addr("0x85ecf584f25db6f146718b86d493e33c5af72052"),
                addr("0x5c9b84105d63f0c8ed35fd62f66d9b8c6800ce01")
            ]
        );
        assert_eq!(dumb.len(), 1);
        assert_eq!(
            dumb[0].address,
            addr("0x1f250df59a777d61cb8bd043c12970f3afe4f925")
        );
    }

    fn trader(n: u8, value: f64, pnl: f64, vlm: f64) -> TraderStats {
        TraderStats {
            address: Address([n; 20]),
            display_name: None,
            account_value: value,
            pnl_day: 0.0,
            pnl_week: 0.0,
            pnl_month: pnl,
            pnl_all_time: 0.0,
            roi_day: 0.0,
            roi_week: 0.0,
            roi_month: 0.0,
            roi_all_time: 0.0,
            volume_month: vlm,
        }
    }

    #[test]
    fn cohort_rules_thresholds_signs_top_n_ties() {
        let rows = vec![
            trader(1, 50_000.0, 10.0, 1.0), // exactly at the threshold: in
            trader(2, 49_999.99, 1e9, 1.0), // below the threshold: out
            trader(3, 1e6, 5.0, 0.0),       // no volume: out
            trader(4, 1e6, 0.0, 1.0),       // zero PnL: neither cohort
            trader(5, 1e6, 10.0, 1.0),      // ties with 1, higher value first
            trader(6, 1e6, 30.0, 1.0),
            trader(7, 1e6, -30.0, 1.0),
            trader(8, 2e6, -5.0, 1.0),
            trader(9, 2e6, -5.0, 1.0), // ties with 8, same value: address order
            trader(6, 1e6, -1e9, 1.0), // repeated address: first row wins
            trader(10, f64::NAN, 50.0, 1.0), // NaN value: out
        ];
        let (smart, dumb) = select_cohorts(rows.clone(), 100);
        let ids = |v: &[TraderStats]| v.iter().map(|t| t.address.0[0]).collect::<Vec<u8>>();
        assert_eq!(ids(&smart), [6, 5, 1]);
        assert_eq!(ids(&dumb), [7, 8, 9]);
        let (smart, dumb) = select_cohorts(rows.clone(), 2);
        assert_eq!(ids(&smart), [6, 5]);
        assert_eq!(ids(&dumb), [7, 8]);
        let (smart, dumb) = select_cohorts(rows, 0);
        assert!(smart.is_empty() && dumb.is_empty());
    }

    #[test]
    fn bad_rows_are_counted_and_documents_checked() {
        let body = br#"{"leaderboardRows":[
            {"ethAddress":"nope","accountValue":"1","windowPerformances":[["month",{"pnl":"1","roi":"0","vlm":"1"}]]},
            {"ethAddress":"0x85ecf584f25db6f146718b86d493e33c5af72052","accountValue":"1e6","windowPerformances":[["day",{"pnl":"1"}]]},
            {"ethAddress":"0x85ecf584f25db6f146718b86d493e33c5af72052","accountValue":"x","windowPerformances":[]},
            {"ethAddress":"0x85ecf584f25db6f146718b86d493e33c5af72052","accountValue":"1e6","windowPerformances":[["month",{"pnl":"7","vlm":"2"}]]}
        ]}"#;
        let p = decode_in_chunks(body, 13).expect("decode");
        assert_eq!((p.rows, p.bad, p.candidates.len()), (1, 3, 1));
        assert_eq!(p.candidates[0].roi_month, 0.0);
        // Truncated, empty, unbalanced, or rows that are all invalid.
        assert!(decode_in_chunks(&body[..body.len() - 3], 64).is_err());
        assert!(decode_in_chunks(br#"{"leaderboardRows":[]}"#, 64).is_err());
        assert!(decode_in_chunks(b"]]]", 64).is_err());
        assert!(decode_in_chunks(br#"{"leaderboardRows":[{"a":1}]}"#, 64).is_err());
        assert!(decode_in_chunks(b"", 64).is_err());
        let deep = format!("{}{}", "[".repeat(100), "]".repeat(100));
        assert!(decode_in_chunks(deep.as_bytes(), 64).is_err());
    }

    #[test]
    fn oversized_rows_and_bodies_are_rejected() {
        let big_name = "x".repeat(MAX_ROW);
        let body = format!(
            r#"{{"leaderboardRows":[{{"ethAddress":"0x85ecf584f25db6f146718b86d493e33c5af72052","accountValue":"1e6","displayName":"{big_name}","windowPerformances":[["month",{{"pnl":"7","vlm":"2"}}]]}},{{"ethAddress":"0x85ecf584f25db6f146718b86d493e33c5af72052","accountValue":"1e6","windowPerformances":[["month",{{"pnl":"7","vlm":"2"}}]]}}]}}"#
        );
        let p = decode_in_chunks(body.as_bytes(), 1000).expect("decode");
        assert_eq!((p.rows, p.bad), (1, 1));
        let mut d = Decoder {
            bytes: MAX_BODY,
            ..Decoder::default()
        };
        assert!(matches!(d.feed(b"x"), Err(SourceError::Decode)));
    }

    #[test]
    fn names_are_cleaned_and_capped() {
        let row = format!(
            r#"{{"ethAddress":"0x85ecf584f25db6f146718b86d493e33c5af72052","accountValue":"1","displayName":" a\u0007{} ","windowPerformances":[["month",{{"pnl":"1","vlm":"1"}}]]}}"#,
            "y".repeat(100)
        );
        let t = parse_row(row.as_bytes()).expect("row");
        assert_eq!(t.display_name.map(|n| n.chars().count()), Some(64));
    }

    #[test]
    fn failure_delays_grow_to_the_poll_interval() {
        let mut b = Backoff::new();
        let d0 = failure_delay(&mut b);
        assert!(
            d0 >= Duration::from_secs(60) && d0 <= Duration::from_secs(75),
            "{d0:?}"
        );
        for _ in 0..10 {
            assert!(failure_delay(&mut b) <= POLL_EVERY);
        }
        assert_eq!(failure_delay(&mut b), POLL_EVERY);
    }

    #[tokio::test]
    async fn fetch_uses_etag_and_enforces_caps() {
        use crate::test_http::{Canned, serve};
        let mut first = Canned::ok(LIVE);
        first.headers.push("ETag: \"abc-5\"".into());
        let not_modified = Canned {
            status: "304 Not Modified",
            headers: Vec::new(),
            body: Vec::new(),
            content_length: None,
        };
        let mut too_big = Canned::ok("{}");
        too_big.content_length = Some(u64::try_from(MAX_BODY).expect("fits") + 1);
        let error = Canned {
            status: "503 Service Unavailable",
            headers: Vec::new(),
            body: b"secret detail".to_vec(),
            content_length: None,
        };
        let (addr, server) = serve(vec![first, not_modified, too_big, error]);
        let url = reqwest::Url::parse(&format!("http://{addr}/Mainnet/leaderboard")).expect("url");
        let http = crate::info::build_http(false).expect("client");
        let Fetched::Rows(parsed, etag) = fetch(&http, &url, None).await.expect("rows") else {
            panic!("expected rows");
        };
        assert_eq!(parsed.rows, 5);
        assert_eq!(etag.as_deref(), Some("\"abc-5\""));
        assert!(matches!(
            fetch(&http, &url, etag.as_deref()).await,
            Ok(Fetched::NotModified)
        ));
        assert!(matches!(
            fetch(&http, &url, None).await,
            Err(SourceError::Decode)
        ));
        let err = fetch(&http, &url, None).await.expect_err("503");
        assert!(matches!(err, SourceError::Status(503)));
        assert!(!err.to_string().contains("127.0.0.1"));
        let seen = server.join().expect("server");
        assert!(!seen[0].to_ascii_lowercase().contains("if-none-match"));
        assert!(
            seen[1]
                .to_ascii_lowercase()
                .contains("if-none-match: \"abc-5\"")
        );
    }

    #[test]
    fn url_must_be_https() {
        assert!(validate_url(URL, "leaderboard_url", Kind::Http).is_ok());
        assert!(
            validate_url(
                "http://stats-data.hyperliquid.xyz/Mainnet/leaderboard",
                "leaderboard_url",
                Kind::Http
            )
            .is_err()
        );
    }
}
