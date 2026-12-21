# hldl-alerts

Alert rules for HL-DL-API. Rules live in a TOML file. The server evaluates them against live data and sends messages to Telegram, Discord or generic webhooks.

The server reads the file path from `HLDL_ALERTS_FILE`. With the variable
unset and no `HLDL_DATA_DIR` (see "Channels managed from the terminal"),
alerts are off.

## Example

```toml
# Channels: where alerts go. Secrets come from environment variables only.

[[channel]]
name = "tg-desk"
kind = "telegram"
bot_token_env = "HLDL_TG_TOKEN"   # variable that holds the bot token
chat_id = -1001234567890            # or: chat_id_env = "HLDL_TG_CHAT"

[[channel]]
name = "discord-alerts"
kind = "discord"
url_env = "HLDL_DISCORD_WEBHOOK_URL"

[[channel]]
name = "my-bot"
kind = "webhook"
url_env = "HLDL_HOOK_URL"
secret_env = "HLDL_HOOK_SECRET"     # optional: sign every request
rate_per_min = 120                  # webhook default 60, max 600
queue_size = 512                    # default 256

# Rules: what to watch.

[[rule]]
name = "big-liquidations"
kind = "liquidation"
channels = ["tg-desk", "discord-alerts"]
min_usd = 1_000_000
coins = ["BTC", "ETH"]
exchanges = ["hyperliquid", "binance", "bybit", "okx"]
side = "long"                       # long | short
cooldown_secs = 60

[[rule]]
name = "smart-whale-buys"
kind = "whale_trade"
channels = ["tg-desk"]
min_usd = 250_000
side = "buy"                        # aggressor side: buy | sell
tags = ["smart", "watchlist"]

[[rule]]
name = "large-trades"
kind = "large_trade"
channels = ["my-bot"]
min_usd = 1_000_000
coins = ["BTC"]

[[rule]]
name = "watchlist-moves"
kind = "position_change"
channels = ["tg-desk", "my-bot"]
kinds = ["opened", "closed", "flipped"]
min_usd = 100_000
wallets = ["0x0123456789abcdef0123456789abcdef01234567"]

[[rule]]
name = "whales-near-liq"
kind = "near_liquidation"
channels = ["discord-alerts"]
max_distance_pct = 3
min_usd = 500_000
tags = ["whale", "smart"]
cooldown_secs = 1800

[[rule]]
name = "extreme-funding"
kind = "funding"
channels = ["tg-desk"]
min_abs_hourly = 0.0005             # 0.05 % per hour
coins = ["BTC", "ETH", "SOL"]
cooldown_secs = 3600

[[rule]]
name = "oi-spikes"
kind = "oi_change"
channels = ["discord-alerts"]
window = "1h"
min_pct = 10
min_oi_usd = 5_000_000

[[rule]]
name = "hlp-flip"
kind = "hlp_flip"
channels = ["tg-desk"]

[[rule]]
name = "hlp-extremes"
kind = "hlp_sentiment"
channels = ["tg-desk"]
min_abs_z = 2
hours = 24
cooldown_secs = 21600

[[rule]]
name = "polymarket-whales"
kind = "poly_whale"
channels = ["my-bot"]
min_usd = 100_000
enabled = false
```

A test parses this block, so it stays valid.

## Channels

| Key | Kinds | Required | Meaning |
|---|---|---|---|
| `name` | all | yes | 1-64 characters of `A-Z a-z 0-9 _ - .`, unique |
| `kind` | all | yes | `telegram`, `discord` or `webhook` |
| `bot_token_env` | telegram | yes | Variable holding the bot token |
| `chat_id` | telegram | one of | Numeric chat id (integer or string) or `@channel` |
| `chat_id_env` | telegram | one of | Variable holding the chat id |
| `url_env` | discord, webhook | yes | Variable holding the URL |
| `secret_env` | webhook | no | Variable holding the HMAC key, at least 16 bytes |
| `rate_per_min` | all | no | Telegram 1-20 (default 20), Discord 1-25 (default 25), webhook 1-600 (default 60) |
| `queue_size` | all | no | 1-10,000, default 256 |

- Secrets never go in the file. A missing or blank variable is a load error
  that names the variable. A set but unusable value is described (for
  example "is an http URL") and never echoed.
- URLs must be `https`. Plain `http` is accepted only for `localhost`,
  `127.0.0.0/8` and `::1`, for local tests.
- Telegram tokens must look like `<digits>:<token>`.

## Rules

Every rule has:

| Key | Default | Meaning |
|---|---|---|
| `name` | required | Unique, same character set as channel names |
| `kind` | required | See below |
| `channels` | required | Channel names, at least one, no repeats |
| `cooldown_secs` | 300 | Per rule and subject; 0 sends every match; max 604,800 |
| `enabled` | true | A disabled rule is validated but never evaluated |

Filters by kind. A key that does not apply to the kind is a load error.
List filters must not be empty; leave the key out to match everything.
`coins` compare without case.

