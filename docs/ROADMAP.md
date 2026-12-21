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
| Ten colour themes (dark, light, high contrast, colour-blind safe), applied before first paint | `terminal/src/styles/themes.css`, `terminal/public/theme-boot.js` |
| Settings: themes, Telegram and Discord alert setup with an admin key, alert rule templates, keyboard, workspaces, account | `terminal/src/lib/settings` |
| First-run guide; Custom workspaces filled from an add-panel catalog | `terminal/src/lib/onboarding`, `terminal/src/lib/shell/PanelCatalog.svelte` |
| Workspace tabs: create, rename, reorder, close with undo, export and import as JSON; direction-aware slide between tabs | `terminal/src/lib/shell/WorkspaceTabs.svelte`, `terminal/src/App.svelte` |
| Price buckets (buy and sell volume by price) on the chart and in a volume profile panel; liquidation-band hover with size, side and positions | `terminal/src/lib/panels/chart`, `terminal/src/lib/panels/vprof` |
| Click a liquidation band, whale print or marker to list the wallets behind it and open them | `terminal/src/lib/panels/_market` |
| News (crypto and markets RSS) and X posts ranked by engagement, as panels and a News workspace | `terminal/src/lib/panels/news`, `terminal/src/lib/panels/xfeed` |
| Phone layout (stacked panels), WCAG 2.2 AA contrast, keyboard paths, reduced motion | |
| CI, Docker image and release tarballs include the built terminal | `.github/workflows`, `Dockerfile` |
| Price alerts: set from the chart, the command line or the ALERTS Price tab; delivered to Telegram, Discord and the terminal | `crates/hldl-alerts/src/price.rs`, `terminal/src/lib/panels/alerts` |

### Next

Compared with leading terminals (Bloomberg, TradingView, Coinglass, Velo), the gaps that fit this project:

| Gap | Fit | Needs |
|---|---|---|
| Order-book liquidity heatmap over time | High for scalpers | Server-side book snapshots and storage |
| Screener: filter coins by funding, OI change, volume, liquidation pressure | High | A query endpoint over existing data |
| Drawing tools (levels, trend lines) saved per coin | Medium | Client only |
| Compare coins on one chart | Medium | Client only |
| Shareable workspace links | Medium | Encode the export JSON in a URL fragment |
| Pop-out panels to a second window or monitor | Medium | Client only |
| Desktop wrapper | Low | Only if users ask |

Out of scope by decision: order entry, wallet keys, anything that trades.
