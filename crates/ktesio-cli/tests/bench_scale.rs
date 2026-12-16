//! `scripts/bench-scale.py` runs the main commands at growing repo sizes,
//! small on each pull request and large weekly, and fails when a ratio is
//! at or over its limit. Unix only, as the script reads CPU and memory with
//! `os.wait4`.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn read(file: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(file);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// The script's TMPDIR, removed when the test ends, also when it fails.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("ktesio-scale-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One run at tiny sizes with `envs` set: the exit code and the output.
fn bench_scale(name: &str, envs: &[(&str, &str)]) -> (Option<i32>, String) {
    let tmp = Scratch::new(name);
    let out = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/bench-scale.py"))
        .arg(env!("CARGO_BIN_EXE_ktb"))
        .args(["--records", "20,60", "--files", "10,30", "--runs", "1"])
        .env("TMPDIR", &tmp.0)
        .env_remove("BENCH_OUT")
        .envs(envs.iter().copied())
        .output()
        .expect("python3 runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.is_empty(), "the script failed:\n{stdout}\n{stderr}");
    (out.status.code(), stdout)
}

/// int-asf52b#ac6: every command's CPU and peak memory at each size of both
/// repos and in a new worktree, as text and as `BENCH` lines; exit 1 with
/// the ratio named when one is over its limit, 0 when none is.
#[test]
fn a_ratio_over_its_limit_fails() {
    let (code, over) = bench_scale("over", &[("BENCH_SCALE_RATIO_LIMIT", "0.001")]);
    assert_eq!(code, Some(1), "{over}");
    assert!(
        over.lines()
            .any(|l| l.starts_with("ratio status, 60 records / 20:")
                && l.ends_with("x (limit 0.001x, OVER)")),
        "{over}"
    );
    let (code, under) = bench_scale("under", &[("BENCH_SCALE_RATIO_LIMIT", "100000")]);
    assert_eq!(code, Some(0), "{under}");
    assert!(!under.contains("OVER"), "{under}");

    for figure in [
        "20 records: status median",
        "60 records: status median",
        "60 records: recall <id> median",
        "60 records: sync (no change) median",
        "10 files: sync (first) median",
        "30 files: sync (one edit) median",
        "30 files: pack (one edit) median",
        "30 files: status (new worktree) median",
        "30 files: sync (new worktree) median",
        "ratio sync (new worktree) / sync (first), 30 files:",
        "peak memory floor:",
    ] {
        assert!(
            under.lines().any(|l| l.starts_with(figure)),
            "{figure:?} in {under}"
        );
    }
    let bench: Vec<serde_json::Value> = under
        .lines()
        .filter_map(|l| l.strip_prefix("BENCH "))
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    for (name, unit) in [
        ("bench-scale: recall <id>, 60 records: CPU", "ms"),
        ("bench-scale: sync (first), 30 files: peak memory", "MB"),
    ] {
        let b = bench
            .iter()
            .find(|b| b["name"] == name)
            .unwrap_or_else(|| panic!("no {name:?} in {under}"));
        assert_eq!(b["unit"], unit);
        assert!(b["value"].as_f64().unwrap() > 0.0, "{b}");
    }
}

/// int-asf52b#ac6: the small tier runs in `ci` on every pull request; the
/// full one weekly, on demand, and when the benchmark itself changes.
#[test]
fn ci_runs_the_small_tier_and_a_weekly_job_the_full_one() {
    let ci = read(".github/workflows/ci.yml");
    assert!(
        ci.contains("run: python3 scripts/bench-scale.py target/release/ktb\n"),
        "{ci}"
    );
    let scale = read(".github/workflows/scale.yml");
    for part in [
        "  schedule:\n    - cron: ",
        "  workflow_dispatch:\n",
        "scripts/bench-scale.py target/release/ktb --tier full\n",
    ] {
        assert!(scale.contains(part), "scale.yml lacks {part:?}:\n{scale}");
    }
    let script = read("scripts/bench-scale.py");
    assert!(
        script.contains(
            r#"TIERS = {"pr": ([400, 2000], [500, 5000]), "full": ([400, 2000, 10_000], [1000, 10_000, 50_000])}"#
        ),
        "the tiers moved: update development.md, then this test"
    );
}
