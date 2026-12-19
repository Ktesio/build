//! The limits of an attempt while ktb's own look at the work tree is slow:
//! a `core.fsmonitor` hook that takes its time once the agent has started.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use ktesio_hosts::{ExecOut, Limits, Runner, exec};
use ktesio_model::{Tier, signal};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo whose fsmonitor hook sleeps `hook_s` seconds each time it
    /// is asked after the agent has started, and notes its pid.
    fn new(name: &str, hook_s: u32) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-limits-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        let r = Repo { dir };
        let d = r.dir.display();
        let hook = r.dir.join("hook.sh");
        exe::write_exe(
            &hook,
            format!(
                "#!/bin/sh\nif [ -f '{d}/started' ]; then echo $$ >> '{d}/hook.pids'; sleep {hook_s}; fi\nexit 1\n"
            ),
        );
        std::fs::write(r.root().join("a.txt"), "a\n").unwrap();
        r.git(&["init", "-q"]);
        r.git(&["add", "-A"]);
        r.git(&["config", "core.fsmonitorHookVersion", "2"]);
        r.git(&["config", "core.fsmonitor", hook.to_str().unwrap()]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    /// An agent that changes nothing, under `timeout_s` and `stall_s`: how
    /// its attempt ended and how long that took.
    fn idle_agent(&self, timeout_s: u64, stall_s: u64) -> (ExecOut, Duration) {
        let t = Instant::now();
        let out = exec(
            &Runner::Cmd(format!(": > '{}/started'; sleep 120", self.dir.display())),
            &self.root(),
            "fast",
            &Tier::new("m", "low"),
            "",
            Limits {
                timeout_s,
                stall_s,
                nests: false,
            },
            &[],
        )
        .unwrap();
        (out, t.elapsed())
    }
    fn hooks(&self) -> Vec<i32> {
        std::fs::read_to_string(self.dir.join("hook.pids"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.parse().ok())
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        for p in self.hooks() {
            signal::kill(p, signal::SIGKILL);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn runs(pid: i32) -> bool {
    Path::new("/bin/ps").exists()
        && Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .is_ok_and(|o| {
                let s = String::from_utf8_lossy(&o.stdout);
                !s.trim().is_empty() && !s.trim().starts_with('Z')
            })
}

/// int-7kc2k6#ac1: a look at the tree that takes 6 s, past what reads as a
/// suspended ktb, counts toward the attempt's time like the rest of it. It
/// used to be left out, so the limit came later with every look.
#[test]
fn a_slow_look_at_the_tree_counts_toward_the_limit() {
    let r = Repo::new("slow", 6);
    let (out, took) = r.idle_agent(18, 60);
    assert!(!r.hooks().is_empty(), "the hook was never asked");
    assert_eq!(out.reply, "timed out after 18 s", "{out:?}");
    let left_out = took.saturating_sub(Duration::from_millis(out.ms));
    assert!(
        left_out < Duration::from_secs(4),
        "{left_out:?} of {took:?} did not count"
    );
}

/// int-7kc2k6#ac2: a look that hangs is stopped with its hook, so the
/// attempt still ends at its limit; with no answer from git the agent is
/// not called stuck, as nothing says it changed no file.
#[test]
fn a_look_at_the_tree_that_hangs_is_stopped() {
    let r = Repo::new("hung", 60);
    let (out, took) = r.idle_agent(8, 2);
    let hooks = r.hooks();
    assert!(!hooks.is_empty(), "the hook was never asked");
    assert_eq!(out.reply, "timed out after 8 s", "{out:?}");
    assert!(took < Duration::from_secs(40), "took {took:?}");
    for p in hooks {
        assert!(!runs(p), "hook {p} still runs");
    }
}

/// int-7kc2k6#ac2: a suspended `ktb` (SIGSTOP, laptop sleep) is not charged
/// for the time it was stopped, so a pause longer than `GAP` and `timeout_s`
/// does not time out the attempt once `ktb` resumes.
#[test]
fn a_suspended_ktb_is_not_charged_for_stopped_time() {
    let dir = std::env::temp_dir().join(format!("ktesio-limits-stop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    struct Rm(PathBuf);
    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _rm = Rm(dir.clone());
    let root = dir.join("repo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    std::fs::create_dir_all(dir.join("apps")).unwrap();
    std::fs::write(root.join("src/a.txt"), "before\n").unwrap();
    std::fs::create_dir_all(root.join(".ktesio")).unwrap();
    let d = dir.display();
    std::fs::write(
        root.join("ktesio.toml"),
        format!(
            "[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"true\"]\n\n[run]\ntimeout_s = 6\nstall_s = 0\ncmd = \": > '{d}/started'; while [ ! -f '{d}/go' ]; do sleep 0.1; done; echo after > src/a.txt\"\n"
        ),
    )
    .unwrap();
    for args in [
        &["init", "-q"][..],
        &["config", "user.email", "t@example.com"],
        &["config", "user.name", "T"],
        &["config", "commit.gpgsign", "false"],
        &["add", "-A"],
        &["commit", "-qm", "start"],
    ] {
        let o = Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}");
    }
    let ktb = |args: &[&str], stdin: &str| -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .arg("--json")
            .current_dir(&root)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", dir.join("home"))
            .env("KTESIO_HOME", dir.join("home"))
            .env("KTESIO_APPS_DIR", dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default());
        if !stdin.is_empty() {
            c.stdin(std::process::Stdio::piped());
        } else {
            c.stdin(std::process::Stdio::null());
        }
        c.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        c
    };
    let mut p = ktb(&["plan"], "x").spawn().unwrap();
    {
        use std::io::Write;
        p.stdin
            .take()
            .unwrap()
            .write_all(br#"{"tasks":[{"goal":"change a","files":["src/a.txt"],"check":"true"}]}"#)
            .unwrap();
    }
    let po = p.wait_with_output().unwrap();
    assert!(
        po.status.success(),
        "{}",
        String::from_utf8_lossy(&po.stderr)
    );
    let plan: serde_json::Value = serde_json::from_slice(&po.stdout).unwrap();
    let slice = plan["slice"].as_str().unwrap().to_string();

    let child = ktb(&["run", &slice], "").spawn().unwrap();
    struct StopGuard(Option<u32>);
    impl Drop for StopGuard {
        fn drop(&mut self) {
            if let Some(id) = self.0 {
                let s = id.to_string();
                let _ = Command::new("kill").args(["-s", "CONT", &s]).status();
                let _ = Command::new("kill").args(["-s", "KILL", &s]).status();
            }
        }
    }
    let mut guard = StopGuard(Some(child.id()));
    let pid = child.id().to_string();
    let started = dir.join("started");
    let t0 = Instant::now();
    while !started.exists() {
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "agent never started"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // Pause ktb itself for 7 s (> GAP=5 s and > timeout_s=6 s), then resume.
    assert!(
        Command::new("kill")
            .args(["-s", "STOP", &pid])
            .status()
            .unwrap()
            .success()
    );
    std::thread::sleep(Duration::from_secs(7));
    std::fs::write(dir.join("go"), "1").unwrap();
    assert!(
        Command::new("kill")
            .args(["-s", "CONT", &pid])
            .status()
            .unwrap()
            .success()
    );
    let out = child.wait_with_output().unwrap();
    guard.0 = None;
    assert!(
        out.status.success(),
        "status={:?} out={} err={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["tasks"][0]["status"], "done", "{v}");
}
