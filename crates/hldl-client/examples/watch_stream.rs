//! Live events until Ctrl-C, reconnecting when the connection drops.
//!
//! ```sh
//! HLDL_URL=http://127.0.0.1:8080 HLDL_KEY=... cargo run -p hldl-client --example watch_stream
//! ```
#![allow(clippy::print_stdout, clippy::print_stderr)]

use hldl_client::Client;

/// Client from `HLDL_URL` (default `http://127.0.0.1:8080`) and `HLDL_KEY`.
fn client() -> Result<Client, hldl_client::Error> {
    let url = std::env::var("HLDL_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let key = std::env::var("HLDL_KEY").unwrap_or_default();
    Client::new(url, key)
}
use futures_util::StreamExt as _;
use hldl_client::{Event, ReconnectPolicy, Topic};

#[tokio::main]
async fn main() -> Result<(), hldl_client::Error> {
    let client = client()?;
    let topics = [Topic::Liquidations, Topic::Whales, Topic::Positions];
    let mut events = client.stream_reconnecting(&topics, ReconnectPolicy::default());

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            item = events.next() => match item {
                None => break,
                // A failed attempt: the stream retries by itself unless the error is fatal.
                Some(Err(e)) => eprintln!("stream problem: {e}"),
                Some(Ok(Event::Liquidation(l))) => {
                    println!("liquidation {:?} {} {:?} ${:.0}", l.exchange, l.coin, l.side, l.notional);
                }
                Some(Ok(Event::WhaleTrade(t))) => {
                    println!("whale {} {:?} ${:.0}", t.coin, t.side, t.notional);
                }
                Some(Ok(Event::PositionChange(c))) => {
                    println!("position {} {:?} {} ${:.0}", c.coin, c.kind, c.address, c.delta_usd);
                }
                Some(Ok(Event::Lagged { skipped })) => eprintln!("fell behind, {skipped} events skipped"),
                Some(Ok(_)) => {}
            },
        }
    }
    Ok(())
}
