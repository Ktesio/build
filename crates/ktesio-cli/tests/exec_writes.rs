//! Files a test runs are written by a child process (`support/exe.rs`). A
//! file the test process wrote itself can be "busy" (ETXTBSY) on Linux for as
//! long as a child another test started holds a copy of its descriptor.

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};

/// Every Rust file of the workspace with tests in it, and its text.
fn files_with_tests() -> Vec<(PathBuf, String)> {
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
                if text.contains("#[test]") {
                    out.push((p, text));
                }
            }
        }
    }
    assert!(out.len() > 150, "found only {} files", out.len());
    out
}

/// The lines that make a file the process wrote runnable: a mode its owner
/// may write and run, or a copy of `ktb`. One that is never run says so in a
/// `// Not run: ...` line above.
fn written_here(text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let runnable = |l: &str| {
        ["from_mode(0o", "set_mode(0o"].iter().any(|call| {
            l.split(call).skip(1).any(|r| {
                let digits = r.split(|c: char| !c.is_digit(8)).next().unwrap();
                u32::from_str_radix(digits, 8).is_ok_and(|m| m & 0o300 == 0o300)
            })
        })
    };
    let copied = |l: &str| {
        l.split_once("fs::copy(")
            .is_some_and(|(_, r)| r.starts_with("ktb()") || r.contains("CARGO_BIN_EXE_ktb"))
    };
    (0..lines.len())
        .filter(|&i| runnable(lines[i]) || copied(lines[i]))
        .filter(|&i| i == 0 || !lines[i - 1].trim().starts_with("// Not run: "))
        .map(|i| i + 1)
        .collect()
}

/// int-asf52b#ac16: no test makes a program of a file it wrote or copied in
/// its own process.
#[test]
fn executables_are_written_by_a_child() {
    let found: Vec<String> = files_with_tests()
        .into_iter()
        .filter(|(p, _)| !p.ends_with("tests/exec_writes.rs"))
        .flat_map(|(p, t)| {
            written_here(&t)
                .into_iter()
                .map(move |n| format!("{}:{n}", p.display()))
        })
        .collect();
    assert!(
        found.is_empty(),
        "write it with write_exe or copy_exe of tests/support/exe.rs: {found:#?}"
    );
}

/// int-asf52b#ac16: the scan sees a mode, a copy and nothing else.
#[test]
fn a_write_in_the_test_process_is_flagged() {
    let t = "std::fs::set_permissions(&p, Permissions::from_mode(0o755)).unwrap();
p.set_mode(0o700);
std::fs::copy(ktb(), &to).unwrap();
std::fs::copy(env!(\"CARGO_BIN_EXE_ktb\"), &to).unwrap();
std::fs::copy(a, b).unwrap();
Permissions::from_mode(0o644);
Permissions::from_mode(0o555);
// Not run: a folder.
Permissions::from_mode(0o755);
";
    assert_eq!(written_here(t), [1, 2, 3, 4]);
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
