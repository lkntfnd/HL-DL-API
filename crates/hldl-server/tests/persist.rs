//! State snapshots: atomic write, restore, rejection of bad files, shutdown.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    io::Write,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use flate2::{Compression, write::GzEncoder};
use hldl_core::{
    AccountSnapshot, Address, AssetCtx, BarRecord, CohortNet, Coin, CoinBars, CoinFlowBuckets,
    CoinOiHistory, Exchange, FlowBucketRecord, HlpDeltaPoint, HlpFlip, Liquidation, Millis,
    NearLiqSnapshot, OiPoint, PolyTrade, PolyTrader, Position, PositionChange, Side, SmartRankings,
    SmartSampleRecord, StateV1, Store, StoreConfig, Tags, Trade, TradeSide, TraderStats, WhaleInfo,
    now_ms,
};
use hldl_server::persist::{self, PersistConfig, RestoreOutcome, STATE_FILE, WriteGuard};
use tokio::sync::watch;

const MIN: Millis = 60_000;

fn addr(n: u8) -> Address {
    Address([n; 20])
}

fn cfg(dir: &Path) -> PersistConfig {
    PersistConfig::new(dir)
}

/// A store with liquidations, trades, flow, bars, OI, whales and position changes from the last minutes.
fn filled_store(tag: f64) -> Store {
    let s = Store::new(StoreConfig {
        whale_trade_usd: 1_000.0,
        large_trade_usd: 10_000.0,
        ..StoreConfig::default()
    });
    let now = now_ms();
    for i in 0..10 {
        let t = now - 30 * MIN + i * MIN;
        s.ingest_trade(Trade {
            coin: s.intern("BTC"),
            side: TradeSide::Buy,
            px: 100.0,
            sz: 200.0,
            notional: 20_000.0 + tag,
            time: t,
            tid: 1,
            hash: None,
            buyer: Some(addr(1)),
            seller: Some(addr(2)),
        });
        s.ingest_liquidation(Liquidation {
            exchange: Exchange::Hyperliquid,
            coin: s.intern("ETH"),
            side: Side::Short,
            px: 2_000.0,
            sz: 1.0,
            notional: 2_000.0 + tag,
            time: t,
            user: None,
        });
        s.set_asset_ctxs([AssetCtx {
            coin: s.intern("BTC"),
            dex: "".into(),
            mark_px: 100.0,
            mid_px: None,
            oracle_px: 100.0,
            funding: 0.0,
            open_interest: 1.0,
            open_interest_usd: 100.0 + tag,
            day_volume_usd: 0.0,
            prev_day_px: None,
            max_leverage: 10,
            updated: t,
        }]);
        s.upsert_account(AccountSnapshot {
            address: addr(5),
            account_value: 1.0,
            total_notional: 1.0,
            positions: vec![Position {
                address: addr(5),
                coin: s.intern("SOL"),
                side: Side::Long,
                size: 1.0 + f64::from(u8::try_from(i).unwrap()),
                entry_px: 10.0,
                mark_px: Some(10.0),
                notional: 10.0,
                unrealized_pnl: 0.0,
                leverage: None,
                liquidation_px: None,
                updated: t,
            }],
            updated: t,
        });
    }
    s.whales.write().tag(addr(7), Tags::SMART, now);
    s
}

fn fresh_store() -> Store {
    Store::new(StoreConfig::default())
}

fn assert_empty(s: &Store) {
    let st = s.export_state();
    assert_eq!(st.item_count(), 0, "store should be empty: {st:?}");
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(bytes).unwrap();
    gz.finish().unwrap()
}

#[test]
fn write_then_restore_into_a_fresh_store() {
    let mut g = WriteGuard::empty_dir();
    let dir = tempfile::tempdir().unwrap();
    let cfg = cfg(dir.path());
    let src = filled_store(0.0);
    let info = persist::snapshot(&src, &cfg, &mut g).unwrap();
    let expected = src.export_state();
    assert_eq!(info.items, expected.item_count());
    assert!(info.items > 40);
    assert_eq!(info.bytes, fs::metadata(cfg.state_path()).unwrap().len());
    assert!(!dir.path().join(format!("{STATE_FILE}.tmp")).exists());

    let dst = fresh_store();
    match persist::restore(&dst, &cfg) {
        RestoreOutcome::Restored {
            path,
            created,
            bytes,
            report,
            ..
        } => {
            assert_eq!(path, cfg.state_path());
            assert_eq!(created, info.time);
            assert_eq!(bytes, info.bytes);
            assert_eq!(report.total(), info.items);
            assert_eq!(report.skipped, 0);
        }
        other => panic!("unexpected outcome {other:?}"),
    }
    assert_eq!(dst.export_state(), expected);
    assert!(dst.whales.read().tags_of(&addr(7)).contains(Tags::SMART));
}

