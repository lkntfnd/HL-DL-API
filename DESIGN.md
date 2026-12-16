---
name: HL-DL-API Terminal
description: A classic amber-on-black financial terminal for Hyperliquid, driven by a command line and tiled, symbol-linked panels.
colors:
  ground: "#0c0a07"
  panel: "#15120d"
  panel-raised: "#1e1912"
  rule: "#3a3226"
  rule-strong: "#6e624c"
  amber: "#ffb000"
  amber-hover: "#ffc340"
  amber-pressed: "#e09a00"
  amber-dim: "#c98a00"
  amber-wash: "#2a2112"
  on-amber: "#100c06"
  text: "#ece4d2"
  text-2: "#b9ad95"
  text-3: "#968b76"
  up: "#3ee08f"
  down: "#ff6b5e"
  up-wash: "#123222"
  down-wash: "#3a1712"
  link-cyan: "#3dd8e8"
  link-magenta: "#ff6ad5"
  link-lime: "#c8f031"
  heat-1: "#93361a"
  heat-2: "#b54b19"
  heat-3: "#d46316"
  heat-4: "#f39205"
  heat-5: "#ffb000"
  heat-6: "#ffd480"
  selection: "#5a4210"
typography:
  body:
    fontFamily: "'Iosevka Term', ui-monospace, monospace"
    fontSize: "0.8125rem"
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: "normal"
    fontFeature: "'tnum' 1, 'zero' 1"
  label:
    fontFamily: "'Iosevka Term', ui-monospace, monospace"
    fontSize: "0.75rem"
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: "normal"
  caption:
    fontFamily: "'Iosevka Term', ui-monospace, monospace"
    fontSize: "0.6875rem"
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: "normal"
  title:
    fontFamily: "'Iosevka Term', ui-monospace, monospace"
    fontSize: "0.8125rem"
    fontWeight: 700
    lineHeight: 1.4
    letterSpacing: "normal"
rounded:
  none: "0px"
spacing:
  xs: "2px"
  sm: "4px"
  md: "6px"
  lg: "8px"
  xl: "12px"
  2xl: "16px"
  3xl: "24px"
  row: "1.25rem"
  bar: "1.375rem"
components:
  function-bar:
    backgroundColor: "{colors.amber-wash}"
    textColor: "{colors.amber}"
    rounded: "{rounded.none}"
    height: "24px"
    padding: "0 0 0 8px"
  function-bar-focused:
    backgroundColor: "{colors.amber}"
    textColor: "{colors.on-amber}"
  function-bar-flash:
    backgroundColor: "{colors.text}"
    textColor: "{colors.on-amber}"
  panel:
    backgroundColor: "{colors.panel}"
    rounded: "{rounded.none}"
  command-line:
    backgroundColor: "{colors.ground}"
    textColor: "{colors.amber}"
    rounded: "{rounded.none}"
    padding: "0 8px"
  command-go:
    backgroundColor: "{colors.amber}"
    textColor: "{colors.on-amber}"
    padding: "0 12px"
  command-go-hover:
    backgroundColor: "{colors.amber-hover}"
  command-go-active:
    backgroundColor: "{colors.amber-pressed}"
  completion-selected:
    backgroundColor: "{colors.amber}"
    textColor: "{colors.on-amber}"
  workspace-tab:
    textColor: "{colors.text-2}"
    padding: "0 8px"
  workspace-tab-active:
    backgroundColor: "{colors.amber}"
    textColor: "{colors.on-amber}"
  toolbar:
    backgroundColor: "{colors.panel}"
    textColor: "{colors.text-2}"
    height: "22px"
    padding: "0 8px"
  toolbar-toggle:
    textColor: "{colors.text-3}"
    height: "16px"
    padding: "0 6px"
  toolbar-toggle-pressed:
    backgroundColor: "{colors.amber-wash}"
    textColor: "{colors.amber}"
  table-row-selected:
    backgroundColor: "{colors.amber-wash}"
    textColor: "{colors.text-2}"
    height: "1.25rem"
  status-line:
    backgroundColor: "{colors.ground}"
    textColor: "{colors.text-2}"
    height: "24px"
    padding: "0 8px"
---

# Design System: HL-DL-API Terminal

## Overview

**Creative North Star: "The Function Terminal"**

The terminal is a classic financial workstation for Hyperliquid traders. A warm near-black ground carries off-white data, and amber marks every piece of chrome: the command line, the function bars, focus, the cursor. Panels tile edge to edge on 1px rules and follow one coin through colored link groups. It is built to sit on a second monitor for a whole session, so density is high and ornament is absent.

Amber means "the terminal" (chrome, labels, selection, focus). Green and red mean market direction only and always come with a sign or a word. Everything is one narrow monospace face with tabular, slashed-zero figures. Corners are square, depth is a border, and nothing glows. The one signature is the heat tape: row size bars step from burnt red to pale amber by USD notional, and a large print flashes the title bar of every panel linked to that coin.

