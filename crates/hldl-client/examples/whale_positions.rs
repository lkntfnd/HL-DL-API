//! The largest long and short positions of tracked whale wallets in one coin.
//!
//! ```sh
//! HLDL_URL=http://127.0.0.1:8080 HLDL_KEY=... cargo run -p hldl-client --example whale_positions
//! ```
#![allow(clippy::print_stdout, clippy::print_stderr)]

use hldl_client::Client;

/// Client from `HLDL_URL` (default `http://127.0.0.1:8080`) and `HLDL_KEY`.
fn client() -> Result<Client, hldl_client::Error> {
    let url = std::env::var("HLDL_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let key = std::env::var("HLDL_KEY").unwrap_or_default();
    Client::new(url, key)
}
use hldl_client::PositionsQuery;

#[tokio::main]
async fn main() -> Result<(), hldl_client::Error> {
    let client = client()?;
    let coin = std::env::args().nth(1).unwrap_or_else(|| "BTC".to_owned());

    let top = client
        .positions(&PositionsQuery::default().coin(&coin).limit(10))
        .await?;
    for (title, side) in [("longs", &top.longs), ("shorts", &top.shorts)] {
        println!("top {title} in {coin}");
        for p in side {
            let who = p
                .label
                .clone()
                .unwrap_or_else(|| p.item.address.to_string());
            println!(
                "  {who:<44} ${:>12.0} entry {:>10.2} liq {}",
                p.item.notional,
                p.item.entry_px,
                p.item
                    .liquidation_px
                    .map_or("-".to_owned(), |x| format!("{x:.2}"))
            );
        }
    }
    Ok(())
}