#[test]
fn missing_directory_or_file_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    let s = fresh_store();
    assert_eq!(
        persist::restore(&s, &cfg(&dir.path().join("absent"))),
        RestoreOutcome::Missing
    );
    assert_eq!(
        persist::restore(&s, &cfg(dir.path())),
        RestoreOutcome::Missing
    );
    assert_empty(&s);
}

#[test]
fn second_write_keeps_the_previous_file_as_prev() {
    let mut g = WriteGuard::empty_dir();
    let dir = tempfile::tempdir().unwrap();
    let cfg = cfg(dir.path());
    let first = filled_store(1.0);
    persist::snapshot(&first, &cfg, &mut g).unwrap();
    assert!(!cfg.prev_path().exists());
    let second = filled_store(2.0);
    persist::snapshot(&second, &cfg, &mut g).unwrap();
    assert!(cfg.state_path().exists());
    assert!(cfg.prev_path().exists());
    assert!(!dir.path().join(format!("{STATE_FILE}.tmp")).exists());

    let current = fresh_store();
    assert!(matches!(
        persist::restore(&current, &cfg),
        RestoreOutcome::Restored { .. }
    ));
    assert_eq!(current.export_state(), second.export_state());

    // Crash between the two renames: only `.prev` is left, and it is restored.
    fs::remove_file(cfg.state_path()).unwrap();
    let previous = fresh_store();
    match persist::restore(&previous, &cfg) {
        RestoreOutcome::Restored { path, .. } => assert_eq!(path, cfg.prev_path()),
        other => panic!("unexpected outcome {other:?}"),
    }
    assert_eq!(previous.export_state(), first.export_state());
}

#[test]
fn bad_state_file_falls_back_to_prev() {
    let mut g = WriteGuard::empty_dir();
    let dir = tempfile::tempdir().unwrap();
    let cfg = cfg(dir.path());
    let first = filled_store(1.0);
    persist::snapshot(&first, &cfg, &mut g).unwrap();
    persist::snapshot(&filled_store(2.0), &cfg, &mut g).unwrap();

    // Corrupt main file: moved aside, `.prev` restored and reported.
    fs::write(cfg.state_path(), b"not gzip").unwrap();
    let s = fresh_store();
    match persist::restore(&s, &cfg) {
        RestoreOutcome::Restored { path, fallback, .. } => {
            assert_eq!(path, cfg.prev_path());
            let fb = fallback.expect("fallback recorded");
            let moved = fb.moved_to.expect("moved aside");
            assert!(moved.exists());
            let name = moved.file_name().unwrap().to_string_lossy().into_owned();
            assert!(
                name.starts_with(&format!("{STATE_FILE}.corrupt-")),
                "{name}"
            );
        }
        other => panic!("unexpected outcome {other:?}"),
    }
    assert!(!cfg.state_path().exists());
    assert_eq!(s.export_state(), first.export_state());

    // Rejected main file (newer version) also falls back.
    let dir = tempfile::tempdir().unwrap();
    let cfg2 = PersistConfig::new(dir.path());
    persist::snapshot(&first, &cfg2, &mut g).unwrap();
    persist::snapshot(&filled_store(3.0), &cfg2, &mut g).unwrap();
    fs::write(
        cfg2.state_path(),
        gzip(br#"{"format":"hldl-state","version":9,"created":1,"state":{}}"#),
    )
    .unwrap();
    let s = fresh_store();
    match persist::restore(&s, &cfg2) {
        RestoreOutcome::Restored { path, fallback, .. } => {
            assert_eq!(path, cfg2.prev_path());
            assert!(fallback.is_some());
        }
        other => panic!("unexpected outcome {other:?}"),
    }
    assert_eq!(s.export_state(), first.export_state());

    // Both bad: the main file's outcome, both moved aside, store empty.
    let dir = tempfile::tempdir().unwrap();
    let cfg3 = PersistConfig::new(dir.path());
    fs::write(cfg3.state_path(), b"junk").unwrap();
    fs::write(cfg3.prev_path(), b"junk too").unwrap();
    let s = fresh_store();
    let outcome = persist::restore(&s, &cfg3);
    assert!(
        matches!(outcome, RestoreOutcome::Corrupt { .. }),
        "{outcome:?}"
    );
    assert!(!cfg3.state_path().exists() && !cfg3.prev_path().exists());
    assert_empty(&s);

    // A good main file never touches `.prev`.
    let dir = tempfile::tempdir().unwrap();
    let cfg4 = PersistConfig::new(dir.path());
    persist::snapshot(&first, &cfg4, &mut g).unwrap();
    fs::write(cfg4.prev_path(), b"junk").unwrap();
    match persist::restore(&fresh_store(), &cfg4) {
        RestoreOutcome::Restored { path, fallback, .. } => {
            assert_eq!(path, cfg4.state_path());
            assert!(fallback.is_none());
        }
        other => panic!("unexpected outcome {other:?}"),
    }
    assert!(cfg4.prev_path().exists());
}

#[test]
fn stale_tmp_file_is_replaced() {
    let mut g = WriteGuard::empty_dir();
    let dir = tempfile::tempdir().unwrap();
    let cfg = cfg(dir.path());
    let tmp = dir.path().join(format!("{STATE_FILE}.tmp"));
    fs::write(&tmp, b"left over from a crash").unwrap();
    persist::snapshot(&filled_store(0.0), &cfg, &mut g).unwrap();
    assert!(!tmp.exists());
    assert!(matches!(
        persist::restore(&fresh_store(), &cfg),
        RestoreOutcome::Restored { .. }
    ));
}

fn expect_moved(outcome: &RestoreOutcome, dir: &Path, kind: &str) {
    let moved = match outcome {
        RestoreOutcome::Rejected { moved_to, .. } if kind == "rejected" => moved_to,
        RestoreOutcome::Corrupt { moved_to, .. } if kind == "corrupt" => moved_to,
        other => panic!("expected {kind}, got {other:?}"),
    };
    let moved = moved.as_ref().expect("file moved aside");
    assert!(moved.exists());
    let name = moved.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with(&format!("{STATE_FILE}.{kind}-")), "{name}");
    assert!(!dir.join(STATE_FILE).exists());
}

