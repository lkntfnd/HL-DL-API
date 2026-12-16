//! Net buying or selling of one wallet over the last hour, from its fills.
//!
//! ```sh
//! HLDL_URL=http://127.0.0.1:8080 HLDL_KEY=... cargo run -p hldl-client --example wallet_flow
//! ```
#![allow(clippy::print_stdout, clippy::print_stderr)]

use hldl_client::Client;

/// Client from `HLDL_URL` (default `http://127.0.0.1:8080`) and `HLDL_KEY`.
fn client() -> Result<Client, hldl_client::Error> {
    let url = std::env::var("HLDL_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let key = std::env::var("HLDL_KEY").unwrap_or_default();
    Client::new(url, key)
}
use hldl_client::{FillsQuery, FlowQuery};

#[tokio::main]
async fn main() -> Result<(), hldl_client::Error> {
    let client = client()?;
    let Some(address) = std::env::args().nth(1) else {
        eprintln!("usage: wallet_flow <0xADDRESS>");
        std::process::exit(2);
    };

    let flow = client
        .user_flow(&address, &FlowQuery::minutes_window(60))
        .await?;
    println!(
        "{} fills: bought ${:.0}, sold ${:.0}, net ${:+.0}",
        flow.count, flow.bought_usd, flow.sold_usd, flow.net_usd
    );
    if let Some(coins) = &flow.coins {
        for (coin, c) in coins {
            println!("  {coin:<8} net ${:>+12.0} ({} fills)", c.net_usd, c.count);
        }
    }

    let fills = client
        .user_fills(&address, &FillsQuery::default().minutes(60).limit(5))
        .await?;
    for f in &fills.fills {
        println!(
            "  {} {:<10} {:>10} @ {} pnl {:+.2}",
            f.time, f.dir, f.sz, f.px, f.closed_pnl
        );
    }
    Ok(())
}
