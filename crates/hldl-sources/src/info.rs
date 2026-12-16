//! Hyperliquid `POST /info` client with a local request-weight budget.
//!
//! Raw methods return the upstream JSON body unchanged (`Bytes`) so the
//! server can cache and forward it without re-encoding.
//!
//! Weights per <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/rate-limits-and-user-limits>:
//! `l2Book`, `allMids`, `clearinghouseState` cost 2; every other info type
//! used here costs 20; `userFillsByTime` and `fundingHistory` add 1 per 20
//! returned items and `candleSnapshot` 1 per 60 returned items (charged after
//! the response).
//! The REST limit is 1200 weight per minute per IP.

use std::{collections::HashMap, time::Duration};

use bytes::{Bytes, BytesMut};
use hldl_core::{AccountSnapshot, Address, AssetCtx, Millis, TradeSide};
use serde::Serialize;
use serde_json::json;

use crate::{
    SourceError, SourcesConfig,
    budget::TokenBucket,
    parse::{self, Fill},
};

/// Request weight of `l2Book`, `allMids` and `clearinghouseState`.
pub const W_LIGHT: u32 = 2;
/// Request weight of every other info type used here.
pub const W_STANDARD: u32 = 20;
/// `userFillsByTime` adds one weight unit per this many returned fills.
pub const FILLS_ITEMS_PER_WEIGHT: usize = 20;
/// `fundingHistory` adds one weight unit per this many returned rows.
pub const FUNDING_ITEMS_PER_WEIGHT: usize = 20;
/// `candleSnapshot` adds one weight unit per this many returned candles.
pub const CANDLES_ITEMS_PER_WEIGHT: usize = 60;
/// Most fills one `userFillsByTime` response holds.
pub const FILLS_PAGE: usize = 2_000;
/// Largest accepted response body. Bigger bodies are a decode error.
const MAX_BODY: usize = 32 << 20;

/// One fill of a wallet, newest-first ordering is applied by callers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UserFill {
    pub coin: String,
    pub px: f64,
    pub sz: f64,
    pub side: TradeSide,
    pub time: Millis,
    /// e.g. "Open Long", "Close Short".
    pub dir: String,
    pub closed_pnl: f64,
    pub fee: f64,
    pub start_position: f64,
    pub hash: String,
    pub tid: u64,
    pub crossed: bool,
    pub liquidation: bool,
}

#[derive(Debug)]
pub struct InfoClient {
    http: reqwest::Client,
    url: reqwest::Url,
    budget: TokenBucket,
}

/// The shared HTTP client settings for every REST source. Redirects are
/// never followed. `https_only` is false only for a loopback test URL
/// (config validation allows plain http nowhere else).
pub(crate) fn build_http(https_only: bool) -> Result<reqwest::Client, SourceError> {
    reqwest::Client::builder()
        .use_rustls_tls()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(https_only)
        .gzip(true)
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(5))
        .pool_idle_timeout(Duration::from_secs(90))
        .user_agent(concat!("hl-dl-api/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| SourceError::Transport)
}

pub(crate) fn map_reqwest_err(e: &reqwest::Error) -> SourceError {
    tracing::debug!(error = %ErrNoUrl(e), "upstream request error");
    if e.is_timeout() {
        SourceError::Timeout
    } else if e.is_decode() {
        SourceError::Decode
    } else if let Some(s) = e.status() {
        SourceError::Status(s.as_u16())
    } else {
        SourceError::Transport
    }
}

/// Display a reqwest error without its URL.
struct ErrNoUrl<'a>(&'a reqwest::Error);

impl std::fmt::Display for ErrNoUrl<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = if self.0.is_timeout() {
            "timeout"
        } else if self.0.is_connect() {
            "connect"
        } else if self.0.is_body() || self.0.is_decode() {
            "body"
        } else if self.0.is_request() {
            "request"
        } else {
            "other"
        };
        f.write_str(kind)
    }
}

