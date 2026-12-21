# HL-DL-API HTTP API

HL-DL-API by lkntfnd is a self-hosted Hyperliquid data layer. `hldl-server`
serves the HTTP API described here.

- Base URL: `http://<HLDL_BIND>` (default `http://127.0.0.1:8080`)
- Methods: `GET` and `HEAD`, plus `POST`, `PUT`, `PATCH` and `DELETE` under
  `/api/notify/` ([Notification settings](#notification-settings-authenticated)).
  Any other method returns `405`.
- Responses are JSON (`application/json`) unless stated otherwise.
- Times are epoch milliseconds (UTC). USD amounts are floating point.
- Responses are gzip or brotli compressed when the client sends `Accept-Encoding`.

## Contents

- [Running the server](#running-the-server)
- [Authentication](#authentication)
- [Rate limits](#rate-limits)
- [Errors](#errors)
- [Caching](#caching)
- [Common parameters](#common-parameters)
- [Wallet labels and tags](#wallet-labels-and-tags)
- [Persistence](#persistence)
- [Web terminal](#web-terminal)
- [Endpoints](#endpoints)
- [Alerts](#alerts-authenticated)
- [Notification settings](#notification-settings-authenticated)
- [Live stream (SSE)](#live-stream-sse)
- [Metrics](#metrics)

## Running the server

```sh
hldl-server keygen                      # prints a new key (line 1) and its SHA-256 (line 2)
export HLDL_API_KEY_HASHES=<sha256 hex> # only hashes are configured, never keys
hldl-server serve                       # `serve` is the default command
```

`hldl-server hash-key` reads a key from stdin and prints its SHA-256 hex digest.

| Variable | Default | Meaning |
|---|---|---|
| `HLDL_BIND` | `127.0.0.1:8080` | Listen address |
| `HLDL_API_KEY_HASHES` | none | Comma-separated SHA-256 hex digests of valid keys |
| `HLDL_API_KEYS_FILE` | none | File with one digest per line; `#` starts a comment |
| `HLDL_ALLOW_NO_AUTH` | `false` | Start with no keys; every endpoint becomes public (logged as a warning) |
| `HLDL_ALLOW_QUERY_KEY` | `false` | Accept the key in the `api_key` query parameter |
| `HLDL_RATE_PER_MIN` / `HLDL_RATE_BURST` | `3600` / `120` | Per-key limit |
| `HLDL_PUBLIC_RATE_PER_MIN` / `HLDL_PUBLIC_RATE_BURST` | `300` / `60` | Per-IP limit on public routes, web terminal files and unknown paths |
| `HLDL_AUTH_FAIL_PER_MIN` | `10` | Failed authentications per IP per minute before 429 |
| `HLDL_AUTH_FAIL_GLOBAL_PER_MIN` | `600` | Failed authentications per minute across all clients before 429 |
| `HLDL_API_IP_RATE_PER_MIN` / `HLDL_API_IP_RATE_BURST` | `12000` / `1000` | Per-IP limit on authenticated routes, with or without a key |
| `HLDL_UPSTREAM_SHARE_PER_KEY` | `0.5` | Share of the proxy upstream budget one key may spend per minute (0 < x <= 1) |
| `HLDL_WHALE_POLL_SHARE` | `0.25` | Share of `HLDL_HL_WEIGHT_PER_MIN` reserved for whale position polling (0..=1) |
| `HLDL_TRUST_PROXY` | `false` | Use `X-Forwarded-For` when the TCP peer is a trusted proxy |
| `HLDL_TRUSTED_PROXIES` | `127.0.0.1/32,::1/128` | Comma-separated CIDRs of reverse proxies whose `X-Forwarded-For` is believed |
| `HLDL_MAX_CONNECTIONS` | `4096` | Open TCP connections; further connections are closed at once |
| `HLDL_CORS_ORIGINS` | none | Comma-separated origins (`https://app.example`) or `*`. Unset: no CORS headers |
| `HLDL_WATCHLIST` | none | Comma-separated addresses that are always tracked |
| `HLDL_WHALE_USD` | `25000` | Whale trade threshold |
| `HLDL_LARGE_TRADE_USD` | `100000` | Large trade threshold |
| `HLDL_POLY_MIN_USD` | `1000` | Polymarket whale fill threshold |
| `HLDL_BINANCE`, `HLDL_BYBIT`, `HLDL_OKX`, `HLDL_POLYMARKET` | `true` | Source toggles |
| `HLDL_HLP` | `true` | Poll the HLP strategy vaults (`/api/hlp/*`) |
| `HLDL_SMART_MONEY` | `true` | Poll the Hyperliquid leaderboard and track smart and dumb wallets (`/api/smart_money/*`) |
| `HLDL_SMART_TOP_N` | `100` | Wallets per cohort (smart and dumb) taken from the leaderboard (1..=500) |
| `HLDL_FUNDING` | `true` | Poll cross-venue predicted funding (`predicted` in `/api/funding*`) |
| `HLDL_HIP3_POSITIONS` | `true` | Also poll HIP-3 dex positions of tracked wallets |
| `HLDL_NEWS` | `true` | Poll RSS and Atom news feeds (`/api/news`) |
| `HLDL_NEWS_FEEDS` | built-in list | `name\|category\|url` entries separated by `;`, replacing the defaults (see [News and X posts](#news-and-x-posts)). Category is `crypto` or `markets`; URLs must be https; at most 32 feeds |
| `HLDL_X_BEARER_TOKEN` | none | X API v2 app bearer token. Unset or empty: the X feed is off and `/api/x/posts` reports `no_token`. Never logged |
| `HLDL_X_QUERY` | crypto and stock-market terms | X recent-search query, at most 512 characters |
| `HLDL_X_POLL_MINS` | `30` | Minutes between X searches (5..=60). Each search returns at most 25 posts, and X bills per post read |
| `HLDL_LABELS_FILE` | none | File of `0xaddress,label` lines naming wallets (see [Wallet labels and tags](#wallet-labels-and-tags)) |
| `HLDL_METRICS` | `false` | Serve Prometheus metrics on `/metrics` (authenticated, see [Metrics](#metrics)) |
| `HLDL_DATA_DIR` | none | Directory for state snapshots (see [Persistence](#persistence)). Unset or empty: no persistence, history is in memory only |
| `HLDL_SNAPSHOT_SECS` | `60` | Seconds between snapshots (10..=3600). Used only with `HLDL_DATA_DIR` |
| `HLDL_ALERTS_FILE` | none | TOML file of alert rules and channels (see [Alerts](#alerts-authenticated)). Unset or empty: alerts are off. An invalid file stops the server at startup |
| `HLDL_TERMINAL_DIR` | none | Directory of the built web terminal, served at `/` (see [Web terminal](#web-terminal)). Unset or empty: `/` is a JSON 404 |
| `HLDL_HL_WEIGHT_PER_MIN` | `800` | Hyperliquid REST weight this server may spend per minute (1..=1200) |
| `HLDL_MAX_STREAMS_PER_KEY` / `HLDL_MAX_STREAMS` | `4` / `512` | SSE stream caps |
| `HLDL_MAX_CONCURRENCY` | `1024` | Requests in flight before `503 overloaded` |
| `HLDL_LOG_FORMAT` | `pretty` | `pretty` or `json` |
| `RUST_LOG` | `info` | Log filter |

Every variable also exists as a flag (`HLDL_RATE_PER_MIN` is `--rate-per-min`).
Invalid values stop the server at startup with a message naming the variable.
A `.env` file in the working directory is loaded when present.

## Authentication

Every endpoint except `/health` and `/api/poly/health` needs an API key.

| How | Example |
|---|---|
| Header (preferred) | `X-API-Key: hldl_...` |
| Bearer token | `Authorization: Bearer hldl_...` |
| Query parameter (only with `HLDL_ALLOW_QUERY_KEY=true`) | `?api_key=hldl_...` |

```sh
curl -H "X-API-Key: $HLDL_KEY" http://127.0.0.1:8080/api/trades.json
```

- The server stores only SHA-256 digests. A presented key is hashed and compared
  in constant time against every configured digest.
- Keys longer than 256 bytes are rejected without hashing.
- The presented key is checked first, so a valid key is accepted from any
  client whatever its failure count.
- Failed attempts are counted per client IP. Past `HLDL_AUTH_FAIL_PER_MIN`
  failures per minute, further wrong keys from that IP get
  `429 auth_rate_limited` with `Retry-After` instead of `401`. Everyone's wrong
  keys get the same answer once `HLDL_AUTH_FAIL_GLOBAL_PER_MIN` failures per
  minute are reached across all clients.
- A request to an authenticated route without any key counts against the public
  per-IP limit (see [Rate limits](#rate-limits)) and gets `429 rate_limited`
  beyond it.
- Keys whose digests are listed in `HLDL_ADMIN_KEY_HASHES` (same format as
  `HLDL_API_KEY_HASHES`) are admin keys. An admin key is also a normal key. Only
  admin keys may change [notification settings](#notification-settings-authenticated);
  the check uses the same constant-time comparison.
- Query keys can leak into proxy and browser logs. The server never logs query
  strings: request logs carry the matched route only. `X-API-Key` and
  `Authorization` are marked sensitive and never logged.

## Rate limits

| Scope | Key | Default |
|---|---|---|
| Authenticated routes | SHA-256 of the API key | 3600/min, burst 120 |
| Authenticated routes | Client IP | 12000/min, burst 1000 |
| Authenticated routes without a key | Client IP | 300/min, burst 60 (shared with public routes) |
| Public routes, web terminal files and unknown paths | Client IP | 300/min, burst 60 |
| Failed authentication | Client IP | 10/min |
| Failed authentication | server | 600/min |
| Upstream (Hyperliquid) weight | SHA-256 of the API key | 50% of the proxy budget per minute (`HLDL_UPSTREAM_SHARE_PER_KEY`) |
| SSE streams | API key / server | 4 per key, 512 total |
| Requests in flight | server | 1024 |
| TCP connections | server | 4096 |

Client IP is the TCP peer. With `HLDL_TRUST_PROXY=true` and a peer inside
`HLDL_TRUSTED_PROXIES`, it is the rightmost `X-Forwarded-For` entry that is not
itself a trusted proxy; `X-Forwarded-For` from any other peer is ignored. IPv6
clients are grouped by /56 for every per-IP limit.

A limited request gets `429` with a `Retry-After` header in seconds. Too many
requests in flight gives `503 overloaded` with `Retry-After: 1`. A connection
beyond `HLDL_MAX_CONNECTIONS` is closed without a response.

Other limits:

- Request bodies over 16 KiB are refused (`413`).
- A request that produces no response headers within 30 s gets `504 timeout`.
  Streams are not cut once open.
- HTTP/1 clients must send complete request headers within 10 s. An idle
  keep-alive connection is closed after 10 s.
- HTTP/2 connections are pinged every 20 s and closed if the peer does not
  answer within 10 s.
- On shutdown the server stops accepting and lets requests in flight finish for
  up to 10 s, then closes the remaining connections (see
  [Persistence](#persistence) for the full sequence).

### Upstream budget

Proxy endpoints (order book, candles, funding history, wallet data, fills,
flow) spend the Hyperliquid REST weight of this server.
`HLDL_HL_WEIGHT_PER_MIN` (default 800) is split into:

| Share | Default |
|---|---|
| Whale polling (`HLDL_WHALE_POLL_SHARE`) | a quarter |
| Market contexts | a quarter |
| Proxy budget | the rest: 400/min |

Each API key may spend `HLDL_UPSTREAM_SHARE_PER_KEY` of the proxy budget per
minute. A request may start while the key's balance covers its first upstream
call. What it actually spent is deducted afterwards, and the key then waits
(`429 key_upstream_quota` with `Retry-After`) until the balance recovers.
Cached responses cost nothing.

Weights: `l2Book` and `clearinghouseState` 2; open orders, candles, fills and
funding history 20, plus 1 per 60 candles, per 20 fills or per 20 funding rows
returned. A full fills page (2000 fills) costs 120.

## Errors

Every error body has the same shape:

```json
{"error": "unknown coin", "code": "unknown_coin"}
```

| Status | Code | Meaning |
|---|---|---|
| 400 | `invalid_address` | Address is not `0x` + 40 hex characters |
| 400 | `invalid_window` | Window label not recognized |
| 400 | `window_not_allowed` | Window exists but this endpoint does not offer it (message lists the allowed set) |
| 400 | `invalid_coin` | Coin does not match `^[A-Za-z0-9]{1,20}(:[A-Za-z0-9]{1,20})?$` |
| 400 | `invalid_dex` | Dex is not 1-20 letters or digits |
| 400 | `invalid_interval` | Candle interval not in the Hyperliquid list |
| 400 | `invalid_time_range` | `start_time`/`end_time` invalid or `start_time >= end_time` |
| 400 | `invalid_param` | A parameter is out of its range (for example `hours=0`), not finite, missing where required (`symbols`), names too many coins, or is not one of its allowed names (`market`, `kind`, `tag`, `side`, `sort`, `by`); the message names the parameter and the allowed values |
| 400 | `time_range_too_large` | `/api/funding/history` range longer than 30 days |
| 400 | `invalid_query` | Query string could not be parsed (for example `limit=abc`) |
| 400 | `invalid_path` | Path parameter could not be decoded |
| 400 | `window_required` | `/flow` called without `minutes` or `since_ms` |
| 400 | `invalid_topic` | Unknown stream topic |
| 401 | `missing_api_key` | No key presented |
| 401 | `invalid_api_key` | Key not recognized |
| 401 | `query_key_disabled` | Key sent in the query string while query keys are disabled |
| 403 | `admin_required` | A notification write with a key that is not in `HLDL_ADMIN_KEY_HASHES` |
| 404 | `not_found` | No such endpoint, or no price alert with this id |
| 404 | `unknown_coin` | Coin is well formed but unknown to the server |
| 404 | `unknown_dex` | Dex is well formed but unknown to the server |
| 404 | `no_price` | The coin is known but no mid or mark price is held yet |
| 405 | `method_not_allowed` | Method other than GET or HEAD outside `/api/notify/` (`Allow: GET, HEAD`) |
| 409 | `persistence_required` | A notification write without `HLDL_DATA_DIR`, or while `notify.json` could not be loaded at startup |
| 409 | `not_configured` | A test message to a channel that is not set up |
| 409 | `limit_reached` | A new price alert while 200 exist |
| 409 | `telegram_webhook_active` | Telegram discovery for a bot that has a webhook set |
| 409 | `telegram_conflict` | Telegram discovery while another program reads the bot's updates |
| 422 | `fills_window_too_large` | The window holds more fills than one request may read within the upstream budget; use a narrower window |
| 429 | `rate_limited` | Per-key or per-IP limit reached |
| 429 | `auth_rate_limited` | Too many failed authentications from this IP |
| 429 | `too_many_streams` | Stream cap reached |
| 429 | `key_upstream_quota` | This key has used its share of the upstream budget (`Retry-After`) |
| 500 | `internal_error` | Server bug; details are only in the server log |
| 500 | `store_write_failed` | `notify.json` could not be written; the settings are unchanged |
| 502 | `upstream_error` | Upstream request failed |
| 503 | `upstream_busy` | Shared Hyperliquid request budget is spent (`Retry-After`) |
| 503 | `overloaded` | Too many requests in flight (`Retry-After`) |
| 504 | `upstream_timeout` | Upstream did not answer in time |
| 504 | `timeout` | Request took longer than 30 s |

Upstream response bodies, URLs and internal error text are never returned.

Every response carries `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`,
`Referrer-Policy: no-referrer`,
`Content-Security-Policy: default-src 'none'; frame-ancestors 'none'` and
`Cache-Control: no-store`. Web terminal files are the exception for caching, and
its `index.html` for the policy (see [Web terminal](#web-terminal)).

## Caching

Hyperliquid limits REST weight per IP, and this server spends that budget on
its own polling and on proxied requests. Proxy responses are cached, and
concurrent identical requests share one upstream call.

| Data | TTL |
|---|---|
| Order book | 1 s |
| Clearinghouse state, open orders, account snapshot, fills | 2 s |
| Candles | 10 s |
| Funding history | 60 s |
| Views computed from the in-memory store | 1 s |

Cache keys contain only validated parameters:

- Free-form numbers (`min_usd`, `limit`, `max_distance_pct`, `min_distance_pct`)
  and list filters (`coins`, `kind`, `tag`, `side`) are applied after the cache,
  so they cannot multiply cache entries or store scans.
- Bounded integers (`hours`) and enumerations (`window`, `market`, `sort`,
  `by`) may be part of a key.
- Candle and bar `start_time` is rounded down and `end_time` up to the interval
  boundary, and funding-history times to the hour, before the cache key and any
  upstream request are built.
- `/api/hlp/deltas` rounds `hours` up to one of six values.
- `/api/position_snapshots` and `/api/positions/changes.json` cache one list and
  apply `hours` after the cache.
- `/api/liquidation_levels` rounds `band_pct` to a multiple of 0.05 and
  `range_pct` to a whole number.

Labels and tags are looked up when a view is built, so a changed label shows
within 1 s. Upstream failures are remembered for 1 s per cache key, so retries
inside that second get the same error without a new upstream call.

Every cache is bounded by an estimated byte weight. Together they hold at most
about 380 MiB, whatever the configuration (the cache library's per-entry
bookkeeping comes on top):

| Cache | Budget |
|---|---|
| Liquidation snapshots (lists, stats, totals) | 128 MiB |
| Wallet fills | 48 MiB |
| Near-liquidation snapshots | 40 MiB |
| Computed views (JSON bodies) | 24 MiB |
| Trade lists, buyers | 24 MiB |
| Position changes | 24 MiB |
| Polymarket fills | 16 MiB |
| Account and open-order proxies | 16 MiB |
| Candles | 16 MiB |
| Position lists, bars, list rows, funding history, order books | 8 MiB each |
| Remembered upstream failures | 4 MiB |

A full near-liquidation ring (300 000 snapshots) and a full liquidation ring
(1 000 000 events) each fit their cache, so the largest views are computed at
most once per second.

## Common parameters

| Parameter | Format |
|---|---|
| `{address}` | `0x` + 40 hex characters, any case |
| `{coin}`, `coin=` | `BTC`, `kPEPE`, or HIP-3 `dex:TICKER` (`xyz:TSLA`). Must be known to the server (seen in mids or market contexts). Exact match first, then upper-cased ticker with lower-cased dex (`btc` finds `BTC`) |
| `{window}` | One of `5m 10m 15m 1h 2h 3h 4h 12h 24h 1d 2d 7d` (`1d` = `24h`), restricted per endpoint |
| `limit` | Integer. Values below 1 become 1, values above the endpoint maximum become the maximum |
| `hours` | Integer in the endpoint's range; outside it is `400 invalid_param` |
| `market` | `all` (default), `crypto` (main-dex coins) or `hip3` (coins with a `dex:` prefix) |
| `symbols=`, `coins=` | Comma-separated coins, at most 20, each validated like `coin` |

Window sets:

| Set | Windows | Used by |
|---|---|---|
| Liquidations | `10m 1h 4h 12h 24h 2d 7d` | liquidation lists and stats |
| Imbalance | `5m 15m 1h 4h 24h` | `/api/imbalance`, `/api/cvd`, `/api/orderflow.json`, `/api/open_interest/changes.json`, `/api/movers.json` |
| Totals | `5m 15m 1h 2h 3h 4h` | `/api/all_liquidations/totals.json` |

## Wallet labels and tags

Every object that names a wallet carries `label` and `tags`:

- `label`: the operator's name for the wallet from `HLDL_LABELS_FILE`, or `null`.
- `tags`: why the wallet is tracked, a list from `whale` (seen in whale-sized
  trades), `watchlist` (`HLDL_WATCHLIST`), `smart` and `dumb` (top and bottom of
  the leaderboard), `hlp` and `liquidator`. Empty when the wallet is not tracked.

Objects with one wallet (positions, position changes, snapshots, smart-money
rows, HLP strategies, whale wallets) use `label` and `tags`. A liquidation has
them only when `user` is known. A trade has `buyer_label`, `buyer_tags`,
`seller_label` and `seller_tags`, each present only when that address is known.
Server-sent events carry the plain objects, without labels or tags.

`HLDL_LABELS_FILE` holds one `0xaddress,label` per line. Blank lines and lines
starting with `#` are skipped; whitespace around both fields is trimmed.
Unicode format characters (invisible characters and bidirectional overrides
such as U+200B-U+200F, U+202A-U+202E, U+2066-U+2069 and U+FEFF) are removed
from a label so it cannot disguise or reverse an address. What remains must be
1-64 characters with no control characters. A repeated address keeps
its last label. At most 100 000 labels and 8 MiB. The path must be a regular
file (not a FIFO, device or directory), and a read that takes longer than 10 s
is abandoned. An invalid file stops the server at startup with the line number
(never the line).

A separate task checks the file every 60 s and reloads it when its
modification time or size changes. If the new content is invalid or the read
times out, the server logs it and keeps the old labels. Replace the file by
atomic rename (write a temporary file in the same directory, then `mv` it over
the old one) so a reload never sees a half-written file.

Control and format characters are removed from leaderboard display names and
HLP vault names from Hyperliquid in the same way.

```
# desk wallets
0x0123456789abcdef0123456789abcdef01234567,Desk One
0x89abcdef0123456789abcdef0123456789abcdef, Market Maker B
```

## Persistence

With `HLDL_DATA_DIR` set, the server writes its history to disk and reads it
back at startup, so a restart or deploy keeps it. Without it, nothing is
written and every start begins with empty history.

| Item | Behaviour |
|---|---|
| File | `<HLDL_DATA_DIR>/state.json.gz`: gzip (level 1) of one JSON document `{"format": "hldl-state", "version": 1, "created": <epoch ms>, "state": {...}}` |
| Directory | Created with mode 0700 when missing. Files are written with mode 0600 |
| Schedule | One snapshot every `HLDL_SNAPSHOT_SECS` (default 60), and a final one at shutdown (bounded to 20 s) |
| Write | The snapshot goes to `state.json.gz.tmp`, is synced, the current file is renamed to `state.json.gz.prev`, the temporary file is renamed to `state.json.gz`, and the directory is synced. A crash at any point leaves a complete file |
| Guard | The writer renames to `.prev` only a `state.json.gz` that this run read at startup or wrote itself (same device, inode, size and modification time). A state file that appears or changes behind the server's back is left in place and the snapshot fails (`last_error` says so) |
| Restore | At startup, before any feed writes. Records past their retention window, stamped in the future (more than 5 minutes after start) or invalid are skipped, as are records over a store's cap: at most 1,000 smart and 1,000 dumb ranked wallets, 1,000 Polymarket leaders, and no wallet beyond the whale registry cap (pinned ones included; the watchlist comes from the configuration) |
| Fallback | If `state.json.gz` is missing, unreadable or rejected, `state.json.gz.prev` is restored |
| Size | About 100 MiB gzipped when every store is at its default cap, and about 1.5 s per snapshot on a fast machine. A snapshot copies the store while it writes, so memory rises briefly |

Saved: liquidations (and the newest Hyperliquid liquidation), whale and large
trades, order-flow buckets, 1-minute bars, open-interest history, the whale
registry, position changes, near-liquidation snapshots, HLP delta history and
flips, smart-money rankings and history, Polymarket whale fills and leaders.

Not saved, because it is re-polled or rebuilt within minutes: raw recent
trades, mids, asset contexts, current positions, HLP strategies, predicted
funding, wallet labels, feed health, and the alert engine's cooldowns and
recent alerts.

Limits and rejected files:

| Condition | Result |
|---|---|
| File over 512 MiB compressed, or over 1 GiB decompressed | Rejected unread or mid-read; renamed to `state.json.gz.rejected-<epoch ms>` |
| Not a regular file (FIFO, socket, device, directory, symlink) | Rejected without being opened; renamed to `state.json.gz.rejected-<epoch ms>` |
| `format` not `hldl-state`, or `version` newer than 1 | Rejected; renamed to `state.json.gz.rejected-<epoch ms>` |
| Not valid gzip or JSON | Renamed to `state.json.gz.corrupt-<epoch ms>` |
| Directory or file cannot be read (permissions, owner, I/O error), or a rejected file cannot be renamed | Left in place. The server starts empty, logs the error and runs with snapshots off: `persistence.enabled` is `false` and `last_error` says why. Fix the file or directory and restart |

After a rejected or corrupt file the server restores `.prev` if it is usable,
otherwise it starts empty. If `.prev` cannot be read either, snapshots are
off as above, so neither file is overwritten. A problem with the state file
never stops the server. The server does not remove renamed files; inspect or
delete them yourself. A failed snapshot is logged, counted in
`persistence.failures` on [`/api/status.json`](#get-apistatusjson) and retried
at the next interval.

Shutdown: on SIGTERM or Ctrl-C the server stops accepting requests and gives
connections and tasks (feeds, alerts) up to 10 s to finish (11 s for
connections). The final snapshot starts after they have stopped, so it holds
their last events. It is bounded to 20 s, and the process waits up to 25 s for
it. The worst case is about 36 s, so set the service stop timeout above that.
The shipped unit uses `TimeoutStopSec=45` and the Compose file
`stop_grace_period: 45s`.

## Web terminal

With `HLDL_TERMINAL_DIR` set, the server serves the built web terminal (the
`terminal/dist` output) at `/`. The directory must exist and contain
`index.html`, or the server exits at startup with code 2. Unset or empty, `/`
stays a JSON 404.

Every route above keeps priority. Paths whose first segment is `api`, `health`
or `metrics` never reach the terminal, so an unknown `/api/...` path is still a
JSON 404.

| Request | Response |
|---|---|
| `/`, `/index.html`, or a path whose last segment has no `.` (client routes such as `/workspace/foo`) | `index.html`, 200 |
| `/assets/<file>` | The file, or a JSON 404 |
| Any other path with an extension (fonts, favicon) | The file, or a JSON 404 |
| A path segment starting with `.` (dotfiles, `..`), also percent-encoded | JSON 404 |
| A method other than GET or HEAD | `405 method_not_allowed` |

| File | `Cache-Control` |
|---|---|
| `index.html` | `no-cache` (revalidated with `If-Modified-Since` on each load) |
| `/assets/*` (content-hashed names) | `public, max-age=31536000, immutable` |
| Other files | `public, max-age=3600` |

`index.html` carries this policy in place of the API one:

```
default-src 'self'; script-src 'self'; style-src 'self'; style-src-attr 'unsafe-inline';
img-src 'self' data:; font-src 'self'; connect-src 'self'; object-src 'none';
base-uri 'none'; form-action 'none'; frame-ancestors 'none'
```

It also carries `Permissions-Policy: camera=(), microphone=(), geolocation=(),
payment=(), usb=()`. `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer` and
`X-Content-Type-Options: nosniff` apply as on every response. Other files keep
the API policy `default-src 'none'`.

When the client accepts it, a `.br` or `.gz` file next to the requested one is
sent instead, with `Content-Encoding` and `Vary: accept-encoding`. Files
without one may be compressed on the fly, as JSON responses are.

The terminal files are public: no API key is needed to load them. The `/api`
calls the terminal makes still need a key. They count against the
public per-IP limit (300/min, burst 60). A cold page load is about 10
requests, and a reload is one or two because assets are cached.

The server follows symbolic links inside the directory, including links that
point outside it. Point `HLDL_TERMINAL_DIR` only at a directory that root owns
and the service user cannot write.

## Endpoints

### Health (public)

#### `GET /health`

`status` is `degraded` when any registered feed is disconnected or has been
silent longer than its cadence allows (a feed that has never sent a message
gets the same limit as grace after startup):

| Feed | Silence limit |
|---|---|
| `hyperliquid_trades`, `hyperliquid_mids` and any other feed | 60 s |
| `hyperliquid_ctx`, `hyperliquid_whales`, `hyperliquid_hlp`, `hyperliquid_funding`, `polymarket` | 5 min |
| `hyperliquid_leaderboard` | 45 min |
| `news_<name>` (one per news feed, the name lower-cased with other characters as `_`) | 30 min |
| `x_search` (only with `HLDL_X_BEARER_TOKEN`) | 3 h |
| `binance_liquidations`, `bybit_liquidations`, `okx_liquidations` | none: quiet markets are normal, only the connection counts |

Only these three fields are public. Feed error text, the version and the
upstream budget are on `/api/status.json`.

```json
{
  "status": "ok",
  "uptime_secs": 3605,
  "feeds": [
    {"name": "hyperliquid_trades", "connected": true, "last_message": 1765890000000,
     "messages": 182734, "reconnects": 1, "errors": 0}
  ]
}
```

#### `GET /api/poly/health`

Polymarket feeds only. `status` is `ok`, `degraded` or `disabled`.

```json
{"status": "ok", "feeds": [...], "whale_trades": 1204, "leaders": 100}
```

### OpenAPI (public)

#### `GET /api/openapi.json`

The OpenAPI 3.1 description of this API (`docs/openapi.json` in the
repository, compiled into the binary). No key is needed; the route is under
the public per-IP rate limit. Generate clients from it or open it in any
OpenAPI tool.

| Header | Value |
|---|---|
| `Content-Encoding` | `gzip` when the request's `Accept-Encoding` allows gzip (compressed once, at first use); otherwise the plain JSON. No other encoding is applied |
| `ETag` | Strong: `"<first 32 hex of the SHA-256 of the JSON>"`, with `-gzip` before the closing quote for the gzipped body |
| `Cache-Control` | `public, max-age=3600` (every other route sends `no-store`) |
| `Vary` | `accept-encoding` |

A request with a matching `If-None-Match` (or `*`) gets `304 Not Modified`
with no body.

```bash
curl -s http://127.0.0.1:8080/api/openapi.json
```

### Status (authenticated)

#### `GET /api/status.json`

`/health` plus build and budget details. `feeds` includes each feed's sanitized
`last_error`. `hl_budget_remaining` is the proxy budget left now;
`hl_budget_per_min` its refill rate.

`persistence` reports the state snapshots (see [Persistence](#persistence)):

| Field | Meaning |
|---|---|
| `enabled` | `true` when `HLDL_DATA_DIR` is set and snapshots run; `false` with `last_error` set when the state file could not be read at startup (snapshots are then off so it is not replaced) |
| `last_snapshot` | `null` until the first snapshot of this run, then `time` (the `created` stamp, epoch ms), `bytes` (compressed size), `duration_ms` (export, serialization, compression and write), `export_ms` (time spent copying the store) and `items` (records written) |
| `snapshots` | Snapshots completed in this run |
| `failures` | Snapshots that failed in this run |
| `last_error` | Short reason of the latest failure (an error kind such as `permission denied`, never a path), or why snapshots are off, or `null` |

With persistence off: `{"enabled": false, "last_snapshot": null, "snapshots": 0, "failures": 0, "last_error": null}`.

`notify` reports the notification settings file (see
[Notification settings](#notification-settings-authenticated)):

| Field | Meaning |
|---|---|
| `enabled` | `true` when `HLDL_DATA_DIR` is set |
| `store` | `missing` (no `notify.json` yet), `ok`, `error` (unreadable or invalid at startup; left untouched, writes refused), or `null` when disabled |
| `error` | Why the file was not loaded, naming a field or position, never a value; otherwise `null` |
| `telegram`, `discord` | Whether each channel is configured |
| `rules` | Number of rule templates |

```json
{
  "status": "ok",
  "version": "0.1.0",
  "uptime_secs": 3605,
  "feeds": [
    {"name": "polymarket", "connected": true, "last_message": 1765890000000,
     "messages": 812, "reconnects": 0, "errors": 1, "last_error": "upstream returned HTTP 429"}
  ],
  "hl_budget_remaining": 96,
  "hl_budget_per_min": 200,
  "open_streams": 2,
  "persistence": {
    "enabled": true,
    "last_snapshot": {"time": 1765889990000, "bytes": 48213344, "duration_ms": 1310,
                      "export_ms": 240, "items": 2914007},
    "snapshots": 59,
    "failures": 0,
    "last_error": null
  },
  "notify": {"enabled": true, "store": "ok", "error": null,
             "telegram": true, "discord": false, "rules": 2}
}
```

### Liquidations

#### `GET /api/liquidations/{window}.json`

Hyperliquid liquidations in the window. Windows: liquidation set.
Same response for `/api/all_liquidations/{window}.json` (all venues),
`/api/binance_liquidations/{window}.json`, `/api/bybit_liquidations/{window}.json`
and `/api/okx_liquidations/{window}.json`.

| Query | Default | Range |
|---|---|---|
| `coin` | all | known coin |
| `min_usd` | `0` | finite, negative becomes 0 |
| `limit` | `500` | 1..=5000 |

`count` and the USD totals cover every match in the window; `data` holds at most
`limit` events, newest first, and `truncated` says whether some were left out.
`side` is the side of the position that was closed. Events with a known `user`
carry `label` and `tags`.

```json
{
  "window": "1h",
  "exchange": "hyperliquid",
  "count": 2,
  "total_usd": 150000.0,
  "long_usd": 100000.0,
  "short_usd": 50000.0,
  "long_count": 1,
  "short_count": 1,
  "truncated": false,
  "data": [
    {"exchange": "hyperliquid", "coin": "BTC", "side": "long", "px": 100000.0,
     "sz": 1.0, "notional": 100000.0, "time": 1765890000000,
     "user": "0x0123456789abcdef0123456789abcdef01234567",
     "label": null, "tags": ["whale"]}
  ],
  "updated": 1765890120000
}
```

#### `GET /api/liquidations/stats.json` and `GET /api/all_liquidations/stats.json`

For every window in the liquidation set: totals, a breakdown per exchange
(only `hyperliquid` on the first path) and the top 20 coins by USD.

```json
{
  "exchange": "all",
  "windows": {
    "10m": {
      "count": 2, "total_usd": 300000.0,
      "long_count": 1, "long_usd": 100000.0,
      "short_count": 1, "short_usd": 200000.0,
      "by_exchange": {
        "hyperliquid": {"count": 1, "total_usd": 100000.0, "long_count": 1, "long_usd": 100000.0, "short_count": 0, "short_usd": 0.0},
        "binance": {"count": 1, "total_usd": 200000.0, "long_count": 0, "long_usd": 0.0, "short_count": 1, "short_usd": 200000.0},
        "bybit": {...}, "okx": {...}
      },
      "top_coins": [
        {"coin": "BTC", "count": 2, "total_usd": 300000.0, "long_count": 1, "long_usd": 100000.0, "short_count": 1, "short_usd": 200000.0}
      ]
    },
    "1h": {...}, "4h": {...}, "12h": {...}, "24h": {...}, "2d": {...}, "7d": {...}
  },
  "updated": 1765890120000
}
```

#### `GET /api/all_liquidations/totals.json`

Rolling totals for the totals set, with the long/short split per exchange.

```json
{
  "windows": {
    "5m": {
      "count": 2, "total_usd": 300000.0,
      "long_count": 1, "long_usd": 100000.0, "short_count": 1, "short_usd": 200000.0,
      "by_exchange": {"hyperliquid": {...}, "binance": {...}, "bybit": {...}, "okx": {...}}
    },
    "15m": {...}, "1h": {...}, "2h": {...}, "3h": {...}, "4h": {...}
  },
  "updated": 1765890120000
}
```

### Trades and whales

#### `GET /api/trades.json`

Latest Hyperliquid trades (recent retention is 15 minutes). Query: `coin`,
`limit` (default 500, max 5000).

```json
{
  "count": 500,
  "data": [
    {"coin": "BTC", "side": "buy", "px": 100000.0, "sz": 0.3, "notional": 30000.0,
     "time": 1765890000000, "tid": 123456789,
     "buyer": "0x...", "seller": "0x...",
     "buyer_label": "Desk One", "buyer_tags": ["whale", "watchlist"],
     "seller_label": null, "seller_tags": []}
  ],
  "updated": 1765890000500
}
```

#### `GET /api/large_trades.json`

Trades at or above `HLDL_LARGE_TRADE_USD` (24 h retention). Same shape and query as above.

#### `GET /api/whales.json`

Trades at or above `HLDL_WHALE_USD` (24 h retention). Same shape and query as above.

#### `GET /api/whale_addresses.txt`

`text/plain; charset=utf-8`: one whale address per line, highest observed
whale volume first.

```
0x0123456789abcdef0123456789abcdef01234567
0x89abcdef0123456789abcdef0123456789abcdef
```

#### `GET /api/whales/wallets.json`

The whale registry, by `volume_usd` descending. Wallets tagged `watchlist`,
`smart`, `dumb`, `hlp` or `liquidator` are `pinned` (never evicted).

```json
{
  "count": 2,
  "data": [
    {"address": "0x...", "first_seen": 1765800000000, "last_seen": 1765890000000,
     "volume_usd": 4500000.0, "trades": 37, "pinned": false, "tags": ["whale"],
     "last_polled": 1765889990000, "label": null}
  ],
  "updated": 1765890000500
}
```

#### `GET /api/buyers.json`

Taker buys (`side: "buy"`) from the whale and large-trade stores (24 h
retention; the newest 50 000 are considered), each trade once, with the
largest buyers.

| Query | Default | Range |
|---|---|---|
| `min_usd` | `5000` | finite, negative becomes 0; applies to each trade |
| `coins` | all | up to 20 known coins, comma-separated |
| `limit` | `200` | 1..=5000 trades in `data` |

`count` and `total_usd` cover every matching trade; `by_buyer` aggregates them
per buyer address (largest `buy_usd` first, at most 50).

```json
{
  "min_usd": 5000.0,
  "coins": ["BTC"],
  "count": 2,
  "total_usd": 180000.0,
  "truncated": false,
  "by_buyer": [
    {"address": "0x...", "label": "Desk One", "tags": ["whale"], "buy_usd": 150000.0,
     "trades": 1, "last_time": 1765890000000}
  ],
  "data": [{"coin": "BTC", "side": "buy", "px": 100000.0, "sz": 1.5, "notional": 150000.0,
            "time": 1765890000000, "tid": 2, "buyer": "0x...", "seller": "0x...",
            "buyer_label": "Desk One", "buyer_tags": ["whale"], "seller_label": null, "seller_tags": ["whale"]}],
  "updated": 1765890000500
}
```

### Order flow

#### `GET /api/orderflow.json`

Flow summaries for every imbalance window. `imbalance = net_usd / (buy_usd + sell_usd)`
in `[-1, 1]`. `coins` is sorted by volume.

```json
{
  "windows": {
    "5m": {
      "window": "5m",
      "total": {"coin": "ALL", "buy_usd": 1.2e7, "sell_usd": 1.0e7, "buy_count": 5400,
                "sell_count": 5100, "net_usd": 2.0e6, "imbalance": 0.0909},
      "coins": [{"coin": "BTC", ...}]
    },
    "15m": {...}, "1h": {...}, "4h": {...}, "24h": {...}
  },
  "updated": 1765890000500
}
```

#### `GET /api/imbalance/{window}.json`

One flow summary (the object under a window above). Windows: imbalance set.

#### `GET /api/cvd/{coin}?window=1h`

Per-minute cumulative volume delta, oldest first. `window`: imbalance set, default `1h`.

```json
{
  "coin": "BTC",
  "window": "1h",
  "points": [{"time": 1765886400000, "delta": 120000.0, "cvd": 120000.0}],
  "updated": 1765890000500
}
```

#### `GET /api/volume_profile/{coin}?window=1h&buckets=50`

Price buckets (volume profile): buy and sell USD of every Hyperliquid trade the
server ingested, by price. `window`: `15m`, `1h` (default), `4h` or `24h`.
`buckets`: 10..=200, default 50. Rows are price ascending, `price` is the low
edge of the bucket, and there are exactly `buckets` rows when the window holds
trades (none, with `bucket_size` 0, when it does not). `mark` is the mark price,
or the mid when no mark is known. `covered_from` is the time (ms) of the oldest
trade in the window, never before the window start, or `null` when the window
holds no trades. The profile starts empty when the server starts, so a
`covered_from` later than the window start means the window is only partly
covered: a `4h` window 7 minutes after a restart holds 7 minutes of trades.

```json
{
  "coin": "BTC",
  "window": "1h",
  "mark": 100012.0,
  "bucket_size": 12.5,
  "covered_from": 1765886400000,
  "rows": [
    {"price": 99800.0, "buy_usd": 1250000.0, "sell_usd": 980000.0},
    {"price": 99812.5, "buy_usd": 640000.0, "sell_usd": 1120000.0}
  ]
}
```

How it is built:

- Each trade adds its notional to a 1 basis point price cell of a 5-minute
  slice. Slices are kept for 24 h. The window start is rounded down to a slice,
  so `15m` covers 15 to 20 minutes.
- The window's price range is split into `buckets` equal rows. A cell that
  spans rows is split between them by overlap, so a narrow range asked for in
  many rows shows an even spread rather than gaps.
- Memory is capped. A slice holds at most 64 cells; past that its cells merge
  pairwise (2 bp, then 4 bp), which keeps every dollar but coarsens the prices.
  At most 1,000,000 cells and 1,024 coins are held in all, about 34 MiB at full
  load (24 MB of cells, 11.8 MB of slice headers). At the cell cap a new slice
  replaces the oldest slice of the same coin; a coin beyond the coin cap is not
  tracked.
- Not saved in snapshots: after a restart the profile starts empty.

### Positions of tracked whales

Wallets enter tracking through the whale registry and the watchlist; their
positions are refreshed from Hyperliquid within the shared request budget.

Every position carries the wallet's `label` and `tags`.

#### `GET /api/positions.json`

| Query | Default | Range |
|---|---|---|
| `coin` | all | known coin |
| `limit` | `50` | 1..=500 per side |
| `market` | `all` | `all`, `crypto` or `hip3`; a `coin` outside the market gives empty lists |

```json
{
  "coin": "BTC",
  "market": "all",
  "longs": [
    {"address": "0x...", "coin": "BTC", "side": "long", "size": 5.0, "entry_px": 98000.0,
     "mark_px": 100000.0, "notional": 500000.0, "unrealized_pnl": 10000.0,
     "leverage": 10.0, "liquidation_px": 80000.0, "updated": 1765890000000,
     "label": "Desk One", "tags": ["watchlist"]}
  ],
  "shorts": [],
  "updated": 1765890000500
}
```

#### `GET /api/positions/all.json`

Top 50 longs and shorts for every coin with a tracked position. Query:
`market` (`all`, `crypto` or `hip3`, default `all`).

```json
{"market": "all", "coins": {"BTC": {"longs": [...], "shorts": [...]}, "ETH": {...}}, "updated": 1765890000500}
```

#### `GET /api/positions/near_liquidation.json`

Positions whose mark price is within `max_distance_pct` of the liquidation
price, closest first.

| Query | Default | Range |
|---|---|---|
| `max_distance_pct` | `5` | clamped to 0..=100; non-finite gives `400 invalid_param` |
| `limit` | `100` | 1..=1000 |

```json
{
  "max_distance_pct": 5.0,
  "count": 1,
  "data": [{"address": "0x...", "coin": "BTC", "side": "long", "notional": 250000.0,
            "mark_px": 100000.0, "liquidation_px": 98000.0, "distance_to_liq_pct": 2.0,
            "label": null, "tags": ["whale"], ...}],
  "updated": 1765890000500
}
```

#### `GET /api/positions/changes.json`

Opened, increased, reduced, closed and flipped positions of tracked wallets,
detected between two polls (24 h retention), newest first.

| Query | Default | Range |
|---|---|---|
| `coin` | all | known coin |
| `kind` | all | `opened`, `increased`, `reduced`, `closed`, `flipped` |
| `tag` | all | wallets currently carrying the tag: `whale`, `watchlist`, `smart`, `dumb`, `hlp`, `liquidator` |
| `min_usd` | `0` | finite; applies to `delta_usd` |
| `hours` | `24` | 1..=24 |
| `limit` | `200` | 1..=5000 |

Sizes are signed (positive long). `delta_usd` is `|size_after - size_before|`
at `px`.

```json
{
  "hours": 24,
  "count": 1,
  "truncated": false,
  "data": [
    {"address": "0x...", "coin": "ETH", "kind": "closed", "size_before": -100.0,
     "size_after": 0.0, "delta_usd": 400000.0, "px": 4000.0, "time": 1765890000000,
     "label": "Desk One", "tags": ["watchlist"]}
  ],
  "updated": 1765890000500
}
```

#### `GET /api/position_snapshots`

Per-minute snapshots of tracked positions within 15 % of their liquidation
price and at least 10 000 USD (24 h retention), newest first.

| Query | Default | Range |
|---|---|---|
| `symbol` | all | known coin |
| `hours` | `24` | 1..=24 |
| `side` | both | `long` or `short` |
| `min_distance_pct` | `0` | 0..=100 |
| `max_distance_pct` | `100` | 0..=100, not below `min_distance_pct` |
| `limit` | `1000` | 1..=5000 |

```json
{
  "symbol": null,
  "hours": 24,
  "count": 1,
  "truncated": false,
  "data": [
    {"time": 1765889940000, "address": "0x...", "coin": "BTC", "side": "long", "size": 2.5,
     "notional": 250000.0, "entry_px": 100000.0, "mark_px": 100000.0,
     "liquidation_px": 98000.0, "distance_pct": 2.0, "label": null, "tags": ["whale"]}
  ],
  "updated": 1765890000500
}
```

#### `GET /api/liquidation_levels/{coin}`

Liquidation prices of tracked positions in `{coin}`, grouped into price bands
of `band_pct` percent of the mark price, covering `mark * (1 ± range_pct/100)`,
price ascending. Empty bands are left out. Longs count in `long_usd` and shorts
in `short_usd` wherever their liquidation price sits. The mark is the latest
mid, else the context mark price.

| Query | Default | Range |
|---|---|---|
| `band_pct` | `0.5` | 0.05..=5, rounded to a multiple of 0.05 |
| `range_pct` | `20` | 1..=50, rounded to a whole number |

```json
{
  "coin": "BTC",
  "mark_px": 100000.0,
  "band_pct": 0.5,
  "range_pct": 20.0,
  "total_long_usd": 750000.0,
  "total_short_usd": 0.0,
  "positions": 2,
  "levels": [
    {"price_low": 97500.0, "price_high": 98000.0, "long_usd": 250000.0, "short_usd": 0.0, "positions": 1}
  ],
  "updated": 1765890000500
}
```

### HLP vault

The Hyperliquidity Provider (HLP) trades through several strategy vaults and
is the counterparty to retail flow, so its combined net delta mirrors retail
positioning. Needs `HLDL_HLP=true`; one delta sample is taken per minute.

#### `GET /api/hlp/positions`

Query `include_strategies` (`true` or `false`, default `false`) adds every
strategy vault with its positions. `summary` is `null` until a vault was read.

```json
{
  "summary": {"account_value": 2.0e8, "strategies": 3, "positions": 120,
              "net_delta_usd": -4500000.0, "gross_usd": 9.0e7, "updated": 1765890000000},
  "combined": [{"coin": "BTC", "size": -40.0, "notional_usd": -4000000.0, "strategies": 2}],
  "strategies": [
    {"address": "0x...", "name": "HLP Strategy A", "account_value": 7.0e7,
     "positions": [{"address": "0x...", "coin": "BTC", "side": "short", ...}],
     "updated": 1765890000000, "label": null, "tags": ["hlp"]}
  ],
  "updated": 1765890000500
}
```

#### `GET /api/hlp/deltas?hours=24`

Per-minute net delta samples, oldest first. `hours`: 1..=168, rounded up to
the next of 1, 6, 12, 24, 72 or 168 (the response's `hours` is the look-back
served). `coins` holds the 20 largest coins of the sample as
`[coin, notional_usd]` pairs.

```json
{
  "hours": 24,
  "count": 1440,
  "points": [{"time": 1765803600000, "net_delta_usd": -4500000.0, "coins": [["BTC", -4000000.0]]}],
  "updated": 1765890000500
}
```

#### `GET /api/hlp/flips?limit=50`

Times the net delta changed sign, newest first. `limit`: 1..=500.

```json
{
  "count": 1,
  "data": [{"time": 1765880000000, "from_delta_usd": 1200000.0, "to_delta_usd": -300000.0,
            "btc_px": 100000.0, "eth_px": 4000.0}],
  "updated": 1765890000500
}
```

#### `GET /api/hlp/sentiment?hours=24`

The current net delta against its samples in the last `hours` (1..=168).
`signal` is `retail_heavily_short` (z >= 2), `retail_short` (z >= 1),
`neutral`, `retail_long` (z <= -1) or `retail_heavily_long` (z <= -2); z is 0
with fewer than 30 samples. `sentiment` is `null` until a vault was read.

```json
{
  "hours": 24,
  "sentiment": {"net_delta_usd": -4500000.0, "mean_usd": -1000000.0, "std_usd": 1500000.0,
                "z_score": -2.33, "percentile": 3.5, "samples": 1440, "window_hours": 24,
                "signal": "retail_heavily_long"},
  "updated": 1765890000500
}
```

#### `GET /api/hlp/liquidators/status`

Hyperliquid liquidations seen by the server: the time of the newest one since
the server started (`null` before the first), count and USD in the last hour
and day, and the health of the feed that detects them (`healthy`: connected and
heard from within the last minute).

```json
{
  "last_liquidation": 1765889880000,
  "windows": {"1h": {"count": 2, "usd": 150000.0}, "24h": {"count": 31, "usd": 4200000.0}},
  "feed": {"name": "hyperliquid_whales", "connected": true, "last_message": 1765889990000,
           "messages": 8123, "reconnects": 0, "errors": 2, "last_error": null, "healthy": true},
  "updated": 1765890000500
}
```

### Smart money

The top and bottom wallets of the Hyperliquid leaderboard by 30-day PnL
(`HLDL_SMART_TOP_N` each) are tagged `smart` and `dumb`, and their positions
are tracked. Needs `HLDL_SMART_MONEY=true`.

#### `GET /api/smart_money/rankings.json`

`rankings_updated` is when the leaderboard was read (0 before the first read).

```json
{
  "smart": [
    {"address": "0x...", "display_name": "trader", "account_value": 5.0e6,
     "pnl_day": 1.0e5, "pnl_week": 4.0e5, "pnl_month": 1.5e6, "pnl_all_time": 9.0e6,
     "roi_day": 0.02, "roi_week": 0.08, "roi_month": 0.3, "roi_all_time": 1.8,
     "volume_month": 2.0e8, "label": null, "tags": ["smart"]}
  ],
  "dumb": [...],
  "rankings_updated": 1765889000000,
  "updated": 1765890000500
}
```

#### `GET /api/smart_money/leaderboard.json?limit=50`

Smart wallets in rank order with their tracked positions. `limit`: 1..=500.
`positions.tracked` is false until the wallet's first snapshot.

```json
{
  "count": 1,
  "data": [
    {"rank": 1, "address": "0x...", "account_value": 5.0e6, "pnl_month": 1.5e6, ...,
     "label": null, "tags": ["smart"],
     "positions": {"tracked": true, "count": 2, "long_usd": 800000.0, "short_usd": 400000.0,
                   "net_usd": 400000.0, "unrealized_pnl": 12000.0,
                   "top": [{"coin": "BTC", "side": "long", "notional": 800000.0}],
                   "updated": 1765889990000}}
  ],
  "updated": 1765890000500
}
```

#### `GET /api/smart_money/signals_10m.json`, `signals_1h.json`, `signals_24h.json`

Per coin: the cohorts' current net positioning (long minus short USD) and its
change since the newest per-minute sample at least the window old, largest
`|smart_net_change_usd|` first. `signal` is `accumulating` (smart net rose and
dumb net did not), `distributing` (the reverse) or `mixed`. Empty until the
server has a sample that old. Only these three windows exist.

```json
{
  "window": "1h",
  "count": 1,
  "data": [{"coin": "BTC", "smart_net_usd": 400000.0, "smart_net_change_usd": 300000.0,
            "dumb_net_usd": 250000.0, "dumb_net_change_usd": 0.0,
            "smart_long_wallets": 1, "smart_short_wallets": 0, "signal": "accumulating"}],
  "updated": 1765890000500
}
```

### Market

#### `GET /api/prices`

Every known perp coin (spot `@N` keys are left out). Fields are `null` when unknown.

```json
{
  "count": 2,
  "data": {
    "BTC": {"dex": "", "mid": 100000.5, "mark": 100001.0, "oracle": 99998.0,
            "funding": 0.0000125, "open_interest": 25000.0, "open_interest_usd": 2.5e9,
            "volume_24h_usd": 3.1e9, "max_leverage": 40, "updated": 1765890000000},
    "xyz:TSLA": {...}
  },
  "updated": 1765890000500
}
```

#### `GET /api/price/{coin}`

```json
{"coin": "BTC", "dex": "", "mid": 100000.5, "mark": 100001.0, "oracle": 99998.0,
 "funding": 0.0000125, "open_interest": 25000.0, "open_interest_usd": 2.5e9,
 "volume_24h_usd": 3.1e9, "max_leverage": 40, "updated": 1765890000000,
 "updated_at": 1765890000500}
```

#### `GET /api/orderbook/{coin}`

Hyperliquid `l2Book`, returned unchanged. Cached 1 s.

```json
{"coin": "BTC", "time": 1765890000000,
 "levels": [[{"px": "99999.0", "sz": "1.2", "n": 3}], [{"px": "100001.0", "sz": "0.8", "n": 2}]]}
```

#### `GET /api/candles/{coin}`

Hyperliquid `candleSnapshot`, returned unchanged. Cached 10 s.

| Query | Default | Rule |
|---|---|---|
| `interval` | `1h` | `1m 3m 5m 15m 30m 1h 2h 4h 8h 12h 1d 3d 1w 1M` |
| `end_time` | now | 0..=now+1d |
| `start_time` | `end_time - 24h` | 0..=now+1d, below `end_time` |

`start_time` is rounded down and `end_time` up to the interval boundary (`1M`
counts as 30 days). A range longer than 5000 candles is then shortened by
moving `start_time` forward.

```json
[{"t": 1765886400000, "T": 1765889999999, "s": "BTC", "i": "1h", "o": "99800.0",
  "c": "100000.0", "h": "100200.0", "l": "99700.0", "v": "812.5", "n": 10234}]
```

#### `GET /api/hip3/meta`

HIP-3 markets (non-main perp dexes).

```json
{
  "total_symbols": 1,
  "dexes": ["xyz"],
  "dex_summary": {"xyz": 1},
  "symbols": [{"coin": "xyz:TSLA", "dex": "xyz", "mark_px": 250.0, "mid_px": 250.1,
               "oracle_px": 249.9, "funding": 0.00001, "open_interest": 1000.0,
               "open_interest_usd": 250000.0, "day_volume_usd": 5000000.0,
               "max_leverage": 10, "updated": 1765890000000}],
  "updated": 1765890000500
}
```

#### `GET /api/hip3/prices`

Same shape as `/api/prices`, limited to `dex:` coins.

#### `GET /api/universe`

Every known coin (from mids or market contexts), sorted. `mark` is the context
mark price, else the mid. `change_24h_pct` compares `mark` with Hyperliquid's
price 24 hours ago. `has_bars`: trade-derived bars exist; `has_oi_history`:
open-interest samples exist for the last hour.

```json
{
  "count": 2,
  "data": {
    "BTC": {"dex": "", "max_leverage": 40, "has_bars": true, "has_oi_history": true,
            "mark": 100001.0, "mid": 100000.5, "change_24h_pct": 2.4},
    "xyz:TSLA": {"dex": "xyz", "max_leverage": 10, "has_bars": false, "has_oi_history": true,
                 "mark": 250.0, "mid": 250.1, "change_24h_pct": -0.8}
  },
  "updated": 1765890000500
}
```

#### `GET /api/ticks/latest`

Every mid price, sorted by coin. `time` is when they were read.

```json
{"count": 2, "time": 1765890000500, "mids": {"BTC": 100000.5, "xyz:TSLA": 250.1}}
```

#### `GET /api/bars?symbols=BTC,ETH`

OHLCV bars built by the server from the public trade tape (48 h retention).
Bars without trades are not emitted.

| Query | Default | Rule |
|---|---|---|
| `symbols` | required | 1-20 known coins, comma-separated (duplicates dropped) |
| `interval` | `1m` | `1m 5m 15m 1h 4h 1d` |
| `end_time` | now | 0..=now+1d |
| `start_time` | `end_time - 24h` | 0..=now+1d, below `end_time` |
| `limit` | `500` | 1..=2880 bars per symbol (the newest are kept) |

Times are rounded to the interval as for candles. `data` holds one list per
symbol in request order, oldest first; `time` is the bar start.

```json
{
  "interval": "1m",
  "start_time": 1765803600000,
  "end_time": 1765890060000,
  "data": {
    "BTC": [{"time": 1765890000000, "open": 100000.0, "high": 100050.0, "low": 99990.0,
             "close": 100020.0, "volume": 1.8, "volume_usd": 180020.0, "trades": 3}],
    "ETH": []
  },
  "updated": 1765890000500
}
```

#### `GET /api/bars/{coin}`

Same query as `/api/bars` without `symbols`.

```json
{"coin": "BTC", "interval": "1h", "start_time": 1765803600000, "end_time": 1765893600000,
 "count": 1, "data": [{"time": 1765890000000, "open": 100000.0, ...}], "updated": 1765890000500}
```

### Open interest, funding and movers

#### `GET /api/open_interest/{coin}?hours=24`

Open interest, funding and mark price sampled once per minute from the market
contexts (48 h retention), oldest first. `hours`: 1..=48.

```json
{
  "coin": "BTC",
  "hours": 24,
  "count": 1440,
  "points": [{"time": 1765803600000, "open_interest": 25000.0, "open_interest_usd": 2.5e9,
              "funding": 0.0000125, "mark_px": 100000.0}],
  "updated": 1765890000500
}
```

#### `GET /api/open_interest/changes.json?window=1h`

For every coin with a sample at least `window` old: the change from that
sample to the latest, largest `|change_usd|` first. `window`: imbalance set,
default `1h`. `limit`: 1..=1000, default 100. `change_pct` and
`price_change_pct` are percent.

```json
{
  "window": "1h",
  "count": 1,
  "data": [{"coin": "BTC", "from_usd": 9.0e7, "to_usd": 1.2e8, "change_usd": 3.0e7,
            "change_pct": 33.3, "price_change_pct": 11.1}],
  "updated": 1765890000500
}
```

#### `GET /api/funding.json?sort=rate`

Every coin with a market context. `funding_hourly` is Hyperliquid's current
hourly rate (a fraction); `funding_annualized_pct` is it x 8760 x 100.
`predicted` lists the next funding per venue from Hyperliquid's
`predictedFundings` (empty with `HLDL_FUNDING=false` or for coins upstream does
not cover), each normalised to an hourly rate (`rate_hourly`) next to the
venue's own `rate` and `interval_hours`. `sort`: `rate` (highest first, default)
or `abs` (largest absolute rate first).

```json
{
  "sort": "rate",
  "count": 1,
  "data": [
    {"coin": "BTC", "dex": "", "funding_hourly": 0.0000125, "funding_annualized_pct": 10.95,
     "predicted": [{"venue": "binance", "rate_hourly": 0.0000125, "rate": 0.0001,
                    "interval_hours": 8.0, "next_funding_time": 1765900800000}],
     "predicted_updated": 1765889990000, "updated": 1765889995000}
  ],
  "updated": 1765890000500
}
```

#### `GET /api/funding/{coin}`

One row of `/api/funding.json`. Fields are `null` when the coin has no market
context.

#### `GET /api/funding/history/{coin}?start_time=&end_time=`

Hyperliquid `fundingHistory`, returned unchanged, oldest first. Defaults to the
last 7 days; `start_time` is rounded down and `end_time` up to the hour; the
range may cover at most 30 days (`400 time_range_too_large`). Upstream returns
at most 500 rows per call: page with a later `start_time`. Cached 60 s; spends
the upstream budget like the other proxy endpoints (weight 20 plus 1 per 20 rows).

```json
[{"coin": "BTC", "fundingRate": "0.0000125", "premium": "0.0001", "time": 1765886400000}]
```

#### `GET /api/movers.json?by=change&window=1h&limit=20`

Top movers by one measure. `window`: imbalance set, default `1h`. `limit`:
1..=100 per side, default 20.

| `by` | `value` |
|---|---|
| `change` (default) | Price change in percent over the window (`24h`: against Hyperliquid's price 24 hours ago; shorter windows: against the per-minute mark samples) |
| `volume` | Traded USD over the window (`24h`: Hyperliquid's 24 h volume; shorter windows: the server's trade bars) |
| `oi_change` | Open-interest change in percent over the window |
| `funding` | Current hourly funding rate (the window is ignored) |

`gainers` holds the highest values above 0 and `losers` the lowest values below
0 (lowest first). For `volume`, which is never negative, `gainers` are the
highest and `losers` the lowest volumes.

```json
{
  "by": "change",
  "window": "1h",
  "gainers": [{"coin": "SOL", "value": 4.2, "mark": 210.5}],
  "losers": [{"coin": "DOGE", "value": -3.1, "mark": 0.41}],
  "updated": 1765890000500
}
```

### Wallet proxy

These call the Hyperliquid info API and share its request budget. When the
budget is spent they return `503 upstream_busy` with `Retry-After`; when the
key has used its share they return `429 key_upstream_quota` (see [Upstream budget](#upstream-budget)).

#### `GET /api/account/{address}` and `GET /api/hl/clearinghouse/{address}`

Raw `clearinghouseState`. Query `dex` (optional): a known HIP-3 dex; empty means
the main dex. Cached 2 s.

#### `GET /api/hl/open_orders/{address}`

Raw `frontendOpenOrders` (a JSON array). Query `coin` keeps only that coin's
orders; `dex` as above. Cached 2 s.

#### `GET /api/user/{address}/positions`

Parsed account snapshot. Cached 2 s.

```json
{"address": "0x...", "account_value": 1000000.0, "total_notional": 900000.0,
 "positions": [{"address": "0x...", "coin": "BTC", "side": "long", ...}],
 "updated": 1765890000000}
```

#### `GET /api/user/{address}/fills`

Fills of the wallet, newest first.

| Query | Default | Rule |
|---|---|---|
| `limit` | `100` | 1..=2000 |
| `minutes` | none | 1..=4320 |
| `since_ms` | none | clamped to the last 30 days |

With both `minutes` and `since_ms`, the later start wins. With neither, the
window is the last 3 days. `since_ms` in the response is the resolved start.
`truncated` is exact: true only when the window holds more fills than `limit`.
`page_summary` covers the returned page only; use `/flow` for window totals.
`oldest_ms` is the cursor for paging backwards. Hyperliquid serves only the
10 000 most recent fills of a wallet.

Upstream returns at most 2000 fills per call, so a busy window needs several
calls, each costing up to 120 weight. Before the first call the server
reserves the worst-case weight of every page the request may use (as many
full pages as the proxy budget can hold at once, at least one, at most six;
one with the default budget). If the budget cannot cover that now, the request
gets `503 upstream_busy` with `Retry-After` and nothing is spent. If the window
holds more fills than those pages can read, the request gets
`422 fills_window_too_large`; use a narrower window, or give the proxy more
budget (`HLDL_HL_WEIGHT_PER_MIN`, `HLDL_WHALE_POLL_SHARE`). `/flow` uses the
same fetch.

```json
{
  "address": "0x...",
  "since_ms": 1765886400000,
  "order": "newest_first",
  "limit": 100,
  "count": 2,
  "truncated": false,
  "newest_ms": 1765889990000,
  "oldest_ms": 1765889000000,
  "page_summary": {"total_pnl": 120.5, "total_volume": 50000.0, "total_fees": 12.5},
  "fills": [
    {"coin": "BTC", "px": 100000.0, "sz": 0.25, "side": "sell", "time": 1765889990000,
     "dir": "Close Long", "closed_pnl": 120.5, "fee": 6.25, "start_position": 0.25,
     "hash": "0x...", "tid": 123, "crossed": true, "liquidation": false}
  ],
  "timestamp": 1765890000000
}
```

#### `GET /api/user/{address}/flow`

Net buying or selling over every fill in the window (not capped by a page size).
A window is required: `minutes` or `since_ms` (same rules as `/fills`), else
`400 window_required`. Optional `coin` restricts to one coin and adds size
fields; without it, `coins` gives a per-coin breakdown (sizes are not summed
across coins).

```json
{
  "address": "0x...",
  "since_ms": 1765886400000,
  "coin": "BTC",
  "count": 14,
  "first_ms": 1765886500000,
  "last_ms": 1765889990000,
  "truncated": false,
  "bought_usd": 300000.0,
  "sold_usd": 120000.0,
  "net_usd": 180000.0,
  "bought_sz": 3.0,
  "sold_sz": 1.2,
  "net_sz": 1.8,
  "timestamp": 1765890000000
}
```

Without `coin`: `"coin": null`, no `*_sz` fields, and
`"coins": {"BTC": {"bought_sz", "sold_sz", "net_sz", "bought_usd", "sold_usd", "net_usd", "count"}}`.

### Polymarket

#### `GET /api/poly/whales`

Large Polymarket fills, newest first. Query: `min_usd` (default 1000), `limit`
(default 200, max 1000).

```json
{
  "min_usd": 1000.0,
  "count": 1,
  "data": [{"wallet": "0x...", "name": "trader", "market": "Will X happen?", "slug": "will-x-happen",
            "outcome": "Yes", "side": "buy", "price": 0.5, "size": 10000.0, "usd": 5000.0,
            "time": 1765889999000, "tx": "0x..."}],
  "updated": 1765890000000
}
```

#### `GET /api/poly/profitable-traders`

```json
{"count": 1, "data": [{"wallet": "0x...", "name": "trader", "pnl": 1000000.0, "volume": 5000000.0, "rank": 1}],
 "updated": 1765890000000}
```

### News and X posts

Headlines from crypto and stock-market RSS 2.0 and Atom feeds, and posts from
the X API v2 recent search ranked by engagement. All text is plain: HTML tags
are stripped (with the content of `script` and `style`), entities decoded,
control and Unicode format characters removed, whitespace collapsed and
lengths capped (titles 300 characters, summaries 400, X text 600). Items whose
link is not `http` or `https` are dropped.

Default feeds (each served RSS 2.0 over https with HTTP 200 and no redirect on
2026-12-16 UTC):

| Name | Category | URL |
|---|---|---|
| CoinDesk | crypto | `https://www.coindesk.com/arc/outboundfeeds/rss/` |
| Cointelegraph | crypto | `https://cointelegraph.com/rss` |
| Decrypt | crypto | `https://decrypt.co/feed` |
| The Block | crypto | `https://www.theblock.co/rss.xml` |
| Bitcoin Magazine | crypto | `https://bitcoinmagazine.com/feed` |
| MarketWatch | markets | `https://feeds.content.dowjones.io/public/rss/mw_topstories` |
| WSJ Markets | markets | `https://feeds.content.dowjones.io/public/rss/RSSMarketsMain` |
| Nasdaq | markets | `https://www.nasdaq.com/feed/rssoutbound?category=Markets` |
| FT Markets | markets | `https://www.ft.com/markets?format=rss` |

`HLDL_NEWS_FEEDS` replaces the list, for example
`HLDL_NEWS_FEEDS="CoinDesk|crypto|https://www.coindesk.com/arc/outboundfeeds/rss/;Reuters|markets|https://example.com/rss"`.

How feeds are polled:

- Each feed has its own task, polled about every 5 minutes (first requests 5 s
  apart). Requests send `If-None-Match` and `If-Modified-Since` from the last
  response; a 304 counts as a successful fetch.
- Responses are capped at 2 MiB and 20 s. Redirects are not followed. The body
  must be UTF-8 XML with an `rss`, `feed` or `RDF` root; malformed XML fails the
  whole fetch.
- At most 100 entries are read per fetch. A failed feed retries after about 30 s,
  then 1, 2, 4, 8 and 16 minutes, then every 30 minutes, and shows as
  `news_<name>` in `/health`.
- Items are deduplicated by URL and kept for 72 h, at most 2,000 in all (the
  oldest go first). An entry without a parsable date gets the fetch time;
  dates in the future are clamped to now.

X posts:

- Only with `HLDL_X_BEARER_TOKEN` (an app-only bearer token). The server calls
  `GET https://api.x.com/2/tweets/search/recent` with `HLDL_X_QUERY`,
  `max_results=25`, `sort_order=relevancy`, a `start_time` 24 h back,
  `post.fields=created_at,public_metrics,author_id` and `expansions=author_id`,
  every `HLDL_X_POLL_MINS` minutes.
- X bills reads per post returned (pay-per-use, posts deduplicated per UTC
  day). The defaults read at most 25 x 48 = 1,200 posts a day. The endpoint
  allows 450 requests per 15 minutes per app, far above this cadence. A 429
  waits for `retry-after` or `x-rate-limit-reset` (at most 1 h); a 401 or 403
  marks the feed `error` and retries after 1 h.
- `engagement` is `likes + reposts + replies + quotes + floor(views / 100)`.
  Posts are kept for 24 h, at most 500; a post seen again has its metrics
  updated.

#### `GET /api/news?category=all&limit=50&since=`

`category`: `crypto`, `markets` or `all` (default). `limit`: 1..=200, default
50. `since`: only items published at or after this time (epoch ms). Newest
first.

```json
{
  "items": [
    {"id": "9f3c1a0b5e7d2c48", "source": "CoinDesk", "category": "crypto",
     "title": "Bitcoin slides as ETF outflows grow", "url": "https://www.coindesk.com/markets/2026/12/16/bitcoin-slides",
     "published": 1797455638000, "summary": "Prices fell sharply."}
  ]
}
```

#### `GET /api/news/sources`

Every configured feed, in configuration order. `ok` is whether the last fetch
succeeded; `last_fetch` is the time of the last successful one; `items` is how
many of its items are held.

```json
{
  "sources": [
    {"name": "CoinDesk", "category": "crypto", "ok": true, "last_fetch": 1797455700000, "items": 25}
  ]
}
```

#### `GET /api/x/posts?limit=50&sort=engagement`

`limit`: 1..=100, default 50. `sort`: `engagement` (default) or `recent`.
`enabled` is false and `reason` is `no_token` without a token. `reason` is
`error` when the last search failed; posts from earlier searches stay.

```json
{
  "enabled": true,
  "reason": null,
  "items": [
    {"id": "1868000000000000001", "author": "Alice", "handle": "alice", "text": "BTC breaks out",
     "url": "https://x.com/alice/status/1868000000000000001", "created": 1797451200000,
     "likes": 900, "reposts": 120, "replies": 30, "quotes": 10, "views": 250000, "engagement": 3560}
  ]
}
```

### Alerts (authenticated)

Read-only views of the alert engine. Rules, channels and secrets are defined
in the file named by `HLDL_ALERTS_FILE` and, for `ui-` channels and rules, by
the [notification settings](#notification-settings-authenticated); the rules format, filters, message
formats and delivery behaviour are documented in
[crates/hldl-alerts/README.md](../crates/hldl-alerts/README.md). The endpoints
never return a secret or a URL.

With alerts off (neither `HLDL_ALERTS_FILE` nor `HLDL_DATA_DIR` set) every endpoint answers `200` with
`"enabled": false`, empty lists and zero counters, so a client can tell "off"
from "no alerts yet":

```json
{"enabled": false, "rules": [], "channels": []}
```

#### `GET /api/alerts/rules.json`

Rules in file order, and channels by name and kind. `periodic` is `true` for
rules evaluated every 60 s from stored state. `filters` holds only the keys
the rule sets.

```json
{
  "enabled": true,
  "rules": [
    {"name": "big-liquidations", "kind": "liquidation", "enabled": true, "periodic": false,
     "channels": ["tg-desk"], "cooldown_secs": 60,
     "filters": {"min_usd": 1000000.0, "coins": ["BTC", "ETH"], "side": "long"}}
  ],
  "channels": [
    {"name": "tg-desk", "kind": "telegram", "rate_per_min": 20, "queue_size": 256}
  ]
}
```

#### `GET /api/alerts/recent.json?limit=100`

Alerts fired since the server started, newest first. The server keeps the last
1000; `limit` is 1..=1000 (default 100). `channels` lists where the alert was
queued. `data` is the matched event or state plus wallet label and tags. `id`
increases within one run and restarts from 1 after a restart. Alerts held back
by a cooldown are not listed (see `suppressed` in stats).

```json
{
  "enabled": true,
  "count": 1,
  "data": [
    {"id": 41, "rule": "big-liquidations", "kind": "liquidation", "time": 1765889999000,
     "subject": "hyperliquid:BTC:long",
     "text": "Liquidation: BTC long $2,000,000\nHyperliquid · 20 BTC @ $100,000\nrule: big-liquidations",
     "data": {"coin": "BTC"},
     "channels": ["tg-desk"]}
  ],
  "updated": 1765890000000
}
```

#### `GET /api/alerts/stats.json`

Engine and per-channel delivery counters since start.

| Field | Meaning |
|---|---|
| `fired` | Alerts that passed their rule and cooldown |
| `suppressed` | Matches held back by a cooldown |
| `lagged` | Stream events skipped because the engine fell behind |
| `events` | Stream events evaluated |
| `periodic_runs` | Evaluations of periodic rules |
| `channels[].enqueued` | Alerts accepted into the channel queue |
| `channels[].delivered` | Alerts the destination accepted |
| `channels[].failed` | Gave up after retries, or got a non-retryable response |
| `channels[].dropped` | Queue full, or still queued at shutdown |
| `channels[].retries` | Retry attempts (HTTP 429, 5xx, transport errors) |

```json
{
  "enabled": true,
  "fired": 41,
  "suppressed": 7,
  "lagged": 0,
  "events": 182734,
  "periodic_runs": 60,
  "channels": [
    {"name": "tg-desk", "kind": "telegram", "enqueued": 41, "delivered": 40,
     "failed": 1, "dropped": 0, "retries": 3}
  ],
  "updated": 1765890000000
}
```

When `failed` or `dropped` grows for a channel, alerts are not reaching its
destination. The server log names the channel and the HTTP status.

### Notification settings (authenticated)

The terminal's Settings view sets up a Telegram bot and a Discord webhook and
simple rule templates. The server stores them in `$HLDL_DATA_DIR/notify.json`
(mode 0600, replaced atomically, schema version 1) and applies every change to
the running alerts engine without a restart. Channels whose settings did not
change keep their queues.

- Reading needs any key. Writing, discovery and test messages need an admin key
  (`403 admin_required`) and `HLDL_DATA_DIR` (`409 persistence_required`).
- Writes, discovery and tests share a limit of 10 per minute per key
  (`429 rate_limited`). Price alert writes have their own limit of 60 per
  minute per key.
- Bot tokens and webhook URLs are never returned or logged. Responses carry the
  last 4 characters as `token_hint` and `url_hint`.
- Only Telegram (`api.telegram.org`) and Discord (`discord.com`,
  `discordapp.com`) are configurable here. Generic webhooks stay in
  `HLDL_ALERTS_FILE`.
- Rules from `HLDL_ALERTS_FILE` keep running. The terminal's channels are named
  `ui-telegram` and `ui-discord` and its rules `ui-<kind>`; they appear in
  `/api/alerts/*` next to the file's. The file may not use the `ui-` prefix.
- If `notify.json` cannot be read or is invalid at startup, the server starts
  without it, reports the reason under `notify` in `/api/status.json`, refuses
  writes with `409 persistence_required` and never overwrites the file. Fix or
  remove it and restart.

Validation. A failed check is `400 invalid_param`. The message is a sentence for
the Settings view: it names the field as the form does ("The bot token does not
look like a Telegram bot token", "The Funding rule: Coin 2 must be ...") and
never repeats the value.

| Field | Pattern |
|---|---|
| `bot_token` | `^\d{5,12}:[A-Za-z0-9_-]{30,64}$` |
| `chat_id` | `^-?\d{1,20}$` |
| `webhook_url` | `^https://(discord\.com\|discordapp\.com)/api/webhooks/\d{5,25}/[A-Za-z0-9_-]{20,100}$` |
| `mention_user_id` | `^\d{15,22}$` |

#### `GET /api/notify/config`

```json
{
  "editable": true,
  "reason": null,
  "telegram": {"configured": true, "bot_username": "desk_alerts_bot",
               "chat_id": "-1001234567890", "token_hint": "x9Qa"},
  "discord": {"configured": true, "mention_user_id": "234567890123456789", "url_hint": "Kd_3"},
  "rules": [
    {"kind": "liquidation", "enabled": true, "min_usd": 1000000, "coins": ["BTC", "ETH"],
     "max_distance_pct": null, "cooldown_secs": 300, "channels": ["telegram", "discord"]}
  ]
}
```

`editable` is `false` with `reason` `admin_required` for a key that is not an
admin key, or `persistence_required` without `HLDL_DATA_DIR` or with an
unusable `notify.json`.

Rules. At most 6, one per `kind`. `coins` empty means every coin.

| `kind` | `min_usd` | `coins` | `max_distance_pct` | Runs as |
|---|---|---|---|---|
| `liquidation` | yes | yes | no | `liquidation` |
| `whale_trade` | yes | yes | no | `whale_trade` |
| `position_change` | yes | yes | no | `position_change` (all change kinds) |
| `near_liquidation` | yes | yes | yes, default 5 | `near_liquidation` |
| `hlp_flip` | no | no | no | `hlp_flip` |
| `funding` | no | yes | no | `funding` at an absolute hourly rate of 0.05 % or more |

A field marked "no" must be `null` (or `[]` for `coins`). `cooldown_secs` is
0..=604800 (default 300). `channels` lists `telegram` and/or `discord`; a rule
whose channels are not configured does not run.

#### `POST /api/notify/telegram/discover`

Body `{"bot_token": "..."}`. Send any message to the bot first (or add it to a
group or channel), then call this. The server calls `getMe`, then `getUpdates`
without an offset, so no update is confirmed and the bot's settings are not
changed. Nothing is stored. Each Telegram call times out after 5 s, the whole
request after 10 s.

```json
{"bot_username": "desk_alerts_bot",
 "chats": [{"id": "-1001234567890", "title": "Desk alerts", "type": "supergroup"}]}
```

Chats are newest first, at most 50. Errors: `400 invalid_param` ("Telegram
rejected the bot token") when Telegram rejects the token, `409 telegram_webhook_active` when the bot has a webhook
(`getUpdates` does not work then; enter the chat id by hand or remove the
webhook), `409 telegram_conflict` when another program polls the bot,
`502 upstream_error`, `504 upstream_timeout`.

#### `PUT /api/notify/telegram`

Body `{"bot_token": "...", "chat_id": "-1001234567890"}`. Omit `bot_token` to
keep the stored one. A new token is checked with `getMe`, which also sets
`bot_username`. Returns the config. `DELETE /api/notify/telegram` removes the
channel and returns the config.

#### `PUT /api/notify/discord`

Body `{"webhook_url": "https://discord.com/api/webhooks/...", "mention_user_id": "234567890123456789"}`.
Omit a field to keep the stored value; `"mention_user_id": null` clears it.
A new `webhook_url` is checked before it is saved with a GET to the URL, which
Discord answers with the webhook's details; nothing is posted to the channel.
An unknown webhook or a wrong token (Discord answers 401, 403 or 404) is
`400 invalid_param` ("Discord does not recognise this webhook URL ..."); other
answers are `502 upstream_error`, and no answer within 10 s is
`504 upstream_timeout`. Nothing is saved after a failed check. With a mention, every message starts with `<@id>` and sets
`allowed_mentions: {"users": [id]}`, so only that user is pinged. Without one,
no mention is parsed. Returns the config. `DELETE /api/notify/discord` removes
the channel and returns the config.

#### `PUT /api/notify/rules`

Body `{"rules": [ ... ]}` with the rule shape above. Replaces every rule
template and returns the config.

#### `POST /api/notify/test`

Body `{"channel": "telegram"}` or `{"channel": "discord"}`. Sends one test
message without retries.

```json
{"delivered": false, "error": "HTTP 400: Bad Request: chat not found"}
```

`error` is the HTTP status plus the provider's short description; it never
holds a token or URL. `409 not_configured` when the channel is not set up.

#### Price alerts

"Tell me when COIN crosses PRICE". An alert is one-shot: when it fires it
becomes `triggered` and stops. Re-arm it or delete it.

```json
{
  "id": "3f9c0a7d12e45b68",
  "coin": "BTC",
  "price": 45000.0,
  "direction": "above",
  "note": "breakout",
  "channels": ["telegram", "discord"],
  "state": "armed",
  "created_ms": 1765890000000,
  "armed_ms": 1765890000000,
  "triggered_ms": null,
  "triggered_px": null
}
```

- The server sets `direction` from the current Hyperliquid mid when the alert is
  created or re-armed: `above` when the price is over the mid, `below` when
  under. A coin without a mid yet ("No live price for BTC yet") or a price
  equal to the mid ("The price equals the current price; choose a level above
  or below it") is `400 invalid_param`, as are mids last updated more than
  30 s ago ("Live prices are stale; try again when the feed reconnects").
- The server compares every armed alert with the mids once per second. `above`
  fires when the mid is at or over the price, `below` when it is at or under
  it. A mid that is not a finite number above 0 is ignored. Coins are perps,
  including HIP-3 `dex:COIN`.
- A fire goes to the alert's `channels` that are set up (others are skipped)
  and always to the stream topic `price_alerts`. The message reads
  `BTC crossed above 45,000 (now 45,012.5) · breakout`, escaped as the rule
  messages are, with the line `rule: price-alert`. A fire whose alert was
  deleted or re-armed in the meantime is not published on the stream.
- The triggered state is saved in `notify.json`, so an alert never fires twice,
  also not after a restart. If saving fails the alert shows as triggered at
  once and is saved with the next change that saves.
- A server build without price alerts cannot read a `notify.json` that holds
  them; remove `price_alerts` from the file before downgrading.
- At most 200 alerts (`409 limit_reached`, "At most 200 price alerts; delete
  some first"). `price` is a number above 0. `note` is at most 80 characters
  after control and format characters are removed. `coin` uses the coin
  syntax of the other endpoints; case is normalised (`btc` is stored as `BTC`,
  `XYZ:tsla` as `xyz:TSLA`).

`GET /api/notify/price_alerts` (any key):

```json
{"enabled": true, "editable": true, "reason": null, "alerts": [ ... ]}
```

`alerts` is newest first. `enabled` is `true` with `HLDL_DATA_DIR`; `editable`
and `reason` work as in `/api/notify/config`.

`POST /api/notify/price_alerts` (admin): body
`{"coin": "BTC", "price": 45000, "note": "breakout", "channels": ["discord"]}`.
`note` and `channels` are optional; without `channels` the alert uses every
channel set up at that moment. Returns `201` with the alert.

`PATCH /api/notify/price_alerts/{id}` (admin): body with any of `price`, `note`
(`null` clears it), `channels` and `"rearm": true`. A new `price` or
`"rearm": true` arms the alert again: `state` becomes `armed`, `direction` is
read from the current mid and the triggered fields become `null`. Returns the
alert.

`DELETE /api/notify/price_alerts/{id}` (admin): `204`. An unknown id is
`404 not_found` for both.

## Live stream (SSE)

#### `GET /api/stream?topics=liquidations,whales,poly&client=<id>`

Server-sent events. `topics` is a comma-separated subset of the topics below.
Absent or empty means `liquidations,whales,poly`; the other topics are sent
only when named.

`client` is optional: an id the client chooses, 8 to 64 characters of `A-Z`,
`a-z`, `0-9`, `_` and `-` (else `400 invalid_param`). A new stream with the
same key and `client` as an open stream replaces it: the open stream ends at
once and the new one takes its slot, so changing topics never meets the
per-key cap. Use one id per browser tab and keep it while the tab is open.
Without `client`, every stream takes its own slot.

| Topic | Event name | Data |
|---|---|---|
| `liquidations` | `liquidation` | a liquidation object |
| `whales` | `whale_trade` | a trade at or above `HLDL_WHALE_USD` |
| `poly` | `poly_whale` | a Polymarket fill object |
| `large_trades` | `large_trade` | a trade at or above `HLDL_LARGE_TRADE_USD` |
| `positions` | `position_change` | a position change object (as in `/api/positions/changes.json`, without `label`/`tags`) |
| `hlp` | `hlp_flip` | an HLP flip object (as in `/api/hlp/flips`) |
| `mids` | `mids` | `{"time": <ms>, "mids": {"BTC": 100000.5, ...}}`: first a snapshot of every coin, then batches of the coins whose mid changed (see below) |
| `news` | `news` | a news item (as in `/api/news`), once per new headline |
| `x` | `x_post` | an X post (as in `/api/x/posts`), once when a post is first kept; metric updates are not sent |
| `price_alerts` | `price_alert` | `{"alert": <price alert, triggered>, "px": 45012.5, "time": <ms>}` when an alert fires (see [Price alerts](#price-alerts)) |
| `price_alerts` | `price_alerts_changed` | `{"time": <ms>}` after any create, edit, delete or fire; fetch `/api/notify/price_alerts` again |

- `mids`: one server-wide ticker compares the mids with the previous second
  once and sends the changed coins to every subscribed stream; nothing is sent
  in a second without changes. Spot keys (`@107`) are left out, as in
  `/api/ticks/latest`. A batch can repeat a coin already in the stream's first
  snapshot. Hyperliquid pushes the mids of each dex about every 10-15 s, so
  batches arrive at that cadence, not every second; for faster price updates
  use `large_trades` or `/api/bars`.
- A comment line is sent every 15 s to keep the connection open.
- A client that falls behind receives `event: lagged` with
  `data: {"skipped": <n>}` and the stream continues with newer events.
- At most 4 open streams per key and 512 in total; beyond that `429 too_many_streams`.
  A stream that replaces its own `client`'s stream reuses that slot and is never refused.
- Streams end when the server shuts down; reconnect after a short delay.

```sh
curl -N -H "X-API-Key: $HLDL_KEY" \
  "http://127.0.0.1:8080/api/stream?topics=liquidations,whales"
```

```
event: liquidation
data: {"exchange":"binance","coin":"BTC","side":"short","px":100000.0,"sz":2.0,"notional":200000.0,"time":1765890000000}

event: whale_trade
data: {"coin":"ETH","side":"buy","px":4000.0,"sz":10.0,"notional":40000.0,"time":1765890000100,"tid":987654321}

event: mids
data: {"time":1765890001000,"mids":{"BTC":100000.5,"ETH":4000.1}}

event: lagged
data: {"skipped":12}
```

The server sends `X-Accel-Buffering: no` for nginx. Also set
`proxy_read_timeout` above 15 s.

## Metrics

#### `GET /metrics`

Only with `HLDL_METRICS=true`; otherwise `404 not_found`. Authenticated like
every API route and counted against the same rate limits. Prometheus text
format (`text/plain; version=0.0.4`).

| Series | Type | Labels |
|---|---|---|
| `hldl_http_requests_total` | counter | `route` (route template, e.g. `/api/cvd/{coin}`; `<unmatched>` for unknown paths), `status` (`2xx` ... `5xx`) |
| `hldl_http_request_duration_seconds_sum` / `_count` | summary | `route`; time to response headers |
| `hldl_feed_messages_total`, `hldl_feed_errors_total`, `hldl_feed_reconnects_total` | counter | `feed` |
| `hldl_feed_connected` | gauge | `feed` (1 or 0) |
| `hldl_upstream_budget_remaining`, `hldl_upstream_budget_per_min` | gauge | Hyperliquid proxy budget |
| `hldl_open_streams` | gauge | |
| `hldl_store_items` | gauge | `store` (`liquidations`, `trades`, `whale_trades`, `large_trades`, `poly_trades`, `position_changes`, `near_liq_snapshots`, `whale_wallets`, `tracked_accounts`, `mids`, `asset_ctxs`, `predicted_funding`, `labels`) |
| `hldl_uptime_seconds` | gauge | |

Raw paths and query strings never appear in labels.

```
# TYPE hldl_http_requests_total counter
hldl_http_requests_total{route="/api/trades.json",status="2xx"} 1520
hldl_http_requests_total{route="/api/cvd/{coin}",status="4xx"} 3
# TYPE hldl_http_request_duration_seconds summary
hldl_http_request_duration_seconds_sum{route="/api/trades.json"} 1.84
hldl_http_request_duration_seconds_count{route="/api/trades.json"} 1520
hldl_feed_connected{feed="hyperliquid_trades"} 1
hldl_store_items{store="liquidations"} 48211
```

```yaml
# prometheus.yml
scrape_configs:
  - job_name: hldl
    metrics_path: /metrics
    authorization: {type: Bearer, credentials_file: /etc/prometheus/hldl_key}
    static_configs: [{targets: ["127.0.0.1:8080"]}]
```
