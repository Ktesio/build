//! `kill -9` of `ktb run` or of a goal run: what it left running (an agent,
//! a check, a commit, a goal session) is ended by the next run in the
//! checkout before that one starts an agent, and nothing else is.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::io::Write;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use ktesio_model::signal;
use serde_json::{Value, json};

/// Stand-in for `[run] cmd`. A goal session notes its pid and its goal run,
/// and whether an agent noted before still runs. It ends at once with
/// `QUICK` set; else it runs what `nest` says once that is there, and
/// sleeps. With `hold` there, a task's first agent adds its line to f0.txt only once the
/// second one runs, and that one gives it 2 s to: two lines in the commit
/// when both lived. The second notes whether the first still ran.
const CMD: &str = r#"#!/bin/sh
cat > /dev/null
look() {
  case "$(ps -o stat= -p "$(cat "$FAKE_TMP/agent.pid")")" in
    ""|Z*) echo gone > "$FAKE_TMP/saw" ;;
    *) echo running > "$FAKE_TMP/saw" ;;
  esac
}
if [ -z "$KTESIO_TASK" ]; then
  if [ -f "$FAKE_TMP/agent.pid" ]; then look; fi
  if [ -n "$QUICK" ]; then echo "ktesio-usage: 100 0.01"; exit 0; fi
  echo "$KTESIO_GOAL_RUN" > "$FAKE_TMP/goal.run"
  echo $$ > "$FAKE_TMP/session.pid"
  i=0; while [ ! -f "$FAKE_TMP/nest" ] && [ $i -lt 3000 ]; do sleep 0.1; i=$((i+1)); done
  . "$FAKE_TMP/nest"
  sleep 300