| Kind | Source | Filters | Subject (cooldown key) |
|---|---|---|---|
| `liquidation` | stream | `min_usd`, `coins`, `exchanges` (hyperliquid, binance, bybit, okx), `side` (long, short) | `exchange:coin:side` |
| `whale_trade` | stream | `min_usd`, `coins`, `side` (buy, sell), `tags` | `coin:side` |
| `large_trade` | stream | same as `whale_trade` | `coin:side` |
| `position_change` | stream | `kinds` (opened, increased, reduced, closed, flipped), `min_usd` (on the size change), `coins`, `tags`, `wallets` | `wallet:coin:kind` |
| `near_liquidation` | every 60 s | `max_distance_pct` (default 5), `min_usd` (position value), `coins`, `tags` | `wallet:coin` |
| `funding` | every 60 s | `min_abs_hourly` (required, fraction, e.g. 0.0005 = 0.05 %/h), `coins` | `coin` |
| `oi_change` | every 60 s | `window` (required: 5m, 10m, 15m, 1h, 2h, 3h, 4h, 12h, 24h), `min_pct` (required, absolute change), `min_oi_usd` (larger of start and end OI), `coins` | `coin` |
| `hlp_flip` | stream | none | `hlp` |
| `hlp_sentiment` | every 60 s | `min_abs_z` (default 2), `hours` (1-168, default 24) | the signal name |
| `poly_whale` | stream | `min_usd` | `wallet:market` |

- `tags` match when the wallet (for trades: buyer or seller) carries any
  listed tag in the whale registry: `whale`, `watchlist`, `smart`, `dumb`,
  `hlp`, `liquidator`.
- `whale_trade` sees trades at or above the server's whale threshold
  (default $25,000); `large_trade` sees trades at or above the large-trade
  threshold (default $100,000).
- `near_liquidation` uses the mark price of the wallet's last snapshot. A
  position that stays near liquidation fires once per wallet and coin per
  cooldown.
- `hlp_sentiment` fires only with at least 30 one-minute samples in the window.

Limits: at most 200 rules and 20 channels, file at most 1 MiB, regular file
only (a symlink to a regular file is fine). Unknown keys anywhere are a load
error. Numbers must be finite and in range (for example `min_usd` 0 to 1e12,
`max_distance_pct` above 0 and at most 100, `min_abs_hourly` above 0 and at
most 1).

## Messages

Messages are short. USD amounts are grouped by thousands, prices are shown to about
five significant digits, and wallets are shortened to `0x1234…abcd` plus the
operator label and registry tags. Example:

```
Liquidation: BTC long $2,000,000
Hyperliquid · 20 BTC @ $100,000
Wallet 0x1234…abcd (Desk A) [whale, smart]
rule: big-liquidations
```

- Every line of a message is cleaned before it is escaped: control
  characters (newlines, tabs) collapse to one space and Unicode format
  characters (category Cf, such as U+202E, U+200B to U+200F, U+2066 to
  U+2069, U+FEFF) are dropped, so a wallet label or a Polymarket name cannot
  add a line or reorder text. Polymarket names, titles, outcomes and slugs
  are already cleaned and capped when they are fetched.
- Telegram: `parse_mode = HTML`; every dynamic value is HTML-escaped; link
  previews off; capped at 4,000 characters on line boundaries.
- Discord: plain `content` with markdown escaped, `@` followed by a
  zero-width space, and `allowed_mentions: {"parse": []}`; capped at 1,900
  characters.
- Webhook: `POST` with `Content-Type: application/json`, an
  `X-HLDL-Delivery` header and body
  `{"id", "rule", "kind", "time", "subject", "text", "data"}`. `id` is 32
  lowercase hex characters (128 bits), unique per alert and equal to
  `X-HLDL-Delivery`; `time` is epoch milliseconds; `data` is the matched
  event or state as JSON plus wallet label and tags.

## Webhook signatures

With `secret_env` set, each request carries:

- `X-HLDL-Timestamp`: Unix seconds.
- `X-HLDL-Signature`: `sha256=` + lowercase hex of
  HMAC-SHA256(key, `<timestamp>.<raw body>`).

To verify: recompute over the exact received body, compare in constant
time, and reject timestamps more than 5 minutes from your clock (replays).

Retries and duplicates: a retry (after HTTP 429, 5xx or a transport error)
sends the same body with the same `id`, and a fresh `X-HLDL-Timestamp` and
signature. A request your server handled but whose response was lost is sent
again. To process each alert once:

1. Verify the signature and the 5-minute timestamp window first.
2. Then dedupe on `id` (the body's, which the signature covers; the
   `X-HLDL-Delivery` header is the same value for routing and logs). Keep
   seen ids for at least 10 minutes: the attempts for one alert end within
   about 4 minutes (4 attempts of up to 10 s, waits capped at 60 s), and the
   timestamp window bounds replays.
3. Answer 2xx for a duplicate too, so it is not retried again.

```python
import hmac, hashlib, time
def verify(key: bytes, ts: str, body: bytes, sig: str) -> bool:
    if abs(time.time() - int(ts)) > 300:
        return False
    mac = hmac.new(key, ts.encode() + b"." + body, hashlib.sha256).hexdigest()
    return hmac.compare_digest("sha256=" + mac, sig)

seen = {}  # id -> first seen, epoch seconds; use a shared store with several workers

def first_delivery(alert_id: str) -> bool:
    now = time.time()
    for k in [k for k, t in seen.items() if now - t > 600]:
        del seen[k]
    if alert_id in seen:
        return False
    seen[alert_id] = now
    return True
```

