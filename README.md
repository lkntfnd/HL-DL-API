# HL-DL-API

A self-hosted Hyperliquid data layer written in Rust, and a keyboard-driven web terminal on top of it: whale positions, liquidations, order flow, funding and live streams.

[![CI](https://img.shields.io/github/actions/workflow/status/lkntfnd/HL-DL-API/ci.yml?branch=main&label=CI)](https://github.com/lkntfnd/HL-DL-API/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![Rust](https://img.shields.io/badge/rust-1.87%2B-orange)](https://www.rust-lang.org)

Whales can see your positions on Hyperliquid. With HL-DL-API you see theirs. The server finds large wallets in the public trade tape, tracks their open positions and shows which ones are closest to liquidation.

It reads Hyperliquid's public REST and WebSocket APIs, the liquidation streams of Binance, Bybit and OKX, and Polymarket's public data. It keeps a bounded view of the market in memory (optionally saved to disk) and serves it over an authenticated HTTP API with live server-sent events.

![Architecture](docs/architecture.svg)

*Upstream feeds flow through the source tasks into a bounded in-memory store, which the HTTP server exposes to clients.*

Maintained by [lkntfnd](https://github.com/lkntfnd).

## Terminal

![HL-DL-API terminal, Overview workspace](docs/terminal.png)

The server ships a web terminal at `/`, in the tradition of classic financial terminals: amber on black, one monospace face, dense tables and tiled panels. It is read-only. It never holds wallet keys and cannot place orders.

- **Command line.** Type a coin and a function, then Enter: `BTC CHART`, `ETH LIQ`, `WALLET 0x…`, `LAYOUT whales`. `HELP` lists every function. Typing anywhere jumps to the command line, and `?` shows every key.
- **Linked panels.** Panels in the same colour group follow one coin. Pick a row in the quote monitor and the chart, positions and order flow switch with it.
- **Workspaces.** Overview, Liquidations, Whales and Scalper presets as tabs. Split, resize, close and replace panels; the layout is saved in the browser.
- **Panels.** Price chart with the liquidation map behind the candles and liquidation and whale prints as markers, liquidation map, liquidation tape and totals, whale positions sorted by distance to liquidation, position changes, whale trades, near-liquidation scanner, order flow and CVD, order book, open interest, funding matrix across venues, movers, HLP, smart and dumb money, wallet inspector, Polymarket whales and alerts.
- **Honest data.** Every panel shows the age of its data and says when it is loading, warming up, stale or empty, and which upstream feeds are down.

Sign in with an API key from your server. The key stays in the browser and is sent only to your server in the `X-API-Key` header.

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
| News and X | Crypto and stock-market headlines from RSS and Atom feeds (nine defaults, configurable), and high-engagement X posts when an X API token is set. Plain text only, deduplicated, live as stream events. |
| Price buckets | Volume profile per coin: buy and sell USD by price over 15 minutes to 24 hours, built from every Hyperliquid trade, in a fixed memory budget. |
| Live stream | Server-sent events for liquidations, whale trades, large trades, position changes, HLP flips, mids, Polymarket whale fills, news headlines and X posts. |
| Labels | Your own names for wallets from a file, plus automatic tags (whale, watchlist, smart, dumb, HLP, liquidator) on every wallet listing. |
| Persistence | With `HLDL_DATA_DIR` set, history is saved to a compressed snapshot every 60 seconds and at shutdown, and restored at startup. Writes are atomic and the previous snapshot is kept as a fallback. |
| Alerts | Rules in a TOML file (liquidation size, whale and large trades, position changes, near-liquidation, funding, open-interest moves, HLP flips, Polymarket whales) send to Telegram, Discord or signed webhooks. Read-only views at `/api/alerts/*`. |
| Client SDK and CLI | `hldl-client`, a typed async Rust client with live-stream reconnect, and `hldl`, a command line client built on it. |
| OpenAPI | An OpenAPI 3.1 description at `/api/openapi.json` (no key needed) and in `docs/openapi.json`, for generated clients. |
| Web terminal | A keyboard-driven terminal at `/` with linked, tiled panels for every data set above. See [Terminal](#terminal). |
| Monitoring | `hldl-monitor` checks the API endpoints and alerts a Telegram chat on failure and recovery. Optional Prometheus `/metrics`. |

## Quick start

Requirements: Rust 1.87 or newer.

Build the workspace:

```bash
git clone https://github.com/lkntfnd/HL-DL-API.git
cd HL-DL-API
cargo build --release
```

Create an API key. The command prints the key (give it to clients) and its hash (put it in the config):

```bash
./target/release/hldl-server keygen
```

Copy the example configuration:

```bash
cp .env.example .env
```

Set `HLDL_API_KEY_HASHES` in `.env` to the printed hash, then start the server:

```bash
./target/release/hldl-server serve
```

Query it. `HLDL_KEY` holds the key that `keygen` printed:

```bash
curl -s -H "X-API-Key: $HLDL_KEY" http://127.0.0.1:8080/api/positions/near_liquidation.json
```

Stream liquidations and whale trades:

```bash
curl -N -H "X-API-Key: $HLDL_KEY" "http://127.0.0.1:8080/api/stream?topics=liquidations,whales"
```

To use the web terminal, build it once (Node 22.12 or newer and pnpm):

```bash
cd terminal && pnpm install --frozen-lockfile && pnpm build && cd ..
```

Start the server with the terminal and open http://127.0.0.1:8080/ in a browser:

```bash
HLDL_TERMINAL_DIR=terminal/dist ./target/release/hldl-server serve
```

The `hldl` command line client reads `HLDL_URL` and `HLDL_KEY`. Install it:

```bash
cargo install --path crates/hldl-cli --locked
```

Show liquidations of the last hour above $100,000:

```bash
hldl liq --window 1h --min-usd 100000
```

Follow the live stream:

```bash
hldl watch --topics liquidations,whales
```

### Docker

```bash
docker build -t hl-dl-api .
```

```bash
docker run --rm -p 127.0.0.1:8080:8080 --env-file .env -e HLDL_BIND=0.0.0.0:8080 hl-dl-api
```

The image is distroless, runs as a non-root user and serves the web terminal at `/`. Inside the container the server must listen on `HLDL_BIND=0.0.0.0:8080`; the value in `.env` is for native installs. The port is published on loopback only. For production, use the Compose setup in [docs/DEPLOY.md](docs/DEPLOY.md), which puts Caddy with automatic HTTPS in front.

### Monitor

```bash
HLDL_MONITOR_API_KEY=$HLDL_KEY TELEGRAM_BOT_TOKEN=... TELEGRAM_CHAT_ID=... ./target/release/hldl-monitor
```

Use `--once` for a single pass that exits non-zero on any failure (cron or CI).

Give the monitor its own API key. Each key has its own share of the upstream budget, and a monitor pass spends part of it. With a shared key, checking more often than every few minutes can trip `429 key_upstream_quota` on the wallet endpoints.

## Workspace layout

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
| `hldl-alerts` | Alert rules file, rule engine and delivery to Telegram, Discord and webhooks. See [crates/hldl-alerts/README.md](crates/hldl-alerts/README.md). |
| `hldl-server` | HTTP API binary. Also saves and restores state snapshots. |
| `hldl-client` | Typed async Rust client for the HTTP API and the live stream. See [crates/hldl-client/README.md](crates/hldl-client/README.md). |
| `hldl-cli` | The `hldl` command line client. |
| `hldl-monitor` | Health monitor binary with Telegram alerts. |
| `terminal/` | The web terminal: Svelte 5, TypeScript and Vite, built to static files that `hldl-server` serves. See [terminal/README.md](terminal/README.md). |

Implementation notes:

- Async runtime: tokio. HTTP: axum and tower. TLS: rustls only, no OpenSSL.
- Proxy responses (order books, accounts, fills, candles) are cached for 1 to 10 seconds, and identical concurrent requests share one upstream call.
- Order flow is stored in per-minute buckets, so memory does not grow with trade rate.
- `unsafe` code is forbidden in every crate. Release builds use fat LTO and one codegen unit.

## Configuration

All settings are environment variables. A `.env` file is loaded if present. [.env.example](.env.example) lists the settings with comments, and the defaults below are the server's.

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
| `HLDL_DATA_DIR` | none | Directory for state snapshots. Unset: history is in memory only |
| `HLDL_SNAPSHOT_SECS` | `60` | Seconds between snapshots (10 to 3600) |
| `HLDL_ALERTS_FILE` | none | TOML file of alert rules and channels. Unset: no alerts. See [crates/hldl-alerts/README.md](crates/hldl-alerts/README.md) |

Settings that this table leaves out (rate bursts, stream caps, CORS, Polymarket threshold and others) are in [.env.example](.env.example).

## API

Parameters and example responses are in [docs/API.md](docs/API.md). The machine-readable description is served at `/api/openapi.json` (no key needed) and stored in [docs/openapi.json](docs/openapi.json).

| Group | Endpoints |
|---|---|
| Health | `/health`, `/api/poly/health`, `/api/openapi.json` (no key), `/api/status.json` (version, budget, feed errors, persistence) |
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
| Alerts | `/api/alerts/rules.json`, `/api/alerts/recent.json`, `/api/alerts/stats.json` (answer `"enabled": false` when alerts are off) |
| Stream | `/api/stream?topics=liquidations,whales,large_trades,positions,hlp,mids,poly` (server-sent events) |
| Ops | `/metrics` (when enabled) |

Windows: liquidations `10m 1h 4h 12h 24h 2d 7d`; imbalance `5m 15m 1h 4h 24h`; totals `5m 15m 1h 2h 3h 4h`.

### How liquidations are detected

| Venue | Source |
|---|---|
| Binance | `!forceOrder@arr` USD-M futures stream |
| Bybit | v5 `allLiquidation.{symbol}` topic, USDT perpetuals |
| OKX | v5 `liquidation-orders` channel, SWAP, size converted with contract value |
| Hyperliquid | The public trade stream has no liquidation flag. The server reads the fills of the HLP liquidator vault every 30 seconds (it is the counterparty of every backstop liquidation) and the fills of tracked wallets whose positions were near liquidation and then shrank. Book liquidations of untracked wallets are not seen. |

### Limitations

- History persists across restarts when `HLDL_DATA_DIR` is set. Without it, data is held in memory only and a restart starts from empty history. Retention is capped either way (liquidations 7 days, whale trades 24 hours, order flow 24 hours). Raw recent trades, mids and current positions are not saved; they are rebuilt within minutes. See [docs/API.md](docs/API.md#persistence).
- Whale positions cover the wallets the server has discovered or that you list, not every Hyperliquid account. Refresh rate depends on the REST weight budget.
- A wallet with more than 2,000 fills in the requested window returns `422 fills_window_too_large` at the default upstream budget. Narrow the window or raise `HLDL_HL_WEIGHT_PER_MIN`.
- Not included: data that needs a full Hyperliquid node or indexer, such as positions of all wallets, HyperEVM events and contracts, and bridge depositors. See [docs/ROADMAP.md](docs/ROADMAP.md).

## Security

- API keys are never stored in plain text. The server keeps SHA-256 hashes and compares digests in constant time.
- Keys are accepted in the `X-API-Key` header or as `Authorization: Bearer`. Query-string keys are off by default.
- Rate limits apply per key and per IP, failed authentication is limited per IP and globally, and each key gets a share of the upstream budget so one client cannot starve the others.
- `X-Forwarded-For` is honoured only from configured proxy addresses.
- A header-read timeout, HTTP/2 keep-alive checks and an open-connection cap defend against slow clients.
- Input is validated before any work or upstream call: addresses, coins (must exist in the live universe), windows, intervals and numeric ranges.
- Only GET and HEAD are accepted. Body size is limited, requests time out, concurrency is capped and panics are isolated.
- Every response carries security headers, and credentials are redacted from logs.
- Errors never expose upstream bodies, URLs or internals.
- CI runs `cargo fmt`, `clippy -D warnings`, tests and `cargo deny` (advisories, licenses, sources). GitHub Actions are pinned by commit SHA.

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## Deployment

[docs/DEPLOY.md](docs/DEPLOY.md) covers native installs with systemd, Caddy for HTTPS, Docker Compose, monitoring and operations.

## Roadmap

[docs/ROADMAP.md](docs/ROADMAP.md) lists what the data layer and the terminal do today and what comes next.

## Contributing

Before opening a pull request, run:

```bash
cargo fmt --all
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo test --workspace
```

For changes in `terminal/` (Node 22.12 or newer and pnpm), run `pnpm check`, `pnpm test` and `pnpm build` in that directory.

CI runs the same checks plus `cargo deny`. Report security problems through [SECURITY.md](SECURITY.md), not a public issue.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

## Disclaimer

This software is not affiliated with Hyperliquid, Binance, Bybit, OKX or Polymarket. Market data is provided as is. Nothing here is financial advice.