fi
if [ -f "$FAKE_TMP/hold" ]; then
  if mkdir "$FAKE_TMP/first" 2>/dev/null; then
    echo $$ > "$FAKE_TMP/agent.pid"
    i=0; while [ ! -f "$FAKE_TMP/second" ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done
  else
    look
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
    /// The pid a process writes to `file`, once it does.
    fn wait_for(&self, file: &str) -> i32 {
        let t = Instant::now();
        loop {
            let pid = std::fs::read_to_string(self.tmp(file)).unwrap_or_default();
            if pid.ends_with('\n') {
                return pid.trim().parse().unwrap();
            }
            assert!(t.elapsed() < Duration::from_secs(60), "no {file}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// Start ktb, kill it outright once the process that writes `file` did,
    /// and give that process's pid, which lives on.
    fn killed_at(&self, args: &[&str], file: &str) -> i32 {
        let mut ktb = self.cmd(args).spawn().unwrap();
        let pid = self.wait_for(file);
        ktb.kill().unwrap();
        ktb.wait().unwrap();
        assert!(runs(pid), "{file}: {pid} died with ktb");
        pid
    }
    fn intent(&self) -> String {
        let g = self.send(
            &["record", "intent", "--title", "A line is there"],
            "Wanted.\n\nac1: f0.txt has a line.\n",
        );
        g["id"].as_str().unwrap().to_string()
    }
    /// A goal run of `goal` whose session ends at once; what it wrote on
    /// stderr.
    fn goal_run(&self, goal: &str) -> String {
        let o = self
            .cmd(&["run", "--intent", goal, "--max-usd", "1", "--reset-spend"])
            .env("QUICK", "1")
            .output()
            .unwrap();
        assert_eq!(json(&o)["steps"].as_array().unwrap().len(), 1, "{o:?}");
        err(&o)
    }
    fn saw(&self) -> String {
        let t = std::fs::read_to_string(self.tmp("saw")).unwrap();
        t.trim().to_string()
    }
    // A restart reaps stale children before deciding whether a new worker
    // may start. The operator checks Git and the child before acknowledging.
    fn recover_interrupted(&self, slice: &str, pid: i32) {
        let before = self.git(&["diff", "HEAD"]);
        let stopped = self.cmd(&["run", slice]).output().unwrap();
        assert!(!stopped.status.success());
        assert!(!runs(pid));
        assert_eq!(before, self.git(&["diff", "HEAD"]));
        assert_eq!(self.commits(), 1);
        let msg = err(&stopped);
        let task = msg
            .split("ktb verify ")
            .nth(1)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        let receipt = self.send(&["verify", task, "--status"], "");
        assert_eq!(receipt["state"], "unknown");
        self.send(
            &[
                "verify",
                task,
                "--acknowledge",
                receipt["id"].as_str().unwrap(),
            ],
            "",
        );
    }
    fn commits(&self) -> usize {
        self.git(&["rev-list", "HEAD"]).lines().count()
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
        for f in ["agent.pid", "check.pid", "hook.pid", "session.pid"] {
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
    assert_eq!(r.saw(), "gone");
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
    r.recover_interrupted(&slice, check);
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
    let g = r.intent();
    let session = r.killed_at(&["run", "--intent", &g, "--max-usd", "1"], "session.pid");
    r.passes(&slice);
    assert!(!runs(session), "the session {session} lives on");
}

/// int-7kc2k6#ac3: so is the agent of a killed plain run when the next run
/// is a goal run: it is gone before the goal's session starts.
#[test]
fn the_next_goal_run_ends_the_agent_a_killed_run_left() {
    let r = Repo::new("goal");
    std::fs::write(r.tmp("hold"), "").unwrap();
    let slice = r.slice("test -f f0.txt");
    let g = r.intent();
    r.killed_at(&["run", &slice], "agent.pid");
    let said = r.goal_run(&g);
    assert_eq!(r.saw(), "gone");
    assert!(said.contains("left 1 process group(s)"), "{said}");
}

/// int-7kc2k6#ac3: so is the commit the killed run was making, with its
/// hooks: it does not land beside the next run's, and git takes its lock on
/// the index away, which a commit of some staged files holds meanwhile (one
/// more was staged while the check ran).
#[test]
fn the_next_run_ends_the_commit_a_killed_one_left() {
    let r = Repo::new("commit");
    exe::write_exe(
        r.root().join(".git/hooks/pre-commit"),
        "#!/bin/sh\nif mkdir ../tmp/hooked 2>/dev/null; then echo $$ > ../tmp/hook.pid; sleep 300; fi\n",
    );
    let slice = r.slice("test -f f0.txt && echo more > late.txt && git add late.txt");
    let hook = r.killed_at(&["run", &slice], "hook.pid");
    assert!(r.root().join(".git/index.lock").exists());
    r.recover_interrupted(&slice, hook);
    r.passes(&slice);
    assert!(!runs(hook), "the hook {hook} lives on");
    assert_eq!(r.commits(), 2, "{}", r.git(&["log", "--oneline"]));
}

/// int-7kc2k6#ac5: a session whose goal run was killed goes on and calls
/// `ktb run`, as its prompt says, or that without its goal run. Neither can
/// end the session it runs in, and neither loses track of it: the next run
/// outside ends it.
#[test]
fn a_session_left_behind_stays_listed_while_it_calls_ktb() {
    for (name, env, code) in [
        ("nested", "", "3"),
        ("unset", "env -u KTESIO_GOAL_RUN", "0"),
    ] {
        let r = Repo::new(name);
        let slice = r.slice("test -f f0.txt");
        let g = r.intent();
        let session = r.killed_at(&["run", "--intent", &g, "--max-usd", "1"], "session.pid");
        let nest = format!(
            "{env} ktb run {slice} > \"$FAKE_TMP/nested\" 2>&1; echo $? > \"$FAKE_TMP/code.new\"; mv \"$FAKE_TMP/code.new\" \"$FAKE_TMP/code\"\n"
        );
        std::fs::write(r.tmp("nest.new"), nest).unwrap();
        std::fs::rename(r.tmp("nest.new"), r.tmp("nest")).unwrap();
        let t = Instant::now();
        while !r.tmp("code").exists() {
            assert!(t.elapsed() < Duration::from_secs(60), "{name}: no reply");
            std::thread::sleep(Duration::from_millis(20));
        }
        let read = |f| std::fs::read_to_string(r.tmp(f)).unwrap();
        let said = read("nested");
        assert_eq!(read("code").trim(), code, "{name}: {said}");
        if name == "nested" {
            assert!(said.contains("has ended"), "{said}");
            assert!(!said.contains("unset it"), "{said}");
        }
        assert!(runs(session), "{name}: {said}");
        r.passes(&slice);
        assert!(!runs(session), "{name}: the session {session} lives on");
    }
}

/// int-7kc2k6#ac3: a `ktb run` a killed goal run's session started in a
/// process group of its own, as some hosts' shells do, is on no list. Once
/// its agent is ended it starts no other and commits nothing.
#[test]
fn a_nested_run_stops_once_its_goal_run_is_dead() {
    let r = Repo::new("own-group");
    std::fs::write(r.tmp("hold"), "").unwrap();
    let slice = r.slice("test -f f0.txt");
    let g = r.intent();
    let mut goal = r
        .cmd(&["run", "--intent", &g, "--max-usd", "1"])
        .spawn()
        .unwrap();
    r.wait_for("session.pid");
    let run = std::fs::read_to_string(r.tmp("goal.run")).unwrap();
    let run = run.trim();
    let pids = r.root().join(format!(".ktesio/cache/{run}.pids"));
    let nested = r
        .cmd(&["run", &slice])
        .env("KTESIO_GOAL_RUN", run)
        .env("KTESIO_GOAL_PIDS", pids)
        .env("KTESIO_INTENT", &g)
        .process_group(0)
        .spawn()
        .unwrap();
    r.wait_for("agent.pid");
    goal.kill().unwrap();
    goal.wait().unwrap();
    r.goal_run(&g);
    let o = nested.wait_with_output().unwrap();
    let v = json(&o);
    assert!(!r.tmp("second").exists(), "a second agent ran: {v}");
    assert_eq!(v["tasks"][0]["status"], "interrupted", "{v}");
    let why = v["stopped"].as_str().unwrap();
    assert!(why.contains(&format!("{run} has ended")), "{v}");
    assert_eq!(r.commits(), 1);
    let s = json(&r.cmd(&["status"]).output().unwrap());
    assert_eq!(s["next"]["cmd"], format!("ktb run {slice}"), "{s}");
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
