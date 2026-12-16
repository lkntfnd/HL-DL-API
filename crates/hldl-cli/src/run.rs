//! Runs a command: calls the client, prints the result.

use std::io::Write as _;

use anyhow::{Context as _, Result};
use hldl_client::{
    BuyersQuery, ChangesQuery, Client, Error, Exchange, FillsQuery, FlowQuery, LevelsQuery,
    LiquidationQuery, LiquidationScope, Market, MoversQuery, NearLiquidationQuery, OiChangesQuery,
    PolyQuery, PositionsQuery, ReconnectPolicy, TradeQuery,
    types::{NearLiquidation, WhaleWallets},
};

use crate::{
    cli::{Cli, Command, Venue},
    render,
    table::Style,
};

struct Ctx {
    client: Client,
    json: bool,
    style: Style,
}

/// Writes `text` to stdout, with a final newline.
fn emit(text: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes())?;
    if !text.ends_with('\n') {
        out.write_all(b"\n")?;
    }
    out.flush()?;
    Ok(())
}

impl Ctx {
    /// Prints the JSON text with `--json`, else the human text.
    fn show_with(
        &self,
        json: impl FnOnce() -> serde_json::Result<String>,
        human: impl FnOnce(Style) -> String,
    ) -> Result<()> {
        if self.json {
            emit(&json().context("cannot encode the response")?)
        } else {
            emit(&human(self.style))
        }
    }
}

/// `show!(ctx, &value, |style| text)`: `--json` prints `value`, else `text`.
macro_rules! show {
    ($ctx:expr, $value:expr, $human:expr) => {
        $ctx.show_with(|| serde_json::to_string_pretty($value), $human)
    };
}

fn client(cli: &Cli) -> Result<Client> {
    let mut b = Client::builder(&cli.url)
        .timeout(cli.timeout)
        .allow_insecure_http(cli.allow_insecure_http)
        .user_agent(format!("hldl-cli/{}", env!("CARGO_PKG_VERSION")));
    if let Some(key) = cli.key.as_ref().and_then(|k| k.value()) {
        b = b.api_key(key);
    }
    Ok(b.build()?)
}

fn now() -> i64 {
    hldl_core::now_ms()
}

fn market_matches(market: Option<Market>, coin: &str) -> bool {
    match market {
        Some(Market::Crypto) => !coin.contains(':'),
        Some(Market::Hip3) => coin.contains(':'),
        Some(Market::All) | None => true,
    }
}

/// `--near-liq` with the coin and market filters the endpoint lacks.
async fn near_liq(
    client: &Client,
    pct: f64,
    coin: Option<&str>,
    market: Option<Market>,
    limit: u32,
) -> Result<NearLiquidation, Error> {
    let filtered = coin.is_some() || matches!(market, Some(Market::Crypto | Market::Hip3));
    let fetch = if filtered { 1_000 } else { limit };
    let mut n = client
        .near_liquidation(
            &NearLiquidationQuery::default()
                .max_distance_pct(pct)
                .limit(fetch),
        )
        .await?;
    n.data.retain(|p| {
        let c: &str = &p.position.item.coin;
        coin.is_none_or(|want| want.eq_ignore_ascii_case(c)) && market_matches(market, c)
    });
    n.data.truncate(limit as usize);
    n.count = n.data.len();
    Ok(n)
}

