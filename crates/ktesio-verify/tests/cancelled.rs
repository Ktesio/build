//! A verify the MCP client cancelled once its checks are behind it commits
//! nothing. The cancel flag is process-wide, so this runs in a binary of
//! its own: no other test's check sees it.

use std::path::{Path, PathBuf};
use std::process::Command;

use ktesio_model::{Config, Repo, signal};
use ktesio_store::Store;
use ktesio_verify::{VerifyArgs, verify};

/// Removes the test folder and clears the cancel flag when the test ends,
/// failing or not.
struct Guard(PathBuf);

impl Drop for Guard {
    fn drop(&mut self) {
        signal::uncancel();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// int-r8rhdc#ac4: a verify cancelled after its last check (here cached,
/// so no check runs) returns a cancelled error and makes no commit. A
/// cancel during a check is covered over stdio in ktesio-cli's
/// mcp_verify_worker tests.
#[test]
fn a_verify_cancelled_after_its_checks_commits_nothing() {
    let d = std::env::temp_dir().join(format!("kt-verify-cancelled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let _g = Guard(d.clone());
    std::fs::create_dir_all(d.join("src")).unwrap();
    git(&d, &["init", "-q"]);
    // Local settings beat a contributor's global ones (signing included).
    for (k, v) in [
        ("user.name", "t"),
        ("user.email", "t@t.t"),
        ("commit.gpgsign", "false"),
    ] {
        git(&d, &["config", k, v]);
    }
    std::fs::write(
        d.join("ktesio.toml"),
        "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [\"true\"]\n",
    )
    .unwrap();
    std::fs::write(d.join("src/a.txt"), "one\n").unwrap();
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "start"]);
    std::fs::write(d.join("src/a.txt"), "two\n").unwrap();

    let repo = Repo::new(d.clone());
    let cfg = Config::load(&d).unwrap();
    let mut store = Store::open(&d).unwrap();
    let args = |commit| VerifyArgs {
        task: "Change a".into(),
        commit,
        tokens: Some(0),
        ..Default::default()
    };
    // The check passes and is cached for this tree.
    let out = verify(&repo, &cfg, &mut store, None, args(false)).unwrap();
    assert!(out.pass, "{:?}", out.ran);

    signal::cancel();
    let err = verify(&repo, &cfg, &mut store, None, args(true))
        .err()
        .expect("a cancelled verify fails");
    // The task's name, not the check's: no check ran, the commit was
    // stopped.
    assert_eq!(err.to_string(), "Change a: cancelled");
    assert_eq!(
        git(&d, &["rev-list", "--count", "HEAD"]),
        "1",
        "it committed"
    );

    // Once the flag is cleared, as the worker does between verifies, the
    // same verify commits.
    signal::uncancel();
    let out = verify(&repo, &cfg, &mut store, None, args(true)).unwrap();
    assert!(out.pass, "{:?}", out.ran);
    assert_eq!(git(&d, &["rev-list", "--count", "HEAD"]), "2");
}
