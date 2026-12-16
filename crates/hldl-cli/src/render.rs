//! Human output: every function turns a typed response into text. Nothing
//! here does I/O, so each one is tested on fixed data.

use hldl_client::{
    Event, Exchange, Side,
    types::{
        Buyers, ChangeKind, Cvd, Feed, Fills, FlowSummary, FundingList, FundingRow, Health,
        HlpFlips, HlpPositions, HlpSentimentReport, LiquidationLevels, LiquidationList,
        LiquidationTotals, Millis, Movers, NearLiquidation, OiChanges, OiSeries, OrderFlow,
        PolyTraders, PolyWhales, Position, PositionChanges, Price, SmartLeaderboard, SmartSignals,
        Status, TopPositions, TradeList, TradeSide, WalletFlow, WhaleWallets,
    },
};

use crate::{
    fmt::{self, NONE},
    table::{Align, Cell, Style, Table, Tone},
};

use Align::{Left, Right};

fn side_cell(side: Side) -> Cell {
    match side {
        Side::Long => Cell::toned("long", Tone::Good),
        Side::Short => Cell::toned("short", Tone::Bad),
    }
}

fn trade_side_cell(side: TradeSide) -> Cell {
    match side {
        TradeSide::Buy => Cell::toned("buy", Tone::Good),
        TradeSide::Sell => Cell::toned("sell", Tone::Bad),
    }
}

fn signed_cell(x: f64) -> Cell {
    Cell::toned(fmt::signed_usd(x), Tone::sign(x))
}

fn pct_cell(x: f64) -> Cell {
    Cell::toned(fmt::pct(x), Tone::sign(x))
}

fn venue(e: Exchange) -> &'static str {
    hldl_client::params::exchange_name(e)
}

fn titled(style: Style, title: &str, table: &Table) -> String {
    if table.is_empty() {
        format!("{}\n  none\n", style.bold(title))
    } else {
        format!("{}\n{}", style.bold(title), table.render(style))
    }
}

fn feeds_table(feeds: &[Feed], now: Millis, errors: bool, style: Style) -> String {
    let mut cols = vec![
        ("feed", Left),
        ("state", Left),
        ("last", Right),
        ("messages", Right),
        ("reconnects", Right),
        ("errors", Right),
    ];
    if errors {
        cols.push(("last error", Left));
    }
    let mut t = Table::new(&cols);
    for f in feeds {
        let mut row = vec![
            Cell::new(&f.name),
            if f.connected {
                Cell::toned("up", Tone::Good)
            } else {
                Cell::toned("down", Tone::Bad)
            },
            Cell::new(f.last_message.map_or(NONE.to_owned(), |t| fmt::ago(t, now))),
            Cell::new(f.messages.to_string()),
            Cell::new(f.reconnects.to_string()),
            Cell::new(f.errors.to_string()),
        ];
        if errors {
            row.push(Cell::new(f.last_error.as_deref().unwrap_or(NONE)));
        }
        t.push(row);
    }
    t.render(style)
}

fn status_tone(status: &str) -> Tone {
    if status == "ok" {
        Tone::Good
    } else {
        Tone::Bad
    }
}

pub fn health(h: &Health, now: Millis, style: Style) -> String {
    format!(
        "status {}  uptime {}\n{}",
        style.tone(status_tone(&h.status), &h.status),
        fmt::uptime(h.uptime_secs),
        feeds_table(&h.feeds, now, false, style)
    )
}

pub fn status(s: &Status, now: Millis, style: Style) -> String {
    format!(
        "status {}  version {}  uptime {}\nupstream budget {} of {} per minute  open streams {}\n{}",
        style.tone(status_tone(&s.status), &s.status),
        s.version,
        fmt::uptime(s.uptime_secs),
        s.hl_budget_remaining,
        s.hl_budget_per_min,
        s.open_streams,
        feeds_table(&s.feeds, now, true, style)
    )
}

pub fn liquidations(l: &LiquidationList, style: Style) -> String {
    let mut out = format!(
        "{} {}: {} liquidations, {} (longs {} / {}, shorts {} / {}){}\n",
        l.exchange,
        l.window,
        l.count,
        fmt::usd(l.total_usd),
        l.long_count,
        fmt::usd(l.long_usd),
        l.short_count,
        fmt::usd(l.short_usd),
        if l.truncated { ", list truncated" } else { "" }
    );
    let mut t = Table::new(&[
        ("time", Left),
        ("venue", Left),
        ("coin", Left),
        ("side", Left),
        ("price", Right),
        ("size", Right),
        ("wallet", Left),
    ]);
    for r in &l.data {
        let x = &r.liquidation;
        t.push(vec![
            Cell::new(fmt::datetime(x.time)),
            Cell::new(venue(x.exchange)),
            Cell::new(&*x.coin),
            side_cell(x.side),
            Cell::new(fmt::px(x.px)),
            Cell::new(fmt::usd(x.notional)),
            Cell::new(
                x.user
                    .as_ref()
                    .map_or(NONE.to_owned(), |u| fmt::who(r.label.as_deref(), u)),
            ),
        ]);
    }
    out.push_str(&t.render(style));
    out
}

