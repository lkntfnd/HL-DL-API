//! `hldl-server`: HL-DL-API HTTP server.

use std::{
    io::{self, Read, Write},
    process::ExitCode,
    sync::Arc,
    time::Duration,
};

use clap::Parser;
use hldl_core::{Store, now_ms};
use hldl_server::{
    AppState, Cli, Command, ServeArgs, ServerConfig, Services,
    auth::{self, MAX_KEY_LEN},
    config::LogFormat,
    labels::{self, LabelsWatcher},
    notify::{self, Notify},
    persist::{self, RestoreOutcome},
};
use hldl_sources::{InfoClient, spawn_all};
use tokio::{net::TcpListener, sync::watch, task::JoinHandle, time::Instant};
use tracing_subscriber::EnvFilter;

const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
const LIMITER_HOUSEKEEPING: Duration = Duration::from_secs(30);
const PERSIST_GRACE: Duration = Duration::from_secs(25);
/// How often `HLDL_LABELS_FILE` is checked for changes.
const LABELS_CHECK: Duration = Duration::from_secs(60);

fn main() -> ExitCode {
    let dotenv = dotenvy::dotenv();
    let cli = Cli::parse();
    match cli.into_command() {
        Command::Keygen => keygen(),
        Command::HashKey => hash_key(),
        Command::Serve(args) => {
            init_tracing(args.log_format);
            if dotenv.as_ref().is_err_and(|e| !e.not_found()) {
                // The parser error can quote a line of the file, which may hold a secret.
                tracing::error!(".env file could not be parsed");
                return ExitCode::from(2);
            }
            serve(args)
        }
    }
}

fn init_tracing(format: LogFormat) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    let res = match format {
        LogFormat::Json => builder.json().flatten_event(true).try_init(),
        LogFormat::Pretty => builder.try_init(),
    };
    if res.is_err() {
        eprintln!("tracing was already initialized");
    }
}

