//! `ktb run --intent` on a host that fails: the run stops at the first
//! session whose host failed, and only there. A stand-in Claude Code CLI
//! answers as `FAKE_MODE` says.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// Stand-in `claude`: notes each session's intent in `sessions`, then
/// prints the result event its mode asks for.
const CLAUDE: &str = r#"#!/bin/sh
cat > /dev/null
result() {
  printf '{"type":"result","is_error":%s,"result":"%s","total_cost_usd":%s,"usage":{"input_tokens":10,"output_tokens":%s}%s}\n' "$@"
}
limited() { result true 'Rate limited' 0 0 ',"api_error_status":429'; }
build() {
  echo "// $KTESIO_INTENT#ac1" >> tests.rs
  git add tests.rs
  git commit -qm "build" -m "Ktesio-Intent: $KTESIO_INTENT"
}
case "$FAKE_MODE" in
  hang) trap 'limited; exit 1' TERM ;;
esac
echo "$KTESIO_INTENT" >> "$FAKE_TMP/sessions"
case "$FAKE_MODE" in
  429) limited; exit 1 ;;
  429-lingers) limited; sleep 60 ;;
  built-429) build; limited; exit 1 ;;
  no-output) result true 'not logged in' 0 0 ''; exit 1 ;;
  commits-no-output) echo x >> f.txt; git add f.txt; git commit -qm work
    result true 'gave up' 0 0 ''; exit 1 ;;
  lingers) result false 'nothing to do' 0.01 5 ''; sleep 60 ;;
  hang) sleep 60 & wait ;;
  *) result false 'nothing to do' 0.01 5 '' ;;
esac
"#;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-goal-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo/.ktesio", "home", "tmp", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        exe::write_exe(r.dir.join("claude"), CLAUDE);
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        std::fs::write(r.root().join(".gitignore"), ".ktesio/cache/\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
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
        assert!(o.status.success(), "git {args:?}: {}", err(&o));
    }
    fn cmd(&self, args: &[&str], mode: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_CLAUDE_BIN", self.dir.join("claude"))
            .env("KTESIO_LINGER_S", "1")
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("FAKE_TMP", self.dir.join("tmp"))
            .env("FAKE_MODE", mode)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn intent(&self, title: &str, links: &[String]) -> String {
        let mut a = vec!["record", "intent", "--title", title];
        for l in links {
            a.extend(["--link", l]);
        }
        let mut ch = self.cmd(&a, "").stdin(Stdio::piped()).spawn().unwrap();
        use std::io::Write;
        let body = b"Why.\nac1: it works\n";
        ch.stdin.take().unwrap().write_all(body).unwrap();
        let v = json(&ch.wait_with_output().unwrap());
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "shape"]);
        v["id"].as_str().unwrap().to_string()
    }
    /// A goal over two parts that do not depend on each other.
    fn goal(&self) -> String {
        let a = format!("depends_on:{}", self.intent("Export CSV", &[]));
        let b = format!("depends_on:{}", self.intent("Import CSV", &[]));
        self.intent("CSV round trip", &[a, b])
    }
    fn run(&self, goal: &str, mode: &str) -> Value {
        let args = [
            "run",
            "--intent",
            goal,
            "--host",
            "claude",
            "--max-usd",
            "5",
        ];
        json(&self.cmd(&args, mode).output().unwrap())
    }
    /// How many sessions started so far.
    fn sessions(&self) -> usize {
        let f: &Path = &self.dir.join("tmp/sessions");
        std::fs::read_to_string(f)
            .unwrap_or_default()
            .lines()
            .count()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|_| panic!("{}{}", String::from_utf8_lossy(&o.stdout), err(o)))
}

/// int-7kc2k6#ac8: a rate limit in the first session is the reason the run
/// stops, the other part gets no session, and the goal goes on from there
/// when the host is back. The same holds for a host that hangs on after it
/// reported the limit, and for one that did nothing at all.
#[test]
fn a_goal_run_stops_at_the_first_host_failure() {
    let r = Repo::new("down");
    let g = r.goal();
    for (i, (mode, why)) in [
        ("429", "host unavailable: API error 429: Rate limited"),
        (
            "429-lingers",
            "host unavailable: API error 429: Rate limited",
        ),
        ("no-output", "host unavailable: not logged in"),
    ]
    .into_iter()
    .enumerate()
    {
        let out = r.run(&g, mode);
        assert_eq!(out["stopped"], why, "{mode}: {out}");
        assert_eq!(out["pass"], false, "{out}");
        assert_eq!(out["steps"].as_array().unwrap().len(), 1, "{mode}: {out}");
        assert_eq!(r.sessions(), i + 1, "{mode}");
    }
    let out = r.run(&g, "ok");
    assert_eq!(out["steps"].as_array().unwrap().len(), 2, "{out}");
}

/// int-7kc2k6#ac8: a session that finished and then hung on, and one that
/// made commits and gave up, are no host failure: the other part is tried.
#[test]
fn other_sessions_do_not_stop_the_goal_run() {
    let r = Repo::new("up");
    let g = r.goal();
    for mode in ["lingers", "commits-no-output"] {
        let out = r.run(&g, mode);
        assert_eq!(out["steps"].as_array().unwrap().len(), 2, "{mode}: {out}");
        let why = out["stopped"].as_str().unwrap();
        assert!(why.contains("is not done after its session"), "{out}");
    }
}

/// int-7kc2k6#ac8: a session that is told to stop and reports a rate limit
/// on its way out was interrupted.
#[test]
fn an_interrupted_session_is_no_host_failure() {
    let r = Repo::new("stop");
    let g = r.goal();
    let args = ["run", "--intent", &g, "--host", "claude", "--max-usd", "5"];
    let child = r.cmd(&args, "hang").spawn().unwrap();
    let t = Instant::now();
    while r.sessions() == 0 {
        assert!(t.elapsed() < Duration::from_secs(60), "no session");
        std::thread::sleep(Duration::from_millis(20));
    }
    ktesio_model::signal::kill(child.id() as i32, ktesio_model::signal::SIGTERM);
    let out = json(&child.wait_with_output().unwrap());
    let why = out["stopped"].as_str().unwrap();
    assert!(why.starts_with("interrupted by SIGTERM"), "{out}");
}

/// int-7kc2k6#ac8: the host fails in the session that finished the goal:
/// the goal is done all the same.
#[test]
fn a_goal_done_before_the_host_failed_passes() {
    let r = Repo::new("done");
    let g = r.intent("Export CSV", &[]);
    let out = r.run(&g, "built-429");
    assert_eq!(out["steps"][0]["done"], true, "{out}");
    assert_eq!(out["pass"], true, "{out}");
    assert!(out.get("stopped").is_none(), "{out}");
}