/// Check the status, read the body up to [`MAX_BODY`] and confirm it is JSON.
pub(crate) async fn read_json_body(mut resp: reqwest::Response) -> Result<Bytes, SourceError> {
    let status = resp.status();
    if status != reqwest::StatusCode::OK {
        return Err(SourceError::Status(status.as_u16()));
    }
    let mut buf = BytesMut::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| map_reqwest_err(&e))? {
        if buf.len() + chunk.len() > MAX_BODY {
            return Err(SourceError::Decode);
        }
        buf.extend_from_slice(&chunk);
    }
    let body = buf.freeze();
    serde_json::from_slice::<serde::de::IgnoredAny>(&body).map_err(|_| SourceError::Decode)?;
    Ok(body)
}

/// `GET` a JSON document (used by the CEX and Polymarket sources).
pub(crate) async fn get_json(http: &reqwest::Client, url: &str) -> Result<Bytes, SourceError> {
    let resp = http
        .get(url)
        .send()
        .await
        .map_err(|e| map_reqwest_err(&e))?;
    read_json_body(resp).await
}

impl InfoClient {
    /// Build the client (rustls, gzip, 10 s timeout, pooled connections).
    ///
    /// The budget is the proxy share of `hl_weight_per_min` (see
    /// [`crate::BudgetSplit`]); background polling uses separate budgets.
    pub fn new(cfg: &SourcesConfig) -> Result<Self, SourceError> {
        Self::with_budget(cfg, crate::BudgetSplit::from_config(cfg).proxy)
    }

    /// Build a client with an explicit per-minute weight budget.
    pub fn with_budget(cfg: &SourcesConfig, weight_per_min: u32) -> Result<Self, SourceError> {
        let url = crate::config::validate_http_url(&cfg.hl_info_url).map_err(|e| {
            tracing::error!(error = %e, "invalid Hyperliquid info URL");
            SourceError::Transport
        })?;
        Ok(Self {
            http: build_http(url.scheme() == "https")?,
            url,
            budget: TokenBucket::new(weight_per_min),
        })
    }

    /// A client that shares this one's connection pool but has its own budget.
    pub(crate) fn sibling(&self, weight_per_min: u32) -> Self {
        Self {
            http: self.http.clone(),
            url: self.url.clone(),
            budget: TokenBucket::new(weight_per_min),
        }
    }

    pub(crate) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Remaining weight in the current budget window (for /health).
    #[must_use]
    pub fn budget_remaining(&self) -> u32 {
        self.budget.remaining()
    }

    /// Configured weight per minute of this client's budget.
    #[must_use]
    pub fn budget_per_min(&self) -> u32 {
        self.budget.per_min()
    }

