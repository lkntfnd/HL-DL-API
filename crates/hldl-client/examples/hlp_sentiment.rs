//! HLP vault net delta as a contrarian read on retail positioning.
//!
//! ```sh
//! HLDL_URL=http://127.0.0.1:8080 HLDL_KEY=... cargo run -p hldl-client --example hlp_sentiment
//! ```
#![allow(clippy::print_stdout, clippy::print_stderr)]

use hldl_client::Client;

/// Client from `HLDL_URL` (default `http://127.0.0.1:8080`) and `HLDL_KEY`.
fn client() -> Result<Client, hldl_client::Error> {
    let url = std::env::var("HLDL_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let key = std::env::var("HLDL_KEY").unwrap_or_default();
    Client::new(url, key)
}
#[tokio::main]
async fn main() -> Result<(), hldl_client::Error> {
    let client = client()?;

    match client.hlp_sentiment(Some(24)).await?.sentiment {
        Some(s) => println!(
            "HLP net delta ${:.0} (z {:.2}, percentile {:.0}, {} samples): {}",
            s.net_delta_usd, s.z_score, s.percentile, s.samples, s.signal
        ),
        None => println!("no HLP vault has been read yet"),
    }

    let positions = client.hlp_positions(false).await?;
    for net in positions.combined.iter().take(5) {
        println!("  {:<8} net ${:>14.0}", net.coin, net.notional_usd);
    }

    let flips = client.hlp_flips(Some(5)).await?;
    for f in &flips.data {
        println!(
            "flip at {}: ${:.0} -> ${:.0} (BTC {})",
            f.time,
            f.from_delta_usd,
            f.to_delta_usd,
            f.btc_px.map_or("-".to_owned(), |p| format!("{p:.0}"))
        );
    }
    Ok(())
}
