//! A ktesio.toml with a field this ktb doesn't know, in a repo a newer ktb
//! set up: toml's error stays and a hint names both versions and the cure
//! (int-8cmbqq#ac1); any other stamp or error stays bare (#ac2). The
//! MCP server's reply carries the same text (#ac3).
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const BOGUS: &str = "[index]\nmodel = \"off\"\n\n[bogus]\nx = 1\n";

/// A temp folder that is removed when dropped, also when a test fails.
struct Tmp(PathBuf);

impl std::ops::Deref for Tmp {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A repo with `toml` as its config, and a stamp holding `stamp` when given.
fn repo_with(name: &str, toml: &str, stamp: Option<&[u8]>) -> Tmp {
    let dir = std::env::temp_dir().join(format!("ktesio-older-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dir = Tmp(dir);
    std::fs::create_dir_all(dir.join(".ktesio")).unwrap();
    std::fs::write(dir.join("ktesio.toml"), toml).unwrap();
    if let Some(s) = stamp {
        std::fs::write(dir.join(".ktesio/installed"), s).unwrap();
    }
    let git = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&*dir)
        .status()
        .unwrap();
    assert!(git.success());
    dir
}

/// A repo with an unknown table, and a stamp naming `stamp` when given.
fn repo(name: &str, stamp: Option<&str>) -> Tmp {
    let text = stamp.map(|s| format!("{s}\n"));
    repo_with(name, BOGUS, text.as_deref().map(str::as_bytes))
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

const HINT: &str = "may be older than ktb 9.9.9, which last set this repo up: run `ktb update` (or move the mise pin), then restart the session so its MCP server starts the new ktb";

#[test]
fn newer_stamp_appends_the_hint() {
    // int-8cmbqq#ac1
    let dir = repo("newer", Some("9.9.9 4f591eae"));
    let err = status_err(&dir);
    assert!(
        err.contains("ktesio.toml: unknown field `bogus`, expected one of"),
        "{err}"
    );
    let want = format!("; this ktb ({VERSION}) {HINT}");
    assert!(err.contains(&want), "{err}");
}

#[test]
fn hint_reaches_unknown_keys_in_known_tables() {
    // int-8cmbqq#ac1
    let dir = repo_with(
        "known",
        "[index]\nmodel = \"off\"\nfoo = 1\n",
        Some(b"9.9.9 4f591eae\n"),
    );
    let err = status_err(&dir);
    assert!(
        err.contains("unknown field `foo`, expected one of"),
        "{err}"
    );
    assert!(err.contains(HINT), "{err}");
}

#[test]
fn older_or_no_stamp_keeps_the_bare_error() {
    // int-8cmbqq#ac2
    for stamp in [Some("0.0.1 4f591eae"), None] {
        let dir = repo("older", stamp);
        let err = status_err(&dir);
        assert!(err.contains("ktesio.toml: unknown field `bogus`"), "{err}");
        assert!(!err.contains("may be older"), "{err}");
    }
}

/// `bytes` as the stamp keeps the error bare.
fn bare(name: &str, bytes: &[u8]) {
    let dir = repo_with(name, BOGUS, Some(bytes));
    let err = status_err(&dir);
    assert!(
        err.contains("unknown field `bogus`, expected one of"),
        "{err}"
    );
    assert!(!err.contains("may be older"), "{err}");
}

#[test]
fn equal_stamp_is_bare() {
    // int-8cmbqq#ac2
    bare("equal", format!("{VERSION} 4f591eae\n").as_bytes());
}

#[test]
fn junk_stamp_is_bare() {
    // int-8cmbqq#ac2
    bare("junk", b"not-a-version\n");
}

#[test]
fn oversized_stamp_is_bare() {
    // int-8cmbqq#ac2
    let mut b = b"9.9.9 ".to_vec();
    b.extend(std::iter::repeat_n(b'a', 70));
    bare("big", &b);
}

#[test]
fn non_utf8_stamp_is_bare() {
    // int-8cmbqq#ac2
    bare("bin", b"9.9.9 \xff\xfe\n");
}

#[test]
fn newer_stamp_with_another_error_is_bare() {
    // int-8cmbqq#ac2
    let dir = repo_with("type", "[index]\nmodel = 5\n", Some(b"9.9.9 4f591eae\n"));
    let err = status_err(&dir);
    assert!(err.contains("ktesio.toml:"), "{err}");
    assert!(!err.contains("may be older"), "{err}");
}

#[test]
fn mcp_reply_carries_the_versions() {
    // int-8cmbqq#ac3
    let dir = repo("mcp", Some("9.9.9 4f591eae"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
        .arg("mcp")
        .current_dir(&*dir)
        .env("HOME", &*dir)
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
    assert!(text.contains("expected one of"), "{text}");
    assert!(text.contains(HINT), "{text}");
}