pub fn liq_totals(t: &LiquidationTotals, by_exchange: bool, style: Style) -> String {
    let mut table = Table::new(&[
        ("window", Left),
        ("events", Right),
        ("total", Right),
        ("longs", Right),
        ("shorts", Right),
    ]);
    for (w, x) in t.windows.iter() {
        table.push(vec![
            Cell::new(w),
            Cell::new(x.totals.count.to_string()),
            Cell::new(fmt::usd(x.totals.total_usd)),
            Cell::new(fmt::usd(x.totals.long_usd)),
            Cell::new(fmt::usd(x.totals.short_usd)),
        ]);
    }
    let mut out = titled(style, "liquidations, all venues", &table);
    if by_exchange {
        let mut per = Table::new(&[
            ("window", Left),
            ("venue", Left),
            ("events", Right),
            ("total", Right),
            ("longs", Right),
            ("shorts", Right),
        ]);
        for (w, x) in t.windows.iter() {
            for (e, s) in x.by_exchange.iter() {
                per.push(vec![
                    Cell::new(w),
                    Cell::new(e),
                    Cell::new(s.count.to_string()),
                    Cell::new(fmt::usd(s.total_usd)),
                    Cell::new(fmt::usd(s.long_usd)),
                    Cell::new(fmt::usd(s.short_usd)),
                ]);
            }
        }
        out.push('\n');
        out.push_str(&titled(style, "per venue", &per));
    }
    out
}

pub fn trades(l: &TradeList, style: Style) -> String {
    let mut t = Table::new(&[
        ("time", Left),
        ("coin", Left),
        ("side", Left),
        ("price", Right),
        ("size", Right),
        ("buyer", Left),
        ("seller", Left),
    ]);
    for r in &l.data {
        let x = &r.trade;
        t.push(vec![
            Cell::new(fmt::datetime(x.time)),
            Cell::new(&*x.coin),
            trade_side_cell(x.side),
            Cell::new(fmt::px(x.px)),
            Cell::new(fmt::usd(x.notional)),
            Cell::new(
                x.buyer
                    .as_ref()
                    .map_or(NONE.to_owned(), |a| fmt::who(r.buyer_label.as_deref(), a)),
            ),
            Cell::new(
                x.seller
                    .as_ref()
                    .map_or(NONE.to_owned(), |a| fmt::who(r.seller_label.as_deref(), a)),
            ),
        ]);
    }
    titled(style, &format!("{} trades, newest first", l.count), &t)
}

pub fn whale_wallets(w: &WhaleWallets, now: Millis, limit: usize, style: Style) -> String {
    let mut t = Table::new(&[
        ("wallet", Left),
        ("volume", Right),
        ("trades", Right),
        ("tags", Left),
        ("last seen", Right),
    ]);
    for x in w.data.iter().take(limit) {
        t.push(vec![
            Cell::new(fmt::who(x.label.as_deref(), &x.info.address)),
            Cell::new(fmt::usd(x.info.volume_usd)),
            Cell::new(x.info.trades.to_string()),
            Cell::new(fmt::tags(&x.info.tags)),
            Cell::new(fmt::ago(x.info.last_seen, now)),
        ]);
    }
    titled(style, &format!("{} whale wallets", w.count), &t)
}

pub fn buyers(b: &Buyers, now: Millis, limit: usize, style: Style) -> String {
    let mut t = Table::new(&[
        ("buyer", Left),
        ("bought", Right),
        ("trades", Right),
        ("tags", Left),
        ("last", Right),
    ]);
    for x in b.by_buyer.iter().take(limit) {
        t.push(vec![
            Cell::new(fmt::who(x.label.as_deref(), &x.address)),
            Cell::new(fmt::usd(x.buy_usd)),
            Cell::new(x.trades.to_string()),
            Cell::new(fmt::tags(&x.tags)),
            Cell::new(fmt::ago(x.last_time, now)),
        ]);
    }
    titled(
        style,
        &format!(
            "{} taker buys of at least {}, {} in total",
            b.count,
            fmt::usd(b.min_usd),
            fmt::usd(b.total_usd)
        ),
        &t,
    )
}

fn position_row(p: &Position, label: Option<&str>) -> Vec<Cell> {
    let dist = p
        .distance_to_liq_pct()
        .map_or(NONE.to_owned(), fmt::pct_plain);
    vec![
        Cell::new(fmt::who(label, &p.address)),
        Cell::new(&*p.coin),
        Cell::new(fmt::usd(p.notional)),
        Cell::new(fmt::px(p.entry_px)),
        Cell::new(p.mark_px.map_or(NONE.to_owned(), fmt::px)),
        Cell::new(p.liquidation_px.map_or(NONE.to_owned(), fmt::px)),
        Cell::new(dist),
        signed_cell(p.unrealized_pnl),
        Cell::new(
            p.leverage
                .map_or(NONE.to_owned(), |l| format!("{}x", fmt::compact(l))),
        ),
    ]
}

const POSITION_COLUMNS: [(&str, Align); 9] = [
    ("wallet", Left),
    ("coin", Left),
    ("notional", Right),
    ("entry", Right),
    ("mark", Right),
    ("liq", Right),
    ("to liq", Right),
    ("uPnL", Right),
    ("lev", Right),
];

pub fn top_positions(p: &TopPositions, style: Style) -> String {
    let mut out = String::new();
    for (title, rows) in [("longs", &p.longs), ("shorts", &p.shorts)] {
        let mut t = Table::new(&POSITION_COLUMNS);
        for r in rows {
            t.push(position_row(&r.item, r.label.as_deref()));
        }
        let coin = p.coin.as_deref().unwrap_or("all coins");
        out.push_str(&titled(
            style,
            &format!("top {title}, {coin}, market {}", p.market),
            &t,
        ));
        out.push('\n');
    }
    out.trim_end().to_owned() + "\n"
}

