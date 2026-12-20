//! Commit dates and record dates must use the same day boundary.
#![cfg(unix)]
#[path = "support/verify_repo.rs"]
mod verify_repo;
use std::process::Command;
use verify_repo::Repo;

fn stale(name: &str, date: &str) -> bool {
    let r = Repo::init("drift-utc", name, None);
    r.put("ktesio.toml", "[index]\nmodel='off'\n");
    let r = r.start();
    r.put(".ktesio/decisions/dec-abcdef.md","+++\nid = \"dec-abcdef\"\nkind = \"decision\"\ntitle = \"Keep rows\"\ncreated = \"2025-02-14\"\npaths = [\"src/rows.rs\"]\n+++\nKeep every row.\n");
    if name == "marker" {
        // This is a filename, not the next commit's timestamp.
        r.put("\x01hide", "another path");
    }
    r.put("src/rows.rs", "pub fn rows() {}\n");
    r.git(&["add", "-A"]);
    let status = Command::new("git")
        .current_dir(r.root())
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", r.dir.join("home"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_COMMITTER_DATE", date)
        .env("GIT_AUTHOR_DATE", "2025-02-14T01:00:00Z")
        .args(["commit", "-qm", "rows"])
        .status()
        .unwrap();
    assert!(status.success());
    let out = r.ok(&["check", "--all", "--json"], "");
    assert_eq!(out["records"], 1, "{out}");
    out["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["kind"] == "stale" && v["id"] == "dec-abcdef")
}

/// int-2txhcz#ac1 Locally tomorrow, but still on the record's UTC day.
#[test]
fn same_utc_day() {
    assert!(!stale("east", "2025-02-15T00:30:00+01:00"));
}

/// int-2txhcz#ac2 Locally today, but already the next UTC day.
#[test]
fn next_utc_day() {
    assert!(stale("west", "2025-02-14T18:30:00-06:00"));
}

/// int-2txhcz#ac2 A pathname cannot override the day of a later file.
#[test]
fn control_byte_in_a_path() {
    assert!(stale("marker", "2025-02-15T00:30:00Z"));
}
