//! `scripts/check-release.sh`, which installs a published release and updates
//! to it, against a stand-in for the site's install script. No network.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Check 2.0.0, updated from 1.0.0. `curl` prints an installer whose `ktb`
/// runs `update` as its `ktb update` and is the real one for the rest.
/// `smoke` is the smoke script of the tag's checkout; none, for a release
/// older than the script, leaves that folder empty.
fn check(name: &str, update: &str, smoke: Option<&str>) -> (i32, String) {
    let t = Tmp(std::env::temp_dir().join(format!(
        "ktesio-check-release-{name}-{}",
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&t.0);
    for d in ["bin", "home", "tmp", "release/scripts"] {
        std::fs::create_dir_all(t.0.join(d)).unwrap();
    }
    let ktb = format!(
        "#!/bin/sh\nv='{v}'\ncase $1 in --version) echo \"ktb $(cat \"$v\")\" ;; update) {update} ;; *) exec '{real}' \"$@\" ;; esac\n",
        v = t.0.join("version").display(),
        real = env!("CARGO_BIN_EXE_ktb"),
    );
    std::fs::write(t.0.join("ktb"), ktb).unwrap();
    // The installer: `--method binary [--version vX.Y.Z]`.
    let installer = format!(
        "set -e\nv=${{4:-v2.0.0}}\nmkdir -p \"$HOME/.local/bin\"\ncp '{d}/ktb' \"$HOME/.local/bin/ktb\"\nchmod 755 \"$HOME/.local/bin/ktb\"\necho \"${{v#v}}\" > '{d}/version'\n",
        d = t.0.display()
    );
    std::fs::write(t.0.join("install.sh"), installer).unwrap();
    exe::write_exe(
        t.0.join("bin/curl"),
        format!("#!/bin/sh\ncat '{}'\n", t.0.join("install.sh").display()),
    );
    if let Some(smoke) = smoke {
        std::fs::write(t.0.join("release/scripts/smoke.sh"), smoke).unwrap();
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/check-release.sh");
    let o = Command::new("sh")
        .arg(script)
        .args(["binary", "v2.0.0", "v1.0.0"])
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", t.0.join("bin").display()),
        )
        .env("HOME", t.0.join("home"))
        .env("TMPDIR", t.0.join("tmp"))
        .env("KTESIO_APPS_DIR", &t.0)
        .env("CHECK_RELEASE_WAIT", "0")
        .env("CHECK_RELEASE_TREE", t.0.join("release"))
        // As GitHub's runner images set them.
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("HOMEBREW_NO_INSTALL_CLEANUP", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
    )
}

/// int-asf52b#ac11: the check updates from the version before, installs the
/// new one and runs the smoke test on it.
#[test]
fn a_release_is_updated_to_and_installed() {
    let (code, out) = check("good", "echo 2.0.0 > \"$v\"", None);
    assert_eq!(code, 0, "{out}");
    for step in [
        "ok   install v1.0.0: ktb 1.0.0 at ",
        "ok   ktb update from v1.0.0: ktb 2.0.0 at ",
        "ok   install: ktb 2.0.0 at ",
        "smoke test passed",
    ] {
        assert!(out.contains(step), "no {step:?}: {out}");
    }
}

/// int-asf52b#ac11: an update that changes nothing, or that installs and then
/// fails, fails the check with an annotation naming version and channel.
#[test]
fn a_broken_update_fails_the_check() {
    for (name, update, says) in [
        (
            "stuck",
            "true",
            "ktb update from v1.0.0: exit 0 and left ktb 1.0.0, not ktb 2.0.0",
        ),
        (
            "late",
            "echo 2.0.0 > \"$v\"; exit 3",
            "ktb update from v1.0.0: installed ktb 2.0.0 and then failed with exit 3",
        ),
    ] {
        let (code, out) = check(name, update, None);
        assert_eq!(code, 1, "{name}: {out}");
        let want = format!("::error title=Release check: v2.0.0 through binary::{says}");
        assert!(out.lines().any(|l| l == want), "{name}: {out}");
    }
}

/// int-asf52b#ac11: a user's machine has none of the Homebrew settings that
/// runner images make; with them the tap never moves to the new version.
#[test]
fn homebrew_runs_as_on_a_users_machine() {
    let update = "env | grep '^HOMEBREW_NO_' || echo 2.0.0 > \"$v\"";
    let (code, out) = check("env", update, None);
    assert_eq!(code, 0, "{out}");
}

/// int-asf52b#ac11: the smoke test is the one of the release under check, so
/// a step added since then cannot fail it.
#[test]
fn the_release_brings_its_own_smoke_test() {
    let update = "echo 2.0.0 > \"$v\"";
    let (code, out) = check("own", update, Some("echo \"own smoke test of $1\"\n"));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("own smoke test of /"), "{out}");
    assert!(!out.contains("ok   init"), "{out}");
    let (code, out) = check("own-bad", update, Some("exit 1\n"));
    assert_eq!(code, 1, "{out}");
    let want = "through binary::the smoke test of the installed ktb fails";
    assert!(out.contains(want), "{out}");
}