fn keygen() -> ExitCode {
    let key = match auth::generate_key() {
        Ok(k) => k,
        Err(_) => {
            eprintln!("error: the operating system random number generator failed");
            return ExitCode::FAILURE;
        }
    };
    let hash = auth::hash_key_hex(key.as_bytes());
    eprintln!("API key (give it to the client; it is not stored and not shown again):");
    let mut out = io::stdout().lock();
    if writeln!(out, "{key}").is_err() {
        return ExitCode::FAILURE;
    }
    let _ = out.flush();
    eprintln!("SHA-256 (add it to HLDL_API_KEY_HASHES or HLDL_API_KEYS_FILE):");
    if writeln!(out, "{hash}").is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn hash_key() -> ExitCode {
    let mut buf = Vec::new();
    let limit = u64::try_from(MAX_KEY_LEN + 3).unwrap_or(u64::MAX);
    if io::stdin()
        .lock()
        .take(limit)
        .read_to_end(&mut buf)
        .is_err()
    {
        eprintln!("error: could not read the key from stdin");
        return ExitCode::FAILURE;
    }
    let key = buf.trim_ascii();
    if key.is_empty() {
        eprintln!("error: no key on stdin");
        return ExitCode::from(2);
    }
    if key.len() > MAX_KEY_LEN {
        eprintln!("error: key is longer than {MAX_KEY_LEN} bytes");
        return ExitCode::from(2);
    }
    let mut out = io::stdout().lock();
    if writeln!(out, "{}", auth::hash_key_hex(key)).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn serve(args: ServeArgs) -> ExitCode {
    let cfg = match args.into_config() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("invalid configuration: {e}");
            return ExitCode::from(2);
        }
    };
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            tracing::error!(error = %e, "could not start the async runtime");
            return ExitCode::FAILURE;
        }
    };
    let result = rt.block_on(run(cfg));
    rt.shutdown_timeout(Duration::from_secs(1));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("server error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cfg: ServerConfig) -> anyhow::Result<()> {
    if cfg.no_auth() {
        tracing::warn!(
            "!!! AUTHENTICATION IS DISABLED (HLDL_ALLOW_NO_AUTH=true and no keys): \
             every endpoint is public. Do not expose this server to untrusted networks. !!!"
        );
    }
    if cfg.allow_query_key {
        tracing::warn!(
            "query-string API keys are enabled; keys may end up in proxy and browser logs"
        );
    }

    let store = Arc::new(Store::new(cfg.store.clone()));
    let labels = cfg.labels.as_ref().map(|l| {
        store.set_labels(l.labels.clone());
        tracing::info!(labels = l.labels.len(), "wallet labels loaded");
        LabelsWatcher::new(l.path.clone(), l.stamp)
    });
    {
        let now = now_ms();
        let mut whales = store.whales.write();
        for addr in &cfg.sources.watchlist {
            whales.pin(*addr, now);
        }
    }
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let (persist_tx, persist_rx) = watch::channel(false);
    let persister = match cfg.persist.clone() {
        Some(pcfg) => {
            let (st, c) = (Arc::clone(&store), pcfg.clone());
            let restored = tokio::task::spawn_blocking(move || persist::restore(&st, &c)).await;
            match &restored {
                Ok(outcome) => tracing::info!(
                    dir = %pcfg.dir.display(),
                    interval_s = pcfg.interval.as_secs(),
                    outcome = restore_label(outcome),
                    snapshots = outcome.write_guard().is_some(),
                    "persistence configured"
                ),
                Err(e) => tracing::error!(error = %e, "state restore failed; starting empty"),
            }
            Some(persist::start(
                Arc::clone(&store),
                pcfg,
                restored.as_ref().ok(),
                persist_rx,
            ))
        }
        None => {
            tracing::info!("persistence disabled (HLDL_DATA_DIR unset); history is in memory only");
            None
        }
    };
    let info =
        Arc::new(InfoClient::new(&cfg.sources).map_err(|e| anyhow::anyhow!("info client: {e}"))?);
    let mut tasks = spawn_all(
        Arc::clone(&store),
        Arc::clone(&info),
        cfg.sources.clone(),
        shutdown_rx.clone(),
    );
    let notify_loaded = match &cfg.persist {
        Some(p) => {
            let dir = p.dir.clone();
            let loaded = tokio::task::spawn_blocking(move || notify::load(&dir))
                .await
                .unwrap_or_else(|_| notify::Loaded::Error("notify.json load failed".to_owned()));
            if let notify::Loaded::Error(e) = &loaded {
                tracing::error!(error = %e, "notification settings not loaded; the file is left untouched and changes are refused");
            }
            Some(loaded)
        }
        None => None,
    };
    let base = cfg.alerts.clone().unwrap_or_default();
    let endpoints = hldl_alerts::ui::Endpoints::default();
    // With HLDL_DATA_DIR the engine always runs, so channels added from the terminal apply without a restart.
    let alerts = (cfg.alerts.is_some() || notify_loaded.is_some()).then(|| {
        let ui = notify_loaded
            .as_ref()
            .map(notify::Loaded::settings)
            .unwrap_or_default();
        let merged = hldl_alerts::ui::merge(&base, &ui, &endpoints);
        tracing::info!(
            rules = merged.rules().len(),
            channels = merged.channels().len(),
            "alerts enabled"
        );
        hldl_alerts::spawn(Arc::clone(&store), merged, shutdown_rx.clone())
    });
    let notify = cfg
        .persist
        .as_ref()
        .zip(notify_loaded)
        .map(|(p, loaded)| Notify::new(p.dir.clone(), loaded, base, alerts.clone(), endpoints));
    let state = AppState::with_services(
        cfg.clone(),
        Arc::clone(&store),
        info,
        shutdown_rx.clone(),
        Services {
            persist: persister.as_ref().map(|p| p.status.clone()),
            alerts: alerts.clone(),
            notify,
        },
    );
    tasks.push(tokio::spawn(housekeeping(
        state.clone(),
        shutdown_rx.clone(),
    )));
    if let Some(h) = state
        .notify
        .as_ref()
        .and_then(|n| n.spawn_price_fires(shutdown_rx.clone()))
    {
        tasks.push(h);
    }
    if let Some(a) = alerts {
        tasks.extend(a.handles());
    }
    if let Some(w) = labels {
        tasks.push(tokio::spawn(labels::run_reloader(
            Arc::clone(&store),
            w,
            LABELS_CHECK,
            labels::READ_TIMEOUT,
            shutdown_rx.clone(),
        )));
    }

    let listener = TcpListener::bind(cfg.bind).await?;
    tracing::info!(
        addr = %listener.local_addr()?,
        keys = cfg.key_hashes.len(),
        version = env!("CARGO_PKG_VERSION"),
        "HL-DL-API listening"
    );
    let app = hldl_server::router(state.clone());
    let graceful = {
        let state = state.clone();
        async move { state.shutdown_signal().await }
    };
    let mut server = tokio::spawn(hldl_server::server::serve(
        listener,
        app,
        cfg.max_connections,
        graceful,
    ));

    let early_exit = tokio::select! {
        () = os_signal() => None,
        res = &mut server => Some(res),
    };
    tracing::info!("shutting down");
    let _ = shutdown_tx.send(true);

    let deadline = Instant::now() + SHUTDOWN_GRACE;
    let server_result = match early_exit {
        Some(res) => res,
        None => match tokio::time::timeout_at(deadline + Duration::from_secs(1), &mut server).await
        {
            Ok(res) => res,
            Err(_) => {
                server.abort();
                Ok(())
            }
        },
    };
    join_tasks(tasks, deadline).await;
    let _ = persist_tx.send(true);
    if let Some(p) = persister {
        match tokio::time::timeout(PERSIST_GRACE, p.task).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::error!(error = %e, "persistence task failed"),
            Err(_) => tracing::error!("final state snapshot did not finish in time"),
        }
    }
    server_result.map_err(|e| anyhow::anyhow!("server task failed: {e}"))
}

fn restore_label(o: &RestoreOutcome) -> &'static str {
    match o {
        RestoreOutcome::Missing => "no state file",
        RestoreOutcome::Restored { fallback: None, .. } => "restored",
        RestoreOutcome::Restored {
            fallback: Some(_), ..
        } => "restored from the previous snapshot",
        RestoreOutcome::Rejected { .. } => "state file rejected; started empty",
        RestoreOutcome::Corrupt { .. } => "state file corrupt; started empty",
        RestoreOutcome::Unavailable { .. } => "state file unreadable; started empty, snapshots off",
    }
}

async fn join_tasks(tasks: Vec<JoinHandle<()>>, deadline: Instant) {
    for mut t in tasks {
        if tokio::time::timeout_at(deadline, &mut t).await.is_err() {
            t.abort();
        }
    }
}

/// Every second: prunes the store and runs its minute tick.
async fn housekeeping(state: AppState, mut shutdown: watch::Receiver<bool>) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_limits = Instant::now();
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            res = shutdown.changed() => {
                if res.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        let store = Arc::clone(&state.store);
        let done = tokio::task::spawn_blocking(move || {
            let now = now_ms();
            store.prune(now);
            store.minute_tick(now);
        })
        .await;
        if let Err(e) = done {
            tracing::error!(error = %e, "store housekeeping failed");
        }
        if last_limits.elapsed() >= LIMITER_HOUSEKEEPING {
            state.limits.housekeeping();
            last_limits = Instant::now();
        }
    }
}

async fn os_signal() {
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
}
