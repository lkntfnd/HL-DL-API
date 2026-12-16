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
