//! `keygen` / `hash-key` round trip and startup configuration validation.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    io::Write,
    process::{Command, Stdio},
};

use clap::Parser;
use hldl_server::{Cli, Command as Cmd, auth};

const BIN: &str = env!("CARGO_BIN_EXE_hldl-server");

fn clean_command() -> Command {
    let mut c = Command::new(BIN);
    for (k, _) in std::env::vars() {
        if k.starts_with("HLDL_") {
            c.env_remove(k);
        }
    }
    c
}

#[test]
fn keygen_and_hash_key_round_trip() {
    let out = clean_command().arg("keygen").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "stdout: {stdout}");
    let (key, hash) = (lines[0], lines[1]);
    assert!(key.starts_with("hldl_"));
    assert_eq!(hash, auth::hash_key_hex(key.as_bytes()));

    let mut child = clean_command()
        .arg("hash-key")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(format!("{key}\n").as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), hash);

    let set = auth::KeySet::new(vec![auth::parse_hash_hex(hash).unwrap()]);
    assert!(set.verify(key.as_bytes()).is_some());
}

#[test]
fn hash_key_rejects_empty_input() {
    let out = clean_command()
        .arg("hash-key")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success());
}

fn serve_config(args: &[&str]) -> Result<hldl_server::ServerConfig, String> {
    let mut argv = vec!["hldl-server", "serve"];
    argv.extend_from_slice(args);
    let cli = Cli::try_parse_from(argv).map_err(|e| e.to_string())?;
    match cli.into_command() {
        Cmd::Serve(a) => a.into_config().map_err(|e| e.to_string()),
        other => panic!("unexpected command {other:?}"),
    }
}

// These tests parse CLI flags; they assume no HLDL_* variables are set in
// the test environment (the subprocess tests above clear them explicitly).
#[test]
fn config_requires_keys_unless_no_auth_is_allowed() {
    let e = serve_config(&[]).unwrap_err();
    assert!(e.contains("no API keys"), "{e}");
    let cfg = serve_config(&["--allow-no-auth"]).unwrap();
    assert!(cfg.no_auth());
    let cfg = serve_config(&[
        "--allow-no-auth=false",
        "--api-key-hashes",
        &"ab".repeat(32),
    ])
    .unwrap();
    assert!(!cfg.no_auth());
    assert_eq!(cfg.key_hashes.len(), 1);
}

#[test]
fn config_rejects_bad_values_without_echoing_them() {
    let e = serve_config(&["--api-key-hashes", "hldl_plaintext_secret"]).unwrap_err();
    assert!(e.contains("entry 1"), "{e}");
    assert!(!e.contains("plaintext_secret"), "{e}");
    let h = "cd".repeat(32);
    for bad in [
        vec!["--api-key-hashes", h.as_str(), "--watchlist", "0x12"],
        vec!["--api-key-hashes", h.as_str(), "--rate-per-min", "0"],
        vec!["--api-key-hashes", h.as_str(), "--whale-usd", "-5"],
        vec![
            "--api-key-hashes",
            h.as_str(),
            "--hl-weight-per-min",
            "5000",
        ],
        vec![
            "--api-key-hashes",
            h.as_str(),
            "--cors-origins",
            "example.com",
        ],
    ] {
        assert!(serve_config(&bad).is_err(), "{bad:?}");
    }
    assert!(serve_config(&["--api-key-hashes", h.as_str(), "--bind", "nope"]).is_err());
}