pub fn near_liquidation(n: &NearLiquidation, style: Style) -> String {
    let mut t = Table::new(&[
        ("wallet", Left),
        ("coin", Left),
        ("side", Left),
        ("notional", Right),
        ("mark", Right),
        ("liq", Right),
        ("to liq", Right),
    ]);
    for r in &n.data {
        let p = &r.position.item;
        t.push(vec![
            Cell::new(fmt::who(r.position.label.as_deref(), &p.address)),
            Cell::new(&*p.coin),
            side_cell(p.side),
            Cell::new(fmt::usd(p.notional)),
            Cell::new(p.mark_px.map_or(NONE.to_owned(), fmt::px)),
            Cell::new(p.liquidation_px.map_or(NONE.to_owned(), fmt::px)),
            Cell::toned(
                r.distance_to_liq_pct
                    .map_or(NONE.to_owned(), fmt::pct_plain),
                Tone::Bad,
            ),
        ]);
    }
    titled(
        style,
        &format!(
            "{} positions within {} of liquidation",
            n.data.len(),
            fmt::pct_plain(n.max_distance_pct)
        ),
        &t,
    )
}

fn kind_cell(k: ChangeKind) -> Cell {
    match k {
        ChangeKind::Opened => Cell::toned("opened", Tone::Good),
        ChangeKind::Increased => Cell::toned("increased", Tone::Good),
        ChangeKind::Reduced => Cell::toned("reduced", Tone::Bad),
        ChangeKind::Closed => Cell::toned("closed", Tone::Bad),
        ChangeKind::Flipped => Cell::toned("flipped", Tone::Plain),
    }
}

pub fn changes(c: &PositionChanges, style: Style) -> String {
    let mut t = Table::new(&[
        ("time", Left),
        ("wallet", Left),
        ("coin", Left),
        ("change", Left),
        ("before", Right),
        ("after", Right),
        ("delta", Right),
        ("price", Right),
    ]);
    for r in &c.data {
        let x = &r.item;
        t.push(vec![
            Cell::new(fmt::datetime(x.time)),
            Cell::new(fmt::who(r.label.as_deref(), &x.address)),
            Cell::new(&*x.coin),
            kind_cell(x.kind),
            Cell::new(fmt::compact(x.size_before)),
            Cell::new(fmt::compact(x.size_after)),
            Cell::new(fmt::usd(x.delta_usd)),
            Cell::new(fmt::px(x.px)),
        ]);
    }
    titled(
        style,
        &format!(
            "{} position changes in {}h{}",
            c.count,
            c.hours,
            if c.truncated { ", list truncated" } else { "" }
        ),
        &t,
    )
}

pub fn levels(l: &LiquidationLevels, style: Style) -> String {
    let max = l
        .levels
        .iter()
        .map(|x| x.long_usd.max(x.short_usd))
        .fold(0.0_f64, f64::max);
    let mut t = Table::new(&[
        ("from", Right),
        ("to", Right),
        ("long USD", Right),
        ("short USD", Right),
        ("n", Right),
        ("", Left),
    ]);
    for x in &l.levels {
        let usd = x.long_usd.max(x.short_usd);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width = if max > 0.0 {
            (usd / max * 20.0).ceil() as usize
        } else {
            0
        };
        let tone = if x.long_usd >= x.short_usd {
            Tone::Good
        } else {
            Tone::Bad
        };
        t.push(vec![
            Cell::new(fmt::px(x.price_low)),
            Cell::new(fmt::px(x.price_high)),
            Cell::new(fmt::usd(x.long_usd)),
            Cell::new(fmt::usd(x.short_usd)),
            Cell::new(x.positions.to_string()),
            Cell::toned("#".repeat(width), tone),
        ]);
    }
    format!(
        "{} liquidation levels, mark {}, bands of {}% within {}%\nlongs {}, shorts {}, {} positions\n{}",
        l.coin,
        fmt::px(l.mark_px),
        fmt::compact(l.band_pct),
        fmt::compact(l.range_pct),
        fmt::usd(l.total_long_usd),
        fmt::usd(l.total_short_usd),
        l.positions,
        if t.is_empty() {
            "  none\n".to_owned()
        } else {
            t.render(style)
        }
    )
}

pub fn smart_leaderboard(b: &SmartLeaderboard, style: Style) -> String {
    let mut t = Table::new(&[
        ("#", Right),
        ("wallet", Left),
        ("30d PnL", Right),
        ("equity", Right),
        ("long", Right),
        ("short", Right),
        ("net", Right),
        ("pos", Right),
        ("top", Left),
    ]);
    for r in &b.data {
        let s = &r.stats.item;
        let name = match (&r.stats.label, &s.display_name) {
            (Some(l), _) if !l.is_empty() => l.clone(),
            (_, Some(n)) if !n.is_empty() => n.clone(),
            _ => fmt::short_addr(&s.address),
        };
        let top = r.positions.top.first().map_or(NONE.to_owned(), |p| {
            format!(
                "{} {} {}",
                p.coin,
                if p.side == Side::Long {
                    "long"
                } else {
                    "short"
                },
                fmt::usd(p.notional)
            )
        });
        t.push(vec![
            Cell::new(r.rank.to_string()),
            Cell::new(name),
            signed_cell(s.pnl_month),
            Cell::new(fmt::usd(s.account_value)),
            Cell::new(fmt::usd(r.positions.long_usd)),
            Cell::new(fmt::usd(r.positions.short_usd)),
            signed_cell(r.positions.net_usd),
            Cell::new(r.positions.count.to_string()),
            Cell::new(top),
        ]);
    }
    titled(style, "smart-money leaderboard", &t)
}