#[test]
fn corrupt_files_are_moved_aside_and_the_store_stays_empty() {
    let valid = {
        let d = tempfile::tempdir().unwrap();
        persist::snapshot(
            &filled_store(0.0),
            &cfg(d.path()),
            &mut WriteGuard::empty_dir(),
        )
        .unwrap();
        fs::read(d.path().join(STATE_FILE)).unwrap()
    };
    let cases: Vec<(&str, Vec<u8>)> =
        vec![
        ("not gzip", b"definitely not gzip".to_vec()),
        ("empty", Vec::new()),
        ("truncated gzip", valid[..valid.len() / 2].to_vec()),
        ("gzip of garbage", gzip(b"{\"format\":\"hldl-state\",\"version\":1,")),
        ("not an object", gzip(b"[1,2,3]")),
        (
            "bad state",
            gzip(br#"{"format":"hldl-state","version":1,"created":1,"state":{"liquidations":5}}"#),
        ),
        (
            "no state",
            gzip(br#"{"format":"hldl-state","version":1,"created":1}"#),
        ),
        (
            "trailing data",
            gzip(br#"{"format":"hldl-state","version":1,"created":1,"state":{}} x"#),
        ),
    ];
    for (name, bytes) in cases {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(STATE_FILE), &bytes).unwrap();
        let s = fresh_store();
        let outcome = persist::restore(&s, &cfg(dir.path()));
        assert!(
            matches!(outcome, RestoreOutcome::Corrupt { .. }),
            "{name}: {outcome:?}"
        );
        expect_moved(&outcome, dir.path(), "corrupt");
        assert_empty(&s);
    }
}

#[test]
fn unknown_format_or_newer_version_is_rejected() {
    let cases = [
        r#"{"format":"hldl-state","version":2,"created":1,"state":{}}"#,
        r#"{"format":"other","version":1,"created":1,"state":{}}"#,
        r#"{"format":"hldl-state","version":0,"state":{}}"#,
        r#"{"state":{},"format":"hldl-state","version":1}"#,
        r#"{"created":1}"#,
        // A newer version whose state no longer parses as v1 is still "rejected", not "corrupt".
        r#"{"format":"hldl-state","version":7,"state":{"liquidations":{"columns":[]}}}"#,
    ];
    for json in cases {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(STATE_FILE), gzip(json.as_bytes())).unwrap();
        let s = fresh_store();
        let outcome = persist::restore(&s, &cfg(dir.path()));
        expect_moved(&outcome, dir.path(), "rejected");
        assert_empty(&s);
    }
    // Unknown fields are ignored and missing sections default.
    let dir = tempfile::tempdir().unwrap();
    let json =
        br#"{"format":"hldl-state","version":1,"created":5,"extra":[1],"state":{"future":true}}"#;
    fs::write(dir.path().join(STATE_FILE), gzip(json)).unwrap();
    match persist::restore(&fresh_store(), &cfg(dir.path())) {
        RestoreOutcome::Restored {
            created, report, ..
        } => {
            assert_eq!(created, 5);
            assert_eq!(report.total(), 0);
        }
        other => panic!("unexpected outcome {other:?}"),
    }
}

#[test]
fn oversize_files_are_rejected() {
    let mut g = WriteGuard::empty_dir();
    let dir = tempfile::tempdir().unwrap();
    let base = cfg(dir.path());
    persist::snapshot(&filled_store(0.0), &base, &mut g).unwrap();
    let size = fs::metadata(base.state_path()).unwrap().len();

    let small_file = PersistConfig {
        max_compressed_bytes: size - 1,
        ..base.clone()
    };
    let s = fresh_store();
    let outcome = persist::restore(&s, &small_file);
    expect_moved(&outcome, dir.path(), "rejected");
    assert_empty(&s);

    // Exactly at the compressed limit is fine; the decompressed limit still applies.
    persist::snapshot(&filled_store(0.0), &base, &mut g).unwrap();
    let small_json = PersistConfig {
        max_compressed_bytes: size + 16,
        max_decompressed_bytes: 1_000,
        ..base.clone()
    };
    let s = fresh_store();
    let outcome = persist::restore(&s, &small_json);
    match &outcome {
        RestoreOutcome::Rejected { reason, .. } => {
            assert!(reason.contains("decompressed"), "{reason}")
        }
        other => panic!("unexpected outcome {other:?}"),
    }
    expect_moved(&outcome, dir.path(), "rejected");
    assert_empty(&s);

    // A gzip bomb: a small file that inflates past the limit.
    let bomb = gzip(&vec![b' '; 4 << 20]);
    assert!(bomb.len() < 64 << 10);
    fs::write(base.state_path(), bomb).unwrap();
    let limited = PersistConfig {
        max_decompressed_bytes: 1 << 20,
        ..base
    };
    let outcome = persist::restore(&fresh_store(), &limited);
    expect_moved(&outcome, dir.path(), "rejected");
}

#[test]
fn directory_that_is_a_file_fails_without_panicking() {
    let mut g = WriteGuard::empty_dir();
    let dir = tempfile::tempdir().unwrap();
    let not_dir = dir.path().join("state");
    fs::write(&not_dir, b"x").unwrap();
    let cfg = cfg(&not_dir);
    assert!(persist::snapshot(&filled_store(0.0), &cfg, &mut g).is_err());
    assert!(matches!(
        persist::restore(&fresh_store(), &cfg),
        RestoreOutcome::Unavailable { .. }
    ));
    assert_eq!(fs::read(&not_dir).unwrap(), b"x");
}

#[cfg(unix)]
#[test]
fn files_are_private_and_symlinked_directories_work() {
    let mut g = WriteGuard::empty_dir();
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("a").join("b");
    let cfg = cfg(&nested);
    persist::snapshot(&filled_store(0.0), &cfg, &mut g).unwrap();
    persist::snapshot(&filled_store(1.0), &cfg, &mut g).unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&nested), 0o700);
    assert_eq!(mode(&dir.path().join("a")), 0o700);
    assert_eq!(mode(&cfg.state_path()), 0o600);
    assert_eq!(mode(&cfg.prev_path()), 0o600);

    // systemd `DynamicUser=yes` makes the state directory a symlink into /var/lib/private.
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&nested, &link).unwrap();
    let via_link = PersistConfig::new(&link);
    persist::snapshot(&filled_store(2.0), &via_link, &mut g).unwrap();
    assert!(matches!(
        persist::restore(&fresh_store(), &via_link),
        RestoreOutcome::Restored { .. }
    ));
    // A symlink planted at the temporary path is not followed.
    let target = dir.path().join("elsewhere");
    fs::write(&target, b"keep").unwrap();
    std::os::unix::fs::symlink(&target, nested.join(format!("{STATE_FILE}.tmp"))).unwrap();
    persist::snapshot(&filled_store(3.0), &cfg, &mut g).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"keep");
}

