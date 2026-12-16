//! Live smoke test against the real upstreams. Run with
//! `cargo test -p hldl-sources --test live_smoke -- --ignored --nocapture`.
//! Optional `SMOKE_SECS` (default 30) sets how long the feeds run.

use std::{collections::HashMap, sync::Arc, time::Duration};

use hldl_core::{Store, StoreConfig};
use hldl_sources::{InfoClient, SourcesConfig, spawn_all};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs network access to Hyperliquid, Binance, Bybit, OKX and Polymarket"]
async fn live_feeds_produce_data() {
    let secs: u64 = std::env::var("SMOKE_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let store = Arc::new(Store::new(StoreConfig::default()));
    let cfg = SourcesConfig {
        // An HLP strategy vault: a wallet that normally has positions.
        watchlist: vec![
            "0x010461c14e146ac35fe42271bdc1134ee31c703a"
                .parse()
                .expect("addr"),
        ],
        ..SourcesConfig::default()
    };
    let info = Arc::new(InfoClient::new(&cfg).expect("client"));
    let (tx, rx) = tokio::sync::watch::channel(false);
    let handles = spawn_all(store.clone(), info.clone(), cfg, rx);
    assert!(!handles.is_empty());
    tokio::time::sleep(Duration::from_secs(secs)).await;

    let mut liqs: HashMap<String, usize> = HashMap::new();
    for l in store.liquidations.read().since(0) {
        *liqs.entry(format!("{:?}", l.exchange)).or_default() += 1;
    }
    eprintln!("trades={}", store.trades.read().len());
    eprintln!("mids={}", store.mids.read().len());
    eprintln!("asset_ctxs={}", store.asset_ctxs.read().len());
    eprintln!("positions_wallets={}", store.positions.read().len());
    eprintln!("whales_registry={}", store.whales.read().len());
    eprintln!("liquidations={liqs:?}");
    eprintln!("poly_trades={}", store.poly_trades.read().len());
    eprintln!("poly_leaders={}", store.poly_leaders.read().len());
    eprintln!("proxy_budget_remaining={}", info.budget_remaining());
    for f in store.feeds.snapshot() {
        eprintln!(
            "feed={} connected={} messages={} reconnects={} errors={} last_error={:?}",
            f.name, f.connected, f.messages, f.reconnects, f.errors, f.last_error
        );
    }

    tx.send(true).expect("shutdown");
    let joined = tokio::time::timeout(Duration::from_secs(10), async {
        for h in handles {
            h.await.expect("task panicked");
        }
    })
    .await;
    assert!(joined.is_ok(), "tasks did not stop within 10 s");
    eprintln!("shutdown=ok");
    assert!(!store.trades.read().is_empty(), "no Hyperliquid trades");
    assert!(!store.asset_ctxs.read().is_empty(), "no asset contexts");
}
