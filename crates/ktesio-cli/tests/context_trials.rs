#![cfg(unix)]

use std::{path::Path, process::Command};

fn python(args: &[&str]) -> String {
    let output = Command::new("python3")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args(["-I", "-B"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

// int-1qrz9h#ac1 int-1qrz9h#ac2 Exercise both external pack slots with the
// tested binary. Ranking and holdout comparisons use separate candidate runs.
#[test]
fn frozen_matrix_accepts_solutions_and_rejects_untouched_controls() {
    let ktb = env!("CARGO_BIN_EXE_ktb");
    let output = python(&[
        "scripts/bench-context.py",
        "--current",
        ktb,
        "--candidate",
        ktb,
    ]);
    let report: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report["negative_controls"], 6);
    for arm in ["plain", "current", "candidate"] {
        assert_eq!(report[arm]["successes"], 18);
        assert_eq!(report[arm]["trials"], 18);
        assert_eq!(report[arm]["usd"], 0.0);
    }
    assert_eq!(report["plain"]["pack_tokens"], 0);
    assert!(report["current"]["pack_tokens"].as_u64().unwrap() > 0);
}

// int-1qrz9h#ac3 Only synthetic events. Never launch a paid host in tests.
#[test]
fn accounting_and_safety_fail_closed() {
    python(&["scripts/bench-context/test_controls.py"]);
}
