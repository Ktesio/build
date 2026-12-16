//! Writes the files a test then runs: stand-in hosts, git hooks, shims and
//! copies of `ktb`. Include it with `#[path = "support/exe.rs"] mod exe;`.
//!
//! A child process does the writing. When a test writes such a file itself,
//! another test of the same binary that starts a process at that moment hands
//! its child a copy of the open descriptor, until that child's exec. Linux
//! refuses to run a file someone can still write (ETXTBSY), so the stand-in
//! fails to start, now and then, and the test fails for no reason of its own.
#![allow(dead_code)] // no test file uses all of it

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Write `body` to `path` as a file that can be run.
pub fn write_exe(path: impl AsRef<Path>, body: impl AsRef<[u8]>) {
    sh(
        "cat > \"$1\" && chmod 755 \"$1\"",
        &[path.as_ref()],
        body.as_ref(),
    );
}

/// Copy the program `from` to `to`.
pub fn copy_exe(from: impl AsRef<Path>, to: impl AsRef<Path>) {
    sh(
        "cp \"$1\" \"$2\" && chmod 755 \"$2\"",
        &[from.as_ref(), to.as_ref()],
        b"",
    );
}

fn sh(script: &str, args: &[&Path], stdin: &[u8]) {
    let mut c = Command::new("sh")
        .args(["-c", script, "sh"])
        .args(args)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    // Dropping the pipe ends `cat`.
    c.stdin.take().unwrap().write_all(stdin).unwrap();
    assert!(c.wait().unwrap().success(), "{script} {args:?}");
}
