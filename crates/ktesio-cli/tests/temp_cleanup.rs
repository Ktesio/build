//! Tests leave nothing in the temp dir: each test file that makes a folder
//! under `temp_dir()` removes it in a `Drop`, so a failing test cleans up
//! too, and each harness that runs `ktb` on a terminal turns off the update
//! check, whose detached child would write into the folder after it is gone.

use std::path::{Path, PathBuf};

/// Every `crates/*/tests/*.rs` file, with its text.
fn test_files() -> Vec<(PathBuf, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut out = Vec::new();
    for c in std::fs::read_dir(crates).unwrap().flatten() {
        let Ok(files) = std::fs::read_dir(c.path().join("tests")) else {
            continue;
        };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                out.push((p, text));
            }
        }
    }
    assert!(out.len() > 100, "found only {} test files", out.len());
    out
}

/// int-qfs6ja#ac4: a test file that makes a temp folder removes it in a
/// `Drop`, which runs when an assertion fails as well.
#[test]
fn temp_folders_are_removed_on_drop() {
    let leaky: Vec<String> = test_files()
        .into_iter()
        .filter(|(_, t)| t.contains("temp_dir()") && !t.contains("impl Drop for"))
        .map(|(p, _)| p.display().to_string())
        .collect();
    assert!(leaky.is_empty(), "temp folders without a Drop: {leaky:?}");
}

/// int-qfs6ja#ac4: a harness that gives `ktb` a terminal through `script`
/// sets `KTESIO_NO_UPDATE_CHECK`, so no update check outlives the test.
#[test]
fn terminal_harnesses_turn_off_the_update_check() {
    let open: Vec<String> = test_files()
        .into_iter()
        .filter(|(_, t)| {
            (t.contains("Command::new(\"script\")")
                || t.contains("Command::new(\"/usr/bin/script\")"))
                && !t.contains("KTESIO_NO_UPDATE_CHECK")
        })
        .map(|(p, _)| p.display().to_string())
        .collect();
    assert!(open.is_empty(), "update check left on: {open:?}");
}
