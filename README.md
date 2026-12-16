# HL-DL-API

A self-hosted Hyperliquid data layer written in Rust.

HL-DL-API connects to Hyperliquid's public REST and WebSocket APIs, plus the
liquidation streams of Binance, Bybit and OKX and Polymarket's public data,
keeps a bounded in-memory view of the market, and serves it over an
authenticated HTTP API with live server-sent events.

Whales can see your positions on Hyperliquid. With HL-DL-API you see theirs:
the server discovers large wallets from the public trade tape, tracks their
open positions, and shows which ones are closest to liquidation.

Maintained by [lkntfnd](https://github.com/lkntfnd).

## Features

| Area | What you get |
|---|---|
| Whale tracking | Wallets discovered from $25k+ trades, the leaderboard's top and bottom traders, and your own watchlist. Top long and short positions per coin (crypto and HIP-3), distance to liquidation, near-liquidation scanner and its one-minute history. |
| Live position changes | Every time a tracked wallet opens, adds to, reduces, flips or closes a position, as an API list and a live event. |
| Liquidation map | Liquidation prices of tracked positions grouped into price bands around the mark. |
| Smart and dumb money | Top and bottom 100 wallets by 30-day PnL from the Hyperliquid leaderboard, and how each cohort's net positioning per coin changed over 10 minutes, 1 hour and 24 hours. |
| HLP | Positions of every HLP strategy vault, combined net delta, delta history, flips, and a sentiment z-score (HLP is the counterparty to retail). |
| Liquidations | Hyperliquid, Binance, Bybit and OKX in one feed. Windows from 10 minutes to 7 days, per-exchange and per-coin stats, rolling long/short totals. |
| Order flow | Recent trades, large trades, buy/sell imbalance by window and coin, per-minute cumulative volume delta (CVD). |
| Market data | Mid, mark and oracle prices, funding, open interest and volume for every perp, including HIP-3 dexes. Order books, candles, trade-built OHLCV bars, open-interest history and changes, market movers. |
| Funding | Current Hyperliquid funding plus predicted funding on Hyperliquid, Binance and Bybit, normalised per hour, and funding history. |
| Wallet lookups | Account state, open orders, fills (newest first) and net buy/sell flow for any address. |
| Polymarket | Large fills (whale trades) and the profit leaderboard. |
| Live stream | Server-sent events for liquidations, whale trades, large trades, position changes, HLP flips, mids and Polymarket whale fills. |
| Labels | Your own names for wallets from a file, plus automatic tags (whale, watchlist, smart, dumb, HLP, liquidator) on every wallet listing. |
| Monitoring | `hldl-monitor` checks every endpoint and alerts a Telegram chat on failure and recovery. Optional Prometheus `/metrics`. |

## Design

```
upstreams ──► hldl-sources ──► hldl-core::Store ──► hldl-server ──► clients
(HL REST/WS,   (tokio tasks,     (bounded, in-memory  (axum: auth,
 CEX WS,        reconnect +      time series and      rate limits,
 Polymarket)    backoff)         aggregates)          cache, SSE)
```

| Crate | Role |
|---|---|
| `hldl-core` | Domain types and bounded stores. No IO. Every collection is capped by age and count. |
| `hldl-sources` | Upstream clients and ingest tasks. Hyperliquid REST calls go through a local request-weight budget so the server stays inside Hyperliquid's per-IP limit. |
| `hldl-server` | HTTP API binary. |
| `hldl-monitor` | Health monitor binary with Telegram alerts. |

Engineering choices:

- Async runtime: tokio. HTTP: axum and tower. TLS: rustls only, no OpenSSL.
- Proxy responses (order books, accounts, fills, candles) are cached for 1 to 10 seconds and identical concurrent requests share one upstream call.
- Order flow is stored in per-minute buckets, so memory does not grow with trade rate.
- `unsafe` code is forbidden in every crate. Release builds use fat LTO and one codegen unit.

## Security

- API keys are never stored in plain text. The server keeps SHA-256 hashes and compares digests in constant time.
- Keys are accepted in the `X-API-Key` header or as `Authorization: Bearer`. Query-string keys are off by default.
- Rate limits per key and per IP, limits on failed authentication per IP and globally, and a per-key share of the upstream budget so one client cannot starve the others.
- `X-Forwarded-For` is honoured only from configured proxy addresses.
- Header-read timeout, HTTP/2 keep-alive checks and an open-connection cap against slow-client attacks.
- Strict input validation: addresses, coins (must exist in the live universe), windows, intervals and numeric ranges are checked before any work or upstream call.
- GET and HEAD only, small body limit, request timeouts, global concurrency limit, panic isolation.
- Security headers on every response; credentials are redacted from logs.
- Errors never expose upstream bodies, URLs or internals.
- CI runs `cargo fmt`, `clippy -D warnings`, tests and `cargo deny` (advisories, licenses, sources). GitHub Actions are pinned by commit SHA.

See [SECURITY.md](SECURITY.md) to report a vulnerability.

## Quick start

Requirements: Rust 1.85 or newer.

```bash
git clone https://github.com/lkntfnd/HL-DL-API.git
cd HL-DL-API
cargo build --release
```

Create an API key. The command prints the key (give it to clients) and its hash (put it in the config):

```bash
./target/release/hldl-server keygen
```

```bash
cp .env.example .env
```

Set `HLDL_API_KEY_HASHES` in `.env` to the printed hash, then start the server:

```bash
./target/release/hldl-server serve
```

Query it:

```bash
curl -s -H "X-API-Key: $HLDL_KEY" http://127.0.0.1:8080/api/positions/near_liquidation.json
```

Stream liquidations and whale trades:

```bash
curl -N -H "X-API-Key: $HLDL_KEY" "http://127.0.0.1:8080/api/stream?topics=liquidations,whales"
```

### Docker

```bash
docker build -t hl-dl-api .
```

```bash
docker run --rm -p 127.0.0.1:8080:8080 --env-file .env -e HLDL_BIND=0.0.0.0:8080 hl-dl-api
```

The image is distroless and runs as a non-root user. `HLDL_BIND=0.0.0.0:8080` is needed inside the container (the `.env` value is for native installs); the port is published on loopback only. For production use the Compose setup in [docs/DEPLOY.md](docs/DEPLOY.md), which puts Caddy with automatic HTTPS in front.

### Monitor

```bash
HLDL_MONITOR_API_KEY=$HLDL_KEY TELEGRAM_BOT_TOKEN=... TELEGRAM_CHAT_ID=... ./target/release/hldl-monitor
```

Use `--once` for a single pass that exits non-zero on any failure (cron or CI).

Give the monitor its own API key. Each key has its own share of the upstream budget, and a monitor pass spends part of it; checking more often than every few minutes with a shared key can trip `429 key_upstream_quota` on the wallet endpoints.

## Configuration

All settings are environment variables (a `.env` file is loaded if present). See [.env.example](.env.example) for the full list with comments.

| Variable | Default | Meaning |
|---|---|---|
| `HLDL_BIND` | `127.0.0.1:8080` | Listen address |
| `HLDL_API_KEY_HASHES` | none | Comma-separated SHA-256 hashes of valid keys |
| `HLDL_RATE_PER_MIN` | `3600` | Requests per minute per key |
| `HLDL_WATCHLIST` | none | Wallets that are always tracked |
| `HLDL_WHALE_USD` | `25000` | Whale trade threshold |
| `HLDL_HL_WEIGHT_PER_MIN` | `800` | Hyperliquid REST weight budget (HL allows 1200 per IP) |
| `HLDL_UPSTREAM_SHARE_PER_KEY` | `0.5` | Share of the proxy budget one key may spend per minute |
| `HLDL_TRUST_PROXY`, `HLDL_TRUSTED_PROXIES` | `false`, loopback | Use `X-Forwarded-For` only from these proxies |
| `HLDL_MAX_CONNECTIONS` | `4096` | Open connection cap |
| `HLDL_BINANCE`, `HLDL_BYBIT`, `HLDL_OKX`, `HLDL_POLYMARKET` | `true` | Optional sources |
| `HLDL_HLP`, `HLDL_SMART_MONEY`, `HLDL_FUNDING`, `HLDL_HIP3_POSITIONS` | `true` | Optional Hyperliquid feeds |
| `HLDL_SMART_TOP_N` | `100` | Wallets per leaderboard cohort |
| `HLDL_LABELS_FILE` | none | `0xaddress,label` per line; reloaded when it changes |
| `HLDL_METRICS` | `false` | Serve Prometheus `/metrics` (authenticated) |

## API

Full reference with parameters and example responses: [docs/API.md](docs/API.md). Deployment: [docs/DEPLOY.md](docs/DEPLOY.md).

| Group | Endpoints |
|---|---|
| Health | `/health`, `/api/poly/health` (no key), `/api/status.json` (version, budget, feed errors) |
| Liquidations | `/api/liquidations/{window}.json`, `/api/liquidations/stats.json`, `/api/all_liquidations/{window}.json`, `/api/all_liquidations/stats.json`, `/api/all_liquidations/totals.json`, `/api/{binance,bybit,okx}_liquidations/{window}.json` |
| Trades and whales | `/api/trades.json`, `/api/large_trades.json`, `/api/buyers.json`, `/api/whales.json`, `/api/whale_addresses.txt`, `/api/whales/wallets.json` |
| Order flow | `/api/orderflow.json`, `/api/imbalance/{window}.json`, `/api/cvd/{coin}` |
| Whale positions | `/api/positions.json`, `/api/positions/all.json` (`?market=crypto\|hip3`), `/api/positions/near_liquidation.json`, `/api/positions/changes.json`, `/api/position_snapshots`, `/api/liquidation_levels/{coin}` |
| Smart money | `/api/smart_money/rankings.json`, `/api/smart_money/leaderboard.json`, `/api/smart_money/signals_{10m,1h,24h}.json` |
| HLP | `/api/hlp/positions`, `/api/hlp/deltas`, `/api/hlp/flips`, `/api/hlp/sentiment`, `/api/hlp/liquidators/status` |
| Market | `/api/prices`, `/api/price/{coin}`, `/api/orderbook/{coin}`, `/api/candles/{coin}`, `/api/bars`, `/api/bars/{coin}`, `/api/universe`, `/api/ticks/latest`, `/api/movers.json`, `/api/hip3/meta`, `/api/hip3/prices` |
| Funding and OI | `/api/funding.json`, `/api/funding/{coin}`, `/api/funding/history/{coin}`, `/api/open_interest/{coin}`, `/api/open_interest/changes.json` |
| Wallets | `/api/account/{address}`, `/api/hl/clearinghouse/{address}`, `/api/hl/open_orders/{address}`, `/api/user/{address}/positions`, `/api/user/{address}/fills`, `/api/user/{address}/flow` |
| Polymarket | `/api/poly/whales`, `/api/poly/profitable-traders` |
| Stream | `/api/stream?topics=liquidations,whales,large_trades,positions,hlp,mids,poly` (server-sent events) |
| Ops | `/metrics` (when enabled) |

Windows: liquidations `10m 1h 4h 12h 24h 2d 7d`; imbalance `5m 15m 1h 4h 24h`; totals `5m 15m 1h 2h 3h 4h`.

## How liquidations are detected

| Venue | Source |
|---|---|
| Binance | `!forceOrder@arr` USD-M futures stream |
| Bybit | v5 `allLiquidation.{symbol}` topic, USDT perpetuals |
| OKX | v5 `liquidation-orders` channel, SWAP, size converted with contract value |
| Hyperliquid | The public trade stream has no liquidation flag. The server reads the fills of the HLP liquidator vault every 30 seconds (it is the counterparty of every backstop liquidation) and the fills of tracked wallets whose positions were near liquidation and then shrank. Book liquidations of untracked wallets are not seen. |

## Limitations

- Data is held in memory. A restart starts from empty history; retention is capped (liquidations 7 days, whale trades 24 hours, order flow 24 hours).
- Whale positions cover the wallets the server has discovered or that you list, not every Hyperliquid account. Refresh rate depends on the REST weight budget.
- A wallet with more than 2,000 fills in the requested window returns `422 fills_window_too_large` at the default upstream budget; narrow the window or raise `HLDL_HL_WEIGHT_PER_MIN`.
- Not included: data that needs a full Hyperliquid node or indexer, such as positions of all wallets, HyperEVM events and contracts, and bridge depositors. See [docs/ROADMAP.md](docs/ROADMAP.md).

## Development

```bash
cargo fmt --all
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo test --workspace
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

This software is not affiliated with Hyperliquid, Binance, Bybit, OKX or Polymarket. Market data is provided as is; nothing here is financial advice.
