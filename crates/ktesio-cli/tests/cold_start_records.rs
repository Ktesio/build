//! `scripts/cold-start.py` also times `status` and `recall <id>` on 400
//! records and prints their CPU time. The `status` figure fails the script
//! at or over its limit; `recall <id>` is measured only. Unix only, as the
//! script reads CPU time with Python's `resource` module.

#![cfg(unix)]

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The figure after `label` and before ` ms` in `line`.
fn ms_after(line: &str, label: &str) -> f64 {
    let at = line
        .find(label)
        .unwrap_or_else(|| panic!("no {label:?} in {line}"))
        + label.len();
    let rest = &line[at..];
    rest[..rest.find(" ms").unwrap()]
        .trim()
        .parse()
        .unwrap_or_else(|e| panic!("{label:?} in {line}: {e}"))
}

/// One run of the script with `COLD_START_RUNS=2` and the given CPU limit:
/// its exit code, the empty-repo line and the 400-record line.
fn cold_start(cpu_limit_ms: &str) -> (Option<i32>, String, String) {
    let out = Command::new("python3")
        .arg(root().join("scripts/cold-start.py"))
        .arg(env!("CARGO_BIN_EXE_ktb"))
        .env("COLD_START_RUNS", "2")
        .env("COLD_START_CPU_LIMIT_MS", cpu_limit_ms)
        // A debug binary is several times the size of a release one.
        .env("COLD_START_SIZE_LIMIT_MB", "100000")
        .env_remove("BENCH_OUT")
        .output()
        .expect("python3 runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("Traceback"),
        "the script failed:\n{stderr}"
    );
    let line = |start: &str| {
        stdout
            .lines()
            .find(|l| l.starts_with(start))
            .unwrap_or_else(|| panic!("no {start:?} line:\n{stdout}\n{stderr}"))
            .to_string()
    };
    (out.status.code(), line("ktb status:"), line("400 records:"))
}

/// int-7724vs#ac1: the cold-start script fails when the median CPU time of
/// `status` on 400 records is at or over its limit, and says so on the
/// 400-record line; under the limit its exit code depends only on the
/// empty-repo median. `docs/data/facts.toml` lists the figure among the
/// ceilings CI enforces. int-qfs6ja#ac2 first added the figure, measured only.
#[test]
fn cold_start_prints_the_400_record_cpu_and_fails_over_its_limit() {
    // Over: a limit no run can meet fails the script, whatever the empty repo did.
    let (code, _, line) = cold_start("0.001");
    assert_eq!(code, Some(1), "{line}");
    assert!(line.contains("(limit 0.001 ms, OVER)"), "{line}");
    assert!(ms_after(&line, "status median") > 0.0, "{line}");
    assert!(line.ends_with("(measured only)"), "{line}");
    assert!(ms_after(&line, "recall <id> median") > 0.0, "{line}");

    // Under: the debug binary may miss the 20 ms budget, and the exit code
    // must say so and nothing else.
    let (code, empty, line) = cold_start("100000");
    assert!(line.contains("(limit 100000 ms)"), "{line}");
    let within = ms_after(&empty, "median") < 20.0;
    assert_eq!(code, Some(if within { 0 } else { 1 }), "{empty}\n{line}");

    // The site lists `status` among the ceilings, with its limit, and
    // `recall <id>` as measured only.
    let facts = std::fs::read_to_string(root().join("docs/data/facts.toml")).unwrap();
    let rows: Vec<&str> = facts.split("\n[[").collect();
    let ceiling = rows
        .iter()
        .find(|r| r.starts_with("ceilings]]") && r.contains("400 records"))
        .expect("facts.toml has a ceilings row for status on 400 records");
    assert!(ceiling.contains("<code>ktb status</code>"), "{ceiling}");
    assert!(
        ceiling.contains("held = \"scripts/cold-start.py\""),
        "{ceiling}"
    );
    assert!(
        ceiling.contains("limit = \"under 30 ms CPU, 80 ms on macOS\""),
        "{ceiling}"
    );
    assert!(
        ceiling
            .lines()
            .any(|l| l.starts_with("measured = \"") && l.contains(" ms CPU")),
        "{ceiling}"
    );
    let script = std::fs::read_to_string(root().join("scripts/cold-start.py")).unwrap();
    assert!(
        script.contains("or (80 if sys.platform == \"darwin\" else 30))"),
        "the script's default limits and the ceiling row differ"
    );
    let measured = rows
        .iter()
        .find(|r| r.starts_with("measured_only]]") && r.contains("400 records"))
        .expect("facts.toml has a measured_only row for recall on 400 records");
    assert!(measured.contains("<code>recall</code> by id"), "{measured}");
    assert!(!measured.contains("<code>ktb status</code>"), "{measured}");
    assert!(measured.contains("limit = \"none\""), "{measured}");
}
