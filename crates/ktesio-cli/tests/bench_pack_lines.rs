//! `scripts/bench-pack.py` prints, measured only, a line for a sync with
//! nothing to do and one for 8 `recall --text` calls started at once. Unix
//! only, as the script reads CPU time with Python's `resource` module.

#![cfg(unix)]

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A temp folder for the script's HOME and TMPDIR, removed when the test
/// ends, also when it fails.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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

/// int-qfs6ja#ac3: `scripts/bench-pack.py` prints a line for a sync with no
/// change and one for 8 parallel `recall --text` calls, both measured only:
/// the exit code still answers the pack budget alone, and
/// `docs/data/facts.toml` lists both figures outside the ceilings.
#[test]
fn bench_pack_prints_a_no_change_sync_and_a_parallel_recall_batch() {
    let dir = std::env::temp_dir().join(format!("ktesio-benchpack-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("tmp")).unwrap();
    let scratch = Scratch(dir);
    // The crate sources the script copies: cargo's registry, wherever it is.
    let cargo = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cargo"));
    let out = Command::new("python3")
        .arg(root().join("scripts/bench-pack.py"))
        .arg(env!("CARGO_BIN_EXE_ktb"))
        // One crate is enough: the lines are what is under test here.
        .arg("1")
        .env("CARGO_HOME", &cargo)
        .env("HOME", &scratch.0)
        // Init's model fetch fails at once, so the test stays offline.
        .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
        .env("TMPDIR", scratch.0.join("tmp"))
        .env("KTESIO_APPS_DIR", &scratch.0)
        .env("KTESIO_NO_UPDATE_CHECK", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("BENCH_PACK_MODEL", "off")
        .env("BENCH_PACK_RUNS", "2")
        .env_remove("BENCH_OUT")
        .output()
        .expect("python3 runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("Traceback") && !stderr.contains("exited"),
        "the script failed:\n{stdout}\n{stderr}"
    );

    let line = |start: &str| {
        stdout
            .lines()
            .find(|l| l.starts_with(start))
            .unwrap_or_else(|| panic!("no {start:?} line:\n{stdout}\n{stderr}"))
    };
    let sync = line("sync (no change):");
    assert!(sync.ends_with("(measured only)"), "{sync}");
    assert!(ms_after(sync, "median") > 0.0, "{sync}");
    assert!(ms_after(sync, "wall,") >= 0.0, "{sync}");
    assert!(sync.contains("2 runs"), "{sync}");
    // The fixed generated record set, not a copy of this repo's records.
    assert!(sync.contains("400 records"), "{sync}");
    let batch = line("8 parallel recall --text:");
    assert!(batch.ends_with("(measured only)"), "{batch}");
    assert!(ms_after(batch, "recall --text:") > 0.0, "{batch}");
    assert!(ms_after(batch, "one call alone") > 0.0, "{batch}");

    // The debug binary may miss the 1 s pack budget: the exit code must say
    // so, and say nothing about the two measured lines.
    let worst = ms_after(line("worst pack:"), "worst pack:");
    assert_eq!(
        out.status.code(),
        Some(if worst < 1000.0 { 0 } else { 1 }),
        "{stdout}\n{stderr}"
    );

    // The site lists both as measured only, never among the ceilings.
    let facts = std::fs::read_to_string(root().join("docs/data/facts.toml")).unwrap();
    let rows: Vec<&str> = facts.split("\n[[").collect();
    for what in ["nothing to do", "started at once"] {
        let row = rows
            .iter()
            .find(|r| r.starts_with("measured_only]]") && r.contains(what))
            .unwrap_or_else(|| panic!("facts.toml has no measured_only row with {what:?}"));
        assert!(row.contains("held = \"scripts/bench-pack.py\""), "{row}");
        assert!(
            !rows
                .iter()
                .any(|r| r.starts_with("ceilings]]") && r.contains(what)),
            "{what:?} is not a ceiling yet"
        );
    }
}