    /// Reserve `weight` for a multi-call request whose total cost is known
    /// only as an upper bound. The bucket may go into bounded debt.
    /// Calls made through the reservation do not touch the bucket until the
    /// reservation is spent; unused weight is returned on drop.
    pub fn reserve(&self, weight: u32) -> Result<Reservation<'_>, ReserveError> {
        match self.budget.try_reserve(weight) {
            Ok(()) => Ok(Reservation {
                budget: &self.budget,
                remaining: weight,
                spent: 0,
            }),
            Err(Some(wait)) => Err(ReserveError::Wait(wait)),
            Err(None) => Err(ReserveError::NeverFits),
        }
    }

    /// Largest weight [`InfoClient::reserve`] can ever grant.
    #[must_use]
    pub fn max_reservation(&self) -> u32 {
        // Capacity derives from a u32 budget.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let max = (2.0 * self.budget.capacity()).floor() as u32;
        max
    }

    async fn post(&self, body: &serde_json::Value, weight: u32) -> Result<Bytes, SourceError> {
        if !self.budget.try_acquire(weight) {
            return Err(SourceError::BudgetExhausted);
        }
        self.send(body).await
    }

    async fn send(&self, body: &serde_json::Value) -> Result<Bytes, SourceError> {
        let resp = self
            .http
            .post(self.url.clone())
            .json(body)
            .send()
            .await
            .map_err(|e| map_reqwest_err(&e))?;
        read_json_body(resp).await
    }

    fn with_dex(mut body: serde_json::Value, dex: &str) -> serde_json::Value {
        if !dex.is_empty() {
            if let Some(o) = body.as_object_mut() {
                o.insert("dex".into(), dex.into());
            }
        }
        body
    }

    /// `clearinghouseState` raw JSON. `dex` empty = main perp dex.
    pub async fn clearinghouse_state(
        &self,
        user: Address,
        dex: &str,
    ) -> Result<Bytes, SourceError> {
        let body = Self::with_dex(
            json!({"type": "clearinghouseState", "user": user.to_string()}),
            dex,
        );
        self.post(&body, W_LIGHT).await
    }

    /// `clearinghouseState` parsed into our model.
    pub async fn account_snapshot(&self, user: Address) -> Result<AccountSnapshot, SourceError> {
        let body = self.clearinghouse_state(user, "").await?;
        parse::parse_clearinghouse(&body, user, hldl_core::now_ms()).ok_or(SourceError::Decode)
    }

    /// `frontendOpenOrders` raw JSON.
    pub async fn open_orders(&self, user: Address, dex: &str) -> Result<Bytes, SourceError> {
        let body = Self::with_dex(
            json!({"type": "frontendOpenOrders", "user": user.to_string()}),
            dex,
        );
        self.post(&body, W_STANDARD).await
    }

    /// `userFillsByTime` with the liquidation details kept.
    pub(crate) async fn fills_by_time(
        &self,
        user: Address,
        start_ms: Millis,
        end_ms: Option<Millis>,
    ) -> Result<Vec<Fill>, SourceError> {
        let mut body = json!({
            "type": "userFillsByTime",
            "user": user.to_string(),
            "startTime": start_ms,
        });
        if let (Some(end), Some(o)) = (end_ms, body.as_object_mut()) {
            o.insert("endTime".into(), end.into());
        }
        let raw = self.post(&body, W_STANDARD).await?;
        let (fills, n) = parse::parse_fills(&raw).ok_or(SourceError::Decode)?;
        self.budget.charge(items_weight(n, FILLS_ITEMS_PER_WEIGHT));
        Ok(fills)
    }

    /// `userFillsByTime` paid from a reservation (see [`InfoClient::reserve`]).
    /// Item weight beyond the reservation is charged to the bucket as debt.
    pub async fn user_fills_by_time_reserved(
        &self,
        res: &mut Reservation<'_>,
        user: Address,
        start_ms: Millis,
        end_ms: Option<Millis>,
    ) -> Result<Vec<UserFill>, SourceError> {
        if !res.take(W_STANDARD) {
            return Err(SourceError::BudgetExhausted);
        }
        let mut body = json!({
            "type": "userFillsByTime",
            "user": user.to_string(),
            "startTime": start_ms,
        });
        if let (Some(end), Some(o)) = (end_ms, body.as_object_mut()) {
            o.insert("endTime".into(), end.into());
        }
        let raw = self.send(&body).await?;
        let (fills, n) = parse::parse_fills(&raw).ok_or(SourceError::Decode)?;
        res.pay(items_weight(n, FILLS_ITEMS_PER_WEIGHT));
        Ok(fills.into_iter().map(|f| f.fill).collect())
    }

    /// `userFillsByTime` for `[start_ms, end_ms]`, parsed, in upstream order.
    /// Upstream returns at most 2000 fills per call and only the 10000 most
    /// recent fills; page by using the last returned time as the next start.
    pub async fn user_fills_by_time(
        &self,
        user: Address,
        start_ms: Millis,
        end_ms: Option<Millis>,
    ) -> Result<Vec<UserFill>, SourceError> {
        Ok(self
            .fills_by_time(user, start_ms, end_ms)
            .await?
            .into_iter()
            .map(|f| f.fill)
            .collect())
    }

    /// `l2Book` raw JSON.
    pub async fn l2_book(&self, coin: &str) -> Result<Bytes, SourceError> {
        self.post(&json!({"type": "l2Book", "coin": coin}), W_LIGHT)
            .await
    }

    /// `candleSnapshot` raw JSON. `interval` is one of 1m 3m 5m 15m 30m 1h 2h 4h 8h 12h 1d 3d 1w 1M.
    /// Upstream returns at most the 5000 most recent candles.
    pub async fn candle_snapshot(
        &self,
        coin: &str,
        interval: &str,
        start_ms: Millis,
        end_ms: Millis,
    ) -> Result<Bytes, SourceError> {
        let body = json!({
            "type": "candleSnapshot",
            "req": {"coin": coin, "interval": interval, "startTime": start_ms, "endTime": end_ms},
        });
        let raw = self.post(&body, W_STANDARD).await?;
        self.budget.charge(items_weight(
            parse::array_len(&raw),
            CANDLES_ITEMS_PER_WEIGHT,
        ));
        Ok(raw)
    }

    /// `metaAndAssetCtxs` for one dex, parsed. Coins of a non-main dex are `dex:TICKER`.
    /// Delisted assets are left out.
    pub async fn asset_ctxs(&self, dex: &str) -> Result<Vec<AssetCtx>, SourceError> {
        let body = Self::with_dex(json!({"type": "metaAndAssetCtxs"}), dex);
        let raw = self.post(&body, W_STANDARD).await?;
        parse::parse_meta_and_ctxs(&raw, dex, hldl_core::now_ms()).ok_or(SourceError::Decode)
    }

    /// `allMids` for one dex, parsed. Only perp coins are returned; spot
    /// pairs and outcome tokens included by upstream for the main dex are
    /// dropped.
    pub async fn all_mids(&self, dex: &str) -> Result<HashMap<String, f64>, SourceError> {
        let body = Self::with_dex(json!({"type": "allMids"}), dex);
        let raw = self.post(&body, W_LIGHT).await?;
        parse::parse_all_mids(&raw)
            .map(|v| v.into_iter().collect())
            .ok_or(SourceError::Decode)
    }

    /// `fundingHistory` raw JSON for `[start_ms, end_ms]` (both inclusive).
    /// Upstream returns at most 500 rows per call (oldest first); page by
    /// using the last returned time + 1 as the next start. Costs 20 plus 1 per
    /// 20 returned rows (charged after the response).
    pub async fn funding_history(
        &self,
        coin: &str,
        start_ms: Millis,
        end_ms: Millis,
    ) -> Result<Bytes, SourceError> {
        let body = json!({
            "type": "fundingHistory",
            "coin": coin,
            "startTime": start_ms,
            "endTime": end_ms,
        });
        let raw = self.post(&body, W_STANDARD).await?;
        self.budget.charge(items_weight(
            parse::array_len(&raw),
            FUNDING_ITEMS_PER_WEIGHT,
        ));
        Ok(raw)
    }

    /// `predictedFundings` raw JSON: per main-dex coin, the next funding rate
    /// on Hyperliquid and on the CEX venues upstream compares against.
    pub async fn predicted_fundings(&self) -> Result<Bytes, SourceError> {
        self.post(&json!({"type": "predictedFundings"}), W_STANDARD)
            .await
    }

    /// `vaultDetails` raw JSON (name, relationship, portfolio, followers).
    pub async fn vault_details(&self, vault: Address) -> Result<Bytes, SourceError> {
        self.post(
            &json!({"type": "vaultDetails", "vaultAddress": vault.to_string()}),
            W_STANDARD,
        )
        .await
    }

    /// Names of all HIP-3 perp dexes (excludes the main dex).
    pub async fn perp_dexs(&self) -> Result<Vec<String>, SourceError> {
        let raw = self.post(&json!({"type": "perpDexs"}), W_STANDARD).await?;
        parse::parse_perp_dexs(&raw).ok_or(SourceError::Decode)
    }
}

