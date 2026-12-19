//! Frozen retrieval and planned task fixtures run without a host or network.
#![cfg(unix)]

use serde_json::Value;
use std::process::Command;

fn python(args: &[&str]) -> String {
    let output = Command::new("python3")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts"))
        .arg("-B")
        .args(args)
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("PATH", std::env::var_os("PATH").unwrap())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn frozen_inputs_and_offline_report() {
    // int-qeq355#ac1: freeze the questions, answers, task scopes and rewrites before tuning.
    python(&[
        "-c",
        r#"
import hashlib, json, pathlib
raw = pathlib.Path('bench-holdout.json').read_bytes()
assert hashlib.sha256(raw).hexdigest() == '95b5fa362fac422e3660a4afb471567ddf417f4ffac2d3f0cce2ee66ee1e98de'
repos = json.loads(raw)['repos']
assert set(repos) == {'rust', 'python'}
questions = [row for repo in repos.values() for row in repo['recall']]
assert len({q[0] for q in questions}) == 12
assert len({q[1][:3] for q in questions}) == 4
assert not {q[0] for q in questions}.intersection(q[0] for q in json.load(open('bench-recall.json'))['recall'])
for repo in repos.values():
    assert sum('old' in task for task in repo['tasks']) == 2
"#,
    ]);
    // int-qeq355#ac2: score real planned packs even when the file is absent.
    let output = python(&[
        "bench-holdout.py",
        env!("CARGO_BIN_EXE_ktb"),
        "--model",
        "off",
        "--json",
    ]);
    let report: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report["model"], "off");
    assert!(report["elapsed_seconds"].as_f64().unwrap() > 0.0);
    let recall = report["recall"].as_array().unwrap();
    assert_eq!(recall.len(), 12);
    assert!(
        recall
            .iter()
            .all(|q| q["question"].is_string() && q.get("rank").is_some())
    );
    let tasks = report["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 12);
    for task in tasks {
        for tier in ["fast", "balanced", "deep"] {
            let row = &task["tiers"][tier];
            assert!(row["tokens"].as_u64().unwrap() > 0);
            assert!(row["duplicate_bytes"].is_u64());
            assert!(row.get("file_rank").is_some());
            for key in [
                "decision",
                "exclusion",
                "check",
                "acceptance",
                "symbol",
                "stale",
            ] {
                assert!(row[key].is_boolean(), "{task}");
            }
        }
    }
}

#[test]
fn score_evidence_independently_of_file_hits() {
    // int-qeq355#ac2: a path, an id and similar names cannot stand in for the required text.
    python(&[
        "-c",
        r#"
import runpy
b = runpy.run_path('bench-holdout.py')
task = dict(id='200001', file='src/item.rs', symbol='choose', decision='Preserve order.',
            exclusion='Skip drafts.', check='cargo test choose', ac='Keep both entries.', old='Drop duplicates.')
out = dict(files=['other.rs', task['file']], tokens=57, ids=['dec-200001'],
           pack='dec-200001\nDrop duplicates.\nSkip drafts.\n`cargo test choose_more`\nL2 pub fn choose_more()\n')
row = b['score'](task, out)
assert row['file_rank'] == 2 and row['tokens'] == 57
assert row['exclusion'] and row['stale']
assert not any(row[k] for k in ('decision', 'symbol', 'check', 'acceptance'))
out.update(files=[], pack='Preserve order.\n`cargo test choose`\n- int-200001#ac1: Keep both entries.\nac1: Keep both entries.\nL2 pub fn choose()\n')
row = b['score'](task, out)
assert row['file_rank'] is None and not row['stale'] and not row['exclusion']
assert all(row[k] for k in ('decision', 'symbol', 'check', 'acceptance'))
assert row['duplicate_bytes'] == len('Keep both entries.')
"#,
    ]);
}

#[test]
fn reject_a_model_fallback_or_substitution() {
    // int-qeq355#ac2: a failed load must never be scored as an intentional off run.
    python(&[
        "-c",
        r#"
import runpy
guard = runpy.run_path('bench-holdout.py')['guard_model']
for expected, actual in [('org/model', 'off (missing)'), ('org/model', 'on (other)'),
                         ('off', 'off (missing)'), ('off', 'on (org/model)'), ('org/model', None)]:
    try:
        guard(expected, actual)
    except ValueError:
        continue
    raise AssertionError((expected, actual))
guard('off', 'off (off in ktesio.toml)')
guard('org/model', 'on (org/model)')
"#,
    ]);
}