pub async fn run(cli: Cli) -> Result<()> {
    let ctx = Ctx {
        client: client(&cli)?,
        json: cli.json,
        style: Style::detect(),
    };
    let c = &ctx.client;
    match cli.command {
        Command::Health => {
            let h = c.health().await?;
            show!(ctx, &h, |s| render::health(&h, now(), s))
        }
        Command::Status => {
            let st = c.status().await?;
            show!(ctx, &st, |s| render::status(&st, now(), s))
        }
        Command::Liq {
            window,
            exchange,
            coin,
            min_usd,
            limit,
        } => {
            let mut q = LiquidationQuery::default().limit(limit);
            if let Some(coin) = coin {
                q = q.coin(coin);
            }
            if let Some(m) = min_usd {
                q = q.min_usd(m);
            }
            let scope = match exchange {
                Venue::All => LiquidationScope::All,
                Venue::One(Exchange::Hyperliquid) => LiquidationScope::Hyperliquid,
                Venue::One(e) => LiquidationScope::Exchange(e),
            };
            let l = c.liquidations_in(scope, window, &q).await?;
            show!(ctx, &l, |s| render::liquidations(&l, s))
        }
        Command::LiqTotals { by_exchange } => {
            let t = c.liquidation_totals().await?;
            show!(ctx, &t, |s| render::liq_totals(&t, by_exchange, s))
        }
        Command::Whales {
            coin,
            limit,
            wallets,
            buyers,
        } => {
            if wallets {
                let w: WhaleWallets = c.whale_wallets().await?;
                show!(ctx, &w, |s| render::whale_wallets(
                    &w,
                    now(),
                    limit as usize,
                    s
                ))
            } else if buyers {
                let mut q = BuyersQuery::default().limit(limit);
                if let Some(coin) = coin {
                    q = q.coin(coin);
                }
                let b = c.buyers(&q).await?;
                show!(ctx, &b, |s| render::buyers(&b, now(), limit as usize, s))
            } else {
                let mut q = TradeQuery::default().limit(limit);
                if let Some(coin) = coin {
                    q = q.coin(coin);
                }
                let t = c.whales(&q).await?;
                show!(ctx, &t, |s| render::trades(&t, s))
            }
        }
        Command::Positions {
            coin,
            market,
            near_liq: pct,
            limit,
        } => {
            if let Some(pct) = pct {
                let n = near_liq(c, pct, coin.as_deref(), market, limit).await?;
                show!(ctx, &n, |s| render::near_liquidation(&n, s))
            } else {
                let mut q = PositionsQuery::default().limit(limit);
                if let Some(coin) = coin {
                    q = q.coin(coin);
                }
                if let Some(m) = market {
                    q = q.market(m);
                }
                let p = c.positions(&q).await?;
                show!(ctx, &p, |s| render::top_positions(&p, s))
            }
        }
        Command::Changes {
            coin,
            kind,
            tag,
            min_usd,
            hours,
            limit,
        } => {
            let mut q = ChangesQuery::default().limit(limit);
            if let Some(coin) = coin {
                q = q.coin(coin);
            }
            if let Some(k) = kind {
                q = q.kind(k);
            }
            if let Some(t) = tag {
                q = q.tag(t);
            }
            if let Some(m) = min_usd {
                q = q.min_usd(m);
            }
            if let Some(h) = hours {
                q = q.hours(h);
            }
            let ch = c.position_changes(&q).await?;
            show!(ctx, &ch, |s| render::changes(&ch, s))
        }
        Command::Levels {
            coin,
            band_pct,
            range_pct,
        } => {
            let mut q = LevelsQuery::default();
            if let Some(b) = band_pct {
                q = q.band_pct(b);
            }
            if let Some(r) = range_pct {
                q = q.range_pct(r);
            }
            let l = c.liquidation_levels(&coin, &q).await?;
            show!(ctx, &l, |s| render::levels(&l, s))
        }
        Command::Smart { signals, limit } => match signals {
            Some(w) => {
                let sig = c.smart_signals(w).await?;
                show!(ctx, &sig, |s| render::smart_signals(
                    &sig,
                    limit as usize,
                    s
                ))
            }
            None => {
                let b = c.smart_leaderboard(Some(limit)).await?;
                show!(ctx, &b, |s| render::smart_leaderboard(&b, s))
            }
        },
        Command::Hlp {
            sentiment,
            flips,
            hours,
            limit,
        } => {
            if sentiment {
                let r = c.hlp_sentiment(hours).await?;
                show!(ctx, &r, |s| render::hlp_sentiment(&r, s))
            } else if flips {
                let f = c.hlp_flips(Some(limit)).await?;
                show!(ctx, &f, |s| render::hlp_flips(&f, s))
            } else {
                let p = c.hlp_positions(false).await?;
                show!(ctx, &p, |s| render::hlp_positions(&p, s))
            }
        }
        Command::Flow { window, cvd, limit } => {
            if let Some(coin) = cvd {
                let v = c.cvd(&coin, window).await?;
                show!(ctx, &v, |s| render::cvd(&v, s))
            } else if let Some(w) = window {
                let f = c.imbalance(w).await?;
                show!(ctx, &f, |s| render::flow_window(&f, limit, s))
            } else {
                let o = c.orderflow().await?;
                show!(ctx, &o, |s| render::orderflow(&o, s))
            }
        }
        Command::Funding { coin, sort, limit } => match coin {
            Some(coin) => {
                let r = c.funding_coin(&coin).await?;
                show!(ctx, &r, |s| render::funding_coin(&r, now(), s))
            }
            None => {
                let f = c.funding(sort).await?;
                show!(ctx, &f, |s| render::funding_list(&f, limit, s))
            }
        },
        Command::Oi {
            window,
            coin,
            hours,
            limit,
        } => match coin {
            Some(coin) => {
                let o = c.open_interest(&coin, hours).await?;
                show!(ctx, &o, |s| render::oi_series(&o, s))
            }
            None => {
                let mut q = OiChangesQuery::default().limit(limit);
                if let Some(w) = window {
                    q = q.window(w);
                }
                let o = c.open_interest_changes(&q).await?;
                show!(ctx, &o, |s| render::oi_changes(&o, s))
            }
        },
        Command::Movers { by, window, limit } => {
            let mut q = MoversQuery::default().limit(limit);
            if let Some(b) = by {
                q = q.by(b);
            }
            if let Some(w) = window {
                q = q.window(w);
            }
            let m = c.movers(&q).await?;
            show!(ctx, &m, |s| render::movers(&m, s))
        }
        Command::Price { coin } => {
            let p = c.price(&coin).await?;
            show!(ctx, &p, |s| render::price(&p, now(), s))
        }
        Command::Wallet {
            address,
            fills,
            flow_minutes,
        } => wallet(&ctx, &address, fills, flow_minutes).await,
        Command::Poly {
            min_usd,
            limit,
            traders,
        } => {
            if traders {
                let t = c.poly_profitable_traders().await?;
                show!(ctx, &t, |s| {
                    let mut shown = t.clone();
                    shown.data.truncate(limit as usize);
                    render::poly_traders(&shown, s)
                })
            } else {
                let mut q = PolyQuery::default().limit(limit);
                if let Some(m) = min_usd {
                    q = q.min_usd(m);
                }
                let w = c.poly_whales(&q).await?;
                show!(ctx, &w, |s| render::poly_whales(&w, s))
            }
        }
        Command::Watch { topics } => watch(&ctx, &topics).await,
    }
}