pub fn smart_signals(s: &SmartSignals, limit: usize, style: Style) -> String {
    let mut t = Table::new(&[
        ("coin", Left),
        ("signal", Left),
        ("smart net", Right),
        ("change", Right),
        ("dumb net", Right),
        ("change", Right),
        ("smart L/S", Right),
    ]);
    for x in s.data.iter().take(limit) {
        let tone = match x.signal.as_str() {
            "accumulating" => Tone::Good,
            "distributing" => Tone::Bad,
            _ => Tone::Plain,
        };
        t.push(vec![
            Cell::new(&x.coin),
            Cell::toned(&x.signal, tone),
            Cell::new(fmt::usd(x.smart_net_usd)),
            signed_cell(x.smart_net_change_usd),
            Cell::new(fmt::usd(x.dumb_net_usd)),
            signed_cell(x.dumb_net_change_usd),
            Cell::new(format!(
                "{}/{}",
                x.smart_long_wallets, x.smart_short_wallets
            )),
        ]);
    }
    titled(style, &format!("smart-money signals, {}", s.window), &t)
}

pub fn hlp_positions(p: &HlpPositions, style: Style) -> String {
    let head = match &p.summary {
        Some(s) => format!(
            "HLP: equity {}, {} strategies, {} positions, net delta {}, gross {}\n",
            fmt::usd(s.account_value),
            s.strategies,
            s.positions,
            fmt::signed_usd(s.net_delta_usd),
            fmt::usd(s.gross_usd)
        ),
        None => "HLP: no vault has been read yet\n".to_owned(),
    };
    let mut t = Table::new(&[
        ("coin", Left),
        ("net USD", Right),
        ("size", Right),
        ("vaults", Right),
    ]);
    for x in &p.combined {
        t.push(vec![
            Cell::new(&*x.coin),
            signed_cell(x.notional_usd),
            Cell::new(fmt::compact(x.size)),
            Cell::new(x.strategies.to_string()),
        ]);
    }
    format!(
        "{head}{}",
        if t.is_empty() {
            String::new()
        } else {
            t.render(style)
        }
    )
}

pub fn hlp_sentiment(r: &HlpSentimentReport, style: Style) -> String {
    match &r.sentiment {
        None => "HLP sentiment: no vault has been read yet\n".to_owned(),
        Some(s) => {
            let tone = if s.signal.contains("short") {
                Tone::Bad
            } else if s.signal.contains("long") {
                Tone::Good
            } else {
                Tone::Plain
            };
            format!(
                "HLP net delta {} over {}h ({} samples)\nmean {}  std {}  z {:+.2}  percentile {:.0}\nsignal {}\n",
                fmt::signed_usd(s.net_delta_usd),
                s.window_hours,
                s.samples,
                fmt::signed_usd(s.mean_usd),
                fmt::usd(s.std_usd),
                s.z_score,
                s.percentile,
                style.tone(tone, &s.signal)
            )
        }
    }
}

pub fn hlp_flips(f: &HlpFlips, style: Style) -> String {
    let mut t = Table::new(&[
        ("time", Left),
        ("from", Right),
        ("to", Right),
        ("BTC", Right),
        ("ETH", Right),
    ]);
    for x in &f.data {
        t.push(vec![
            Cell::new(fmt::datetime(x.time)),
            signed_cell(x.from_delta_usd),
            signed_cell(x.to_delta_usd),
            Cell::new(x.btc_px.map_or(NONE.to_owned(), fmt::px)),
            Cell::new(x.eth_px.map_or(NONE.to_owned(), fmt::px)),
        ]);
    }
    titled(style, "HLP net-delta flips, newest first", &t)
}

pub fn orderflow(o: &OrderFlow, style: Style) -> String {
    let mut t = Table::new(&[
        ("window", Left),
        ("buys", Right),
        ("sells", Right),
        ("net", Right),
        ("imbalance", Right),
        ("trades", Right),
    ]);
    for (w, s) in o.windows.iter() {
        let x = &s.total;
        t.push(vec![
            Cell::new(w),
            Cell::new(fmt::usd(x.buy_usd)),
            Cell::new(fmt::usd(x.sell_usd)),
            signed_cell(x.net_usd),
            Cell::toned(fmt::ratio_pct(x.imbalance), Tone::sign(x.imbalance)),
            Cell::new((x.buy_count + x.sell_count).to_string()),
        ]);
    }
    titled(style, "order flow, all coins", &t)
}

pub fn flow_window(f: &FlowSummary, limit: usize, style: Style) -> String {
    let mut t = Table::new(&[
        ("coin", Left),
        ("buys", Right),
        ("sells", Right),
        ("net", Right),
        ("imbalance", Right),
        ("trades", Right),
    ]);
    for x in std::iter::once(&f.total).chain(f.coins.iter().take(limit)) {
        t.push(vec![
            Cell::new(&*x.coin),
            Cell::new(fmt::usd(x.buy_usd)),
            Cell::new(fmt::usd(x.sell_usd)),
            signed_cell(x.net_usd),
            Cell::toned(fmt::ratio_pct(x.imbalance), Tone::sign(x.imbalance)),
            Cell::new((x.buy_count + x.sell_count).to_string()),
        ]);
    }
    titled(style, &format!("order flow, {}", f.window), &t)
}

pub fn cvd(c: &Cvd, style: Style) -> String {
    let mut t = Table::new(&[("time", Left), ("delta", Right), ("cvd", Right)]);
    let skip = c.points.len().saturating_sub(10);
    for p in c.points.iter().skip(skip) {
        t.push(vec![
            Cell::new(fmt::clock(p.time)),
            signed_cell(p.delta),
            signed_cell(p.cvd),
        ]);
    }
    titled(
        style,
        &format!(
            "{} cumulative volume delta, {}, last {} minutes",
            c.coin,
            c.window,
            c.points.len().min(10)
        ),
        &t,
    )
}

