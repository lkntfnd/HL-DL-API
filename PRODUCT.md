# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Svelte 5 (runes) with TypeScript strict and Vite, in `terminal/`. Charts use TradingView lightweight-charts (Apache-2.0) for price series and hand-written canvas for heatmaps, the liquidation map and depth views. The built app is static files served by `hldl-server` at `/`, same origin as the API.

## Users

Active discretionary perpetual-futures traders on Hyperliquid. They self-host `hldl-server`, keep the terminal open for a whole session on a large monitor, and watch whale positions, liquidations and order flow to time entries and exits.

## Product Purpose

HL-DL-API gives traders the visibility that large players already have: the positions, liquidation levels and flows of the wallets that move the market. The terminal turns the data layer into a live, keyboard-driven workspace. Success means a trader sees a liquidation cascade, a whale flip or a funding dislocation the moment it happens, with the context to act.

## Positioning

Self-hosted and open source. The trader runs the data layer, holds the keys and pays no subscription. Data comes straight from Hyperliquid's public API and WebSockets plus Binance, Bybit, OKX and Polymarket, with nothing resold or delayed.

## Operating Context

- Used beside an exchange UI, often on a second monitor, for hours at a time.
- Live data arrives over one SSE stream and REST endpoints of `hldl-server` (see `docs/API.md`, `docs/openapi.json`).
- The user authenticates with an API key issued by their own server.
- Some views need minutes of server uptime before they fill (smart-money signals, 1 h movers).

## Capabilities and Constraints

- Read-only analytics. The terminal never holds wallet keys, signs or places orders.
- Notification channels (Telegram, Discord) and rule templates are edited in Settings, and only with an admin key (`HLDL_ADMIN_KEY_HASHES`) on a server with `HLDL_DATA_DIR`. Other keys see them read-only. Price alerts (one-shot "coin crosses price", created from the chart, the command line or the ALERTS Price tab) follow the same rule: any key sees them, only an admin key creates, edits or deletes them. Rules in the server's alerts TOML file are not edited in the terminal. Everything else in the terminal is read-only.
- Data available: liquidations (HL, Binance, Bybit, OKX), whale and large trades, tracked positions and changes, near-liquidation scanner, liquidation map, HLP vaults, smart and dumb money cohorts, order flow, CVD, bars, open interest, funding across venues, movers, wallet inspector, Polymarket whales, alerts history.
- Not available: positions of untracked wallets, HyperEVM events.
- Open decisions: desktop wrapper, multi-user workspace sharing.

## Brand Commitments

- Name: HL-DL-API. Owner and maintainer: lkntfnd.
- Classic financial terminal identity: amber on black, monospace, keyboard-first. Green and red appear only as data meaning (up/down, long/short).

## Evidence on Hand

Live data from the user's own server. No testimonials, customer logos, benchmarks or pricing exist; none may be invented.

## Product Principles

1. The newest market event is never more than a glance away.
2. Every action has a keyboard path; the mouse is optional.
3. Density with order: more data per pixel than a retail app, never at the cost of scanning.
4. Honest data: show staleness, gaps and warm-up states instead of empty or fake numbers.
5. Read-only by design: nothing in the terminal can move funds.

## Accessibility & Inclusion

WCAG 2.2 AA contrast for text, visible focus on every control, no meaning carried by color alone (long/short also by sign or label), reduced-motion respected.
