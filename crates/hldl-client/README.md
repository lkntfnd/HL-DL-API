# hldl-client

Typed async Rust client for the HL-DL-API HTTP API and its live stream.
Every endpoint in `docs/API.md`, including alerts and `/api/openapi.json`, has one method. Responses decode into structs that match the server's JSON, so a changed server response fails with a decode error and no field goes missing silently.

```toml
[dependencies]
hldl-client = { path = "crates/hldl-client" }
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

## Usage

```rust
use hldl_client::{Client, LiquidationQuery, Window};

#[tokio::main]
async fn main() -> Result<(), hldl_client::Error> {
    let client = Client::new("http://127.0.0.1:8080", std::env::var("HLDL_KEY").unwrap_or_default())?;

    let liqs = client
        .all_liquidations(Window::H1, &LiquidationQuery::default().coin("BTC").min_usd(50_000.0))
        .await?;
    println!("{} liquidations, ${:.0}", liqs.count, liqs.total_usd);
    Ok(())
}
```

Configuration with the builder:

```rust
use std::time::Duration;
use hldl_client::Client;

let client = Client::builder("https://hldl.example.com")
    .api_key(std::env::var("HLDL_KEY").unwrap_or_default())
    .timeout(Duration::from_secs(10))
    .user_agent("my-bot/1.0")
    .build()?;
```

- The key is sent as `X-API-Key`, kept in a type whose `Debug` shows only its
  length, and marked sensitive in the HTTP stack. It never appears in a URL.
- Only `http` and `https` base URLs are accepted, without credentials, query
  or fragment. A path prefix (`https://host/hldl`) is kept.
- With a key, plain `http` is accepted only to a loopback host (`localhost`,
  `127.0.0.0/8`, `::1`), because the key would otherwise travel in clear
  text. `build()` fails with `Error::InvalidInput` for any other host unless
  you call `.allow_insecure_http(true)`. Use `https` where you can.
- Response bodies are read in chunks up to `.max_response_bytes(n)` (default
  64 MiB, `DEFAULT_MAX_RESPONSE_BYTES`). A larger body fails with
  `Error::TooLarge` without being read in full.
- Redirects are not followed, so the key cannot be forwarded to another host.
- `/health` and `/api/poly/health` work without a key.

## Parameters

Each endpoint with options takes a small struct that implements `Default` and is set with chained methods. Values are checked before a request is sent (windows against
the endpoint's set, coin syntax, ranges such as `hours`, finite numbers,
addresses) and fail with `Error::InvalidInput`.

```rust
use hldl_client::{ChangeKind, ChangesQuery, Tag};

let changes = client
    .position_changes(&ChangesQuery::default().kind(ChangeKind::Closed).tag(Tag::Smart).min_usd(100_000.0))
    .await?;
```

## Errors

```rust
match client.price("NOPE").await {
    Err(hldl_client::Error::Api { status, code, message, retry_after }) => {
        // 404 unknown_coin "unknown coin" None
    }
    Err(other) => { /* Http, Decode { endpoint, source }, InvalidInput, Stream */ }
    Ok(price) => {}
}
```

`Error::code()`, `status()`, `retry_after()` and `is_retryable()` give the common
checks. A response that is not the server's error JSON (for example a proxy's
HTML page) becomes `Api` with code `http_<status>`.

## Live stream

```rust
use futures_util::StreamExt as _;
use hldl_client::{Event, ReconnectPolicy, Topic};

let mut events = client.stream_reconnecting(
    &[Topic::Liquidations, Topic::Whales, Topic::Mids],
    ReconnectPolicy::default(),
);
while let Some(item) = events.next().await {
    match item {
        Ok(Event::Liquidation(l)) => println!("{} {:?} ${:.0}", l.coin, l.side, l.notional),
        Ok(Event::Lagged { skipped }) => eprintln!("skipped {skipped}"),
        Ok(_) => {}
        Err(e) => eprintln!("{e}"), // a failed attempt; the stream retries
    }
}
```

- `client.stream(&topics)` is one connection: it ends at the first transport
  error or when the server closes it.
- `client.stream_reconnecting(&topics, policy)` reconnects with capped
  exponential backoff (default 0.5 s doubling to 30 s, a server `Retry-After`
  raises the wait) and yields each failed attempt as an `Err`. Fatal errors
  (bad key, bad topic) and `ReconnectPolicy::max_retries` end it. Events sent
  while disconnected are lost.
- Event names: `liquidation`, `whale_trade`, `large_trade`, `poly_whale`,
  `position_change`, `hlp_flip`, `mids`, `lagged`; anything else arrives as
  `Event::Unknown { name, data }`.
- A stream is reported broken after 45 s without data (the server sends a
  comment every 15 s); change it with `stream_idle_timeout`.
- The SSE parser is in `hldl_client::sse` and handles split chunks, CRLF,
  multi-line data and comments.

## Endpoints

| Area | Methods |
|---|---|
| Health | `health`, `poly_health`, `status`, `metrics` |
| Liquidations | `liquidations`, `all_liquidations`, `binance_liquidations`, `bybit_liquidations`, `okx_liquidations`, `liquidations_in`, `liquidation_stats`, `all_liquidation_stats`, `liquidation_totals` |
| Trades and whales | `trades`, `large_trades`, `whales`, `whale_addresses`, `whale_wallets`, `buyers` |
| Order flow | `orderflow`, `imbalance`, `cvd` |
| Positions | `positions`, `positions_all`, `near_liquidation`, `position_changes`, `position_snapshots`, `liquidation_levels` |
| HLP | `hlp_positions`, `hlp_deltas`, `hlp_flips`, `hlp_sentiment`, `hlp_liquidators_status` |
| Smart money | `smart_rankings`, `smart_leaderboard`, `smart_signals` |
| Market | `prices`, `price`, `orderbook`, `candles`, `hip3_meta`, `hip3_prices`, `bars`, `coin_bars`, `universe`, `ticks_latest` |
| Open interest, funding | `open_interest`, `open_interest_changes`, `funding`, `funding_coin`, `funding_history`, `movers` |
| Wallets | `clearinghouse`, `account`, `open_orders`, `user_positions`, `user_fills`, `user_flow` |
| Polymarket | `poly_whales`, `poly_profitable_traders` |
| Stream | `stream`, `stream_reconnecting` |

`clearinghouse`, `account` and `open_orders` return the upstream JSON
(`serde_json::Value`). `orderbook`, `candles` and `funding_history` decode
Hyperliquid's documented shapes, where numbers are decimal strings.

## Examples

Each reads `HLDL_URL` (default `http://127.0.0.1:8080`) and `HLDL_KEY`.

```sh
cargo run -p hldl-client --example liquidations
cargo run -p hldl-client --example whale_positions -- ETH
cargo run -p hldl-client --example near_liquidation
cargo run -p hldl-client --example watch_stream
cargo run -p hldl-client --example smart_money
cargo run -p hldl-client --example hlp_sentiment
cargo run -p hldl-client --example wallet_flow -- 0x...
```

## Tests

`cargo test -p hldl-client` runs unit tests and `tests/contract.rs`. The
contract tests start the real `hldl-server` router on `127.0.0.1:0` over a
synthetic store (and a mock Hyperliquid info endpoint for the proxy routes)
and call every client method. They need permission to bind local ports.