#[test]
fn config_reads_keys_file() {
    let dir = std::env::temp_dir().join(format!("hldl-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("keys.txt");
    let a = "ab".repeat(32);
    let b = "CD".repeat(32);
    std::fs::write(&path, format!("# clients\n{a}\n\n{b} # second\n{a}\n")).unwrap();
    let cfg = serve_config(&["--api-keys-file", path.to_str().unwrap()]).unwrap();
    assert_eq!(cfg.key_hashes.len(), 2);
    std::fs::write(&path, "not-a-hash\n").unwrap();
    let e = serve_config(&["--api-keys-file", path.to_str().unwrap()]).unwrap_err();
    assert!(e.contains("line 1"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn default_command_is_serve() {
    let cli = Cli::try_parse_from(["hldl-server", "--allow-no-auth"]).unwrap();
    assert!(matches!(cli.into_command(), Cmd::Serve(_)));
    let cli = Cli::try_parse_from(["hldl-server", "keygen"]).unwrap();
    assert!(matches!(cli.into_command(), Cmd::Keygen));
}

#[test]
fn config_new_feature_settings() {
    let h = "ab".repeat(32);
    let cfg = serve_config(&["--api-key-hashes", &h]).unwrap();
    assert!(!cfg.metrics);
    assert!(cfg.labels.is_none());
    assert!(cfg.sources.hlp && cfg.sources.smart_money && cfg.sources.funding);
    assert!(cfg.sources.hip3_positions);
    assert_eq!(cfg.sources.smart_top_n, 100);
    let cfg = serve_config(&[
        "--api-key-hashes",
        &h,
        "--metrics",
        "--hlp=false",
        "--smart-money=false",
        "--funding=false",
        "--hip3-positions=false",
        "--smart-top-n",
        "500",
    ])
    .unwrap();
    assert!(cfg.metrics);
    assert!(!cfg.sources.hlp && !cfg.sources.smart_money && !cfg.sources.funding);
    assert!(!cfg.sources.hip3_positions);
    assert_eq!(cfg.sources.smart_top_n, 500);
    for n in ["0", "501"] {
        let e = serve_config(&["--api-key-hashes", &h, "--smart-top-n", n]).unwrap_err();
        assert!(e.contains("HLDL_SMART_TOP_N"), "{e}");
    }
}

#[test]
fn config_reads_labels_file() {
    let dir = std::env::temp_dir().join(format!("hldl-labels-cfg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("labels.csv");
    let h = "ab".repeat(32);
    let a = "0x0123456789abcdef0123456789abcdef01234567";
    std::fs::write(&path, format!("# desk wallets\n\n{a},Desk One\n")).unwrap();
    let cfg = serve_config(&[
        "--api-key-hashes",
        &h,
        "--labels-file",
        path.to_str().unwrap(),
    ])
    .unwrap();
    let labels = cfg.labels.unwrap();
    assert_eq!(labels.labels.len(), 1);
    assert_eq!(&*labels.labels[&a.parse().unwrap()], "Desk One");

    std::fs::write(&path, format!("{a},ok\n{a} private-note-without-comma\n")).unwrap();
    let e = serve_config(&[
        "--api-key-hashes",
        &h,
        "--labels-file",
        path.to_str().unwrap(),
    ])
    .unwrap_err();
    assert!(e.contains("HLDL_LABELS_FILE line 2"), "{e}");
    assert!(!e.contains("private-note"), "{e}");
    let missing = dir.join("missing.csv");
    let e = serve_config(&[
        "--api-key-hashes",
        &h,
        "--labels-file",
        missing.to_str().unwrap(),
    ])
    .unwrap_err();
    assert!(e.contains("HLDL_LABELS_FILE could not be read"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn config_persistence_and_alerts() {
    let h = "ab".repeat(32);
    let cfg = serve_config(&["--api-key-hashes", &h]).unwrap();
    assert!(cfg.persist.is_none() && cfg.alerts.is_none());

    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_str().unwrap();
    let cfg = serve_config(&[
        "--api-key-hashes",
        &h,
        "--data-dir",
        d,
        "--snapshot-secs",
        "120",
    ])
    .unwrap();
    let p = cfg.persist.unwrap();
    assert_eq!(p.dir, dir.path());
    assert_eq!(p.interval.as_secs(), 120);
    assert_eq!(
        serve_config(&["--api-key-hashes", &h, "--data-dir", d])
            .unwrap()
            .persist
            .unwrap()
            .interval
            .as_secs(),
        60
    );
    for n in ["9", "3601"] {
        let e = serve_config(&["--api-key-hashes", &h, "--snapshot-secs", n]).unwrap_err();
        assert!(e.contains("HLDL_SNAPSHOT_SECS"), "{e}");
    }

    let rules = dir.path().join("alerts.toml");
    std::fs::write(
        &rules,
        "[[channel]]\nname = \"c\"\nkind = \"discord\"\nurl_env = \"HLDL_TEST_UNSET_DISCORD_URL_9F3\"\n\n[[rule]]\nname = \"r\"\nkind = \"hlp_flip\"\nchannels = [\"c\"]\n",
    )
    .unwrap();
    let e = serve_config(&[
        "--api-key-hashes",
        &h,
        "--alerts-file",
        rules.to_str().unwrap(),
    ])
    .unwrap_err();
    assert!(e.contains("HLDL_ALERTS_FILE"), "{e}");
    assert!(
        e.contains("HLDL_TEST_UNSET_DISCORD_URL_9F3"),
        "names the variable: {e}"
    );
    std::fs::write(&rules, "[[rule]]\nname = \"r\"\nkind = \"nope\"\n").unwrap();
    assert!(
        serve_config(&[
            "--api-key-hashes",
            &h,
            "--alerts-file",
            rules.to_str().unwrap()
        ])
        .is_err()
    );
    std::fs::write(&rules, "").unwrap();
    let cfg = serve_config(&[
        "--api-key-hashes",
        &h,
        "--alerts-file",
        rules.to_str().unwrap(),
    ])
    .unwrap();
    assert_eq!(cfg.alerts.unwrap().rules().len(), 0);
    let e = serve_config(&[
        "--api-key-hashes",
        &h,
        "--alerts-file",
        dir.path().join("missing.toml").to_str().unwrap(),
    ])
    .unwrap_err();
    assert!(e.contains("HLDL_ALERTS_FILE"), "{e}");
}
