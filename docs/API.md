# HL-DL-API HTTP API

HL-DL-API by lkntfnd is a self-hosted Hyperliquid data layer. This document
describes the HTTP API served by `hldl-server`.

- Base URL: `http://<HLDL_BIND>` (default `http://127.0.0.1:8080`)
- Methods: `GET` and `HEAD` only. Any other method returns `405`.
- Responses are JSON (`application/json`) unless stated otherwise.
- Times are epoch milliseconds (UTC). USD amounts are floating point.
- Responses may be gzip or brotli compressed when the client sends `Accept-Encoding`.

## Contents

- [Running the server](#running-the-server)
- [Authentication](#authentication)
- [Rate limits](#rate-limits)
- [Errors](#errors)
- [Caching](#caching)
- [Common parameters](#common-parameters)
- [Endpoints](#endpoints)
- [Live stream (SSE)](#live-stream-sse)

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
| `HLDL_PUBLIC_RATE_PER_MIN` / `HLDL_PUBLIC_RATE_BURST` | `120` / `30` | Per-IP limit on public routes and unknown paths |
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
- The presented key is always checked first: a valid key is accepted from
  any client, whatever its failure count.
- Failed attempts are counted per client IP. Beyond `HLDL_AUTH_FAIL_PER_MIN`
  failures per minute, further wrong keys from that IP get
  `429 auth_rate_limited` with `Retry-After` instead of `401`. The same
  happens to everyone's wrong keys once `HLDL_AUTH_FAIL_GLOBAL_PER_MIN`
  failures per minute are reached across all clients.
- Requests to authenticated routes without any key count against the public
  per-IP limit (`HLDL_PUBLIC_RATE_PER_MIN`); beyond it they get `429 rate_limited`.
- Query keys can leak into proxy and browser logs. The server never logs query
  strings: request logs carry the matched route only. `X-API-Key` and
  `Authorization` are marked sensitive and never logged.

## Rate limits

| Scope | Key | Default |
|---|---|---|
| Authenticated routes | SHA-256 of the API key | 3600/min, burst 120 |
| Authenticated routes | Client IP | 12000/min, burst 1000 |
| Authenticated routes without a key | Client IP | 120/min, burst 30 (shared with public routes) |
| Public routes and unknown paths | Client IP | 120/min, burst 30 |
| Failed authentication | Client IP | 10/min |
| Failed authentication | server | 600/min |
| Upstream (Hyperliquid) weight | SHA-256 of the API key | 25% of the proxy budget per minute |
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

Other limits: request bodies over 16 KiB are refused (`413`); a request that
produces no response headers within 30 s gets `504 timeout` (streams are not
cut once open). HTTP/1 clients must send complete request headers within 10 s,
and an idle keep-alive connection is closed after 10 s. HTTP/2 connections are
pinged every 20 s and closed if the peer does not answer within 10 s. On
shutdown the server stops accepting, lets requests in flight finish for up to
10 s, then closes the remaining connections.

### Upstream budget

Proxy endpoints (order book, candles, wallet data, fills, flow) spend the
Hyperliquid REST weight of this server. `HLDL_HL_WEIGHT_PER_MIN` (default 800)
is split into whale polling (`HLDL_WHALE_POLL_SHARE`, default a quarter), market
contexts (a quarter) and the proxy budget (the rest: 400/min by default). Each
API key may spend `HLDL_UPSTREAM_SHARE_PER_KEY` of the proxy budget per minute.
A request may start while the key's balance covers its first upstream call;
what it actually spent is deducted afterwards, and the key then waits
(`429 key_upstream_quota` with `Retry-After`) until the balance recovers.
Cached responses cost nothing.

Weights: `l2Book` and `clearinghouseState` 2; open orders, candles and fills 20,
plus 1 per 60 candles or per 20 fills returned. A full fills page (2000 fills)
costs 120.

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
| 400 | `invalid_param` | A numeric parameter is not finite |
| 400 | `invalid_query` | Query string could not be parsed (for example `limit=abc`) |
| 400 | `invalid_path` | Path parameter could not be decoded |
| 400 | `window_required` | `/flow` called without `minutes` or `since_ms` |
| 400 | `invalid_topic` | Unknown stream topic |
| 401 | `missing_api_key` | No key presented |
| 401 | `invalid_api_key` | Key not recognized |
| 401 | `query_key_disabled` | Key sent in the query string while query keys are disabled |
| 404 | `not_found` | No such endpoint |
| 404 | `unknown_coin` | Coin is well formed but unknown to the server |
| 404 | `unknown_dex` | Dex is well formed but unknown to the server |
| 405 | `method_not_allowed` | Method other than GET or HEAD (`Allow: GET, HEAD`) |
| 429 | `rate_limited` | Per-key or per-IP limit reached |
| 429 | `auth_rate_limited` | Too many failed authentications from this IP |
| 429 | `too_many_streams` | Stream cap reached |
| 429 | `key_upstream_quota` | This key has used its share of the upstream budget (`Retry-After`) |
| 500 | `internal_error` | Server bug; details are only in the server log |
| 502 | `upstream_error` | Upstream request failed |
| 422 | `fills_window_too_large` | The window holds more fills than one request may read within the upstream budget; use a narrower window |
| 503 | `upstream_busy` | Shared Hyperliquid request budget is spent (`Retry-After`) |
| 503 | `overloaded` | Too many requests in flight (`Retry-After`) |
| 504 | `upstream_timeout` | Upstream did not answer in time |
| 504 | `timeout` | Request took longer than 30 s |

Upstream response bodies, URLs and internal error text are never returned.

Every response carries `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`,
`Referrer-Policy: no-referrer`,
`Content-Security-Policy: default-src 'none'; frame-ancestors 'none'` and
`Cache-Control: no-store`.

## Caching

Hyperliquid limits REST weight per IP, and this server shares that budget
between its own polling and proxied requests. Proxy responses are cached, and
concurrent identical requests share one upstream call:

| Data | TTL |
|---|---|
| Order book | 1 s |
| Clearinghouse state, open orders, account snapshot, fills | 2 s |
| Candles | 10 s |
| Views computed from the in-memory store | 1 s |

Cache keys contain only validated parameters. Free-form numbers (`min_usd`,
`limit`, `max_distance_pct`) are applied after the cache, so they cannot
multiply cache entries or store scans. Candle `start_time` is rounded down and
`end_time` up to the interval boundary before the cache key and the upstream
request are built. Upstream failures are remembered for 1 s per cache key, so
retries inside that second get the same error without a new upstream call.

## Common parameters

| Parameter | Format |
|---|---|
| `{address}` | `0x` + 40 hex characters, any case |
| `{coin}`, `coin=` | `BTC`, `kPEPE`, or HIP-3 `dex:TICKER` (`xyz:TSLA`). Must be known to the server (seen in mids or market contexts). Exact match first, then upper-cased ticker with lower-cased dex (`btc` finds `BTC`) |
| `{window}` | One of `5m 10m 15m 1h 2h 3h 4h 12h 24h 1d 2d 7d` (`1d` = `24h`), restricted per endpoint |
| `limit` | Integer. Values below 1 become 1, values above the endpoint maximum become the maximum |

Window sets:

| Set | Windows | Used by |
|---|---|---|
| Liquidations | `10m 1h 4h 12h 24h 2d 7d` | liquidation lists and stats |
| Imbalance | `5m 15m 1h 4h 24h` | `/api/imbalance`, `/api/cvd`, `/api/orderflow.json` |
| Totals | `5m 15m 1h 2h 3h 4h` | `/api/all_liquidations/totals.json` |

## Endpoints

### Health (public)

#### `GET /health`

`status` is `degraded` when any registered feed is disconnected or has sent
nothing for more than 60 s (a feed that has never sent a message gets 60 s of
grace after startup). Only these three fields are public; feed error text,
the version and the upstream budget are on `/api/status.json`.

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

### Status (authenticated)

#### `GET /api/status.json`

`/health` plus build and budget details. `feeds` includes each feed's sanitized
`last_error`. `hl_budget_remaining` is the proxy budget left now;
`hl_budget_per_min` its refill rate.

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
  "open_streams": 2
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
`side` is the side of the position that was closed.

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
     "user": "0x0123456789abcdef0123456789abcdef01234567"}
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
     "buyer": "0x...", "seller": "0x..."}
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

The whale registry, by `volume_usd` descending. Watchlist wallets are `pinned`.

```json
{
  "count": 2,
  "data": [
    {"address": "0x...", "first_seen": 1765800000000, "last_seen": 1765890000000,
     "volume_usd": 4500000.0, "trades": 37, "pinned": false, "last_polled": 1765889990000}
  ],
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

### Positions of tracked whales

Wallets enter tracking through the whale registry and the watchlist; their
positions are refreshed from Hyperliquid within the shared request budget.

#### `GET /api/positions.json`

| Query | Default | Range |
|---|---|---|
| `coin` | all | known coin |
| `limit` | `50` | 1..=500 per side |

```json
{
  "coin": "BTC",
  "longs": [
    {"address": "0x...", "coin": "BTC", "side": "long", "size": 5.0, "entry_px": 98000.0,
     "mark_px": 100000.0, "notional": 500000.0, "unrealized_pnl": 10000.0,
     "leverage": 10.0, "liquidation_px": 80000.0, "updated": 1765890000000}
  ],
  "shorts": [],
  "updated": 1765890000500
}
```

#### `GET /api/positions/all.json`

Top 50 longs and shorts for every coin with a tracked position.

```json
{"coins": {"BTC": {"longs": [...], "shorts": [...]}, "ETH": {...}}, "updated": 1765890000500}
```

#### `GET /api/positions/near_liquidation.json`

Positions whose mark price is within `max_distance_pct` of the liquidation
price, closest first.

| Query | Default | Range |
|---|---|---|
| `max_distance_pct` | `5` | 0..=100 |
| `limit` | `100` | 1..=1000 |

```json
{
  "max_distance_pct": 5.0,
  "count": 1,
  "data": [{"address": "0x...", "coin": "BTC", "side": "long", "notional": 250000.0,
            "mark_px": 100000.0, "liquidation_px": 98000.0, "distance_to_liq_pct": 2.0, ...}],
  "updated": 1765890000500
}
```

### Market

#### `GET /api/prices`

Every known coin. Fields are `null` when unknown.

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

## Live stream (SSE)

#### `GET /api/stream?topics=liquidations,whales,poly`

Server-sent events. `topics` is a comma-separated subset; absent means all.

| Topic | Event name | Data |
|---|---|---|
| `liquidations` | `liquidation` | a liquidation object |
| `whales` | `whale_trade` | a trade object |
| `poly` | `poly_whale` | a Polymarket fill object |

- A comment line is sent every 15 s to keep the connection open.
- A client that falls behind receives `event: lagged` with
  `data: {"skipped": <n>}` and the stream continues with newer events.
- At most 4 open streams per key and 512 in total; beyond that `429 too_many_streams`.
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

event: lagged
data: {"skipped":12}
```

Behind nginx, the server sends `X-Accel-Buffering: no`; also set
`proxy_read_timeout` above 15 s.