fn predicted(r: &FundingRow) -> String {
    if r.predicted.is_empty() {
        return NONE.to_owned();
    }
    r.predicted
        .iter()
        .map(|v| format!("{} {}", v.venue, fmt::funding_hourly(v.rate_hourly)))
        .collect::<Vec<_>>()
        .join("  ")
}

pub fn funding_list(f: &FundingList, limit: usize, style: Style) -> String {
    let mut t = Table::new(&[
        ("coin", Left),
        ("hourly", Right),
        ("annualized", Right),
        ("predicted (hourly)", Left),
    ]);
    for r in f.data.iter().take(limit) {
        let hourly = r.funding_hourly;
        t.push(vec![
            Cell::new(&r.coin),
            Cell::toned(
                hourly.map_or(NONE.to_owned(), fmt::funding_hourly),
                Tone::sign(hourly.unwrap_or(0.0)),
            ),
            Cell::new(r.funding_annualized_pct.map_or(NONE.to_owned(), fmt::pct)),
            Cell::new(predicted(r)),
        ]);
    }
    titled(style, &format!("funding, sorted by {}", f.sort), &t)
}

pub fn funding_coin(r: &FundingRow, now: Millis, style: Style) -> String {
    let mut t = Table::new(&[
        ("venue", Left),
        ("hourly", Right),
        ("own rate", Right),
        ("interval", Right),
        ("next", Right),
    ]);
    for v in &r.predicted {
        t.push(vec![
            Cell::new(&*v.venue),
            Cell::toned(
                fmt::funding_hourly(v.rate_hourly),
                Tone::sign(v.rate_hourly),
            ),
            Cell::new(fmt::funding_hourly(v.rate)),
            Cell::new(format!("{}h", fmt::compact(v.interval_hours))),
            Cell::new(v.next_funding_time.map_or(NONE.to_owned(), |n| {
                if n >= now {
                    format!("in {}", fmt::ago(now, n))
                } else {
                    fmt::ago(n, now)
                }
            })),
        ]);
    }
    format!(
        "{} funding: hyperliquid {} per hour ({} a year)\n{}",
        r.coin,
        r.funding_hourly
            .map_or(NONE.to_owned(), fmt::funding_hourly),
        r.funding_annualized_pct.map_or(NONE.to_owned(), fmt::pct),
        if t.is_empty() {
            "  no predictions\n".to_owned()
        } else {
            t.render(style)
        }
    )
}

pub fn oi_changes(o: &OiChanges, style: Style) -> String {
    let mut t = Table::new(&[
        ("coin", Left),
        ("from", Right),
        ("to", Right),
        ("change", Right),
        ("change %", Right),
        ("price %", Right),
    ]);
    for x in &o.data {
        t.push(vec![
            Cell::new(&*x.coin),
            Cell::new(fmt::usd(x.from_usd)),
            Cell::new(fmt::usd(x.to_usd)),
            signed_cell(x.change_usd),
            pct_cell(x.change_pct),
            pct_cell(x.price_change_pct),
        ]);
    }
    titled(style, &format!("open-interest change, {}", o.window), &t)
}

pub fn oi_series(s: &OiSeries, style: Style) -> String {
    let mut t = Table::new(&[
        ("time", Left),
        ("OI", Right),
        ("OI USD", Right),
        ("mark", Right),
        ("funding", Right),
    ]);
    let n = s.points.len();
    let step = (n / 12).max(1);
    for (i, p) in s.points.iter().enumerate() {
        if i % step == 0 || i + 1 == n {
            t.push(vec![
                Cell::new(fmt::datetime(p.time)),
                Cell::new(fmt::compact(p.open_interest)),
                Cell::new(fmt::usd(p.open_interest_usd)),
                Cell::new(fmt::px(p.mark_px)),
                Cell::new(fmt::funding_hourly(p.funding)),
            ]);
        }
    }
    let change = match (s.points.first(), s.points.last()) {
        (Some(a), Some(b)) if a.open_interest_usd > 0.0 => {
            format!(
                ", {} over the period",
                fmt::pct((b.open_interest_usd / a.open_interest_usd - 1.0) * 100.0)
            )
        }
        _ => String::new(),
    };
    titled(
        style,
        &format!(
            "{} open interest, last {}h, {} samples{change}",
            s.coin, s.hours, s.count
        ),
        &t,
    )
}

pub fn movers(m: &Movers, style: Style) -> String {
    let fmt_value = |v: f64| match m.by.as_str() {
        "volume" => fmt::usd(v),
        "funding" => fmt::funding_hourly(v),
        _ => fmt::pct(v),
    };
    let mut out = String::new();
    for (title, rows) in [("gainers", &m.gainers), ("losers", &m.losers)] {
        let mut t = Table::new(&[("coin", Left), (m.by.as_str(), Right), ("mark", Right)]);
        for x in rows {
            t.push(vec![
                Cell::new(&*x.coin),
                Cell::toned(
                    fmt_value(x.value),
                    if m.by == "volume" {
                        Tone::Plain
                    } else {
                        Tone::sign(x.value)
                    },
                ),
                Cell::new(x.mark.map_or(NONE.to_owned(), fmt::px)),
            ]);
        }
        out.push_str(&titled(
            style,
            &format!("{title} by {}, {}", m.by, m.window),
            &t,
        ));
        out.push('\n');
    }
    out.trim_end().to_owned() + "\n"
}

