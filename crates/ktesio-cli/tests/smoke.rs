//! `scripts/smoke.sh`, the test each release binary passes before it is
//! uploaded.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run the script with `sh` on a `ktb` that runs `cmd` for the command `broken`
/// and is the real one for the rest.
fn smoke(sh: &str, name: &str, broken: &str, cmd: &str) -> (Output, Tmp) {
    let t = Tmp(std::env::temp_dir().join(format!("ktesio-smoke-{name}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&t.0);
    std::fs::create_dir_all(t.0.join("tmp")).unwrap();
    let ktb = t.0.join("ktb");
    exe::write_exe(
        &ktb,
        format!(
            "#!/bin/sh\ncase \"$1 $2\" in '{broken} '*) {cmd} ;; esac\nexec '{}' \"$@\"\n",
            env!("CARGO_BIN_EXE_ktb")
        ),
    );
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/smoke.sh");
    let o = Command::new(sh)
        .arg(script)
        .arg(&ktb)
        .env("TMPDIR", t.0.join("tmp"))
        .env("PATH", "/usr/bin:/bin")
        .env("KTESIO_APPS_DIR", &t.0)
        .env("LEFT", t.0.join("group"))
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
        let (o, t) = smoke("sh", name, broken, "exit 3");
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

/// int-asf52b#ac10: a `ktb` that a signal ends while its check runs on fails
/// the script, which then ends that check. In dash where there is one: it is
/// `sh` on Debian and Ubuntu, and its `kill` takes no `--`.
#[test]
fn a_check_that_outlives_its_verify_fails_the_smoke_test() {
    let dash = Path::new("/bin/dash").exists();
    // The check, in a process group of its own as ktb starts it, left alone.
    let leaves = "[ \"$2\" != Wait ] || exec python3 -c 'import subprocess; subprocess.Popen([\"sh\", \"-c\", \"echo $$ > ../group; echo $$ > $LEFT; exec sleep 60\"], start_new_session=True).wait()'";
    let (o, t) = smoke(
        if dash { "/bin/dash" } else { "sh" },
        "orphan",
        "verify",
        leaves,
    );
    let out = String::from_utf8_lossy(&o.stdout);
    let group = std::fs::read_to_string(t.0.join("group")).unwrap_or_else(|_| panic!("{o:?}"));
    let alive = || {
        let ps = Command::new("ps")
            .args(["-o", "stat=", "-p", group.trim()])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&ps.stdout).trim().to_string();
        !stat.is_empty() && !stat.starts_with('Z')
    };
    let gone = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        !alive()
    });
    if !gone {
        let _ = Command::new("kill").args(["-9", group.trim()]).status();
    }
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(out.contains("FAIL the check outlived its verify"), "{out}");
    assert!(gone, "the script left the check running");
}
