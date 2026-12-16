//! `kill -9` of `ktb run` or of a goal run: what it left running (an agent,
//! a check, a goal session) is ended by the next run in the checkout before
//! that one starts an agent, and nothing else is.
#![cfg(unix)]

use std::io::Write;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use ktesio_model::signal;
use serde_json::{Value, json};

/// Stand-in for `[run] cmd`. A goal session notes its pid and sleeps. With
/// `hold` there, a task's first agent adds its line to f0.txt only once the
/// second one runs, and that one gives it 2 s to: two lines in the commit
/// when both lived. The second notes whether the first still ran.
const CMD: &str = r#"#!/bin/sh
cat > /dev/null
if [ -z "$KTESIO_TASK" ]; then echo $$ > "$FAKE_TMP/session.pid"; sleep 300; fi
if [ -f "$FAKE_TMP/hold" ]; then
  if mkdir "$FAKE_TMP/first" 2>/dev/null; then
    echo $$ > "$FAKE_TMP/agent.pid"
    i=0; while [ ! -f "$FAKE_TMP/second" ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done
  else
    case "$(ps -o stat= -p "$(cat "$FAKE_TMP/agent.pid")")" in
      ""|Z*) echo gone > "$FAKE_TMP/saw" ;;
      *) echo running > "$FAKE_TMP/saw" ;;
    esac
    : > "$FAKE_TMP/second"
    i=0; while [ ! -f f0.txt ] && [ $i -lt 20 ]; do sleep 0.1; i=$((i+1)); done
  fi
fi
echo "a line by $KTESIO_TASK" >> f0.txt
echo "ktesio-usage: 100 0.01"
"#;