It rejects the category default of a sidebar dashboard of rounded dark cards with pastel charts.

**Key Characteristics:**
- Warm near-black ground, amber chrome, off-white data text.
- Green and red carry direction only, never decoration.
- One monospace face, tabular figures, four sizes in practice.
- 1px rules, 0 radius, no shadows, no glow.
- Title bars are the loudest element: filled amber when focused, amber wash otherwise.
- Tiled panels; rows and bars are 20 to 24px high.
- Every state (loading, warming up, stale, reconnecting, error) is stated in words in the title bar.

## Colors

A warm, restrained palette: brown-tinted blacks, one amber, one off-white, two direction colors, three extra link hues.

### Primary
- **Terminal Amber** (`amber`): Chrome and emphasis. Command line text and border, focused function bar fill, active tab fill, selected completion, pressed toggles, sort-active headers, focus ring, caret, links, scrollbar hover (via `amber-dim`).
- **Amber Hover / Pressed / Dim** (`amber-hover`, `amber-pressed`, `amber-dim`): Hover and active steps for amber fills; `amber-dim` is the border of the focused panel and tab hover.
- **Amber Wash** (`amber-wash`): The unfocused function bar fill, selected table rows, pressed toggle fill, row-print flash start.
- **Ink on Amber** (`on-amber`): The only text and icon color allowed on an amber, text-colored or link-colored fill.

### Secondary (link groups)
- **Link Cyan, Magenta, Lime** (`link-cyan`, `link-magenta`, `link-lime`) plus amber as the fourth: The chip in a panel title bar that shows which symbol group the panel follows. Used only on that chip.

### Neutral
- **Ground** (`ground`): App background, command line, header, status line, input wells.
- **Panel** (`panel`): Panel bodies, toolbars, sticky table headers, chart background.
- **Panel Raised** (`panel-raised`): Completion list, hover row.
- **Rule / Rule Strong** (`rule`, `rule-strong`): `rule` is the 1px divider and panel border; `rule-strong` is control borders, scrollbar thumbs and the proximity track.
- **Text, Text 2, Text 3** (`text`, `text-2`, `text-3`): Primary data and emphasis; body table cells and status line; column headers, units, muted values. `text-3` is the lowest permitted text tone.
- **Selection** (`selection`): Text selection background.

### Direction and heat
- **Up / Down** (`up`, `down`, with `up-wash`, `down-wash`): Price and PnL direction, long and short. Always paired with a sign, word or shape.
- **Heat 1 to 6** (`heat-1` to `heat-6`): The six-step ramp for notional size bars and the liquidation map bands, burnt red through amber to pale amber. Steps are log-scaled between the panel's MIN filter and 100x that floor (or the largest visible row if larger).

### Named Rules
**The Amber Is Chrome Rule.** Amber marks the terminal's own surfaces and state. It never encodes market direction.

**The Direction Only Rule.** Green and red appear only for up/down or long/short, and never without a sign or label beside them.

**The Ink On Amber Rule.** Text on any filled amber, off-white or link-colored surface is `on-amber`. Text never keeps its normal color on those fills.

## Typography

**Display Font:** none.
**Body Font:** Iosevka Term (self-hosted woff2, weights 400 and 700) with `ui-monospace, monospace` fallback.
**Label/Mono Font:** the same face.

**Character:** A narrow terminal monospace at small sizes. Figures are tabular with slashed zeros, so columns of numbers align and 0 is never read as O.

### Hierarchy
- **Title** (700, 13px, 1.4): Mnemonics in title bars (`CHART`, `LIQ`), command input (uppercase), active tab, strong cells.
- **Body** (400, 13px, 1.4): Document default, panel text, command completions.
- **Label** (400, 12px, 1.4): Toolbars, table headers and cells, status line, status text in title bars. This is the most used size.
- **Caption** (400, 11px, 1.4): Dense secondary readouts such as scale ticks and wallet suffixes.

There is no display size. Hierarchy comes from weight, color tone (`text`, `text-2`, `text-3`, amber) and fill, not from scale.

### Named Rules
**The One Face Rule.** One monospace family everywhere, including inputs, buttons and the chart axes. No second face.

**The Tabular Rule.** Numbers use tabular, slashed-zero figures and right-align in columns.

## Layout

The app is a fixed full-viewport column: header (command line, workspace tabs, UTC clock, feed-health dots), a tiled panel area, and a one-line status line. The body never scrolls; each panel scrolls inside itself. The panel area is a nested split tree with draggable splitters. Workspaces are tabs, each holding its own tree.

Density is set by two heights: row `1.25rem` (20px) and bar `1.375rem` (22px, with a 24px floor on title bars, status line and touch targets). Spacing steps are 2, 4, 6, 8, 12, 16 and 24px; 4, 6, 8 and 12 do most of the work. Gaps between toolbar items are 12px, between a bar's controls 6px.

