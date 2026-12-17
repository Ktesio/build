//! Each agent `ktb run` starts leads its own process group, out of reach of
//! the terminal's Ctrl-C: SIGINT, SIGTERM or SIGHUP sent to `ktb run`, or
//! to a goal run, must end that group too and leave the run's state
//! settled, not an agent running on with open spend rows.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use ktesio_store::rusqlite::Connection;
use serde_json::Value;

/// Stand-in host. A task attempt writes its process group to `agent.pg`
/// and sleeps a minute, or with `FAKE_QUICK` changes `src/a.txt` and
/// exits. With `FAKE_FIRST` only the first attempt does that. A goal session plans one task for its intent and
/// runs it with the real `ktb run`.
const FAKE: &str = r#"#!/bin/sh
prompt=$(cat)
if [ -n "$KTESIO_TASK" ]; then
  echo "ktesio-usage: 100 0.25"
  if [ -n "$FAKE_QUICK" ]; then echo two >> src/a.txt; exit 0; fi
  if [ -n "$FAKE_FIRST" ] && mkdir "$FAKE_TMP/first" 2> /dev/null; then echo two >> src/a.txt; exit 0; fi
  ps -o pgid= -p $$ | tr -d ' ' > "$FAKE_TMP/agent.pg.new"
  mv "$FAKE_TMP/agent.pg.new" "$FAKE_TMP/agent.pg"
  sleep 60
  exit 0
fi
printf '{"intent":"%s","tasks":[{"goal":"build %s","files":["src/a.txt"],"check":"true"}]}' \
  "$KTESIO_INTENT" "$KTESIO_INTENT" | ktb plan --json > "$FAKE_TMP/plan.out"
slice=$(sed -n 's/.*"slice":"\(slc-[0-9a-z]*\)".*/\1/p' "$FAKE_TMP/plan.out")
ktb run "$slice" --json > "$FAKE_TMP/run.out"
echo "built $KTESIO_INTENT"
echo "ktesio-usage: 1000 0.5"
"#;

/// How long a host gets to finish after SIGTERM (`TERM_GRACE` in exec).
const TERM_GRACE: Duration = Duration::from_secs(10);

