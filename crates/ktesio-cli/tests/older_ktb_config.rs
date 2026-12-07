//! A ktesio.toml with a table this ktb doesn't know, in a repo a newer ktb
//! set up: the error names both versions and the cure (int-8cmbqq#ac1), and
//! an older or missing stamp keeps the bare unknown-field error (#ac2). The
//! MCP server's reply carries the same text (#ac3).
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A repo with an unknown table, and a stamp naming `stamp` when given.
fn repo(name: &str, stamp: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ktesio-older-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".ktesio")).unwrap();
    std::fs::write(
        dir.join("ktesio.toml"),
        "[index]\nmodel = \"off\"\n\n[bogus]\nx = 1\n",
    )
    .unwrap();
    if let Some(s) = stamp {
        std::fs::write(dir.join(".ktesio/installed"), format!("{s}\n")).unwrap();
    }
    let git = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status()
        .unwrap();
    assert!(git.success());
    dir
}

fn ktb(dir: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
    c.current_dir(dir)
        .env("HOME", dir)
        .env("KTESIO_NO_UPDATE_CHECK", "1");
    c
}

/// The message a failed `ktb status --json` prints on stderr.
fn status_err(dir: &Path) -> String {
    let o = ktb(dir).args(["status", "--json"]).output().unwrap();
    assert!(!o.status.success(), "status should fail");
    String::from_utf8_lossy(&o.stderr).trim().to_string()
}

#[test]
fn newer_stamp_names_both_versions() {
    // int-8cmbqq#ac1
    let dir = repo("newer", Some("9.9.9 4f591eae"));
    let err = status_err(&dir);
    let want = format!(
        "ktesio.toml: unknown field `bogus`: this ktb ({VERSION}) is older than the one this repo was set up with (9.9.9); update ktb and restart the session's MCP server"
    );
    assert!(err.contains(&want), "{err}");
}

#[test]
fn older_or_no_stamp_keeps_the_bare_error() {
    // int-8cmbqq#ac2
    for stamp in [Some("0.0.1 4f591eae"), None] {
        let dir = repo("older", stamp);
        let err = status_err(&dir);
        assert!(err.contains("ktesio.toml: unknown field `bogus`"), "{err}");
        assert!(!err.contains("older than"), "{err}");
    }
}

#[test]
fn mcp_reply_carries_the_versions() {
    // int-8cmbqq#ac3
    let dir = repo("mcp", Some("9.9.9 4f591eae"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
        .arg("mcp")
        .current_dir(&dir)
        .env("HOME", &dir)
        .env("KTESIO_NO_UPDATE_CHECK", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |id: u64, method: &str, params: Value| -> Value {
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        loop {
            line.clear();
            assert!(out.read_line(&mut line).unwrap() > 0, "ktb mcp exited");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == id {
                return v;
            }
        }
    };
    ask(1, "initialize", json!({}));
    let v = ask(2, "tools/call", json!({"name": "status", "arguments": {}}));
    let _ = child.kill();
    let _ = child.wait();
    let text = v["result"]["content"][0]["text"].as_str().unwrap_or("");
    assert_eq!(v["result"]["isError"], true, "{v}");
    assert!(text.contains(VERSION) && text.contains("9.9.9"), "{text}");
    assert!(
        text.contains("older than the one this repo was set up with"),
        "{text}"
    );
}
