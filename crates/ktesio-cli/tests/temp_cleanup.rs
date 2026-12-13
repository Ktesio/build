//! Tests leave nothing in the temp dir: each folder a test makes under
//! `temp_dir()` is removed in a `Drop`, so a failing test cleans up too, and
//! each harness that runs `ktb` on a terminal turns off the update check,
//! whose detached child would write into the folder after it is gone.

use std::path::{Path, PathBuf};

/// Every `crates/*/tests/*.rs` file, with its text.
fn test_files() -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    for c in crate_dirs() {
        let Ok(files) = std::fs::read_dir(c.join("tests")) else {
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

/// The `#[cfg(test)]` part of every `crates/*/src` file that has one, from
/// the first test attribute on; the lines before it are left blank, so line
/// numbers stay the file's.
fn unit_tests() -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut todo: Vec<PathBuf> = crate_dirs().map(|c| c.join("src")).collect();
    while let Some(d) = todo.pop() {
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = f.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                let at = ["#[cfg(test)]", "#[cfg(all(test"]
                    .iter()
                    .filter_map(|a| text.find(a))
                    .min();
                if let Some(at) = at {
                    let blank = "\n".repeat(text[..at].matches('\n').count());
                    out.push((p, blank + &text[at..]));
                }
            }
        }
    }
    assert!(out.len() > 30, "found only {} unit test modules", out.len());
    out
}

fn crate_dirs() -> impl Iterator<Item = PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    std::fs::read_dir(crates)
        .unwrap()
        .flatten()
        .map(|c| c.path())
}

/// int-qfs6ja#ac4: a test file or unit test module that makes a temp folder
/// removes it in a `Drop`, which runs when an assertion fails as well.
#[test]
fn temp_folders_are_removed_on_drop() {
    let leaky: Vec<String> = test_files()
        .into_iter()
        .chain(unit_tests())
        .filter(|(_, t)| t.contains("temp_dir()") && !t.contains("impl Drop for"))
        .map(|(p, _)| p.display().to_string())
        .collect();
    assert!(leaky.is_empty(), "temp folders without a Drop: {leaky:?}");
}

/// The lines that remove a whole folder by hand, `let _ = remove_dir_all(&x)`,
/// other than in a `Drop`, right after the folder is named (clearing what an
/// earlier run left) or right before it is made again.
fn removed_by_hand(text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        let Some(arg) = t
            .strip_prefix("let _ = ")
            .and_then(|r| r.split_once("fs::remove_dir_all("))
            .and_then(|(_, r)| r.strip_suffix(");"))
        else {
            continue;
        };
        let name = arg.trim_start_matches('&');
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        {
            continue; // a sub-folder, removed as a step of the test
        }
        let var = name.split('.').next().unwrap();
        let next = lines.get(i + 1).map_or("", |n| n.trim());
        // The statement before: back to the line that ends the one before it.
        let mut start = i.saturating_sub(1);
        while start > 0 && !lines[start - 1].trim_end().ends_with([';', '{', '}']) {
            start -= 1;
        }
        let named = lines[start..i].iter().any(|s| {
            let s = s.trim();
            s.starts_with(&format!("let {var} ")) || s.starts_with(&format!("let {var}:"))
        });
        // Inside a `Drop`: the nearest function above is `fn drop`, so a
        // removal after other clean-up steps (a permission reset) counts.
        let in_drop = lines[..i]
            .iter()
            .rev()
            .map(|s| s.trim())
            .find(|s| s.starts_with("fn ") || s.contains(" fn "))
            .is_some_and(|s| s.starts_with("fn drop"));
        if !in_drop && !named && !next.contains("create_dir") {
            out.push(i + 1);
        }
    }
    out
}

/// int-qfs6ja#ac4: no test removes its folder with a line at its end, which
/// a failing assertion skips; a `Drop` guard removes it instead.
#[test]
fn temp_folders_are_not_removed_by_hand() {
    let by_hand: Vec<String> = test_files()
        .into_iter()
        .chain(unit_tests())
        .filter(|(_, t)| t.contains("temp_dir()"))
        .flat_map(|(p, t)| {
            removed_by_hand(&t)
                .into_iter()
                .map(move |n| format!("{}:{n}", p.display()))
        })
        .collect();
    assert!(by_hand.is_empty(), "removed by hand: {by_hand:?}");
}

/// int-qfs6ja#ac4: the scan flags a removal at the end of a test and lets
/// a `Drop` (also after other clean-up steps), a clear right after naming
/// the folder and a reset pass.
#[test]
fn a_removal_at_the_end_of_a_test_is_flagged() {
    let t = "fn t() {
    let d = std::env::temp_dir().join(\"x\");
    RM(&d);
    std::fs::create_dir_all(&d).unwrap();
    RM(&d);
    std::fs::create_dir_all(&d).unwrap();
    RM(d.join(\"sub\"));
    assert!(true);
    RM(&d);
}
impl Drop for Rm {
    fn drop(&mut self) {
        RM(&self.0);
    }
}
impl Drop for Locked {
    fn drop(&mut self) {
        unlock(&self.0);
        RM(&self.0);
    }
}
"
    .replace("RM", "let _ = std::fs::remove_dir_all");
    assert_eq!(removed_by_hand(&t), [9]);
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