struct Repo {
    dir: PathBuf,
    path: String,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-run-signals-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "tmp"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let bin = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let r = Repo { dir, path };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        std::fs::write(r.dir.join("fake.sh"), FAKE).unwrap();
        std::fs::create_dir_all(r.root().join("src")).unwrap();
        std::fs::write(r.root().join("src/a.txt"), "one\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        let o = r.cmd(&["init", "--host", "claude"]).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let cfg = r.root().join("ktesio.toml");
        let mut t = std::fs::read_to_string(&cfg).unwrap();
        // The repo's one check writes its process group to `check.pg`;
        // it sleeps a minute once `hold` exists.
        let check = format!(
            "echo $$ > {tmp}/check.pg; if [ -e {tmp}/hold ]; then sleep 60; fi",
            tmp = r.dir.join("tmp").display()
        );
        t.push_str(&format!(
            "\n[run]\ncmd = \"sh {}\"\nsession_s = 120\n\n[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [{check:?}]\n",
            r.dir.join("fake.sh").display()
        ));
        std::fs::write(&cfg, t).unwrap();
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
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    /// `ktb` in the repo with a clean environment and JSON out.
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
    fn stdin(&self, args: &[&str], input: &str) -> Value {
        let mut ch = self.cmd(args).stdin(Stdio::piped()).spawn().unwrap();
        use std::io::Write;
        ch.stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        json(ch.wait_with_output().unwrap())
    }
    fn intent(&self, title: &str) -> String {
        let v = self.stdin(&["record", "intent", "--title", title], "Why.\n");
        let id = v["id"].as_str().unwrap().to_string();
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "shape"]);
        id
    }
    /// A slice of one task for a new intent, done once `check` passes.
    fn slice(&self, title: &str, check: &str) -> String {
        let intent = self.intent(title);
        let plan = serde_json::json!({"intent": intent, "tasks": [
            {"goal": title, "files": ["src/a.txt"], "check": check}
        ]});
        let v = self.stdin(&["plan"], &plan.to_string());
        v["slice"].as_str().unwrap().to_string()
    }
    fn status(&self) -> Value {
        json(self.cmd(&["status"]).output().unwrap())
    }
    /// The status of `slice` in the run state.
    fn state(&self, slice: &str) -> String {
        let sql = "SELECT status FROM slices WHERE id=?1";
        self.db().query_row(sql, [slice], |r| r.get(0)).unwrap()
    }
    /// `ktb run SLICE`, sent `signal` once its agent hangs: its reply.
    fn run_until(&self, slice: &str, env: &[(&str, &str)], name: &str) -> Value {
        let mut c = self.cmd(&["run", slice]);
        let child = c.envs(env.iter().copied()).spawn().unwrap();
        let pg = self.agent();
        gone_in_grace(pg, signal(&child, name));
        self.settled();
        let o = finish(child);
        let n = if name == "HUP" { 1 } else { 2 };
        assert_eq!(o.status.code(), Some(128 + n), "{o:?}");
        json(o)
    }
    fn agent_file(&self) -> PathBuf {
        self.dir.join("tmp/agent.pg")
    }
    /// The hanging agent's process group, once it has started.
    fn agent(&self) -> i32 {
        self.group(&self.agent_file())
    }
    /// The process group `file` names, once it does.
    fn group(&self, file: &Path) -> i32 {
        let t0 = Instant::now();
        loop {
            if let Some(n) = std::fs::read_to_string(file)
                .ok()
                .and_then(|t| t.trim().parse().ok())
            {
                return n;
            }
            assert!(
                t0.elapsed() < Duration::from_secs(120),
                "the agent never started"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// The agent's group is gone: Drop has nothing left to kill.
    fn settled(&self) {
        std::fs::remove_file(self.agent_file()).unwrap();
    }
    fn db(&self) -> Connection {
        Connection::open(self.root().join(".ktesio/cache/index.db")).unwrap()
    }
    fn count(&self, sql: &str) -> i64 {
        self.db().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        // A failed run leaves the sleeping agent or check behind: end it
        // here. A test that saw a group gone took its file away first.
        for f in [self.agent_file(), self.dir.join("tmp/check.pg")] {
            if let Ok(t) = std::fs::read_to_string(f) {
                let _ = Command::new("kill")
                    .args(["-s", "KILL", "--", &format!("-{}", t.trim())])
                    .stderr(Stdio::null())
                    .status();
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn json(o: Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
        panic!(
            "{:?}: {}{}",
            o.status,
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    })
}

/// Some process of group `pg` is still alive.
fn alive(pg: i32) -> bool {
    Command::new("kill")
        .args(["-0", "--", &format!("-{pg}")])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn signal(child: &Child, name: &str) -> Instant {
    let sent = Instant::now();
    let ok = Command::new("kill")
        .args(["-s", name, &child.id().to_string()])
        .status()
        .unwrap();
    assert!(ok.success());
    sent
}

/// The group is gone within TERM_GRACE plus 1 s of `since`.
fn gone_in_grace(pg: i32, since: Instant) {
    gone_within(pg, since, TERM_GRACE + Duration::from_secs(1));
}

fn gone_within(pg: i32, since: Instant, limit: Duration) {
    while alive(pg) {
        assert!(
            since.elapsed() < limit,
            "agent group {pg} still running {:?} after the signal",
            since.elapsed()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Wait up to a minute for `child`: its output.
fn finish(mut child: Child) -> Output {
    let t0 = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if t0.elapsed() >= Duration::from_secs(60) {
            let _ = child.kill();
            panic!("ktb did not exit within a minute of the signal");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

/// int-xnc5a1#ac2: SIGTERM during `ktb run` ends the agent's process group
/// within the TERM grace plus 1 s; the run starts nothing more, records no
/// outcome, prints its reply with the task interrupted, marks the slice
/// stopped and exits 128 plus the signal.
#[test]
fn a_signal_to_run_ends_the_agent_and_stops_the_slice() {
    let r = Repo::new("run");
    let intent = r.intent("Change a");
    let plan = r.stdin(
        &["plan"],
        &serde_json::json!({"intent": intent, "tasks": [
            {"goal": "change a", "files": ["src/a.txt"], "check": "true"},
            {"goal": "change a again", "files": ["src/a.txt"], "check": "true"}
        ]})
        .to_string(),
    );
    let slice = plan["slice"].as_str().unwrap().to_string();
    let child = r.cmd(&["run", &slice]).spawn().unwrap();
    let pg = r.agent();
    assert!(alive(pg));
    let sent = signal(&child, "TERM");
    gone_in_grace(pg, sent);
    r.settled();
    let o = finish(child);
    assert_eq!(o.status.code(), Some(143), "{o:?}");
    let out = json(o);
    assert_eq!(out["interrupted"], "SIGTERM", "{out}");
    assert_eq!(out["pass"], false, "{out}");
    let tasks = out["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1, "the second task started: {out}");
    assert_eq!(tasks[0]["status"], "interrupted", "{out}");
    assert_eq!(tasks[0]["attempts"][0]["tokens"], 100, "{out}");
    assert_eq!(r.count("SELECT count(*) FROM outcomes"), 0);
    assert_eq!(
        r.count(&format!(
            "SELECT count(*) FROM slices WHERE id='{slice}' AND status='stopped'"
        )),
        1
    );
}

/// int-xnc5a1#ac1, int-xnc5a1#ac2: Ctrl-C while `ktb run` verifies an
/// attempt ends the check's group within 1 s; the attempt records no
/// outcome and makes no commit, and the run exits 130 with its reply.
#[test]
fn ctrl_c_during_a_runs_check_stops_the_run() {
    let r = Repo::new("check");
    let intent = r.intent("Change a");
    let plan = r.stdin(
        &["plan"],
        &serde_json::json!({"intent": intent, "tasks": [
            {"goal": "change a", "files": ["src/a.txt"], "check": "true"}
        ]})
        .to_string(),
    );
    let slice = plan["slice"].as_str().unwrap().to_string();
    std::fs::write(r.dir.join("tmp/hold"), "").unwrap();
    let child = r
        .cmd(&["run", &slice])
        .env("FAKE_QUICK", "1")
        .spawn()
        .unwrap();
    let check = r.dir.join("tmp/check.pg");
    let pg = r.group(&check);
    assert!(alive(pg));
    let sent = signal(&child, "INT");
    gone_within(pg, sent, Duration::from_secs(1));
    std::fs::remove_file(&check).unwrap();
    let o = finish(child);
    assert_eq!(o.status.code(), Some(130), "{o:?}");
    let out = json(o);
    assert_eq!(out["interrupted"], "SIGINT", "{out}");
    assert_eq!(out["tasks"][0]["status"], "interrupted", "{out}");
    assert_eq!(r.count("SELECT count(*) FROM outcomes"), 0);
    let log = Command::new("git")
        .args(["log", "--oneline"])
        .current_dir(r.root())
        .output()
        .unwrap();
    // Only `start` and `shape`: the attempt made no commit.
    assert_eq!(String::from_utf8_lossy(&log.stdout).lines().count(), 2);
    // The attempt's work stays in the tree.
    assert_eq!(
        std::fs::read_to_string(r.root().join("src/a.txt")).unwrap(),
        "one\ntwo\n"
    );
}

/// int-xnc5a1#ac2: Ctrl-C during a goal run ends the agent of its nested
/// run within the TERM grace plus 1 s. The nested run settles first: it
/// prints its reply, marks its slice stopped and meters what its agent
/// reported. The goal run closes every open spend row, is marked stopped
/// with no question open, removes its pids file and exits 130 with its
/// reply.
#[test]
fn ctrl_c_to_a_goal_run_ends_its_agents_and_settles() {
    let r = Repo::new("goal");
    let intent = r.intent("Change a");
    let child = r
        .cmd(&["run", "--intent", &intent, "--max-usd", "5"])
        .spawn()
        .unwrap();
    let pg = r.agent();
    assert!(alive(pg));
    let sent = signal(&child, "INT");
    gone_in_grace(pg, sent);
    r.settled();
    let o = finish(child);
    assert_eq!(o.status.code(), Some(130), "{o:?}");
    let out = json(o);
    assert_eq!(out["pass"], false, "{out}");
    let stopped = out["stopped"].as_str().unwrap();
    assert!(stopped.starts_with("interrupted by SIGINT"), "{out}");
    let run = out["run"].as_str().unwrap();
    assert_eq!(
        r.count(&format!(
            "SELECT count(*) FROM goal_runs WHERE id='{run}' AND status='stopped' AND ask=''"
        )),
        1
    );
    assert_eq!(r.count("SELECT count(*) FROM spend WHERE open=1"), 0);
    assert!(
        !r.root().join(format!(".ktesio/cache/{run}.pids")).exists(),
        "the pids file is left"
    );
    // The nested run was not killed before it settled.
    let nested = std::fs::read_to_string(r.dir.join("tmp/run.out")).unwrap();
    let nested: Value = serde_json::from_str(&nested)
        .unwrap_or_else(|e| panic!("the nested run printed no reply ({e}): {nested:?}"));
    assert_eq!(nested["interrupted"], "SIGTERM", "{nested}");
    assert_eq!(nested["tasks"][0]["status"], "interrupted", "{nested}");
    let plan: Value =
        serde_json::from_str(&std::fs::read_to_string(r.dir.join("tmp/plan.out")).unwrap())
            .unwrap();
    let slice = plan["slice"].as_str().unwrap();
    assert_eq!(
        r.count(&format!(
            "SELECT count(*) FROM slices WHERE id='{slice}' AND status='stopped'"
        )),
        1
    );
    let (tokens, usd): (i64, Option<f64>) = r
        .db()
        .query_row(
            "SELECT tokens, usd FROM spend WHERE what LIKE 'tsk-%'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((tokens, usd), (100, Some(0.25)));
}

/// int-7kc2k6#ac9: SIGHUP (a closed terminal, a lost connection) ends the
/// agent like the other signals but leaves the slice open, and `status`
/// leads back to it: also when the attempt it cut short was a retry.
#[test]
fn a_hang_up_leaves_the_slice_open() {
    let r = Repo::new("hup");
    r.slice("Change a", "true");
    // `at` is in seconds, and `next` takes the newest.
    let sql = "UPDATE slices SET at=at-60";
    r.db().execute(sql, []).unwrap();
    let slice = r.slice("Change a again", "false");
    for env in [&[][..], &[("FAKE_FIRST", "1")][..]] {
        let out = r.run_until(&slice, env, "HUP");
        assert_eq!(out["interrupted"], "SIGHUP", "{out}");
        assert_eq!(out["tasks"][0]["status"], "interrupted", "{out}");
        assert_eq!(r.state(&slice), "open", "{out}");
        let st = r.status();
        assert_eq!(st["next"]["cmd"], format!("ktb run {slice}"), "{st}");
        assert!(st.get("stopped").is_none(), "{st}");
    }
    assert_eq!(
        r.count("SELECT attempts FROM tasks WHERE status='failed'"),
        1
    );
}

/// int-7kc2k6#ac9: Ctrl-C stops the slice: `next` goes to the other open
/// one, and `status` names the stopped one and how to go on with it or drop
/// it, until it is dropped, or for a week.
#[test]
fn status_names_the_slice_stopped_last() {
    let r = Repo::new("named");
    let open = r.slice("Change a", "true");
    let slice = r.slice("Change a again", "true");
    assert!(r.status().get("stopped").is_none());
    r.run_until(&slice, &[], "INT");
    assert_eq!(r.state(&slice), "stopped");
    let st = r.status();
    assert_eq!(st["next"]["cmd"], format!("ktb run {open}"), "{st}");
    let said = st["stopped"].as_str().unwrap_or_default();
    for part in [
        format!("{slice} stopped with 1 task(s) left"),
        format!("`ktb run {slice}`"),
        format!("`ktb plan --close {slice}`"),
    ] {
        assert!(said.contains(&part), "{part}: {st}");
    }

    let week = 7 * 24 * 3600;
    let back = |s: i64| {
        let sql =
            "UPDATE meta SET v=?1 || ' ' || (strftime('%s','now') - ?2) WHERE k='stopped_slice'";
        let set = ktesio_store::rusqlite::params![slice, s];
        assert_eq!(r.db().execute(sql, set).unwrap(), 1);
    };
    back(week + 60);
    assert!(r.status().get("stopped").is_none(), "{}", r.status());
    back(week - 3600);
    assert_eq!(r.status()["stopped"], said);
    let o = r.cmd(&["plan", "--close", &slice]).output().unwrap();
    assert!(o.status.success(), "{o:?}");
    assert!(r.status().get("stopped").is_none(), "{}", r.status());
}

/// int-7kc2k6#ac9: planning a new slice for the same intent drops the note
/// pointing at the stopped slice, so `status` stops suggesting the old one.
#[test]
fn a_newer_slice_for_the_same_intent_drops_the_stopped_note() {
    let r = Repo::new("replaced");
    let intent = r.intent("Change a");
    let plan_for = |int_id: &str| -> String {
        let p = r.stdin(
            &["plan"],
            &serde_json::json!({
                "intent": int_id,
                "tasks": [{"goal": "change a", "files": ["src/a.txt"], "check": "true"}]
            })
            .to_string(),
        );
        p["slice"].as_str().unwrap().to_string()
    };
    let slice_a = plan_for(&intent);
    r.run_until(&slice_a, &[], "INT");
    assert_eq!(r.state(&slice_a), "stopped");
    assert!(
        r.status()["stopped"]
            .as_str()
            .is_some_and(|s| s.contains(&slice_a)),
        "{}",
        r.status()
    );

    // Re-planning the same intent replaces the stopped-slice note, even after
    // the intent is restated and the newer slice finishes.
    let restated = r.stdin(
        &[
            "record",
            "intent",
            "--supersedes",
            &intent,
            "--state",
            "in-progress",
        ],
        "",
    );
    let intent2 = restated["id"].as_str().unwrap().to_string();
    let slice_b = plan_for(&intent2);
    assert!(
        r.status().get("stopped").is_none(),
        "replaced stopped slice still named: {}",
        r.status()
    );
    let o = r.cmd(&["plan", "--close", &slice_b]).output().unwrap();
    assert!(o.status.success(), "{o:?}");
    assert!(
        r.status().get("stopped").is_none(),
        "old stopped slice returned after closing replacement: {}",
        r.status()
    );

    // Even when `meta.stopped_slice` still points at the older stopped slice
    // alongside a newer slice for the same intent (without `plan()` clearing
    // it), `stopped_slice_conn` suppresses it on the WITHOUT ROWID `slices`
    // table.
    let intent3 = r.intent("Change b");
    let old_s = plan_for(&intent3);
    r.run_until(&old_s, &[], "INT");
    let _new_s = plan_for(&intent3);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    r.db()
        .execute(
            "INSERT OR REPLACE INTO meta(k, v) VALUES('stopped_slice', ?1)",
            [format!("{old_s} {now}")],
        )
        .unwrap();
    assert!(
        r.status().get("stopped").is_none(),
        "stopped_slice_conn did not suppress superseded slice: {}",
        r.status()
    );
}
