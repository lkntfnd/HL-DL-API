---
version: 1
slug: "terminal-src-app-svelte"
primary_target: "terminal/src/App.svelte"
related_targets: []
---

## Scope

The HL-DL-API terminal: one route, the whole app (`terminal/`). Mode: Operate.

## Audience and task

Active Hyperliquid perp traders, all-session, large monitor, second screen beside the exchange. Task: notice market events the moment they happen (liquidation cascades, whale opens and flips, funding and OI dislocations, HLP and smart-money shifts) and drill into a coin or wallet in one keystroke sequence. Read-only.

## Constraints

Same-origin static app served by hldl-server; no external hosts (fonts, CDNs, analytics). API key held in the browser. Data warm-up states and feed outages must be visible, never hidden. Keyboard path for every action.

## Direction contract

THESIS: A classic financial terminal for Hyperliquid: a command line that opens any function by mnemonic (`BTC LIQ`, `WHALES`, `HLP`), amber function bars, and tiled panels linked by symbol. It refuses the category default of a sidebar dashboard of rounded dark cards with pastel charts.

OWN-WORLD: Warm near-black ground, amber chrome (function bars filled amber with black text, labels, focus, cursor), off-white data text, green and red only for direction and always paired with a sign. Four link-group colours (amber, cyan, magenta, lime) tag panels that follow the same symbol. One narrow monospace face with tabular figures everywhere. 1px rules, square corners, no shadows, no gradients, no glow.

STORY: The trader reads the whole market in one glance, sees an event print on the tape, types the coin and function, presses Enter, and every linked panel follows.

FIRST VIEWPORT: Row 1: amber command line (at least 20rem) with inline completions, taking the width the workspace tabs leave; right: workspace tabs sized to their names (capped at 55% of the viewport, shortening to three-letter codes one tab at a time, inactive tabs first), UTC clock, feed health dots. Body: tiling grid. Left two thirds top: price chart with the liquidation map drawn as horizontal heat bands behind candles and liquidation prints as markers. Right column: live liquidation tape over a whale-position-change feed. Bottom left: whale positions table sorted by distance to liquidation. Bottom middle: order flow and CVD. Last row: status line with stream state, event rate and server budget.

FORM: Brief-pinned classic financial terminal grammar (user choice, concept-seed not run, seed key: none). Translation for Operate: the command line is a real text input with a listbox of completions, and navigation also exists as standard tabs and buttons; tables are real tables with sortable headers. Signature move: the heat tape. Each liquidation and large trade prints as a row whose size bar length and amber-to-red heat encode USD notional, and a print above the panel threshold flashes the header of every panel linked to that coin.

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance

## Unresolved

Desktop wrapper; sharing workspaces between users.