/// Why a reservation was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReserveError {
    /// The budget will have room after this long.
    Wait(Duration),
    /// The weight exceeds what the budget can ever grant.
    NeverFits,
}

/// Weight set aside by [`InfoClient::reserve`]. Unused weight goes back to
/// the budget on drop.
#[derive(Debug)]
pub struct Reservation<'a> {
    budget: &'a TokenBucket,
    remaining: u32,
    spent: u32,
}

impl Reservation<'_> {
    /// Weight spent through this reservation so far.
    #[must_use]
    pub fn spent(&self) -> u32 {
        self.spent
    }

    /// Weight still reserved.
    #[must_use]
    pub fn remaining(&self) -> u32 {
        self.remaining
    }

    /// Spend `w` up front; false (nothing spent) if the reservation is short.
    fn take(&mut self, w: u32) -> bool {
        if self.remaining < w {
            return false;
        }
        self.remaining -= w;
        self.spent = self.spent.saturating_add(w);
        true
    }

    /// Spend `w` known after a response; any excess becomes bucket debt.
    fn pay(&mut self, w: u32) {
        let from_res = w.min(self.remaining);
        self.remaining -= from_res;
        if w > from_res {
            self.budget.charge(w - from_res);
        }
        self.spent = self.spent.saturating_add(w);
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if self.remaining > 0 {
            self.budget.refund(self.remaining);
        }
    }
}