One-line rows (title bars, toolbars, readouts) fit by priority using `data-fit` steps: items drop whole, never truncate mid-glyph, and compact stand-ins appear at narrow widths. Tables are fixed-layout with sticky headers and ellipsis cells.

Below 900px the header wraps the command line to its own row, the status line wraps, and the help sheet and splitters switch to a compact form.

## Elevation & Depth

Flat. There are no shadows, gradients or glow; the base stylesheet resets `border-radius` and `box-shadow` on every element. Depth is shown by tone (`ground` under `panel` under `panel-raised`) and by 1px borders. Focus is raised by color: the focused panel's border becomes `amber-dim` and its title bar fills solid amber. Overlays (completion list, menus, help sheet) use `panel-raised` with an amber or `rule-strong` border and a z-index, not a shadow.

### Named Rules
**The Flat Rule.** Hierarchy comes from tone, border and fill. A new surface adds no shadow.

**The Fill Is Focus Rule.** A filled amber title bar means the panel has keyboard focus; a `text`-colored bar is the 700ms flash for a large linked print.

## Shapes

Square. Radius is 0 everywhere. Borders are 1px (`rule` for structure, `rule-strong` for controls, amber for the active or primary control). The symbol tag in a title bar is a 1px outlined box, dashed when no coin is set. Link-group chips are solid colored squares with a letter. The proximity track is a 1px left rule. Size bars are 8px-high rectangles.

## Components

### Function bar (panel title bar)
- **Shape:** full-width bar, 24px, no radius.
- **Color:** `amber-wash` fill with amber text at rest; solid amber with `on-amber` text when focused; `text` fill for the flash.
- **Content:** bold mnemonic, title, outlined symbol tag, link chip, controls, then right-aligned status (`LIVE`, `LOADING`, `WARMING UP`, `STALE`, `RECONNECTING`, `ERROR`, `NO COIN`) and split/close actions. Warn status is underlined, error is bold.
- **Hover:** an action button inverts to `on-amber` fill with amber glyph.

### Command line
- **Style:** `ground` well, 1px amber border, bold uppercase amber input, grey placeholder. A solid amber GO button sits at the right.
- **Focus:** a 2px `text` outline with 1px offset on the whole control.
- **Completions:** `panel-raised` listbox, amber border, 20px rows with a bold label and a `text-2` detail; the selected row is amber with `on-amber`.

### Workspace tabs
- **Style:** 1px `rule` bordered boxes, `text-2` text. Hover turns text amber and border `amber-dim`. Active tab is solid amber with bold `on-amber` text. Close control appears on hover or focus.

### Toolbars and toggles
- **Style:** 22px `panel` row with `rule` bottom border. Selects, inputs and toggle buttons are 16px high with `rule-strong` borders on a `ground` well.
- **Pressed toggle:** amber border, `amber-wash` fill, amber text.

### Tables
- **Style:** real tables, 20px rows, `text-2` cells, `text` plus bold for the key column, `text-3` sticky headers. Sortable headers are buttons and turn amber when active or hovered. Selected row is `amber-wash`; hover is `panel-raised`. New rows print with a 1.4s `amber-wash` fade.
- **Size bars (signature, heat tape):** an 8px bar whose length encodes USD notional and whose fill is `heat-1` to `heat-6`.

### Status line
- **Style:** 24px `ground` strip with `rule` top border, 12px `text-2` items; healthy items are amber, warnings are `text` with an amber underline. Right end holds attribution and the keys hint.

### Charts
- **Style:** lightweight-charts themed from the same tokens: `panel` background, `rule` grid, `text-3` axis text at 11px in the terminal face, 1px amber crosshair with amber labels. Up and down candles use `up` and `down`. The liquidation map is drawn as `heat` bands behind the candles.

## Do's and Don'ts

### Do:
- **Do** read colors in components from the CSS custom properties; the chart reads the same tokens at runtime.
- **Do** pair green and red with a sign, word or shape (LONG/SHORT, `+`/`-`, a crossed dot for a down feed).
- **Do** use `on-amber` text on every amber, `text` or link-colored fill.
- **Do** state data conditions in words in the title bar: loading, warming up, stale with age, reconnecting, refused, error.
- **Do** give every control a keyboard path and a visible 2px focus ring (`--focus`, flipped to `on-amber` on filled bars).
- **Do** let one-line rows drop items whole with `data-fit` and `{@attach fit}` instead of truncating.
- **Do** keep touch targets at least 24px with an extended hit area (`::after` inset -4px) when the visible control is 16px.
- **Do** respect reduced motion; the base stylesheet already collapses animation and transition durations.

### Don't:
- **Don't** add radius, shadows, gradients, glow or blur to a new surface.
- **Don't** introduce a second typeface or a display size.
- **Don't** use green or red as accent, status-ok or decoration.
- **Don't** use amber to mean market direction.
- **Don't** build a sidebar of rounded cards or use pastel chart palettes.
- **Don't** load fonts, scripts or images from external hosts.
- **Don't** let a value or state show as an empty cell; show the warm-up or outage state instead.