#[tokio::test]
async fn shutdown_writes_a_final_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = PersistConfig {
        interval: Duration::from_secs(3_600),
        ..cfg(dir.path())
    };
    let store = Arc::new(filled_store(0.0));
    let (tx, rx) = watch::channel(false);
    let handle = persist::spawn(Arc::clone(&store), cfg.clone(), WriteGuard::empty_dir(), rx);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !cfg.state_path().exists(),
        "no snapshot before the first interval"
    );
    tx.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(20), handle.task)
        .await
        .expect("task ends after the final snapshot")
        .unwrap();
    let last = handle
        .status
        .last_snapshot()
        .expect("final snapshot recorded");
    assert_eq!(last.items, store.export_state().item_count());
    assert_eq!(handle.status.report().snapshots, 1);
    let restored = fresh_store();
    assert!(matches!(
        persist::restore(&restored, &cfg),
        RestoreOutcome::Restored { .. }
    ));
    assert_eq!(restored.export_state(), store.export_state());
}

#[tokio::test]
async fn dropped_shutdown_sender_also_ends_with_a_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = watch::channel(false);
    let handle = persist::spawn(
        Arc::new(filled_store(0.0)),
        cfg(dir.path()),
        WriteGuard::empty_dir(),
        rx,
    );
    drop(tx);
    tokio::time::timeout(Duration::from_secs(20), handle.task)
        .await
        .unwrap()
        .unwrap();
    assert!(dir.path().join(STATE_FILE).exists());
}

