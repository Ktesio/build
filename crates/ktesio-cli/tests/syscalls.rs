//! `scripts/syscalls.py` holds the file system calls a command makes per
//! record to their caps, counted by `strace` on Linux. Here a stand-in
//! `strace` reports a known number of calls per record, so the script's own
//! sums and exit code are tested on every Unix.

#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes `strace -c`'s table to the file after `-o`: 50 calls of each kind,
/// then 1 open, 3 stats (over two calls) and 2 reads per record.
const STRACE: &str = r#"#!/bin/sh
while [ "$1" != -o ]; do shift; done
n=$(ls .ktesio/intents .ktesio/decisions .ktesio/assumptions .ktesio/lessons | grep -c '\.md$')
cat > "$2" <<EOF
% time     seconds  usecs/call     calls    errors syscall
------ ----------- ----------- --------- --------- ----------------
 50.00    0.000100           1 $((50 + n)) 3 openat
 30.00    0.000060           1 $((50 + 2 * n)) statx
 10.00    0.000020           1 $((50 + n)) 7 newfstatat
 10.00    0.000020           1 $((50 + 2 * n)) read
------ ----------- ----------- --------- --------- ----------------
100.00    0.000200           1 $((200 + 6 * n)) 10 total
EOF
"#;

/// The script with the stand-in and a stat cap of `stat` for each command:
/// its exit code and output.
fn syscalls(stat: u32) -> (Option<i32>, String) {
    let dir = std::env::temp_dir().join(format!("ktesio-strace-{stat}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = Scratch(dir);
    // Written by a child: a file this process holds open for writing cannot
    // run while another test's fork still has the handle.
    let mut sh = Command::new("sh")
        .args(["-c", "cat > strace && chmod +x strace"])
        .current_dir(&dir.0)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    sh.stdin
        .take()
        .unwrap()
        .write_all(STRACE.as_bytes())
        .unwrap();
    assert!(sh.wait().unwrap().success());
    let cap = serde_json::json!({"open": 1, "stat": stat, "read": 2});
    let caps = serde_json::json!({"status": cap, "recall <id>": cap, "sync (no change)": cap});
    let path = std::env::var("PATH").unwrap_or_default();
    let out = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/syscalls.py"))
        .arg(env!("CARGO_BIN_EXE_ktb"))
        .args(["--records", "50,100"])
        .env("SYSCALLS_CAPS", caps.to_string())
        .env("PATH", format!("{}:{path}", dir.0.display()))
        .env("TMPDIR", &dir.0)
        .env_remove("BENCH_OUT")
        .output()
        .expect("python3 runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.is_empty(), "the script failed:\n{stdout}\n{stderr}");
    (out.status.code(), stdout)
}

/// int-asf52b#ac7: the calls per record, not the fixed ones, are held to
/// their cap, and a count under it fails as well as one over it.
#[test]
fn calls_per_record_off_their_cap_fail() {
    let (code, out) = syscalls(3);
    assert_eq!(code, Some(0), "{out}");
    let line = "recall <id>: 250 stat calls at 50 records, 400 at 100: 3.00 per record (cap 3)";
    assert!(out.contains(line), "{out}");

    let (code, out) = syscalls(2);
    assert_eq!(code, Some(1), "{out}");
    let line = "status makes 3.00 stat calls per record, cap 2\n";
    assert!(out.contains(line), "{out}");

    let (code, out) = syscalls(4);
    assert_eq!(code, Some(1), "{out}");
    let line = "status makes 3.00 stat calls per record, cap 4: lower the cap\n";
    assert!(out.contains(line), "{out}");
}

/// int-asf52b#ac7: CI's Linux job runs the count.
#[test]
fn ci_counts_system_calls() {
    let ci = include_str!("../../../.github/workflows/ci.yml");
    assert!(
        ci.contains("python3 scripts/syscalls.py target/release/ktb\n"),
        "{ci}"
    );
}
