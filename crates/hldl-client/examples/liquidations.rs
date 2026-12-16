//! Liquidations of the last hour on every venue, with the split per venue.
//!
//! ```sh
//! HLDL_URL=http://127.0.0.1:8080 HLDL_KEY=... cargo run -p hldl-client --example liquidations
//! ```
#![allow(clippy::print_stdout, clippy::print_stderr)]

use hldl_client::Client;

/// Client from `HLDL_URL` (default `http://127.0.0.1:8080`) and `HLDL_KEY`.
fn client() -> Result<Client, hldl_client::Error> {
    let url = std::env::var("HLDL_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let key = std::env::var("HLDL_KEY").unwrap_or_default();
    Client::new(url, key)
}
use hldl_client::{LiquidationQuery, Window};

#[tokio::main]
async fn main() -> Result<(), hldl_client::Error> {
    let client = client()?;

    let list = client
        .all_liquidations(
            Window::H1,
            &LiquidationQuery::default().min_usd(25_000.0).limit(10),
        )
        .await?;
    println!(
        "{} liquidations >= $25k in the last hour: ${:.0} total (${:.0} longs, ${:.0} shorts)",
        list.count, list.total_usd, list.long_usd, list.short_usd
    );
    for row in &list.data {
        let l = &row.liquidation;
        println!(
            "{:<12} {:<8} {:<5} ${:>12.0} at {}",
            format!("{:?}", l.exchange),
            l.coin,
            format!("{:?}", l.side),
            l.notional,
            l.px
        );
    }

    let totals = client.liquidation_totals().await?;
    for (window, w) in totals.windows.iter() {
        println!(
            "{window:>4}: {} events, ${:.0}",
            w.totals.count, w.totals.total_usd
        );
    }
    Ok(())
}