#[tokio::test]
async fn periodic_snapshots_run_and_failures_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = PersistConfig {
        interval: Duration::from_millis(100),
        ..cfg(dir.path())
    };
    let (tx, rx) = watch::channel(false);
    let handle = persist::spawn(
        Arc::new(filled_store(0.0)),
        cfg.clone(),
        WriteGuard::empty_dir(),
        rx,
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while handle.status.report().snapshots < 2 {
        assert!(Instant::now() < deadline, "no periodic snapshots");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(cfg.prev_path().exists());
    tx.send(true).unwrap();
    handle.task.await.unwrap();
    assert_eq!(handle.status.failures(), 0);

    // A directory that cannot be used: every attempt fails and is counted, the task still ends.
    let blocked = dir.path().join("blocked");
    fs::write(&blocked, b"x").unwrap();
    let (tx, rx) = watch::channel(false);
    let handle = persist::spawn(
        Arc::new(filled_store(0.0)),
        PersistConfig {
            interval: Duration::from_millis(100),
            ..PersistConfig::new(&blocked)
        },
        WriteGuard::empty_dir(),
        rx,
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while handle.status.failures() < 1 {
        assert!(Instant::now() < deadline, "failure not recorded");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tx.send(true).unwrap();
    handle.task.await.unwrap();
    let report = handle.status.report();
    assert!(report.failures >= 2, "{report:?}");
    assert!(report.last_snapshot.is_none());
    assert!(report.last_error.is_some());
}

#[test]
fn writer_replaces_only_a_state_file_it_read_or_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = cfg(dir.path());
    let mut first = WriteGuard::empty_dir();
    persist::snapshot(&filled_store(1.0), &cfg, &mut first).unwrap();
    let written = fs::read(cfg.state_path()).unwrap();

    // A writer that expects an empty directory leaves the file alone.
    let err = persist::snapshot(&filled_store(2.0), &cfg, &mut WriteGuard::empty_dir())
        .expect_err("unknown state file is not rotated");
    assert!(!err.to_string().contains(&*dir.path().to_string_lossy()));
    assert_eq!(fs::read(cfg.state_path()).unwrap(), written);
    assert!(!cfg.prev_path().exists());
    assert!(!dir.path().join(format!("{STATE_FILE}.tmp")).exists());

    // The same goes for a file replaced behind the writer's back.
    fs::write(cfg.state_path(), b"someone else's file").unwrap();
    assert!(persist::snapshot(&filled_store(3.0), &cfg, &mut first).is_err());
    assert_eq!(fs::read(cfg.state_path()).unwrap(), b"someone else's file");
    assert!(!cfg.prev_path().exists());

    // A file read by restore may be rotated.
    let dir = tempfile::tempdir().unwrap();
    let cfg = PersistConfig::new(dir.path());
    persist::snapshot(&filled_store(1.0), &cfg, &mut WriteGuard::empty_dir()).unwrap();
    let outcome = persist::restore(&fresh_store(), &cfg);
    let mut guard = outcome.write_guard().expect("restored: snapshots allowed");
    persist::snapshot(&filled_store(2.0), &cfg, &mut guard).unwrap();
    persist::snapshot(&filled_store(3.0), &cfg, &mut guard).unwrap();
    assert!(cfg.prev_path().exists());
}

#[cfg(unix)]
#[tokio::test]
async fn unreadable_state_file_is_never_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let cfg = PersistConfig {
        interval: Duration::from_millis(100),
        ..cfg(dir.path())
    };
    persist::snapshot(&filled_store(1.0), &cfg, &mut WriteGuard::empty_dir()).unwrap();
    let original = fs::read(cfg.state_path()).unwrap();
    fs::set_permissions(cfg.state_path(), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(cfg.state_path()).is_ok() {
        // Running as root: mode 000 does not stop reads.
        fs::set_permissions(cfg.state_path(), fs::Permissions::from_mode(0o600)).unwrap();
        eprintln!("skipped: mode 000 file is readable (root)");
        return;
    }

    let store = Arc::new(fresh_store());
    let outcome = persist::restore(&store, &cfg);
    assert!(
        matches!(outcome, RestoreOutcome::Unavailable { .. }),
        "{outcome:?}"
    );
    assert!(outcome.write_guard().is_none());
    assert_empty(&store);

    let (tx, rx) = watch::channel(false);
    let handle = persist::start(Arc::clone(&store), cfg.clone(), Some(&outcome), rx);
    let report = handle.status.report();
    assert!(!handle.status.is_enabled());
    assert_eq!(report.last_error.as_deref(), Some(persist::DISABLED_REASON));
    // Several intervals and a shutdown pass without any write.
    tokio::time::sleep(Duration::from_millis(400)).await;
    // The disabled persister holds no receiver, so the send may fail.
    let _ = tx.send(true);
    handle.task.await.unwrap();
    assert_eq!(handle.status.report().snapshots, 0);
    assert!(handle.status.last_snapshot().is_none());
    assert!(!cfg.prev_path().exists());
    assert!(!dir.path().join(format!("{STATE_FILE}.tmp")).exists());

    fs::set_permissions(cfg.state_path(), fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(cfg.state_path()).unwrap(), original);
}

#[tokio::test]
async fn restore_that_did_not_complete_means_no_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = PersistConfig {
        interval: Duration::from_millis(100),
        ..cfg(dir.path())
    };
    persist::snapshot(&filled_store(1.0), &cfg, &mut WriteGuard::empty_dir()).unwrap();
    let original = fs::read(cfg.state_path()).unwrap();

    // The restore task panics, as main.rs would see it.
    let restored = tokio::task::spawn_blocking(|| -> RestoreOutcome {
        panic!("simulated restore failure");
    })
    .await;
    assert!(restored.is_err());
    let (tx, rx) = watch::channel(false);
    let handle = persist::start(
        Arc::new(filled_store(2.0)),
        cfg.clone(),
        restored.as_ref().ok(),
        rx,
    );
    assert!(!handle.status.is_enabled());
    tokio::time::sleep(Duration::from_millis(400)).await;
    // The disabled persister holds no receiver, so the send may fail.
    let _ = tx.send(true);
    handle.task.await.unwrap();
    assert_eq!(handle.status.report().snapshots, 0);
    assert_eq!(fs::read(cfg.state_path()).unwrap(), original);
    assert!(!cfg.prev_path().exists());
}

#[cfg(unix)]
#[test]
fn fifo_at_the_state_path_is_moved_aside_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = cfg(dir.path());
    let made = std::process::Command::new("mkfifo")
        .arg(cfg.state_path())
        .status();
    if !made.is_ok_and(|s| s.success()) {
        eprintln!("skipped: mkfifo not available");
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let c = cfg.clone();
    std::thread::spawn(move || {
        let _ = tx.send(persist::restore(&fresh_store(), &c));
    });
    let outcome = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("restore must not block on a FIFO");
    match &outcome {
        RestoreOutcome::Rejected { reason, .. } => {
            assert!(reason.contains("regular file"), "{reason}");
        }
        other => panic!("unexpected outcome {other:?}"),
    }
    expect_moved(&outcome, dir.path(), "rejected");
    assert!(outcome.write_guard().is_some());
}

#[cfg(unix)]
#[test]
fn unreadable_prev_after_a_corrupt_main_keeps_snapshots_off() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let cfg = cfg(dir.path());
    let mut g = WriteGuard::empty_dir();
    persist::snapshot(&filled_store(1.0), &cfg, &mut g).unwrap();
    persist::snapshot(&filled_store(2.0), &cfg, &mut g).unwrap();
    fs::write(cfg.state_path(), b"not gzip").unwrap();
    fs::set_permissions(cfg.prev_path(), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(cfg.prev_path()).is_ok() {
        fs::set_permissions(cfg.prev_path(), fs::Permissions::from_mode(0o600)).unwrap();
        eprintln!("skipped: mode 000 file is readable (root)");
        return;
    }
    let outcome = persist::restore(&fresh_store(), &cfg);
    fs::set_permissions(cfg.prev_path(), fs::Permissions::from_mode(0o600)).unwrap();
    assert!(
        matches!(outcome, RestoreOutcome::Unavailable { .. }),
        "{outcome:?}"
    );
    assert!(outcome.write_guard().is_none());
    assert!(cfg.prev_path().exists());
}

#[test]
fn default_decompressed_limit_is_one_gib() {
    let c = PersistConfig::new("x");
    assert_eq!(c.max_decompressed_bytes, 1 << 30);
    assert_eq!(c.max_decompressed_bytes, persist::DEFAULT_MAX_DECOMPRESSED);
}

// ---------------------------------------------------------------------------
// Full-caps measurement. Run in release mode:
// cargo test --release -p hldl-server --test persist -- --ignored --nocapture
// ---------------------------------------------------------------------------

const COINS: usize = 230;

fn coin_names() -> Vec<Coin> {
    (0..COINS).map(|i| Coin::from(format!("COIN{i}"))).collect()
}

fn hex_hash(i: u64) -> Arc<str> {
    Arc::from(format!("0x{i:064x}"))
}

fn wallet(i: u64) -> Address {
    let mut a = [0u8; 20];
    a[..8].copy_from_slice(&i.to_be_bytes());
    a[12..].copy_from_slice(&i.wrapping_mul(0x9e37_79b9_7f4a_7c15).to_be_bytes());
    Address(a)
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines
)]
fn full_caps_state(cfg: &StoreConfig, now: Millis) -> StateV1 {
    let coins = coin_names();
    let minute = now - now.rem_euclid(MIN);
    let coin = |i: usize| Coin::clone(&coins[i % COINS]);
    let px = |i: usize| 100.0 + (i % 997) as f64 * 0.137;
    let span = |retention: Millis, n: usize, i: usize| {
        now - retention + 1_000 + (retention - 2_000) * i as Millis / n as Millis
    };
    let liquidations = (0..cfg.liquidation_max)
        .map(|i| Liquidation {
            exchange: [
                Exchange::Hyperliquid,
                Exchange::Binance,
                Exchange::Bybit,
                Exchange::Okx,
            ][i % 4],
            coin: coin(i),
            side: if i % 2 == 0 { Side::Long } else { Side::Short },
            px: px(i),
            sz: 1.234 + (i % 13) as f64,
            notional: px(i) * 3.21,
            time: span(cfg.liquidation_retention_ms, cfg.liquidation_max, i),
            user: (i % 4 == 0).then(|| wallet(i as u64)),
        })
        .collect();
    let trades = |n: usize, retention: Millis| -> Vec<Trade> {
        (0..n)
            .map(|i| Trade {
                coin: coin(i),
                side: if i % 2 == 0 {
                    TradeSide::Buy
                } else {
                    TradeSide::Sell
                },
                px: px(i),
                sz: 1_000.0 + i as f64,
                notional: px(i) * (1_000.0 + i as f64),
                time: span(retention, n, i),
                tid: i as u64,
                hash: Some(hex_hash(i as u64)),
                buyer: Some(wallet(i as u64)),
                seller: Some(wallet(i as u64 + 1)),
            })
            .collect()
    };
    let flow_minutes = usize::try_from(cfg.flow_retention_ms / MIN).unwrap();
    let flow = coins
        .iter()
        .map(|c| CoinFlowBuckets {
            coin: Coin::clone(c),
            buckets: (0..flow_minutes)
                .map(|m| FlowBucketRecord {
                    minute: minute - (flow_minutes - 1 - m) as Millis * MIN,
                    buy_usd: 12_345.67 + m as f64,
                    sell_usd: 11_111.11 + m as f64,
                    buy_count: 42,
                    sell_count: 37,
                })
                .collect(),
        })
        .collect();
    let bar_minutes = usize::try_from(cfg.bar_retention_ms / MIN).unwrap();
    let bars = coins
        .iter()
        .map(|c| CoinBars {
            coin: Coin::clone(c),
            bars: (0..bar_minutes)
                .map(|m| {
                    let t = minute - (bar_minutes - 1 - m) as Millis * MIN;
                    BarRecord {
                        time: t,
                        open: px(m),
                        high: px(m) + 1.5,
                        low: px(m) - 1.5,
                        close: px(m) + 0.25,
                        volume: 123.456,
                        volume_usd: 123.456 * px(m),
                        trades: 77,
                        first_t: t + 120,
                        last_t: t + 59_870,
                    }
                })
                .collect(),
        })
        .collect();
    let oi_minutes = usize::try_from(cfg.oi_retention_ms / MIN).unwrap();
    let oi = coins
        .iter()
        .map(|c| CoinOiHistory {
            coin: Coin::clone(c),
            points: (0..oi_minutes)
                .map(|m| OiPoint {
                    time: minute - (oi_minutes - 1 - m) as Millis * MIN,
                    open_interest: 12_345.678 + m as f64,
                    open_interest_usd: 98_765_432.1 + m as f64,
                    funding: 0.000_012_5,
                    mark_px: px(m),
                })
                .collect(),
        })
        .collect();
    let whales = (0..cfg.whale_registry_max)
        .map(|i| WhaleInfo {
            address: wallet(i as u64),
            first_seen: now - 3_600_000,
            last_seen: now - 60_000,
            volume_usd: 1_000_000.0 + i as f64,
            trades: 12,
            pinned: false,
            tags: Tags::WHALE,
            last_polled: Some(now - 30_000),
        })
        .collect();
    let position_changes = (0..cfg.position_change_max)
        .map(|i| PositionChange {
            address: wallet(i as u64),
            coin: coin(i),
            kind: hldl_core::ChangeKind::Increased,
            size_before: 10.5,
            size_after: 12.75,
            delta_usd: 2.25 * px(i),
            px: px(i),
            liquidation_px: Some(px(i) * 0.8),
            time: span(cfg.position_change_retention_ms, cfg.position_change_max, i),
        })
        .collect();
    let near_liq = (0..cfg.near_liq_max)
        .map(|i| NearLiqSnapshot {
            time: span(cfg.near_liq_retention_ms, cfg.near_liq_max, i),
            address: wallet(i as u64),
            coin: coin(i),
            side: Side::Long,
            size: 3.5,
            notional: 3.5 * px(i),
            entry_px: px(i) * 1.1,
            mark_px: px(i),
            liquidation_px: px(i) * 0.92,
            distance_pct: 8.0,
        })
        .collect();
    let hlp_minutes = usize::try_from(cfg.hlp_retention_ms / MIN).unwrap();
    let hlp_history = (0..hlp_minutes)
        .map(|m| HlpDeltaPoint {
            time: minute - (hlp_minutes - 1 - m) as Millis * MIN,
            net_delta_usd: -12_345_678.9 + m as f64,
            coins: (0..20).map(|c| (coin(c), 1_234_567.8 - c as f64)).collect(),
        })
        .collect();
    let hlp_flips = (0..1_000)
        .map(|i| HlpFlip {
            time: minute - (1_000 - i) * MIN,
            from_delta_usd: 1.0,
            to_delta_usd: -1.0,
            btc_px: Some(65_000.0),
            eth_px: Some(3_000.0),
        })
        .collect();
    let stats = |i: u64| TraderStats {
        address: wallet(i),
        display_name: Some(format!("trader{i}")),
        account_value: 1_234_567.0,
        pnl_day: 1.0,
        pnl_week: 2.0,
        pnl_month: 3.0,
        pnl_all_time: 4.0,
        roi_day: 0.1,
        roi_week: 0.2,
        roi_month: 0.3,
        roi_all_time: 0.4,
        volume_month: 5.0,
    };
    let smart_rankings = Some(SmartRankings {
        smart: (0..100).map(stats).collect(),
        dumb: (100..200).map(stats).collect(),
        updated: now,
    });
    let smart_minutes = usize::try_from(cfg.smart_retention_ms / MIN).unwrap();
    let cohort = || {
        (0..100)
            .map(|c| {
                (
                    coin(c),
                    CohortNet {
                        long_usd: 1_234_567.8,
                        short_usd: 765_432.1,
                        long_wallets: 12,
                        short_wallets: 7,
                    },
                )
            })
            .collect()
    };
    let smart_history = (0..smart_minutes)
        .map(|m| SmartSampleRecord {
            time: minute - (smart_minutes - 1 - m) as Millis * MIN,
            smart: cohort(),
            dumb: cohort(),
        })
        .collect();
    let poly_trades = (0..cfg.poly_max)
        .map(|i| PolyTrade {
            wallet: format!("0x{i:040x}").into(),
            name: Some("someone".into()),
            market: "Will the thing happen by the end of the year?".into(),
            slug: Some("will-the-thing-happen".into()),
            outcome: "Yes".into(),
            side: TradeSide::Buy,
            price: 0.42,
            size: 12_345.0,
            usd: 5_184.9,
            time: span(cfg.poly_retention_ms, cfg.poly_max, i),
            tx: hex_hash(i as u64),
        })
        .collect();
    let poly_leaders = (0..100)
        .map(|i| PolyTrader {
            wallet: format!("0x{i:040x}").into(),
            name: None,
            pnl: 1.0,
            volume: 2.0,
            rank: i,
        })
        .collect();
    StateV1 {
        liquidations,
        last_hl_liquidation: None,
        whale_trades: trades(cfg.whale_trade_max, cfg.whale_trade_retention_ms),
        large_trades: trades(cfg.large_trade_max, cfg.large_trade_retention_ms),
        flow,
        bars,
        oi,
        whales,
        position_changes,
        near_liq,
        hlp_history,
        hlp_flips,
        smart_rankings,
        smart_history,
        poly_trades,
        poly_leaders,
    }
}