pub fn price(p: &Price, now: Millis, _style: Style) -> String {
    let r = &p.row;
    let opt = |v: Option<f64>, f: fn(f64) -> String| v.map_or(NONE.to_owned(), f);
    let dex = match r.dex.as_deref() {
        Some("") | None => "main",
        Some(d) => d,
    };
    format!(
        "{} ({dex} dex)\nmid {}  mark {}  oracle {}\nfunding {} per hour  open interest {} ({})\n24h volume {}  max leverage {}  updated {} ago\n",
        p.coin,
        opt(r.mid, fmt::px),
        opt(r.mark, fmt::px),
        opt(r.oracle, fmt::px),
        opt(r.funding, fmt::funding_hourly),
        opt(r.open_interest, fmt::compact),
        opt(r.open_interest_usd, fmt::usd),
        opt(r.volume_24h_usd, fmt::usd),
        r.max_leverage.map_or(NONE.to_owned(), |l| format!("{l}x")),
        r.updated.map_or(NONE.to_owned(), |t| fmt::ago(t, now)),
    )
}

pub fn wallet_positions(a: &hldl_client::types::AccountSnapshot, style: Style) -> String {
    let mut t = Table::new(&POSITION_COLUMNS);
    for p in &a.positions {
        t.push(position_row(p, None));
    }
    titled(
        style,
        &format!(
            "{}: account value {}, notional {}",
            a.address,
            fmt::usd(a.account_value),
            fmt::usd(a.total_notional)
        ),
        &t,
    )
}

pub fn fills(f: &Fills, style: Style) -> String {
    let mut t = Table::new(&[
        ("time", Left),
        ("coin", Left),
        ("direction", Left),
        ("price", Right),
        ("size", Right),
        ("closed PnL", Right),
        ("fee", Right),
    ]);
    for x in &f.fills {
        t.push(vec![
            Cell::new(fmt::datetime(x.time)),
            Cell::new(&x.coin),
            Cell::toned(
                &x.dir,
                if x.liquidation {
                    Tone::Bad
                } else {
                    Tone::Plain
                },
            ),
            Cell::new(fmt::px(x.px)),
            Cell::new(fmt::usd(x.px * x.sz)),
            signed_cell(x.closed_pnl),
            Cell::new(fmt::usd(x.fee)),
        ]);
    }
    titled(
        style,
        &format!(
            "last {} fills (page PnL {}, volume {}, fees {}){}",
            f.count,
            fmt::signed_usd(f.page_summary.total_pnl),
            fmt::usd(f.page_summary.total_volume),
            fmt::usd(f.page_summary.total_fees),
            if f.truncated {
                ", more in the window"
            } else {
                ""
            }
        ),
        &t,
    )
}

pub fn wallet_flow(f: &WalletFlow, style: Style) -> String {
    let mut out = format!(
        "flow since {}: {} fills, bought {}, sold {}, net {}\n",
        fmt::full_datetime(f.since_ms),
        f.count,
        fmt::usd(f.bought_usd),
        fmt::usd(f.sold_usd),
        fmt::signed_usd(f.net_usd)
    );
    if let Some(coins) = &f.coins {
        let mut t = Table::new(&[
            ("coin", Left),
            ("fills", Right),
            ("bought", Right),
            ("sold", Right),
            ("net", Right),
            ("net size", Right),
        ]);
        let mut rows: Vec<_> = coins.iter().collect();
        rows.sort_by(|a, b| b.1.net_usd.abs().total_cmp(&a.1.net_usd.abs()));
        for (coin, c) in rows {
            t.push(vec![
                Cell::new(coin),
                Cell::new(c.count.to_string()),
                Cell::new(fmt::usd(c.bought_usd)),
                Cell::new(fmt::usd(c.sold_usd)),
                signed_cell(c.net_usd),
                Cell::new(fmt::compact(c.net_sz)),
            ]);
        }
        out.push_str(&t.render(style));
    }
    out
}

pub fn poly_whales(w: &PolyWhales, style: Style) -> String {
    let mut t = Table::new(&[
        ("time", Left),
        ("market", Left),
        ("outcome", Left),
        ("side", Left),
        ("price", Right),
        ("size", Right),
        ("trader", Left),
    ]);
    for x in &w.data {
        t.push(vec![
            Cell::new(fmt::datetime(x.time)),
            Cell::new(fmt::clip(&x.market, 44)),
            Cell::new(&*x.outcome),
            trade_side_cell(x.side),
            Cell::new(fmt::compact(x.price)),
            Cell::new(fmt::usd(x.usd)),
            Cell::new(fmt::clip(x.name.as_deref().unwrap_or(&x.wallet), 18)),
        ]);
    }
    titled(
        style,
        &format!(
            "{} polymarket fills of at least {}",
            w.count,
            fmt::usd(w.min_usd)
        ),
        &t,
    )
}

pub fn poly_traders(w: &PolyTraders, style: Style) -> String {
    let mut t = Table::new(&[
        ("#", Right),
        ("trader", Left),
        ("PnL", Right),
        ("volume", Right),
    ]);
    for x in &w.data {
        t.push(vec![
            Cell::new(x.rank.to_string()),
            Cell::new(fmt::clip(x.name.as_deref().unwrap_or(&x.wallet), 24)),
            signed_cell(x.pnl),
            Cell::new(fmt::usd(x.volume)),
        ]);
    }
    titled(style, "polymarket most profitable traders", &t)
}

fn side_word(side: Side) -> &'static str {
    match side {
        Side::Long => "long",
        Side::Short => "short",
    }
}