async fn wallet(
    ctx: &Ctx,
    address: &str,
    fills: Option<u32>,
    flow_minutes: Option<u32>,
) -> Result<()> {
    let c = &ctx.client;
    let positions = c.user_positions(address).await?;
    let fills = match fills {
        Some(n) => Some(
            c.user_fills(address, &FillsQuery::default().limit(n))
                .await?,
        ),
        None => None,
    };
    let flow = match flow_minutes {
        Some(m) => Some(c.user_flow(address, &FlowQuery::minutes_window(m)).await?),
        None => None,
    };
    if ctx.json {
        let v = serde_json::json!({"positions": positions, "fills": fills, "flow": flow});
        return emit(&serde_json::to_string_pretty(&v)?);
    }
    let mut out = render::wallet_positions(&positions, ctx.style);
    if let Some(f) = &fills {
        out.push('\n');
        out.push_str(&render::fills(f, ctx.style));
    }
    if let Some(f) = &flow {
        out.push('\n');
        out.push_str(&render::wallet_flow(f, ctx.style));
    }
    emit(&out)
}

async fn watch(ctx: &Ctx, topics: &[hldl_client::Topic]) -> Result<()> {
    use futures_util::StreamExt as _;
    let mut events = ctx
        .client
        .stream_reconnecting(topics, ReconnectPolicy::default());
    let mut last_error: Option<Error> = None;
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return Ok(()),
            item = events.next() => match item {
                None => {
                    return match last_error {
                        Some(e) => Err(e.into()),
                        None => Ok(()),
                    };
                }
                Some(Ok(event)) => {
                    last_error = None;
                    if ctx.json {
                        emit(&serde_json::to_string(&event)?)?;
                    } else {
                        emit(&render::event_line(&event, ctx.style))?;
                    }
                }
                Some(Err(e)) => {
                    eprintln!("warning: {e}{}", if e.is_decode() { "" } else { "; reconnecting" });
                    last_error = Some(e);
                }
            },
        }
    }
}

