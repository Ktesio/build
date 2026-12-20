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

// int-wndfh1#ac1 int-wndfh1#ac2 int-wndfh1#ac3 A read-only report never
// runs a host or rewrites an unfinished ledger. The Python controls above
// exercise complete pairs, zero successes, costs, retries and safety.
#[test]
fn report_stays_offline() {
    let code = r#"
from pathlib import Path
import tempfile, subprocess, sys, json
with tempfile.TemporaryDirectory() as tmp:
    path=Path(tmp)/"unfinished.jsonl"
    for body in ('{"accounted":false,"outcome":"pending"}\n', '{"usd":1', ''):
        path.write_text(body)
        cmd=[sys.executable,'-I','-B','scripts/bench-context.py','--report',str(path)]
        report=json.loads(subprocess.check_output(cmd))
        assert not report["eligible"] and report["stop"]
        assert path.read_text()==body
        assert subprocess.call(cmd+['--out',str(path)], stderr=subprocess.DEVNULL)!=0
"#;
    python(&["-c", code]);
}