/// One line for a live event. Times are the event's own, in UTC.
pub fn event_line(e: &Event, style: Style) -> String {
    let tag = |name: &str, tone: Tone| style.tone(tone, &format!("{name:<6}"));
    match e {
        Event::Liquidation(l) => format!(
            "{} {} {} {} {} {} @ {}{}",
            fmt::clock(l.time),
            tag("LIQ", Tone::Bad),
            venue(l.exchange),
            l.coin,
            side_word(l.side),
            fmt::usd(l.notional),
            fmt::px(l.px),
            l.user
                .as_ref()
                .map_or(String::new(), |u| format!("  {}", fmt::short_addr(u)))
        ),
        Event::WhaleTrade(t) | Event::LargeTrade(t) => format!(
            "{} {} {} {} {} @ {}{}{}",
            fmt::clock(t.time),
            tag(
                if matches!(e, Event::WhaleTrade(_)) {
                    "WHALE"
                } else {
                    "LARGE"
                },
                Tone::Good
            ),
            t.coin,
            if t.side == TradeSide::Buy {
                "buy"
            } else {
                "sell"
            },
            fmt::usd(t.notional),
            fmt::px(t.px),
            t.buyer
                .as_ref()
                .map_or(String::new(), |a| format!("  buyer {}", fmt::short_addr(a))),
            t.seller.as_ref().map_or(String::new(), |a| format!(
                "  seller {}",
                fmt::short_addr(a)
            )),
        ),
        Event::PolyWhale(p) => format!(
            "{} {} {} {} {} {} @ {}",
            fmt::clock(p.time),
            tag("POLY", Tone::Plain),
            fmt::clip(&p.market, 40),
            p.outcome,
            if p.side == TradeSide::Buy {
                "buy"
            } else {
                "sell"
            },
            fmt::usd(p.usd),
            fmt::compact(p.price)
        ),
        Event::PositionChange(c) => format!(
            "{} {} {} {} {:?} {} -> {} ({})",
            fmt::clock(c.time),
            tag("POS", Tone::Plain),
            fmt::short_addr(&c.address),
            c.coin,
            c.kind,
            fmt::compact(c.size_before),
            fmt::compact(c.size_after),
            fmt::usd(c.delta_usd)
        ),
        Event::HlpFlip(f) => format!(
            "{} {} net delta {} -> {}",
            fmt::clock(f.time),
            tag("HLP", Tone::Plain),
            fmt::signed_usd(f.from_delta_usd),
            fmt::signed_usd(f.to_delta_usd)
        ),
        Event::Mids(m) => {
            let pick = |coin: &str| m.mids.get(coin).map(|p| format!("{coin} {}", fmt::px(*p)));
            let shown: Vec<String> = ["BTC", "ETH"].iter().filter_map(|c| pick(c)).collect();
            format!(
                "{} {} {} coins{}",
                fmt::clock(m.time),
                tag("MIDS", Tone::Dim),
                m.mids.len(),
                if shown.is_empty() {
                    String::new()
                } else {
                    format!("  {}", shown.join("  "))
                }
            )
        }
        Event::Lagged { skipped } => format!("{} {skipped} events skipped", tag("LAG", Tone::Bad)),
        Event::Unknown { name, .. } => format!("{} {}", tag("?", Tone::Dim), fmt::clip(name, 40)),
        // `Event` is non-exhaustive: show new kinds by name.
        other => format!("{} {}", tag("?", Tone::Dim), other.name()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use hldl_client::decode_event;
    use hldl_client::sse::SseMessage;

    const ADDR: &str = "0x0123456789abcdef0123456789abcdef01234567";

    macro_rules! json {
        ($s:expr $(,)?) => {
            serde_json::from_str($s).unwrap()
        };
    }

    #[test]
    fn liquidation_list() {
        let l: LiquidationList = json!(&format!(
            r#"{{"window":"1h","exchange":"hyperliquid","count":2,"total_usd":150000.0,
            "long_usd":100000.0,"short_usd":50000.0,"long_count":1,"short_count":1,
            "truncated":false,"data":[
            {{"exchange":"hyperliquid","coin":"BTC","side":"long","px":100000.0,"sz":1.0,
            "notional":100000.0,"time":1765890000000,"user":"{ADDR}","label":"Desk One","tags":["whale"]}},
            {{"exchange":"binance","coin":"ETH","side":"short","px":4000.5,"sz":12.5,
            "notional":50000.0,"time":1765889000000}}],"updated":1765890120000}}"#
        ));
        let out = liquidations(&l, Style::PLAIN);
        assert_eq!(
            out,
            "hyperliquid 1h: 2 liquidations, $150K (longs 1 / $100K, shorts 1 / $50K)\n\
             time            venue        coin  side    price   size  wallet\n\
             12-16 13:00:00  hyperliquid  BTC   long   100000  $100K  Desk One\n\
             12-16 12:43:20  binance      ETH   short  4000.5   $50K  -\n"
        );
    }

    #[test]
    fn totals_tables() {
        let t: LiquidationTotals = json!(
            r#"{"windows":{"5m":{"count":2,"total_usd":300000.0,"long_count":1,"long_usd":100000.0,
            "short_count":1,"short_usd":200000.0,"by_exchange":{"hyperliquid":{"count":1,
            "total_usd":100000.0,"long_count":1,"long_usd":100000.0,"short_count":0,"short_usd":0.0}}}},
            "updated":1}"#,
        );
        let out = liq_totals(&t, false, Style::PLAIN);
        assert!(out.contains("5m"), "{out}");
        assert!(out.contains("$300K") && out.contains("$200K"), "{out}");
        assert!(!out.contains("per venue"));
        let out = liq_totals(&t, true, Style::PLAIN);
        assert!(
            out.contains("per venue") && out.contains("hyperliquid"),
            "{out}"
        );
    }

    #[test]
    fn empty_lists_say_none() {
        let t: TradeList = json!(r#"{"count":0,"data":[],"updated":1}"#);
        assert!(trades(&t, Style::PLAIN).contains("none"));
    }

    #[test]
    fn near_liquidation_table() {
        let n: NearLiquidation = json!(&format!(
            r#"{{"max_distance_pct":5.0,"count":1,"data":[{{"address":"{ADDR}","coin":"ETH",
            "side":"short","size":100.0,"entry_px":4000.0,"mark_px":4000.0,"notional":400000.0,
            "unrealized_pnl":0.0,"leverage":10.0,"liquidation_px":4100.0,"updated":1,
            "label":null,"tags":[],"distance_to_liq_pct":2.5}}],"updated":2}}"#
        ));
        let out = near_liquidation(&n, Style::PLAIN);
        assert!(
            out.starts_with("1 positions within 5% of liquidation\n"),
            "{out}"
        );
        assert!(
            out.contains("0x0123…4567") && out.contains("$400K") && out.contains("2.5%"),
            "{out}"
        );
        assert!(out.contains("short"), "{out}");
    }

    #[test]
    fn colors_only_when_asked() {
        let t: TradeList = json!(&format!(
            r#"{{"count":1,"data":[{{"coin":"BTC","side":"buy","px":1.0,"sz":2.0,"notional":2.0,
            "time":5,"tid":1,"buyer":"{ADDR}"}}],"updated":1}}"#
        ));
        assert!(!trades(&t, Style::PLAIN).contains('\u{1b}'));
        assert!(trades(&t, Style { color: true }).contains("\u{1b}[32mbuy"));
    }

    #[test]
    fn hlp_views() {
        let p: HlpPositions = json!(r#"{"summary":null,"combined":[],"updated":1}"#);
        assert!(hlp_positions(&p, Style::PLAIN).contains("no vault"));
        let s: HlpSentimentReport = json!(
            r#"{"hours":24,"sentiment":{"net_delta_usd":-4500000.0,"mean_usd":-1000000.0,
            "std_usd":1500000.0,"z_score":-2.33,"percentile":3.5,"samples":1440,"window_hours":24,
            "signal":"retail_heavily_long"},"updated":1}"#,
        );
        let out = hlp_sentiment(&s, Style::PLAIN);
        assert!(
            out.contains("-$4.5M")
                && out.contains("z -2.33")
                && out.contains("retail_heavily_long"),
            "{out}"
        );
    }

    #[test]
    fn event_lines() {
        let m = |event: &str, data: &str| SseMessage {
            event: Some(event.to_owned()),
            data: data.to_owned(),
            ..SseMessage::default()
        };
        let liq = decode_event(&m(
            "liquidation",
            r#"{"exchange":"binance","coin":"BTC","side":"short","px":100000.0,"sz":2.0,"notional":200000.0,"time":1765890000000}"#,
        ))
        .unwrap();
        assert_eq!(
            event_line(&liq, Style::PLAIN),
            "13:00:00 LIQ    binance BTC short $200K @ 100000"
        );
        let whale = decode_event(&m(
            "whale_trade",
            r#"{"coin":"ETH","side":"buy","px":4000.0,"sz":10.0,"notional":40000.0,"time":1765890000100,"tid":9}"#,
        ))
        .unwrap();
        assert_eq!(
            event_line(&whale, Style::PLAIN),
            "13:00:00 WHALE  ETH buy $40K @ 4000"
        );
        let mids = decode_event(&m(
            "mids",
            r#"{"time":1765890001000,"mids":{"BTC":100000.5,"ETH":4000.1,"SOL":200.0}}"#,
        ))
        .unwrap();
        assert_eq!(
            event_line(&mids, Style::PLAIN),
            "13:00:01 MIDS   3 coins  BTC 100000  ETH 4000.1"
        );
        let lag = decode_event(&m("lagged", r#"{"skipped":12}"#)).unwrap();
        assert_eq!(event_line(&lag, Style::PLAIN), "LAG    12 events skipped");
        let unknown = decode_event(&m("future", "{}")).unwrap();
        assert_eq!(event_line(&unknown, Style::PLAIN), "?      future");
        let colored = event_line(&liq, Style { color: true });
        assert!(colored.contains("\u{1b}[31mLIQ"), "{colored:?}");
    }

    #[test]
    fn movers_use_the_right_unit() {
        let m: Movers = json!(
            r#"{"by":"funding","window":"1h","gainers":[{"coin":"SOL","value":0.0000125,"mark":210.5}],
            "losers":[],"updated":1}"#,
        );
        let out = movers(&m, Style::PLAIN);
        assert!(out.contains("+0.0013%") && out.contains("210.5"), "{out}");
        let m: Movers = json!(
            r#"{"by":"volume","window":"24h","gainers":[{"coin":"BTC","value":3100000000.0,"mark":null}],
            "losers":[],"updated":1}"#,
        );
        assert!(movers(&m, Style::PLAIN).contains("$3.1B"));
    }

    #[test]
    fn levels_bars_scale_to_the_largest_band() {
        let l: LiquidationLevels = json!(
            r#"{"coin":"BTC","mark_px":100000.0,"band_pct":0.5,"range_pct":20.0,
            "total_long_usd":750000.0,"total_short_usd":0.0,"positions":3,"levels":[
            {"price_low":97500.0,"price_high":98000.0,"long_usd":500000.0,"short_usd":0.0,"positions":2},
            {"price_low":95000.0,"price_high":95500.0,"long_usd":250000.0,"short_usd":0.0,"positions":1}],
            "updated":1}"#,
        );
        let out = levels(&l, Style::PLAIN);
        assert!(out.contains(&"#".repeat(20)), "{out}");
        assert!(out.contains("#".repeat(10).as_str()), "{out}");
        assert!(
            out.starts_with("BTC liquidation levels, mark 100000, bands of 0.5% within 20%"),
            "{out}"
        );
    }
}
