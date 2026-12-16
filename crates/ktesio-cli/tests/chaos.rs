//! `scripts/chaos.py`, which kills `ktb` at random moments and looks for
//! damage: it passes on this build and sees the damage it looks for.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run the script on a `ktb` that runs `first`, a shell line, before the real
/// one takes over: the exit code and the output.
fn chaos(name: &str, first: &str) -> (Option<i32>, String) {
    let t = Tmp(std::env::temp_dir().join(format!("ktesio-chaos-{name}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&t.0);
    std::fs::create_dir_all(&t.0).unwrap();
    let ktb = t.0.join("ktb");
    exe::write_exe(
        &ktb,
        format!(
            "#!/bin/sh\n{first}\nexec '{}' \"$@\"\n",
            env!("CARGO_BIN_EXE_ktb")
        ),
    );
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/chaos.py"))
        .arg(&ktb)
        .args(["--runs", "6", "--seed", "7"])
        .env("TMPDIR", &t.0)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&o.stderr));
    (o.status.code(), text)
}

/// int-asf52b#ac17: killed at any moment, this `ktb` leaves a repo that still
/// works. How many kills land before the end depends on the machine, so the
/// script's own floor for that does not count here.
#[test]
fn a_killed_ktb_breaks_nothing() {
    let (_, out) = chaos("good", ":");
    assert!(
        out.contains("status, sync, the index and the records are fine"),
        "{out}"
    );
}

/// int-asf52b#ac17: a record left half written, a damaged index and a temp
/// file left behind each fail the script, which names them and the seed.
#[test]
fn damage_fails_the_run() {
    for (name, first, says) in [
        (
            "half",
            // Every `record` leaves a torn file beside the one it writes.
            "[ \"$1\" != record ] || printf '+++\\nid = \"dec-' > .ktesio/decisions/dec-000000.md",
            "records that no longer load: .ktesio/decisions/dec-000000.md",
        ),
        (
            "index",
            "[ \"$1 $2\" != 'sync --json' ] || { '{ktb}' \"$@\" && printf junk > .ktesio/cache/index.db; exit; }",
            "the index is damaged: ",
        ),
        (
            "temp",
            "[ \"$1\" != plan ] || : > .ktesio/cache/scan.tmp1",
            "temp files left, seed 7: .ktesio/cache/scan.tmp1",
        ),
    ] {
        let first = first.replace("{ktb}", env!("CARGO_BIN_EXE_ktb"));
        let (code, out) = chaos(name, &first);
        assert_eq!(code, Some(1), "{name}: {out}");
        assert!(out.contains(says), "{name}: {out}");
    }
}
