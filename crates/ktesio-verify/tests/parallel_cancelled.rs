//! Cancelling a parallel `[verify] parallel = true` batch stops every running
//! child process group cleanly. Runs in its own test binary because the cancel
//! flag is process-wide.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use ktesio_model::{Config, Repo, signal};
use ktesio_store::Store;
use ktesio_verify::{VerifyArgs, verify};

struct Guard(PathBuf);

impl Drop for Guard {
    fn drop(&mut self) {
        signal::uncancel();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) {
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
}

/// int-29becm#ac2: cancelling `[verify] parallel = true` kills every running
/// command's process group and returns promptly without committing.
#[test]
fn parallel_verify_cancel_stops_all_running_commands() {
    let d = std::env::temp_dir().join(format!("kt-par-cancel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let _g = Guard(d.clone());
    std::fs::create_dir_all(d.join("src")).unwrap();
    git(&d, &["init", "-q"]);
    for (k, v) in [
        ("user.name", "t"),
        ("user.email", "t@t.t"),
        ("commit.gpgsign", "false"),
    ] {
        git(&d, &["config", k, v]);
    }
    let p1 = d.join("p1.pid");
    let p2 = d.join("p2.pid");
    let c1 = format!("echo $$ > '{}'; exec sleep 30", p1.display());
    let c2 = format!("echo $$ > '{}'; exec sleep 30", p2.display());
    std::fs::write(
        d.join("ktesio.toml"),
        format!(
            "[index]\nmodel = \"off\"\n[verify]\ndetect = false\nparallel = true\n\
             commands = [{c1:?}, {c2:?}]\n"
        ),
    )
    .unwrap();
    std::fs::write(d.join("src/a.txt"), "one\n").unwrap();
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "start"]);
    std::fs::write(d.join("src/a.txt"), "two\n").unwrap();

    let repo = Repo::new(d.clone());
    let cfg = Config::load(&d).unwrap();
    let mut store = Store::open(&d).unwrap();
    let p1_wait = p1.clone();
    let p2_wait = p2.clone();
    signal::uncancel();
    let stopper = std::thread::spawn(move || {
        let start = Instant::now();
        while (!p1_wait.exists() || !p2_wait.exists()) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(30));
        signal::cancel();
    });
    let t0 = Instant::now();
    let err = verify(
        &repo,
        &cfg,
        &mut store,
        None,
        VerifyArgs {
            task: "Parallel cancel".into(),
            commit: true,
            tokens: Some(0),
            ..Default::default()
        },
    )
    .expect_err("parallel verify must fail when cancelled");
    let _ = stopper.join();
    signal::uncancel();
    assert!(err.to_string().contains("cancelled"), "{err}");
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "cancel took {:?}",
        t0.elapsed()
    );
    for pf in [&p1, &p2] {
        let pid: i32 = std::fs::read_to_string(pf).unwrap().trim().parse().unwrap();
        assert!(
            !signal::kill(pid, signal::PROBE),
            "parallel child pid {pid} survived cancel"
        );
    }
}
