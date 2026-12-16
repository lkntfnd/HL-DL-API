# Roadmap

HL-DL-API has two parts:

1. Data layer (this repository): a Rust server that collects public market data and serves it over an authenticated API and live streams.
2. Terminal: an open-source visualization client on top of the data layer, where each trader chooses the panels and data they need. Work starts after the data layer is complete.

## 1. Data layer

### Done

| Area | Endpoints |
|---|---|
| Hyperliquid trades, mids, market contexts (main dex and HIP-3) | `/api/prices`, `/api/universe`, `/api/ticks/latest` |
| Whale discovery and position tracking, crypto/HIP-3 split, near-liquidation scanner and history | `/api/positions*`, `/api/position_snapshots` |
| Live position changes of tracked wallets | `/api/positions/changes.json`, SSE `positions` |
| Liquidation map from tracked liquidation prices | `/api/liquidation_levels/{coin}` |
| Liquidations: Hyperliquid (backstop and tracked wallets), Binance, Bybit, OKX | `/api/*liquidations*` |
| Smart and dumb money (leaderboard cohorts and positioning signals) | `/api/smart_money/*` |
| HLP positions, net delta history, flips, sentiment, liquidator status | `/api/hlp/*` |
| Order flow, CVD, large trades, buyers, trade-built OHLCV bars | `/api/orderflow.json`, `/api/cvd/{coin}`, `/api/bars*`, `/api/buyers.json` |
| Open-interest history and changes, market movers | `/api/open_interest/*`, `/api/movers.json` |
| Cross-venue predicted funding and funding history | `/api/funding*` |
| Wallet proxy: account, open orders, fills, flow | `/api/account/*`, `/api/user/*` |
| Polymarket whale fills and leaderboard | `/api/poly/*` |
| Wallet labels and tags on every wallet listing | `HLDL_LABELS_FILE` |
| Live streams: liquidations, whale and large trades, position changes, HLP flips, mids, Polymarket | `/api/stream` |
| Security: hashed keys, rate limits, per-key upstream quota, proxy trust, connection caps, bounded caches | |
| Operations: monitor with Telegram alerts, Prometheus metrics, deploy guide, systemd, Caddy, Compose, release builds | `docs/DEPLOY.md` |
| CI: fmt, clippy, tests, cargo-deny | |
| Persistence: state snapshots to disk, atomic writes, previous-snapshot fallback, restore at start | `HLDL_DATA_DIR`, `persistence` in `/api/status.json` |
| Alert rules (liquidations, whale and large trades, position changes, near-liquidation, funding, OI moves, HLP, Polymarket) delivered to Telegram, Discord or signed webhooks | `HLDL_ALERTS_FILE`, `/api/alerts/*`, `crates/hldl-alerts/README.md` |
| Rust client SDK and `hldl` CLI | `crates/hldl-client`, `crates/hldl-cli` |
| OpenAPI 3.1 description, checked against the router in tests | `/api/openapi.json`, `docs/openapi.json` |

### Out of scope

Needs a full Hyperliquid node or an indexer: positions of all wallets, HyperEVM events and contracts, bridge depositors.

## 2. Terminal

### Done

| Area | Where |
|---|---|
| Web app served by `hldl-server` at `/`, strict CSP, no external hosts | `terminal/`, `HLDL_TERMINAL_DIR` |
| Command line with mnemonics and completions, keyboard focus model, help sheet | `terminal/src/lib/command`, `terminal/src/lib/shell` |
| Tiled, resizable workspaces with presets, saved in the browser; link groups that make panels follow one coin | `terminal/src/lib/state` |
| Panels: chart with liquidation map, liquidation map, liquidation tape and totals, whale positions, position changes, whale trades, near liquidation, order flow and CVD, order book, open interest, funding matrix, movers, HLP, smart money, wallet inspector, Polymarket, alerts, quote monitor | `terminal/src/lib/panels` |
| Phone layout (stacked panels), WCAG 2.2 AA contrast, keyboard paths, reduced motion | |
| CI, Docker image and release tarballs include the built terminal | `.github/workflows`, `Dockerfile` |

### Next

- Rename, close and reorder workspace tabs; export and import layouts as JSON.
- Per-panel alert previews from the server's rules (still view-only).
- Desktop wrapper, if users ask for one.
