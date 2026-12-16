# Roadmap

HL-DL-API is two projects:

1. **Data layer** (this repository): a Rust server that collects public market data and serves it over an authenticated API and live streams.
2. **Terminal**: an open-source visualization client on top of the data layer, where each trader chooses the panels and data they need. Work starts after the data layer is complete.

## 1. Data layer

### Done

| Area | Status |
|---|---|
| Hyperliquid trades, mids, market contexts (main dex and HIP-3) | Live |
| Whale discovery and position tracking, near-liquidation scanner | Live |
| Liquidations: Hyperliquid (backstop and tracked wallets), Binance, Bybit, OKX | Live |
| Order flow: imbalance, CVD, large trades | Live |
| Wallet proxy: account, open orders, fills, flow | Live |
| Polymarket whale fills and leaderboard | Live |
| Security: hashed keys, rate limits, per-key upstream quota, proxy trust, connection caps | Live |
| Monitor with Telegram alerts | Live |
| CI: fmt, clippy, tests, cargo-deny | Live |

### In progress

| Area | Endpoints |
|---|---|
| HLP vault positioning, net delta history, flips, sentiment z-score, liquidator status | `/api/hlp/*` |
| Smart and dumb money from the Hyperliquid leaderboard, cohort positioning signals | `/api/smart_money/*` |
| Trade-derived OHLCV bars, universe, latest ticks | `/api/bars`, `/api/universe`, `/api/ticks/latest` |
| Open-interest history and changes, market movers | `/api/open_interest/*`, `/api/movers.json` |
| Cross-venue predicted funding (Hyperliquid, Binance, Bybit), funding history | `/api/funding*` |
| Liquidation map from tracked liquidation prices | `/api/liquidation_levels/{coin}` |
| Live position changes of tracked wallets (opened, increased, reduced, closed, flipped) | `/api/positions/changes.json`, SSE `positions` |
| Near-liquidation snapshot history | `/api/position_snapshots` |
| HIP-3 positions of tracked wallets, crypto/HIP-3 split | `?market=` on position endpoints |
| Wallet labels and tags (whale, watchlist, smart, dumb, HLP, liquidator) | all wallet listings |
| More SSE topics: large trades, position changes, HLP flips, mids | `/api/stream` |
| Prometheus metrics | `/metrics` |
| Deployment guide for a German VPS, systemd units, Caddy, Docker Compose, release builds | `docs/DEPLOY.md` |

### Next

| Item | Why |
|---|---|
| Persistence (snapshots to disk, restore on start) | History survives restarts and deploys |
| Alert rules (liquidation size, whale position change, near-liquidation, funding, OI moves) delivered to Telegram, Discord or webhooks | Traders get notified without watching a screen |
| Rust client SDK and `hldl` CLI | Replaces the old example scripts; typed access for bots |
| OpenAPI description | Generated clients for the terminal and other languages |

### Out of scope

Needs a full Hyperliquid node or an indexer: positions of all wallets, HyperEVM events and contracts, bridge depositors.

## 2. Terminal

Open questions to settle before design:

- Form: web app (browser, self-hosted next to the server) or desktop app.
- Layout model: free grid of panels the user arranges and saves, or fixed workspaces with presets (scalper, whale watcher, liquidation hunter).
- Panels: chart with liquidation map overlay, whale position table, live liquidation tape, order-flow and CVD, funding and OI heatmaps, HLP sentiment gauge, smart-money signals, wallet inspector, Polymarket whales.
- Customisation: per-panel filters (coins, size thresholds, tags), saved layouts, themes, alert rules created from the UI.
- Access: one server per user, or one shared server with per-user keys.
