//! Hyperliquid `POST /info` client with a local request-weight budget.
//!
//! Raw methods return the upstream JSON body unchanged (`Bytes`) so the
//! server can cache and forward it without re-encoding.

use std::collections::HashMap;

use bytes::Bytes;
use hldl_core::{AccountSnapshot, Address, AssetCtx, Millis, TradeSide};
use serde::Serialize;

use crate::{SourceError, SourcesConfig};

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
    _private: (),
}

impl InfoClient {
    /// Build the client (rustls, gzip, 10 s timeout, pooled connections).
    pub fn new(_cfg: &SourcesConfig) -> Result<Self, SourceError> {
        todo!()
    }
    /// Remaining weight in the current budget window (for /health).
    #[must_use]
    pub fn budget_remaining(&self) -> u32 {
        todo!()
    }
    /// `clearinghouseState` raw JSON. `dex` empty = main perp dex.
    pub async fn clearinghouse_state(&self, _user: Address, _dex: &str) -> Result<Bytes, SourceError> {
        todo!()
    }
    /// `clearinghouseState` parsed into our model.
    pub async fn account_snapshot(&self, _user: Address) -> Result<AccountSnapshot, SourceError> {
        todo!()
    }
    /// `frontendOpenOrders` raw JSON.
    pub async fn open_orders(&self, _user: Address, _dex: &str) -> Result<Bytes, SourceError> {
        todo!()
    }
    /// `userFillsByTime` for `[start_ms, end_ms]`, parsed, in upstream order.
    pub async fn user_fills_by_time(
        &self,
        _user: Address,
        _start_ms: Millis,
        _end_ms: Option<Millis>,
    ) -> Result<Vec<UserFill>, SourceError> {
        todo!()
    }
    /// `l2Book` raw JSON.
    pub async fn l2_book(&self, _coin: &str) -> Result<Bytes, SourceError> {
        todo!()
    }
    /// `candleSnapshot` raw JSON. `interval` is one of 1m 3m 5m 15m 30m 1h 2h 4h 8h 12h 1d 3d 1w 1M.
    pub async fn candle_snapshot(
        &self,
        _coin: &str,
        _interval: &str,
        _start_ms: Millis,
        _end_ms: Millis,
    ) -> Result<Bytes, SourceError> {
        todo!()
    }
    /// `metaAndAssetCtxs` for one dex, parsed. Coins of a non-main dex are `dex:TICKER`.
    pub async fn asset_ctxs(&self, _dex: &str) -> Result<Vec<AssetCtx>, SourceError> {
        todo!()
    }
    /// `allMids` for one dex, parsed.
    pub async fn all_mids(&self, _dex: &str) -> Result<HashMap<String, f64>, SourceError> {
        todo!()
    }
    /// Names of all HIP-3 perp dexes (excludes the main dex).
    pub async fn perp_dexs(&self) -> Result<Vec<String>, SourceError> {
        todo!()
    }
}
