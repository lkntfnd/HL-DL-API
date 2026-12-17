---
name: HL-DL-API Terminal
description: A financial terminal for Hyperliquid in ten user-selectable themes (amber on black by default), driven by a command line and tiled, symbol-linked panels.
colors:
  ground: "#0c0a07"
  panel: "#15120d"
  panel-raised: "#1e1912"
  rule: "#3a3226"
  rule-strong: "#786c55"
  amber: "#ffb000"
  amber-hover: "#ffc340"
  amber-pressed: "#e09a00"
  amber-dim: "#c98a00"
  amber-wash: "#2a2112"
  on-amber: "#100c06"
  text: "#ece4d2"
  text-2: "#b9ad95"
  text-3: "#9e937d"
  up: "#3ee08f"
  down: "#ff6b5e"
  up-wash: "#123222"
  down-wash: "#3a1712"
  link-cyan: "#3dd8e8"
  link-magenta: "#ff6ad5"
  link-lime: "#c8f031"
  heat-1: "#a7482c"
  heat-2: "#c45929"
  heat-3: "#e06d26"
  heat-4: "#ed8e09"
  heat-5: "#fcaf06"
  heat-6: "#ffd480"
  link-amber: "#ffb000"
  focus: "#ffb000"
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
  heading:
    fontFamily: "'Iosevka Term', ui-monospace, monospace"
    fontSize: "0.9375rem"
    fontWeight: 700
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
  touch: "44px"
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
  menu:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.none}"
  menu-item-selected:
    backgroundColor: "{colors.amber}"
    textColor: "{colors.on-amber}"
  notice:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.text}"
  status-line:
    backgroundColor: "{colors.ground}"
    textColor: "{colors.text-2}"
    height: "24px"
    padding: "0 8px"
---

# Design System: HL-DL-API Terminal

## Overview

**Creative North Star: "The Function Terminal"**

The terminal is a classic financial workstation for Hyperliquid traders. A near-black ground carries off-white data, and one accent marks every piece of chrome: the command line, the function bars, focus, the cursor. Panels tile edge to edge on 1px rules and follow one coin through colored link groups. It sits on a second monitor for a whole session, so density is high and ornament is absent.

The user picks one of ten themes in Settings (default Amber, saved in `hldl.prefs`). A theme changes color values only; structure, type, spacing and rules are identical in all of them. Hex values in the frontmatter and in Colors are the Amber default.

The accent means "the terminal" (chrome, labels, selection, focus). The up and down colors mean market direction only and always come with a sign or a word. Everything is one narrow monospace face with tabular, slashed-zero figures. Corners are square, depth is a border, nothing glows. The signature is the heat ramp: row size bars and liquidation-map bands step through six heat colors by USD notional, and a large print flashes the title bar of every panel linked to that coin.

It rejects the category default of a sidebar dashboard of rounded dark cards with pastel charts.

**Key Characteristics:**
- Near-black (or, in two themes, light) ground, one accent for chrome, off-white data text.
- Up and down carry direction only, never decoration.
- One monospace face, tabular figures, no display size.
- 1px rules, 0 radius, no shadows, no glow.
- Title bars are the loudest element: filled accent when focused, accent wash otherwise.
- Tiled panels; rows and bars are 20 to 24px high, 44px controls on coarse pointers.
- Every state (loading, warming up, stale, reconnecting, error) is stated in words.

## Colors

Token names are fixed across themes; only values change. The accent token is still named `amber` in every theme (it holds blue in Ice, white in Graphite); do not rename per theme.

### Token contract
Every theme block in `terminal/src/styles/themes.css` defines all 30 tokens as `#rrggbb` plus `color-scheme`. `themes.test.ts` fails a theme that omits one.

| Group | Tokens |
|---|---|
| Surfaces | `ground`, `panel`, `panel-raised` |
| Rules | `rule`, `rule-strong` |
| Accent | `amber`, `amber-hover`, `amber-pressed`, `amber-dim`, `amber-wash`, `on-amber` |
| Text | `text`, `text-2`, `text-3` |
| Direction | `up`, `down`, `up-wash`, `down-wash` |
| Link groups | `link-amber`, `link-cyan`, `link-magenta`, `link-lime` |
| Heat | `heat-1` to `heat-6` |
| Other | `focus`, `selection` |

### Contrast floors (enforced per theme in `themes.test.ts`)