struct Repo {
    dir: PathBuf,
    path: String,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-orphans-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "tmp", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let ktb = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        let path = format!("{}:/usr/bin:/bin", ktb.display());
        let r = Repo { dir, path };
        std::fs::write(r.dir.join("cmd.sh"), CMD).unwrap();
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "maintenance.auto", "false"]);
        r.git(&["config", "gc.auto", "0"]);
        std::fs::write(r.root().join("README.md"), "# app\n").unwrap();
        std::fs::write(
            r.root().join("ktesio.toml"),
            format!(
                "[index]\nmodel = \"off\"\n\n[run]\ncmd = \"sh {}\"\nstall_s = 300\n",
                r.dir.join("cmd.sh").display()
            ),
        )
        .unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn tmp(&self, name: &str) -> PathBuf {
        self.dir.join("tmp").join(name)
    }
    fn pids(&self) -> PathBuf {
        self.root().join(".ktesio/cache/run.pids")
    }
    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {}", err(&o));
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", &self.path)
            .env("FAKE_TMP", self.dir.join("tmp"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn send(&self, args: &[&str], stdin: &str) -> Value {
        let mut ch = self.cmd(args).stdin(Stdio::piped()).spawn().unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        json(&ch.wait_with_output().unwrap())
    }
    /// A slice of one task over f0.txt, checked with `check`.
    fn slice(&self, check: &str) -> String {
        let p = json!({"tasks": [{"goal": "add a line", "files": ["f0.txt"], "check": check}]});
        let p = self.send(&["plan"], &p.to_string());
        p["slice"].as_str().unwrap().to_string()
    }
    /// Start ktb, kill it outright once the process that writes `file` did,
    /// and give that process's pid, which lives on.
    fn killed_at(&self, args: &[&str], file: &str) -> i32 {
        let mut ktb = self.cmd(args).spawn().unwrap();
        let t = Instant::now();
        let pid = loop {
            let pid = std::fs::read_to_string(self.tmp(file)).unwrap_or_default();
            if pid.ends_with('\n') {
                break pid.trim().parse().unwrap();
            }
            assert!(t.elapsed() < Duration::from_secs(60), "no {file}");
            std::thread::sleep(Duration::from_millis(5));
        };
        ktb.kill().unwrap();
        ktb.wait().unwrap();
        assert!(runs(pid), "{file}: {pid} died with ktb");
        pid
    }
    /// `ktb run SLICE` to its end: it passes; what it wrote on stderr.
    fn passes(&self, slice: &str) -> String {
        let o = self.cmd(&["run", slice]).output().unwrap();
        assert_eq!(json(&o)["pass"], true, "{}{}", json(&o), err(&o));
        assert!(!self.pids().exists(), "a finished run leaves no list");
        err(&o)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        for f in ["agent.pid", "check.pid", "session.pid"] {
            if let Some(p) = std::fs::read_to_string(self.tmp(f))
                .ok()
                .and_then(|t| t.trim().parse::<i32>().ok())
            {
                for p in signal::family(p) {
                    signal::kill(p, signal::SIGKILL);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A `sleep` in its own group, ended with the test.
struct Sleeper(Child);

impl Sleeper {
    fn new() -> Sleeper {
        let mut c = Command::new("sleep");
        Sleeper(c.arg("300").process_group(0).spawn().unwrap())
    }
    fn id(&self) -> u32 {
        self.0.id()
    }
    fn ended(&mut self) -> bool {
        self.0.try_wait().unwrap().is_some()
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn runs(pid: i32) -> bool {
    let o = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&o.stdout);
    !s.trim().is_empty() && !s.trim().starts_with('Z')
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|_| panic!("{}{}", String::from_utf8_lossy(&o.stdout), err(o)))
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// int-7kc2k6#ac3: the agent a killed run left is gone before the next run
/// starts its own on the same task, and the commit has one agent's line.
#[test]
fn the_next_run_ends_the_agent_a_killed_one_left() {
    let r = Repo::new("agent");
    std::fs::write(r.tmp("hold"), "").unwrap();
    let slice = r.slice("test -f f0.txt");
    r.killed_at(&["run", &slice], "agent.pid");
    let said = r.passes(&slice);
    assert_eq!(
        std::fs::read_to_string(r.tmp("saw")).unwrap().trim(),
        "gone"
    );
    let f = r.git(&["show", "HEAD:f0.txt"]);
    assert_eq!(f.lines().count(), 1, "{f}");
    assert!(
        said.contains("a run that was killed left 1 process group(s)"),
        "{said}"
    );
}

/// int-7kc2k6#ac3: so is a check the killed run was waiting for.
#[test]
fn the_next_run_ends_the_check_a_killed_one_left() {
    let r = Repo::new("check");
    let slice = r.slice(
        "if mkdir ../tmp/checked 2>/dev/null; then echo $$ > ../tmp/check.pid; sleep 300; fi; true",
    );
    let check = r.killed_at(&["run", &slice], "check.pid");
    r.passes(&slice);
    assert!(!runs(check), "the check {check} lives on");
}

/// int-7kc2k6#ac5: a goal session is listed as it starts, not at the first
/// watch 2 s later: one whose goal run is killed at once is ended by the
/// next `ktb run`, a plain one included.
#[test]
fn the_next_run_ends_a_goal_session_killed_at_its_start() {
    let r = Repo::new("session");
    let slice = r.slice("test -f f0.txt");
    let g = r.send(
        &["record", "intent", "--title", "A line is there"],
        "Wanted.\n\nac1: f0.txt has a line.\n",
    );
    let g = g["id"].as_str().unwrap().to_string();
    let session = r.killed_at(&["run", "--intent", &g, "--max-usd", "1"], "session.pid");
    r.passes(&slice);
    assert!(!runs(session), "the session {session} lives on");
}

/// int-7kc2k6#ac4: of what a list names, only a process with the start time
/// it gives is ended: not one whose id was used again, not one an older ktb
/// listed by its id alone.
#[test]
fn only_a_process_that_is_the_one_listed_is_ended() {
    let r = Repo::new("reused");
    let slice = r.slice("test -f f0.txt");
    let (mut listed, mut reused, mut bare) = (Sleeper::new(), Sleeper::new(), Sleeper::new());
    let at = |s: &Sleeper| signal::started(s.id()).unwrap();
    std::fs::write(
        r.pids(),
        format!(
            "{} {}\n{} {}\n{}\n",
            reused.id(),
            at(&reused) - 1,
            listed.id(),
            at(&listed),
            bare.id()
        ),
    )
    .unwrap();
    r.passes(&slice);
    assert!(listed.ended(), "the listed process lives on");
    assert!(!reused.ended(), "a process that only has the id was ended");
    assert!(!bare.ended(), "a process with no start time was ended");
}
