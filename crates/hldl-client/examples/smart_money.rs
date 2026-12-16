//! What the best leaderboard wallets are doing: positions and 1 hour signals.
//!
//! ```sh
//! HLDL_URL=http://127.0.0.1:8080 HLDL_KEY=... cargo run -p hldl-client --example smart_money
//! ```
#![allow(clippy::print_stdout, clippy::print_stderr)]

use hldl_client::Client;

/// Client from `HLDL_URL` (default `http://127.0.0.1:8080`) and `HLDL_KEY`.
fn client() -> Result<Client, hldl_client::Error> {
    let url = std::env::var("HLDL_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let key = std::env::var("HLDL_KEY").unwrap_or_default();
    Client::new(url, key)
}
use hldl_client::SignalWindow;

#[tokio::main]
async fn main() -> Result<(), hldl_client::Error> {
    let client = client()?;

    let board = client.smart_leaderboard(Some(5)).await?;
    for row in &board.data {
        let name = row
            .stats
            .item
            .display_name
            .clone()
            .unwrap_or_else(|| row.stats.item.address.to_string());
        println!(
            "#{} {name}: 30d PnL ${:.0}, net ${:.0} over {} positions",
            row.rank, row.stats.item.pnl_month, row.positions.net_usd, row.positions.count
        );
    }

    let signals = client.smart_signals(SignalWindow::H1).await?;
    println!("smart-money signals, last hour");
    for s in signals.data.iter().take(10) {
        println!(
            "  {:<8} {:<13} smart net ${:>12.0} (change ${:>+12.0}), dumb change ${:>+12.0}",
            s.coin, s.signal, s.smart_net_usd, s.smart_net_change_usd, s.dumb_net_change_usd
        );
    }
    Ok(())
}