| Floor | Pairs |
|---|---|
| 4.5:1 text | `text`, `text-2`, `text-3`, `amber`, `up`, `down` on `ground`, `panel`, `panel-raised`; `amber`, `text`, `text-2`, `text-3` on `amber-wash`; `text-3` on `up-wash` and `down-wash`; `up` on `up-wash`; `down` on `down-wash`; `on-amber` on `amber`, `amber-hover`, `amber-pressed`, `text`, each `link-*`; `text` on `selection` |
| 3:1 UI | `rule-strong` on `ground`, `panel`, `panel-raised`, `amber-wash`; `focus` on `ground`, `panel`, `panel-raised`, `amber-wash`; `amber-dim` on `ground`, `panel`, `panel-raised`; each `link-*` on `ground`, `panel`, `panel-raised`; `heat-1` to `heat-6` on `panel` |
| Heat ramp | Lightness (OKLab) steps one direction only across `heat-1` to `heat-6`; `heat-6` is never `text` |

`rule` is a divider and has no floor. A theme value is tuned to pass these floors, not the reverse.

### Themes

| id | Scheme | `ground` | `amber` (accent) | `on-amber` | `text` | `up` | `down` | Note |
|---|---|---|---|---|---|---|---|---|
| amber (default) | dark | #0c0a07 | #ffb000 | #100c06 | #ece4d2 | #3ee08f | #ff6b5e | Warm black, amber chrome |
| phosphor | dark | #050b07 | #4dff88 | #021006 | #d6f5df | #6cd4ff | #ff7a7a | Green screen; up is blue |
| ice | dark | #06090e | #7cc8ff | #04101c | #e2ebf5 | #3ee08f | #ff6b6b | Blue-black, pale blue chrome |
| graphite | dark | #111112 | #ededed | #111112 | #d8d8dc | #4cd98a | #ff6f61 | Neutral greys, white chrome |
| solarized | dark | #002b36 | #e0b030 | #002b36 | #eee8d5 | #b0c63a | #ff8a80 | Teal ground, yellow chrome |
| nord | dark | #2e3440 | #8fc8d8 | #2e3440 | #eceff4 | #c4f5ac | #ffa8b2 | Slate ground, frost chrome |
| mono | dark | #000000 | #ffffff | #000000 | #ffffff | #66ffa3 | #ff8f8f | High contrast; yellow `focus` and heat |
| okabe | dark | #0b0b0d | #f0e442 | #0b0b0d | #ececec | #56b4e9 | #e69f00 | Colour-blind safe (Okabe-Ito) |
| paper | light | #efe8da | #8a5300 | #fffaf0 | #1e1910 | #0b6e3a | #b3261e | Warm paper; heat darkens as it grows |
| daylight | light | #e9ebee | #1d5fbf | #ffffff | #15181d | #0a7a3d | #c22a20 | Neutral light, blue chrome |

### Primary (accent)
- **Accent** (`amber`, `amber-hover`, `amber-pressed`, `amber-dim`, `amber-wash`, `on-amber`): Chrome and emphasis. Command line text and border, focused function bar fill, active tab fill, selected completion and menu item, pressed toggles, sort-active headers, caret, links, `accent-color`. `amber-dim` is the focused panel border, tab hover and scrollbar hover. `amber-wash` is the unfocused function bar, selected rows, pressed toggles, row-print flash start. `on-amber` is the only text color allowed on an accent, `text` or link-colored fill.
- **Focus** (`focus`): the 2px focus ring. Equals the accent in every theme except Mono (yellow).

### Secondary (link groups)
- **Link amber, cyan, magenta, lime** (`link-amber`, `link-cyan`, `link-magenta`, `link-lime`): the chip in a panel title bar showing which symbol group the panel follows. Used only on that chip. Names are slots, not hues: `link-amber` follows the accent, and `link-cyan` is orange in Ice and Nord and brown in Daylight.

### Neutral
- **Ground** (`ground`): app background, command line, header, status line, input wells.
- **Panel** (`panel`): panel bodies, toolbars, sticky table headers, chart background.
- **Panel Raised** (`panel-raised`): completion list, menus, notices, hover row, onboarding and help sheets.
- **Rule / Rule Strong** (`rule`, `rule-strong`): `rule` is the 1px divider and panel border; `rule-strong` is control borders, scrollbar thumbs, proximity track.
- **Text, Text 2, Text 3** (`text`, `text-2`, `text-3`): primary data; body cells and status line; column headers, units, muted values. `text-3` is the lowest permitted text tone.
- **Selection** (`selection`): text selection background.