/// The text printed to stderr for a failed run. API errors carry their code.
pub fn describe(e: &anyhow::Error) -> String {
    let client_error = e.downcast_ref::<Error>();
    if let Some(Error::Api {
        code,
        message,
        retry_after,
        ..
    }) = client_error
    {
        let mut s = format!("error[{code}]: {message}");
        if let Some(d) = retry_after {
            s.push_str(&format!(" (retry in {}s)", d.as_secs()));
        }
        if code == "missing_api_key" {
            s.push_str("\nhint: set HLDL_KEY or pass --key");
        }
        return s;
    }
    match client_error {
        // The client's messages leave out the transport cause; append it.
        Some(Error::Http(inner)) => {
            let mut s = format!("error: {e}");
            let mut cause = std::error::Error::source(inner);
            while let Some(c) = cause {
                s.push_str(&format!(": {c}"));
                cause = c.source();
            }
            s
        }
        Some(other) => format!("error: {other}"),
        None => format!("error: {e:#}"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn api_errors_show_their_code() {
        let e: anyhow::Error = Error::Api {
            status: 404,
            code: "unknown_coin".into(),
            message: "unknown coin".into(),
            retry_after: None,
        }
        .into();
        assert_eq!(describe(&e), "error[unknown_coin]: unknown coin");
        let e: anyhow::Error = Error::Api {
            status: 429,
            code: "rate_limited".into(),
            message: "slow down".into(),
            retry_after: Some(Duration::from_secs(7)),
        }
        .into();
        assert_eq!(describe(&e), "error[rate_limited]: slow down (retry in 7s)");
        let e: anyhow::Error = Error::Api {
            status: 401,
            code: "missing_api_key".into(),
            message: "no key".into(),
            retry_after: None,
        }
        .into();
        assert!(describe(&e).contains("HLDL_KEY"));
    }

    #[test]
    fn other_errors_have_no_code() {
        let e: anyhow::Error = Error::InvalidInput("bad window".into()).into();
        assert_eq!(describe(&e), "error: invalid input: bad window");
        let e = anyhow::anyhow!("boom");
        assert_eq!(describe(&e), "error: boom");
    }

    #[test]
    fn market_filter() {
        assert!(market_matches(None, "BTC"));
        assert!(market_matches(Some(Market::All), "xyz:TSLA"));
        assert!(market_matches(Some(Market::Crypto), "BTC"));
        assert!(!market_matches(Some(Market::Crypto), "xyz:TSLA"));
        assert!(market_matches(Some(Market::Hip3), "xyz:TSLA"));
        assert!(!market_matches(Some(Market::Hip3), "BTC"));
    }
}