/// Counts bytes written.
struct Counter(u64);
impl Write for Counter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
#[ignore = "measurement at default caps; run with --release --ignored --nocapture"]
fn full_caps_snapshot_timing() {
    let store_cfg = StoreConfig::default();
    let now = now_ms();
    let state = full_caps_state(&store_cfg, now);
    let store = Store::new(store_cfg.clone());
    let report = store.import_state(state, now);
    eprintln!(
        "filled: {} records, {} skipped",
        report.total(),
        report.skipped
    );
    assert_eq!(report.skipped, 0);

    let t = Instant::now();
    let exported = store.export_state();
    let export = t.elapsed();
    let mut counter = Counter(0);
    let t = Instant::now();
    serde_json::to_writer(&mut counter, &exported).unwrap();
    let ser = t.elapsed();
    eprintln!(
        "export (clone, all locks) {:?}; JSON {:.1} MiB serialized in {:?}",
        export,
        counter.0 as f64 / f64::from(1 << 20),
        ser
    );
    drop(exported);

    let dir = tempfile::tempdir().unwrap();
    let cfg = PersistConfig::new(dir.path());
    let mut g = WriteGuard::empty_dir();
    for round in 0..2 {
        let info = persist::snapshot(&store, &cfg, &mut g).unwrap();
        eprintln!(
            "snapshot {round}: {} items, {:.1} MiB on disk, total {} ms (export {} ms)",
            info.items,
            info.bytes as f64 / f64::from(1 << 20),
            info.duration_ms,
            info.export_ms
        );
    }

    let fresh = Store::new(store_cfg);
    let t = Instant::now();
    let outcome = persist::restore(&fresh, &cfg);
    let restore = t.elapsed();
    match outcome {
        RestoreOutcome::Restored { report, .. } => {
            eprintln!("restore: {} records in {:?}", report.total(), restore);
        }
        other => panic!("unexpected outcome {other:?}"),
    }
}