### Direction and heat
- **Up / Down** (`up`, `down`, `up-wash`, `down-wash`): price and PnL direction, long and short. Always paired with a sign, word or shape. Values are not green and red in Phosphor and Okabe (up is blue).
- **Heat 1 to 6** (`heat-1` to `heat-6`): the ramp for notional size bars and chart overlays. Row size bars (LIQ) are log-scaled between the panel's MIN filter and 100x that floor, or the largest visible row if larger. The chart liquidation map and the LMAP panel use `heatScale`: log scale over the three decades below the largest band. Chart bands below 10% of the largest band are not painted (heat floor). Chart band opacity runs 0.1 (step 1) to 0.6 (step 6), geometric, so candles show through.
- **Price buckets** (chart volume profile overlay): horizontal bars at the right edge of the price pane, buy in `up` and sell in `down` at 0.75 opacity, point of control in the accent, active bucket in `text`.

### Named Rules
**The Accent Is Chrome Rule.** In each theme the accent (`amber`) marks the terminal's own surfaces and state. It never encodes market direction, and no theme may set `amber` equal to `up` or `down`.

**The Direction Only Rule.** `up` and `down` appear only for up/down or long/short, and never without a sign or label beside them. This holds for the blue/orange pairs of Phosphor and Okabe.

**The Ink On Accent Rule.** Text on any filled accent, `text` or link-colored surface is `on-amber`. Text never keeps its normal color on those fills.

**The Floors Rule.** A theme ships only if every pair in the contrast table passes. Widen a value, never the test.

## Typography

**Display Font:** none.
**Body Font:** Iosevka Term (self-hosted woff2, weights 400 and 700) with `ui-monospace, monospace` fallback.
**Label/Mono Font:** the same face.

**Character:** A narrow terminal monospace at small sizes. Figures are tabular with slashed zeros, so columns of numbers align and 0 is never read as O.

### Hierarchy
- **Heading** (700, 15px, 1.4, `--fs-4`): Settings section headings and the wallet summary values only.
- **Title** (700, 13px, 1.4): Mnemonics in title bars (`CHART`, `LIQ`), command input (uppercase), active tab, strong cells.
- **Body** (400, 13px, 1.4): Document default, panel text, command completions.
- **Label** (400, 12px, 1.4): Toolbars, table headers and cells, status line, title bar status. Most used size.
- **Caption** (400, 11px, 1.4): Dense secondary readouts such as scale ticks and wallet suffixes.

There is no display size. Hierarchy comes from weight, color tone and fill, not from scale.

### Named Rules
**The One Face Rule.** One monospace family everywhere, including inputs, buttons and the chart axes. No second face.

**The Tabular Rule.** Numbers use tabular, slashed-zero figures and right-align in columns.

## Layout

The app is a fixed full-viewport column: header (command line, workspace tabs, menu, UTC clock, feed-health dots), a tiled panel area, and a one-line status line. The body never scrolls; each panel scrolls inside itself. The panel area is a nested split tree with draggable splitters. Workspaces are tabs, each holding its own tree. Settings is a view in the same slot as a workspace; first-run onboarding is a right-edge sheet.

Density is set by two heights: row `1.25rem` (20px) and bar `1.375rem` (22px, 24px floor on title bars, status line and fine-pointer targets). Spacing steps are 2, 4, 6, 8, 12, 16 and 24px; 4, 6, 8 and 12 do most of the work.

One-line rows fit by priority using `data-fit` steps: items drop whole, never truncate mid-glyph. Tables are fixed-layout with sticky headers and ellipsis cells.

Under `pointer: coarse`, buttons, menu items and settings inputs rise to 44px high (panel bars keep the 24px floor with a 44px retry control). Below 900px the command line takes its own row and the help sheet and splitters go compact.

Switching workspaces or Settings slides the view 6% sideways over 260ms (`quintOut`), direction following tab order. A switch during a slide cuts over at once; reduced motion makes it instant.

## Elevation & Depth

Flat. There are no shadows, gradients or glow; the base stylesheet resets `border-radius` and `box-shadow` on every element. Depth is tone (`ground` under `panel` under `panel-raised`) and 1px borders. Focus is color: the focused panel's border becomes `amber-dim` and its title bar fills solid accent. Overlays (completion list, menus, sheets) use `panel-raised`, an accent or `rule-strong` border and a z-index (30 listbox, 40 sheet), not a shadow. A theme switch suppresses all transitions for two frames.

### Named Rules
**The Flat Rule.** Hierarchy comes from tone, border and fill. A new surface adds no shadow.

**The Fill Is Focus Rule.** A filled accent title bar means the panel has keyboard focus; a `text`-colored bar is the 700ms flash for a large linked print.

## Shapes

Square. Radius is 0 everywhere. Borders are 1px (`rule` structure, `rule-strong` controls, accent for the active or primary control). The symbol tag in a title bar is a 1px outlined box, dashed when no coin is set. Link-group chips are solid colored squares with a letter. Size bars are 8px-high rectangles.

## Components

