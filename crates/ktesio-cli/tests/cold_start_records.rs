//! `scripts/cold-start.py` also times `status` and `recall <id>` on 400
//! records and prints their CPU time, measured only: its exit code still
//! answers the empty-repo budget alone. Unix only, as the script reads CPU
//! time with Python's `resource` module.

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

/// int-qfs6ja#ac2: the cold-start script times `status` and `recall <id>`
/// in a repo with 400 records and prints their CPU figure, its exit code
/// depends only on the empty-repo median, and `docs/data/facts.toml` shows
/// the figure as measured only, outside the ceilings CI enforces.
#[test]
fn cold_start_prints_the_400_record_cpu_and_fails_only_on_the_empty_repo() {
    let out = Command::new("python3")
        .arg(root().join("scripts/cold-start.py"))
        .arg(env!("CARGO_BIN_EXE_ktb"))
        .env("COLD_START_RUNS", "2")
        .output()
        .expect("python3 runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("Traceback"),
        "the script failed:\n{stderr}"
    );

    let line = stdout
        .lines()
        .find(|l| l.starts_with("400 records:"))
        .unwrap_or_else(|| panic!("no 400-record line:\n{stdout}\n{stderr}"));
    assert!(line.ends_with("(measured only, no limit yet)"), "{line}");
    assert!(ms_after(line, "status median") > 0.0, "{line}");
    assert!(ms_after(line, "recall <id> median") > 0.0, "{line}");

    // The debug binary may miss the 20 ms budget: the exit code must say so,
    // and say nothing about the 400 records.
    let empty = stdout
        .lines()
        .find(|l| l.starts_with("ktb status:"))
        .unwrap_or_else(|| panic!("no empty-repo line:\n{stdout}"));
    let within = ms_after(empty, "median") < 20.0;
    assert_eq!(
        out.status.code(),
        Some(if within { 0 } else { 1 }),
        "{stdout}"
    );

    // The site lists it as measured only, never among the ceilings CI enforces.
    let facts = std::fs::read_to_string(root().join("docs/data/facts.toml")).unwrap();
    let rows: Vec<&str> = facts.split("\n[[").collect();
    let row = rows
        .iter()
        .find(|r| r.starts_with("measured_only]]") && r.contains("400 records"))
        .expect("facts.toml has a measured_only row for the 400 records");
    assert!(row.contains("held = \"scripts/cold-start.py\""), "{row}");
    assert!(row.contains("ms CPU"), "{row}");
    assert!(
        !rows
            .iter()
            .any(|r| r.starts_with("ceilings]]") && r.contains("400 records")),
        "the 400-record figure is not a ceiling yet"
    );
}
