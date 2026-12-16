//! `scripts/wait-ci.sh`, which holds a release until `ci` is green on its
//! commit, against a stand-in `gh`.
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

/// Run the script with a `gh` that gives these answers, one per call and the
/// last one from then on; "fail" is a call that exits 1. Returns the exit
/// code, the output and how often `gh` was asked.
fn wait(name: &str, answers: &[&str]) -> (i32, String, usize) {
    let t = Tmp(std::env::temp_dir().join(format!("ktesio-gate-{name}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&t.0);
    std::fs::create_dir_all(&t.0).unwrap();
    std::fs::write(t.0.join("answers"), answers.join("\n") + "\n").unwrap();
    let gh = "#!/bin/sh\ncd \"$(dirname \"$0\")\"\necho \"$*\" >> calls\nn=$(wc -l < calls)\na=$(sed -n \"$((n))p\" answers)\n[ -n \"$a\" ] || a=$(tail -1 answers)\n[ \"$a\" != fail ] || exit 1\necho \"$a\"\n";
    exe::write_exe(t.0.join("gh"), gh);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/wait-ci.sh");
    let o = Command::new("sh")
        .arg(script)
        .arg("abc123")
        .env("PATH", format!("{}:/usr/bin:/bin", t.0.display()))
        // Seconds: 3 looks for a run to appear, 4 for its verdict.
        .env("WAIT_CI_POLL", "1")
        .env("WAIT_CI_START", "2")
        .env("WAIT_CI_LIMIT", "3")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let calls = std::fs::read_to_string(t.0.join("calls")).unwrap();
    assert!(calls.contains("--workflow ci.yml"), "{calls}");
    assert!(calls.contains("--event push --commit abc123"), "{calls}");
    (
        o.status.code().unwrap(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        calls.lines().count(),
    )
}

/// int-asf52b#ac12: the release goes on once ci is green on its commit, after
/// waiting for it to start and end, and over an answer GitHub failed to give.
#[test]
fn a_green_ci_lets_the_release_go_on() {
    let (code, out, calls) = wait(
        "green",
        &[
            "none  ",
            "fail",
            "in_progress  https://ci/1",
            "completed success https://ci/1",
        ],
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("ci is green on abc123: https://ci/1"), "{out}");
    assert_eq!(calls, 4, "{out}");
}

/// int-asf52b#ac12: a red or cancelled ci, a commit ci never ran on, and a run
/// that does not end all stop the release, each with its own reason.
#[test]
fn anything_else_stops_the_release() {
    for (name, answer, calls, says) in [
        (
            "red",
            "completed failure https://ci/1",
            1,
            "without passing: failure https://ci/1.",
        ),
        // A fix on main is another commit: this one's run stays red.
        (
            "broken",
            "completed failure https://ci/1",
            1,
            "If it was a flake, re-run ci, then this job. If main needs a fix, merge it, then start the release workflow on main with Run workflow.",
        ),
        (
            "cancelled",
            "completed cancelled https://ci/1",
            1,
            "without passing: cancelled",
        ),
        ("never", "none  ", 3, "ci has no run for a push of abc123."),
        (
            "slow",
            "in_progress  https://ci/1",
            4,
            "ci gave no verdict on abc123",
        ),
        ("mute", "fail", 4, "(last: unknown)"),
    ] {
        let (code, out, asked) = wait(name, &[answer]);
        assert_eq!(code, 1, "{name}: {out}");
        assert!(
            out.contains("::error title=Not published::"),
            "{name}: {out}"
        );
        assert!(out.contains(says), "{name}: {out}");
        assert_eq!(asked, calls, "{name}: {out}");
    }
}
