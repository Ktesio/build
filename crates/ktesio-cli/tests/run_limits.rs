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