### Function bar (panel title bar)
- **Color:** `amber-wash` fill with accent text at rest; solid accent with `on-amber` when focused; `text` fill for the flash. 24px, no radius.
- **Content:** bold mnemonic, title, outlined symbol tag, link chip, controls, then right-aligned status (`LIVE`, `LOADING`, `WARMING UP`, `STALE`, `RECONNECTING`, `ERROR`, `NO COIN`) and split/close actions. Warn status is underlined, error is bold.

### Command line
- **Style:** `ground` well, 1px accent border, bold uppercase accent input, grey placeholder, solid accent GO button. Focus is a 2px `text` outline, 1px offset.
- **Completions:** `panel-raised` listbox, accent border, 20px rows; selected row is accent with `on-amber`.

### Workspace tabs
- 1px `rule` boxes, `text-2` text; hover turns text accent and border `amber-dim`; active is solid accent with bold `on-amber`.

### Menus
- **Style:** `MenuButton` trigger is a 24px (44px coarse) `rule` bordered box. The list is `panel-raised` with a 1px accent border at z 30; items are 24px (44px coarse); the selected item is accent with `on-amber`. Forced-colors uses `Highlight` for the focus ring.

### Notices
- A `role="status"` line on `panel-raised` with a `rule-strong` border and `text` text, 20px line height; empty text hides it.

### Settings and onboarding
- Settings sections use an accent 15px bold heading, 1px bordered inputs and selects on `ground` wells, and a theme gallery of miniatures that preview a theme on focus and apply it on choice. Onboarding is a `panel-raised` sheet with a 1px accent left border, 62ch max text and an accent primary button.

### Toolbars and toggles
- 22px `panel` row with `rule` bottom border. Selects, inputs and toggles are 16px high with `rule-strong` borders on `ground`. Pressed toggle: accent border, `amber-wash` fill, accent text.

### Tables
- Real tables, 20px rows, `text-2` cells, `text` plus bold for the key column, `text-3` sticky headers. Sortable headers are buttons that turn accent when active or hovered. Selected row `amber-wash`; hover `panel-raised`. New rows print with a 1.4s `amber-wash` fade.
- **Size bars (heat tape):** 8px bar whose length encodes USD notional and whose fill is `heat-1` to `heat-6`.

### Status line
- 24px `ground` strip with `rule` top border, 12px `text-2` items; healthy items accent, warnings `text` with an accent underline.

### Charts
- lightweight-charts colors are read at runtime from the same tokens (`panel` background, `rule` grid, `text-3` axis at 11px, 1px accent crosshair). Candles use `up` and `down`. Canvases redraw when the theme revision changes. The liquidation map and price-bucket overlay draw behind and beside the candles as described in Colors.

## Do's and Don'ts

### Do:
- **Do** read colors from the CSS custom properties, never literals; the chart reads the same tokens at runtime.
- **Do** define all 30 tokens and `color-scheme` in any new theme, add it to `themes.ts`, to the light list in `theme-boot.js` if light, and pass `themes.test.ts`.
- **Do** pair `up` and `down` with a sign, word or shape (LONG/SHORT, `+`/`-`, a crossed dot for a down feed).
- **Do** use `on-amber` text on every accent, `text` or link-colored fill.
- **Do** state data conditions in words in the title bar.
- **Do** give every control a keyboard path and a visible 2px `--focus` ring (`on-amber` on filled bars).
- **Do** let one-line rows drop items whole with `data-fit` and `{@attach fit}` instead of truncating.
- **Do** keep fine-pointer targets at least 24px (extended `::after` hit area when the visible control is 16px) and coarse-pointer targets at 44px.
- **Do** respect reduced motion; the base stylesheet collapses animation and transition durations and the tab slide goes instant.

### Don't:
- **Don't** add radius, shadows, gradients, glow or blur to a new surface.
- **Don't** introduce a second typeface or a display size.
- **Don't** use `up` or `down` as accent, status-ok or decoration.
- **Don't** use the accent to mean market direction.
- **Don't** build a sidebar of rounded cards or use pastel chart palettes.
- **Don't** load fonts, scripts or images from external hosts.
- **Don't** let a value or state show as an empty cell; show the warm-up or outage state instead.
- **Don't** paint chart heat bands below the heat floor.

## Theme boot

`terminal/public/theme-boot.js` runs before the stylesheets, reads `theme` from `localStorage['hldl.prefs']`, accepts `^[a-z]{1,24}$`, and sets `data-theme` and the `color-scheme` meta (light for `paper`, `daylight`) so first paint is themed. `src/lib/theme/boot.ts` re-validates against the theme list and falls back to `amber`. A test keeps the boot script's key, id pattern and light list in step with `themes.ts`.
