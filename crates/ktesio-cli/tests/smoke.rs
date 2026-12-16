//! `scripts/smoke.sh`, the test each release binary passes before it is
//! uploaded.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run the script on a `ktb` that answers `broken` with exit 3 and is the
/// real one for the rest.
fn smoke(name: &str, broken: &str) -> (Output, Tmp) {
    let t = Tmp(std::env::temp_dir().join(format!("ktesio-smoke-{name}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&t.0);
    std::fs::create_dir_all(t.0.join("tmp")).unwrap();
    let ktb = t.0.join("ktb");
    // Written by a child: a script this process wrote can be "busy".
    let body = format!(
        "#!/bin/sh\n[ \"$1\" != {broken} ] || exit 3\nexec '{}' \"$@\"\n",
        env!("CARGO_BIN_EXE_ktb")
    );
    let ok = Command::new("sh")
        .args(["-c", "printf %s \"$2\" > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(&ktb)
        .arg(body)
        .status()
        .unwrap();
    assert!(ok.success());
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/smoke.sh");
    let o = Command::new("sh")
        .arg(script)
        .arg(&ktb)
        .env("TMPDIR", t.0.join("tmp"))
        .env("PATH", "/usr/bin:/bin")
        .env("KTESIO_APPS_DIR", &t.0)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (o, t)
}

/// int-asf52b#ac10: the script passes on this build, fails on a `ktb` whose
/// `init` breaks, naming the step, and leaves no folder either way.
#[test]
fn a_broken_command_fails_the_smoke_test() {
    for (name, broken, code, says) in [
        ("good", "none", 0, "smoke test passed"),
        ("bad", "init", 1, "FAIL init: exit 3, wanted 0"),
    ] {
        let (o, t) = smoke(name, broken);
        let out = String::from_utf8_lossy(&o.stdout);
        assert_eq!(o.status.code(), Some(code), "{name}: {o:?}");
        assert!(out.contains(says), "{name}: {out}");
        // git and the hosts doctor asks for a version may keep files of their
        // own there; `mktemp -d` names the script's folder `tmp.*`.
        let left = std::fs::read_dir(t.0.join("tmp"))
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("tmp."));
        assert!(!left, "{name}: left its folder in the temp dir");
    }
}
