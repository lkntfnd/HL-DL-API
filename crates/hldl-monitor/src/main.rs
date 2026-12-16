#![cfg_attr(test, allow(clippy::unwrap_used))]

mod alert;
mod checks;
mod config;

use std::process::ExitCode;
use std::time::Duration;

use anyhow::Context as _;
use clap::Parser as _;
use tracing_subscriber::EnvFilter;

use alert::{Alert, State, Telegram, transition};
use checks::CheckResult;
use config::Cli;

#[tokio::main]
async fn main() -> ExitCode {
    // A missing .env is normal.
    dotenvy::dotenv().ok();
    let cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    match run(cli).await {
        Ok(code) => code,
        Err(e) => {
            tracing::error!(error = %format!("{e:#}"), "monitor failed");
            ExitCode::from(2)
        }
    }
}

async fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    let list = checks::endpoints(cli.test_wallet.as_deref()).map_err(anyhow::Error::msg)?;
    let client = checks::build_client(Duration::from_secs(cli.timeout_secs))
        .map_err(|e| e.without_url())
        .context("build http client")?;

    let telegram = match (cli.telegram_bot_token.clone(), cli.telegram_chat_id.clone()) {
        (Some(token), Some(chat)) => Some(Telegram::new(client.clone(), token, chat)),
        _ => {
            tracing::info!("telegram not configured, alerts are only logged");
            None
        }
    };
    if cli.api_key.is_none() {
        tracing::warn!("no API key set, authenticated endpoints will fail");
    }
    tracing::info!(base_url = %cli.base_url, endpoints = list.len(), once = cli.once, "monitor starting");

    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    let mut state: Option<State> = None;

    loop {
        let results = tokio::select! {
            r = checks::run_all(&client, &cli.base_url, cli.api_key.as_ref(), &list, cli.concurrency) => r,
            () = &mut shutdown => break,
        };
        log_results(&results);
        let all_ok = results.iter().all(|r| r.ok);

        let (next, mut alerts) = transition(state.as_ref(), &results);
        if cli.once && all_ok {
            // Cron runs would otherwise send a summary every time.
            alerts.clear();
        }
        state = Some(next);
        for alert in &alerts {
            notify(telegram.as_ref(), alert, &cli.base_url).await;
        }

        if cli.once {
            return Ok(if all_ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(cli.interval_secs)) => {}
            () = &mut shutdown => break,
        }
    }
    tracing::info!("shutdown signal received, exiting");
    Ok(ExitCode::SUCCESS)
}

fn log_results(results: &[CheckResult]) {
    let failed = results.iter().filter(|r| !r.ok).count();
    for r in results {
        if !r.ok {
            tracing::warn!(path = %r.path, status = ?r.status, latency_ms = r.latency_ms, detail = %r.detail, "check failed");
        } else if let Some(w) = &r.warning {
            tracing::warn!(path = %r.path, latency_ms = r.latency_ms, warning = %w, "check passed with warning");
        } else {
            tracing::debug!(path = %r.path, latency_ms = r.latency_ms, "check passed");
        }
    }
    tracing::info!(total = results.len(), failed, "pass complete");
}

async fn notify(telegram: Option<&Telegram>, alert: &Alert, base_url: &str) {
    tracing::warn!(alert = %alert.plain(), "alert");
    if let Some(t) = telegram {
        if let Err(e) = t.send(&alert.html(base_url)).await {
            tracing::error!(error = %e, "telegram send failed");
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let term = async {
            match signal(SignalKind::terminate()) {
                Ok(mut s) => {
                    s.recv().await;
                }
                Err(_) => std::future::pending::<()>().await,
            }
        };
        tokio::select! { () = ctrl_c => {}, () = term => {} }
    }
    #[cfg(not(unix))]
    ctrl_c.await;
}