## Delivery

- One bounded queue per channel. A full queue drops the alert and counts it.
- Sliding one-minute rate limit per channel (`rate_per_min`).
- Up to 4 attempts on HTTP 429, 5xx and transport errors. The wait is
  `Retry-After` (header, or Telegram `parameters.retry_after`, or Discord
  `retry_after`), else 1 s, 2 s, 4 s; every wait is capped at 60 s. Other
  4xx responses are not retried.
- 10 s request timeout. Redirects are not followed.
- Errors are logged with the channel name and HTTP status or a transport
  error with the URL removed. Tokens and URLs are never logged; `Debug`
  output of the config prints `Secret(***)`.
- At shutdown, alerts still queued are counted as dropped.

## Channels managed from the terminal

`hldl_alerts::ui` holds the settings the web terminal edits through
`/api/notify/*` (see `docs/API.md`, "Notification settings"): one Telegram
bot and chat, one Discord webhook with an optional user to mention, and at most
six rule templates, one per kind (`liquidation`, `whale_trade`,
`position_change`, `near_liquidation`, `hlp_flip`, `funding`).

- The server stores them in `$HLDL_DATA_DIR/notify.json` (schema version 1,
  mode 0600, at most 256 KiB). `UiSettings::from_json` validates every field
  and its errors name the field, never the value.
- `ui::merge` appends them to the TOML configuration: channels `ui-telegram`
  and `ui-discord`, rules `ui-<kind>`. The `ui-` prefix is reserved, so a TOML
  file that uses it fails to load. A rule whose channels are not configured is
  left out. A terminal `funding` rule fires at an absolute hourly rate of
  0.05 % or more.
- `Alerts::reconfigure` applies a new merged configuration without a restart.
  The engine keeps its rules and channels in one snapshot that is swapped
  under a lock. A channel whose name and settings are unchanged keeps its
  queue, worker and counters. A removed or changed channel's worker delivers
  what it already holds, then stops. Cooldowns are keyed by rule name, so
  they survive a reconfigure.
- Only `api.telegram.org` and `discord.com` / `discordapp.com` webhook URLs are
  accepted; generic webhooks stay TOML-only.
- Discord: with a mention configured, messages start with `<@id>` and send
  `allowed_mentions: {"users": [id]}` only, so nobody else is pinged.
- `ui::discover` calls `getMe`, then `getUpdates` without an offset and without
  `allowed_updates`, so it confirms no update and changes no bot setting. Each
  call times out after 5 s, both together after 10 s. A bot with a webhook
  cannot use `getUpdates`; that is reported, not fixed.
- `ui::send_test` sends one message without retries and returns the HTTP
  status plus the provider's short description on failure.

## Price alerts

`hldl_alerts::price` holds one-shot price alerts that the terminal creates
through `/api/notify/price_alerts` (see `docs/API.md`, "Price alerts").

- `Direction::infer(price, mid)` gives `above` when the price is over the mid and
  `below` when under; no mid or a price equal to it is an error. The server
  calls it at create and re-arm time.
- The engine compares the armed alerts with `Store.mids` every second. `above`
  fires at mid >= price, `below` at mid <= price; a mid that is not finite or
  not above 0 is ignored. A fire is sent to the
  alert's channels that are set up (`ui-telegram`, `ui-discord`; others are
  skipped) as one line, `BTC crossed above 45,000 (now 45,012.5) · note`, with
  the footer `rule: price-alert`, through the same formatter and escaping as
  rule messages. Fires do not count in `fired` and do not enter `recent`.
- The engine marks a fired alert in memory at once and reports it on the
  receiver from `Alerts::take_price_fires`; the receiver ends after the last
  fire once the price loop stopped on shutdown. The server saves
  `triggered_ms` and `triggered_px` in `notify.json`; a fire it cannot save
  shows as triggered at once and is saved with the next write. `Alerts::set_price_alerts` never re-arms an
  alert whose current arming (`id`, `armed_ms`) already fired, so a list read
  before the save lands cannot fire it twice. Re-arming moves `armed_ms`
  forward.
- `notify.json` keeps the list under `price_alerts` (left out when empty; the
  schema version stays 1). `UiSettings::from_json` checks at most 200 alerts,
  16-hex ids, the coin syntax, a price above 0, a cleaned note of at most 80
  characters and consistent triggered fields. The file limit is 256 KiB. A
  build without price alerts cannot read a `notify.json` that has them; remove
  `price_alerts` before downgrading.
- Fired alerts carry the kind `price_alert`, which is not a rule kind: the
  alerts file and the terminal's rule templates refuse it.

## Read-only views

`Alerts::rules()`, `Alerts::channels()`, `Alerts::recent(n)` (newest first,
last 1,000 kept) and `Alerts::stats()` serialize to JSON and hold no secret
or URL.
