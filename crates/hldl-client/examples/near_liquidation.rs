//! Positions within a few percent of their liquidation price, closest first.
//!
//! ```sh
//! HLDL_URL=http://127.0.0.1:8080 HLDL_KEY=... cargo run -p hldl-client --example near_liquidation
//! ```
#![allow(clippy::print_stdout, clippy::print_stderr)]

use hldl_client::Client;

/// Client from `HLDL_URL` (default `http://127.0.0.1:8080`) and `HLDL_KEY`.
fn client() -> Result<Client, hldl_client::Error> {
    let url = std::env::var("HLDL_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let key = std::env::var("HLDL_KEY").unwrap_or_default();
    Client::new(url, key)
}
use hldl_client::NearLiquidationQuery;

#[tokio::main]
async fn main() -> Result<(), hldl_client::Error> {
    let client = client()?;
    let near = client
        .near_liquidation(
            &NearLiquidationQuery::default()
                .max_distance_pct(3.0)
                .limit(20),
        )
        .await?;
    println!(
        "{} positions within {}% of liquidation",
        near.count, near.max_distance_pct
    );
    for p in &near.data {
        let pos = &p.position.item;
        println!(
            "{:<8} {:<5} ${:>12.0} mark {:>10.2} liq {:>10.2} ({:.2}% away)",
            pos.coin,
            format!("{:?}", pos.side),
            pos.notional,
            pos.mark_px.unwrap_or_default(),
            pos.liquidation_px.unwrap_or_default(),
            p.distance_to_liq_pct.unwrap_or_default()
        );
    }
    Ok(())
}