/// Extra weight for `n` returned items at one unit per `per` items.
#[must_use]
pub fn items_weight(n: usize, per: usize) -> u32 {
    u32::try_from(n / per.max(1)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_item_weight() {
        assert_eq!(items_weight(0, 20), 0);
        assert_eq!(items_weight(19, 20), 0);
        assert_eq!(items_weight(2000, 20), 100);
        assert_eq!(items_weight(5000, 60), 83);
        assert_eq!(items_weight(5, 0), 5);
    }

    #[test]
    fn reservation_spends_then_refunds() {
        let c = InfoClient::with_budget(&SourcesConfig::default(), 600).expect("client");
        assert_eq!(c.max_reservation(), 600);
        assert_eq!(
            c.reserve(601).expect_err("too big"),
            ReserveError::NeverFits
        );
        {
            let mut r = c.reserve(120).expect("fits");
            assert!(r.take(20));
            r.pay(30);
            assert_eq!(r.spent(), 50);
            assert_eq!(r.remaining(), 70);
            assert_eq!(c.budget_remaining(), 180);
        }
        // The unused 70 came back.
        assert_eq!(c.budget_remaining(), 250);
        let mut r = c.reserve(10).expect("fits");
        r.pay(40); // 30 beyond the reservation is charged as debt
        drop(r);
        assert_eq!(c.budget_remaining(), 210);
    }

    #[test]
    fn dex_is_omitted_for_main() {
        let b = InfoClient::with_dex(json!({"type": "allMids"}), "");
        assert_eq!(b, json!({"type": "allMids"}));
        let b = InfoClient::with_dex(json!({"type": "allMids"}), "xyz");
        assert_eq!(b, json!({"type": "allMids", "dex": "xyz"}));
    }

    #[test]
    fn client_rejects_non_https_url() {
        let cfg = SourcesConfig {
            hl_info_url: "http://api.hyperliquid.xyz/info".into(),
            ..SourcesConfig::default()
        };
        assert!(matches!(
            InfoClient::with_budget(&cfg, 10),
            Err(SourceError::Transport)
        ));
        let ok = InfoClient::with_budget(&SourcesConfig::default(), 100).expect("client");
        assert_eq!(ok.budget_per_min(), 100);
        let sib = ok.sibling(7);
        assert_eq!(sib.budget_per_min(), 7);
    }

    #[test]
    fn default_client_gets_proxy_share() {
        let c = InfoClient::new(&SourcesConfig::default()).expect("client");
        assert_eq!(c.budget_per_min(), 400);
    }

    #[tokio::test]
    async fn exhausted_budget_fails_fast_without_network() {
        let cfg = SourcesConfig {
            hl_info_url: "http://127.0.0.1:9/info".into(),
            ..SourcesConfig::default()
        };
        let c = InfoClient::with_budget(&cfg, 0).expect("client");
        let user: Address = "0x0000000000000000000000000000000000000001"
            .parse()
            .expect("addr");
        assert!(matches!(
            c.clearinghouse_state(user, "").await,
            Err(SourceError::BudgetExhausted)
        ));
        assert!(matches!(
            c.perp_dexs().await,
            Err(SourceError::BudgetExhausted)
        ));
    }

    #[tokio::test]
    async fn funding_history_charges_base_and_item_weight() {
        let rows: Vec<String> = (0..500)
            .map(|i| {
                format!(
                    r#"{{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0004","time":{}}}"#,
                    1_700_000_000_000_i64 + i * 3_600_000
                )
            })
            .collect();
        let body = format!("[{}]", rows.join(","));
        let (addr, server) = crate::test_http::serve(vec![
            crate::test_http::Canned::ok(body.clone()),
            crate::test_http::Canned::ok("[]"),
        ]);
        let cfg = SourcesConfig {
            hl_info_url: format!("http://{addr}/info"),
            ..SourcesConfig::default()
        };
        let c = InfoClient::with_budget(&cfg, 600).expect("client"); // capacity 300
        let raw = c
            .funding_history("BTC", 1_700_000_000_000, 1_701_800_000_000)
            .await
            .expect("history");
        assert_eq!(&raw[..], body.as_bytes(), "raw passthrough");
        // 20 base + 500 / 20 = 25 for the rows.
        assert_eq!(c.budget_remaining(), 300 - 45);
        c.funding_history("BTC", 0, 1).await.expect("empty");
        assert_eq!(c.budget_remaining(), 300 - 45 - 20);
        let seen = server.join().expect("server");
        let req = &seen[0];
        assert!(req.starts_with("POST /info "), "{req}");
        let json_body = &req[req.find("\r\n\r\n").expect("body") + 4..];
        let v: serde_json::Value = serde_json::from_str(json_body).expect("json");
        assert_eq!(
            v,
            json!({"type": "fundingHistory", "coin": "BTC", "startTime": 1_700_000_000_000_i64, "endTime": 1_701_800_000_000_i64})
        );
    }

    #[tokio::test]
    async fn funding_history_respects_budget() {
        let cfg = SourcesConfig {
            hl_info_url: "http://127.0.0.1:9/info".into(),
            ..SourcesConfig::default()
        };
        let c = InfoClient::with_budget(&cfg, 10).expect("client");
        assert!(matches!(
            c.funding_history("BTC", 0, 1).await,
            Err(SourceError::BudgetExhausted)
        ));
        assert!(matches!(
            c.predicted_fundings().await,
            Err(SourceError::BudgetExhausted)
        ));
    }

    #[tokio::test]
    async fn connection_refused_maps_to_transport() {
        let cfg = SourcesConfig {
            hl_info_url: "http://127.0.0.1:9/info".into(),
            ..SourcesConfig::default()
        };
        let c = InfoClient::with_budget(&cfg, 100).expect("client");
        let r = c.l2_book("BTC").await;
        assert!(matches!(r, Err(SourceError::Transport)), "{r:?}");
        let msg = format!("{}", r.expect_err("err"));
        assert!(!msg.contains("127.0.0.1"));
    }
}
