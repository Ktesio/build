//! Files a test runs are written by a child process (`support/exe.rs`). A
//! file the test process wrote itself can be "busy" (ETXTBSY) on Linux for as
//! long as a child another test started holds a copy of its descriptor.

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};

/// Every Rust file under `crates/` that holds test code, and its text: all
/// under a `tests` folder, shared helpers included, and the ones under `src`
/// with tests in them.
fn test_files() -> Vec<(PathBuf, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut out = Vec::new();
    let mut todo = vec![crates.to_path_buf()];
    while let Some(d) = todo.pop() {
        for f in std::fs::read_dir(&d).unwrap().flatten() {
            let p = f.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                let p = p.strip_prefix(crates).unwrap();
                if in_tests(p) || text.contains("#[test]") {
                    out.push((p.to_path_buf(), text));
                }
            }
        }
    }
    assert!(out.len() > 150, "found only {} files", out.len());
    out
}

fn in_tests(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str() == "tests")
}

/// The lines that make a file the process wrote runnable: a mode its owner
/// may write and run, the `chmod` program or, in a `tests` folder, any copy,
/// since a copy keeps the mode. One that is never run says so in a
/// `// Not run: ...` line above.
fn written_here(text: &str, in_tests: bool) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let runnable = |i: usize| {
        ["from_mode(", "set_mode(", ".mode("].iter().any(|call| {
            lines[i].split(call).skip(1).any(|r| {
                // rustfmt may put the argument on a line of its own.
                let next = lines.get(i + 1).copied().unwrap_or_default();
                let arg = if r.is_empty() { next } else { r }.trim();
                let digits = arg.strip_prefix("0o").unwrap_or_default();
                let digits = digits.split(|c: char| !c.is_digit(8)).next().unwrap();
                u32::from_str_radix(digits, 8).is_ok_and(|m| m & 0o300 == 0o300)
            })
        })
    };
    (0..lines.len())
        .filter(|&i| !lines[i].trim().starts_with("//"))
        .filter(|&i| {
            runnable(i)
                || lines[i].contains("\"chmod\"")
                || (in_tests && lines[i].contains("fs::copy("))
        })
        .filter(|&i| i == 0 || !lines[i - 1].trim().starts_with("// Not run: "))
        .map(|i| i + 1)
        .collect()
}

/// int-asf52b#ac16: no test makes a program of a file it wrote or copied in
/// its own process.
#[test]
fn executables_are_written_by_a_child() {
    let files = test_files();
    let helper = Path::new("tests/support/exe.rs");
    assert!(files.iter().any(|(p, _)| p.ends_with(helper)));
    let found: Vec<String> = files
        .into_iter()
        .filter(|(p, _)| !p.ends_with(helper) && !p.ends_with("tests/exec_writes.rs"))
        .flat_map(|(p, t)| {
            written_here(&t, in_tests(&p))
                .into_iter()
                .map(move |n| format!("{}:{n}", p.display()))
        })
        .collect();
    assert!(
        found.is_empty(),
        "write it with write_exe or copy_exe of tests/support/exe.rs: {found:#?}"
    );
}

/// int-asf52b#ac16: the scan sees each way to make a program, however
/// rustfmt breaks the call, and nothing else.
#[test]
fn a_write_in_the_test_process_is_flagged() {
    for flagged in [
        "std::fs::set_permissions(&p, Permissions::from_mode(0o755)).unwrap();",
        "p.set_mode(0o700);",
        "    Permissions::from_mode(\n        0o755,\n    )",
        "OpenOptions::new().write(true).create(true).mode(0o755).open(&p)",
        "Command::new(\"chmod\").args([\"+x\", &p]).status()",
        "std::fs::copy(ktb(), &to).unwrap();",
        "std::fs::copy(env!(\"CARGO_BIN_EXE_ktb\"), &to).unwrap();",
        "let exe = env!(\"CARGO_BIN_EXE_ktb\"); std::fs::copy(exe, &to).unwrap();",
        "std::fs::copy(\n    stand_in,\n    &to,\n)",
    ] {
        assert_eq!(written_here(flagged, true), [1], "{flagged}");
    }
    for fine in [
        "Permissions::from_mode(0o644);",
        "Permissions::from_mode(0o555);",
        "OpenOptions::new().mode(0o600)",
        "// Not run: a folder.\nPermissions::from_mode(0o755);",
        "// Not run: text.\nstd::fs::copy(a, b).unwrap();",
        "/// `from_mode(0o755)` in a comment",
        "let script = \"#!/bin/sh\\nchmod 755 x\\n\";",
    ] {
        assert!(written_here(fine, true).is_empty(), "{fine}");
    }
    // Product code beside unit tests copies files that are its business.
    assert!(written_here("std::fs::copy(a, b)?;", false).is_empty());
}

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// int-asf52b#ac16: scripts written and run at once from many threads, each
/// of which starts processes, all start. With `fs::write` this failed in 20
/// of 20 runs in a Linux container (dec-q03tns).
#[cfg(unix)]
#[test]
fn a_script_runs_right_after_it_is_written() {
    let d = std::env::temp_dir().join(format!("ktesio-exec-writes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let t = Tmp(d);
    std::fs::create_dir_all(&t.0).unwrap();
    std::thread::scope(|s| {
        for thread in 0..8 {
            let dir = &t.0;
            s.spawn(move || {
                for i in 0..25 {
                    let p = dir.join(format!("{thread}-{i}"));
                    exe::write_exe(&p, format!("#!/bin/sh\nexit {i}\n"));
                    let st = std::process::Command::new(&p).status();
                    let code = st.unwrap_or_else(|e| panic!("{}: {e}", p.display())).code();
                    assert_eq!(code, Some(i));
                }
            });
        }
    });
    let copy = t.0.join("copy");
    exe::copy_exe(t.0.join("0-7"), &copy);
    let st = std::process::Command::new(&copy).status().unwrap();
    assert_eq!(st.code(), Some(7));
}
