//! `ktb run --intent`: a goal driven to done under a hard cap, with a
//! stand-in host (`[run] cmd`) that plans and runs through the real `ktb`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

/// Stand-in host. A task attempt (KTESIO_TASK set) cites every check its
/// prompt names. A goal session plans one task for its intent with
/// `ktb plan` and runs it with `ktb run`. Each reports usage the way a
/// custom runner does.
const FAKE: &str = r#"#!/bin/sh
prompt=$(cat)
if [ -n "$KTESIO_TASK" ]; then
  if [ -n "$FAKE_HANG" ]; then echo $$ > "$FAKE_TMP/agent.pid"; sleep 60; fi
  mkdir -p tests
  printf '%s\n' "$prompt" | grep -o 'int-[0-9a-z]\{6\}#ac[0-9]*' | sort -u | sed 's|^|// |' >> tests/cited.rs
  echo "ktesio-usage: 100 0.25"
  exit 0
fi
echo $$ > "$FAKE_TMP/session.pid"
if [ -n "$FAKE_SLEEP" ]; then echo "ktesio-usage: 1000 0.5"; sleep 20; fi
if [ -z "$FAKE_NOOP" ] && [ "$KTESIO_INTENT" != "$FAKE_SKIP" ]; then
  acs=$(printf '%s\n' "$prompt" | grep -o "$KTESIO_INTENT#ac[0-9]*" | sed 's/.*#//' | sort -u | sed 's/.*/"&"/' | paste -sd, -)
  printf '{"intent":"%s","tasks":[{"goal":"build %s","files":["tests/cited.rs"],"check":"%s","acs":[%s]}]}' \
    "$KTESIO_INTENT" "$KTESIO_INTENT" "${FAKE_CHECK:-true}" "$acs" | ktb plan --json > "$FAKE_TMP/plan.out"
  slice=$(sed -n 's/.*"slice":"\(slc-[0-9a-z]*\)".*/\1/p' "$FAKE_TMP/plan.out")
  ktb run "$slice" ${FAKE_HOST:+--host "$FAKE_HOST"} --json > "$FAKE_TMP/run.out"
fi
if [ -n "$FAKE_HOLD" ]; then sleep "$FAKE_HOLD"; fi
echo "built $KTESIO_INTENT"
[ -n "$FAKE_NOUSAGE" ] || echo "ktesio-usage: 1000 0.5"
"#;

struct Repo {
    dir: PathBuf,
    path: String,
}

impl Repo {
    fn new(name: &str, session_s: u32) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-goal-{name}-{}", std::process::id()));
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
        std::fs::write(r.root().join("README.md"), "# app\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        // The tests keep the real PATH for the stand-in host, so without this
        // init, and each repo's first sync, would fetch the model with curl.
        let cfg = r.root().join("ktesio.toml");
        std::fs::write(&cfg, "[index]\nmodel = \"off\"\n").unwrap();
        r.ktb(&["init", "--host", "claude"], &[]);
        let mut t = std::fs::read_to_string(&cfg).unwrap();
        t.push_str(&format!(
            "\n[run]\ncmd = \"sh {}\"\nsession_s = {session_s}\n",
            r.dir.join("fake.sh").display()
        ));
        std::fs::write(&cfg, t).unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str]) -> String {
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
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        self.cmd(args, env).output().unwrap()
    }
    fn cmd(&self, args: &[&str], env: &[(&str, &str)]) -> Command {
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
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            c.env(k, v);
        }
        c
    }
    /// Poll `ktb status` until its next command contains `cmd`.
    fn wait_next(&self, cmd: &str) -> Value {
        for _ in 0..400 {
            let st = self.ktb(&["status"], &[]);
            if st["next"]["cmd"].as_str().unwrap_or("").contains(cmd) {
                return st;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("status never asked for {cmd}");
    }
    fn set(&self, line: &str) {
        let cfg = self.root().join("ktesio.toml");
        let t = std::fs::read_to_string(&cfg).unwrap();
        std::fs::write(&cfg, t.replace("[run]\n", &format!("[run]\n{line}\n"))).unwrap();
    }
    fn ktb(&self, args: &[&str], env: &[(&str, &str)]) -> Value {
        let o = self.run(args, env);
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
            panic!(
                "{args:?}: {}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        })
    }
    fn intent(&self, title: &str, links: &[String], body: &str) -> String {
        let mut a = vec!["record", "intent", "--title", title];
        for l in links {
            a.push("--link");
            a.push(l);
        }
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        let o = c
            .args(&a)
            .arg("--json")
            .current_dir(self.root())
            .env("HOME", self.dir.join("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .and_then(|mut ch| {
                use std::io::Write;
                ch.stdin.take().unwrap().write_all(body.as_bytes())?;
                ch.wait_with_output()
            })
            .unwrap();
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        v["id"].as_str().unwrap().to_string()
    }
    /// A goal over two parts, committed.
    fn goal(&self) -> (String, String, String) {
        let a = self.intent("Export CSV", &[], "Why.\nac1: a file\nac2: a header\n");
        let b = self.intent("Import CSV", &[], "Why.\nac1: rows load\n");
        let g = self.intent(
            "CSV round trip",
            &[format!("depends_on:{a}"), format!("depends_on:{b}")],
            "The goal.",
        );
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "shape"]);
        (g, a, b)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ids(v: &Value) -> Vec<String> {
    v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["intent"].as_str().unwrap().to_string())
        .collect()
}

/// int-vj7tyd#ac1, int-vj7tyd#ac3: each part gets one session, in build
/// order, until the goal is done; sessions and their nested attempts are
/// all metered.
#[test]
fn goal_runs_to_done() {
    let r = Repo::new("done", 60);
    let (g, a, b) = r.goal();
    let dry = r.ktb(&["run", "--intent", &g, "--max-usd", "5", "--dry-run"], &[]);
    assert_eq!(dry["order"].as_array().unwrap().len(), 3, "{dry}");
    assert!(dry["order"][0].as_str().unwrap().starts_with(&a), "{dry}");

    let out = r.ktb(&["run", "--intent", &g, "--max-usd", "5"], &[]);
    assert_eq!(out["pass"], true, "{out}");
    assert_eq!(ids(&out), vec![a.clone(), b.clone()], "{out}");
    assert!(
        out["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["done"] == true)
    );
    // Two sessions (1,000 tokens, $0.50 each) and one task attempt in each.
    assert_eq!(out["spent"]["tokens"], 2200, "{out}");
    assert!(
        (out["spent"]["usd"].as_f64().unwrap() - 1.5).abs() < 1e-9,
        "{out}"
    );
    assert_eq!(out["spent"]["usd_partial"], false);
    let log = r.git(&["log", "--format=%(trailers:key=Ktesio-Intent,valueonly)"]);
    assert!(log.contains(&a) && log.contains(&b), "{log}");
    let st = r.ktb(&["status", "--left"], &[]);
    assert_eq!(st["left"]["done"], 3, "{st}");
}

/// Goal test repos run with the model off, so a sync never fetches it.
#[test]
fn goal_repos_never_fetch_the_model() {
    let r = Repo::new("offline", 60);
    let out = r.ktb(&["sync"], &[]);
    let emb = out["embeddings"].as_str().unwrap();
    assert!(emb.starts_with("off"), "embeddings = {emb}: {out}");
    assert!(
        !r.dir.join("home/Library/Caches/ktesio/models").exists()
            && !r.dir.join("home/.cache/ktesio/models").exists(),
        "a models folder was created in the fake home"
    );
}

/// int-vj7tyd#ac2: no cap, no run; a reached cap stops before the next call.
#[test]
fn goal_run_needs_and_keeps_a_cap() {
    let r = Repo::new("cap", 60);
    let (g, _a, b) = r.goal();
    let o = r.run(&["run", "--intent", &g], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("needs a cap"));

    let out = r.ktb(&["run", "--intent", &g, "--max-usd", "0.6"], &[]);
    assert_eq!(out["pass"], false);
    assert_eq!(out["steps"].as_array().unwrap().len(), 1, "{out}");
    assert!(
        out["stopped"]
            .as_str()
            .unwrap()
            .contains("cost cap reached: $0.75 of $0.60"),
        "{out}"
    );
    let st = r.ktb(&["status"], &[]);
    assert_eq!(st["next"]["cmd"], format!("/ktb-build {b}"), "{st}");
}

fn json(o: Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
        panic!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    })
}

/// int-vj7tyd#ac2, int-vj7tyd#ac3, int-he1e1r#ac1, int-he1e1r#ac4: at the
/// cap the session keeps running and the person is asked; a nested run
/// starts no attempt meanwhile. Kill ends it, stashes its work and says
/// what to decide.
#[test]
fn cap_question_kill_stashes_the_session() {
    let r = Repo::new("capkill", 60);
    let (g, a, _b) = r.goal();
    let none = r.run(&["run", "--answer", "keep"], &[]);
    assert_eq!(none.status.code(), Some(2));
    let child = r
        .cmd(
            &["run", "--intent", &g, "--max-usd", "0.2"],
            // The nested run can return before the session receives the kill.
            // Keep the fake session alive until then, before it reports usage.
            &[("FAKE_CHECK", "false"), ("FAKE_HOLD", "30")],
        )
        .spawn()
        .unwrap();
    let st = r.wait_next("ktb run --answer keep|pause|kill");
    let why = st["next"]["why"].as_str().unwrap();
    assert!(why.contains(&a) && why.contains("pauses in 30 min"), "{st}");
    let bad = r.run(&["run", "--answer", "continue"], &[]);
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("answer keep, pause, kill"),
        "{bad:?}"
    );
    r.ktb(&["run", "--answer", "kill"], &[]);
    let out = json(child.wait_with_output().unwrap());
    assert_eq!(out["pass"], false, "{out}");
    let stopped = out["stopped"].as_str().unwrap();
    assert!(
        stopped.starts_with(&format!("{a} was killed at the cap (cost cap reached"))
            && stopped.contains("it made no commits"),
        "{stopped}"
    );
    assert!(
        out["stashes"]
            .to_string()
            .contains(&format!("ktb: stopped {a} at the cap")),
        "{out}"
    );
    // Only the first attempt ($0.25) ran; the killed session reported none.
    assert!(
        (out["spent"]["usd"].as_f64().unwrap() - 0.25).abs() < 1e-9,
        "{out}"
    );
    let st = r.ktb(&["status"], &[]);
    assert!(
        !st["next"]["cmd"].as_str().unwrap().contains("--answer"),
        "{st}"
    );
}

/// int-he1e1r#ac2: keep lets the session's nested attempts go past the
/// cap; no new session starts after it.
#[test]
fn cap_question_keep_finishes_the_session() {
    let r = Repo::new("capkeep", 60);
    let (g, a, _b) = r.goal();
    let child = r
        .cmd(
            &["run", "--intent", &g, "--max-usd", "0.2"],
            &[("FAKE_CHECK", "false")],
        )
        .spawn()
        .unwrap();
    r.wait_next("--answer keep");
    r.ktb(&["run", "--answer", "keep"], &[]);
    let out = json(child.wait_with_output().unwrap());
    assert_eq!(ids(&out), vec![a], "{out}");
    assert!(
        out["stopped"]
            .as_str()
            .unwrap()
            .contains("cost cap reached"),
        "{out}"
    );
    let run = std::fs::read_to_string(r.dir.join("tmp/run.out")).unwrap();
    let run: Value = serde_json::from_str(&run).unwrap();
    let task = &run["tasks"][0];
    assert_ne!(task["status"], "capped", "{run}");
    assert!(task["attempts"].as_array().unwrap().len() > 1, "{run}");
}

/// int-he1e1r#ac3: no answer within `cap_wait_s` pauses the session's
/// processes; continue resumes it past the cap.
#[cfg(unix)]
#[test]
fn unanswered_cap_question_pauses_the_session() {
    let r = Repo::new("cappause", 60);
    r.set("cap_wait_s = 1");
    let (g, a, _b) = r.goal();
    let child = r
        .cmd(
            &["run", "--intent", &g, "--max-usd", "0.2"],
            &[("FAKE_HOLD", "4")],
        )
        .spawn()
        .unwrap();
    let st = r.wait_next("ktb run --answer continue|redo|kill");
    assert!(st["next"]["action"].as_str().unwrap().contains(&a), "{st}");
    let pid = std::fs::read_to_string(r.dir.join("tmp/session.pid")).unwrap();
    let ps = Command::new("ps")
        .args(["-o", "stat=", "-p", pid.trim()])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&ps.stdout).trim().starts_with('T'),
        "{ps:?}"
    );
    r.ktb(&["run", "--answer", "continue"], &[]);
    let out = json(child.wait_with_output().unwrap());
    assert_eq!(out["steps"][0]["done"], true, "{out}");
    assert_eq!(out["steps"].as_array().unwrap().len(), 1, "{out}");
}

/// int-he1e1r#ac3, int-he1e1r#ac4: redo from a pause stashes the session's
/// work and starts the part over past the cap.
#[test]
fn redo_starts_the_part_over() {
    let r = Repo::new("capredo", 60);
    let (g, a, _b) = r.goal();
    let second = r.dir.join("tmp/second");
    let check = format!("test -f {}", second.display());
    let child = r
        .cmd(
            &["run", "--intent", &g, "--max-usd", "0.2"],
            &[("FAKE_CHECK", &check)],
        )
        .spawn()
        .unwrap();
    r.wait_next("--answer keep");
    r.ktb(&["run", "--answer", "pause"], &[]);
    r.wait_next("--answer continue|redo|kill");
    std::fs::write(&second, "").unwrap();
    r.ktb(&["run", "--answer", "redo"], &[]);
    let out = json(child.wait_with_output().unwrap());
    assert_eq!(ids(&out), vec![a.clone(), a.clone()], "{out}");
    assert_eq!(out["steps"][1]["done"], true, "{out}");
    assert!(
        out["stashes"]
            .to_string()
            .contains(&format!("ktb: stopped {a} at the cap")),
        "{out}"
    );
    // The stopped session reported no usage, so nothing more starts.
    assert_eq!(out["spent"]["unmetered"], true, "{out}");
    assert!(
        out["stopped"]
            .as_str()
            .unwrap()
            .contains("reported no usage"),
        "{out}"
    );
}

/// int-vj7tyd#ac4: an intent left unfinished stops the run with the reason;
/// a rerun resumes at the first unfinished intent.
#[test]
fn unfinished_intent_stops_and_rerun_resumes() {
    let r = Repo::new("resume", 60);
    let (g, a, b) = r.goal();
    let out = r.ktb(
        &["run", "--intent", &g, "--max-usd", "5"],
        &[("FAKE_NOOP", "1")],
    );
    assert_eq!(out["pass"], false);
    assert!(
        out["stopped"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{a} is not done after its session: built {a}")),
        "{out}"
    );
    let out = r.ktb(&["run", "--intent", &g, "--max-usd", "5"], &[]);
    assert_eq!(out["pass"], true, "{out}");
    assert_eq!(ids(&out), vec![a, b]);
}

/// int-vj7tyd#ac3: a session killed at its time limit still counts.
#[test]
fn killed_session_is_metered() {
    let r = Repo::new("killed", 2);
    let (g, a, _b) = r.goal();
    let out = r.ktb(
        &["run", "--intent", &g, "--max-tokens", "100000"],
        &[("FAKE_SLEEP", "1")],
    );
    assert_eq!(out["pass"], false, "{out}");
    assert_eq!(out["steps"][0]["intent"], a.as_str());
    assert_eq!(out["steps"][0]["tokens"], 1000, "{out}");
    assert!(
        out["steps"][0]["reply"]
            .as_str()
            .unwrap()
            .contains("timed out"),
        "{out}"
    );
    // Both parts are independent, so each gets a session, killed and metered.
    assert_eq!(out["steps"].as_array().unwrap().len(), 2, "{out}");
    assert_eq!(out["spent"]["tokens"], 2000, "{out}");
}

/// int-vj7tyd#ac3: a call that reports no usage stops the run, since the
/// cap can no longer be enforced.
#[test]
fn call_without_usage_stops_the_run() {
    let r = Repo::new("nousage", 60);
    let (g, a, _b) = r.goal();
    let out = r.ktb(
        &["run", "--intent", &g, "--max-tokens", "100000"],
        &[("FAKE_NOUSAGE", "1")],
    );
    assert_eq!(out["pass"], false, "{out}");
    assert_eq!(ids(&out), vec![a], "{out}");
    assert_eq!(out["spent"]["unmetered"], true, "{out}");
    assert!(
        out["stopped"].as_str().unwrap().contains("no usage"),
        "{out}"
    );
}

/// int-7kc2k6#ac7: a session whose host is not there costs nothing, so the
/// next run of the goal says so again and the one after the host is back
/// goes on, all under the same cap.
#[test]
fn session_that_never_started_costs_nothing() {
    let r = Repo::new("nohost", 60);
    let (g, a, _b) = r.goal();
    let run = ["run", "--intent", &g, "--max-usd", "5"];
    for _ in 0..2 {
        let out = r.ktb(
            &[&run[..], &["--host", "claude"]].concat(),
            &[("KTESIO_CLAUDE_BIN", "/nonexistent/claude")],
        );
        let why = out["stopped"].as_str().unwrap();
        assert!(
            why.starts_with(&format!("{a} session did not start: ")),
            "{out}"
        );
        assert_eq!(out["spent"]["unmetered"], false, "{out}");
        assert_eq!(out["spent"]["usd_partial"], false, "{out}");
        assert_eq!(out["spent"]["tokens"], 0, "{out}");
    }
    let out = r.ktb(&run, &[]);
    assert_eq!(out["pass"], true, "{out}");
}

/// int-7kc2k6#ac7: so does an attempt of a nested run; the session that
/// ran it is metered, and the goal run goes on to the next part.
#[test]
fn attempt_that_never_started_costs_nothing() {
    let r = Repo::new("nonested", 60);
    let (g, a, b) = r.goal();
    let out = r.ktb(
        &["run", "--intent", &g, "--max-usd", "5"],
        &[
            ("FAKE_HOST", "claude"),
            ("KTESIO_CLAUDE_BIN", "/nonexistent/claude"),
        ],
    );
    let nested = std::fs::read_to_string(r.dir.join("tmp/run.out")).unwrap();
    assert!(nested.contains("host unavailable: "), "{nested}");
    assert_eq!(ids(&out), vec![a, b], "{out}");
    assert_eq!(out["spent"]["unmetered"], false, "{out}");
    assert_eq!(out["spent"]["tokens"], 2000, "{out}");
    assert_eq!(out["spent"]["usd"], 1.0, "{out}");
}

/// int-vj7tyd#ac2: a nested run fails closed when its goal run is not
/// running, instead of running uncapped.
#[test]
fn nested_run_needs_a_running_goal_run() {
    let r = Repo::new("closed", 60);
    let (g, _a, _b) = r.goal();
    let out = r.ktb(&["run", "--intent", &g, "--max-usd", "5"], &[]);
    assert_eq!(out["pass"], true, "{out}");
    let run = out["run"].as_str().unwrap();
    let plan = std::fs::read_to_string(r.dir.join("tmp/plan.out")).unwrap();
    let plan: Value = serde_json::from_str(&plan).unwrap();
    let slice = plan["slice"].as_str().unwrap();
    let o = r.run(&["run", slice], &[("KTESIO_GOAL_RUN", run)]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("names no running goal run"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// int-vj7tyd#ac3: a session killed at its limit takes the agents of its
/// nested run with it, and their unreported spend stops the goal run.
#[cfg(unix)]
#[test]
fn killed_session_ends_its_agents() {
    let r = Repo::new("orphan", 4);
    let (g, _a, _b) = r.goal();
    let out = r.ktb(
        &["run", "--intent", &g, "--max-tokens", "100000"],
        &[("FAKE_HANG", "1")],
    );
    assert_eq!(out["pass"], false, "{out}");
    assert_eq!(out["spent"]["unmetered"], true, "{out}");
    let pid = std::fs::read_to_string(r.dir.join("tmp/agent.pid")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    // Gone, or a zombie nobody reaps (as under a container's init).
    let st = Command::new("ps")
        .args(["-o", "stat=", "-p", pid.trim()])
        .output()
        .unwrap();
    let st = String::from_utf8_lossy(&st.stdout);
    let alive = !st.trim().is_empty() && !st.trim().starts_with('Z');
    assert!(!alive, "agent {pid} outlived its session");
}

/// int-0kt6cz#ac3: a goal is planned part by part, and ktb-shape only
/// shapes.
#[test]
fn planning_a_goal_names_its_next_part() {
    let r = Repo::new("plangoal", 60);
    let (g, a, _b) = r.goal();
    let plan = format!(r#"{{"intent":"{g}","tasks":[{{"goal":"do it all","files":["x.rs"]}}]}}"#);
    let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
    let mut ch = c
        .args(["plan", "--json"])
        .current_dir(r.root())
        .env("HOME", r.dir.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    ch.stdin.take().unwrap().write_all(plan.as_bytes()).unwrap();
    let o = ch.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("is a goal") && err.contains(&a), "{err}");
    let shape = include_str!("../../ktesio-hosts/packages/skills/ktb-shape/SKILL.md");
    assert!(shape.contains("Shape only: never build, plan or run tasks here"));
}

impl Repo {
    fn stdin(&self, args: &[&str], input: &str) -> Output {
        let mut ch = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .current_dir(self.root())
            .env("HOME", self.dir.join("home"))
            .env("PATH", &self.path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        ch.stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        ch.wait_with_output().unwrap()
    }
    /// Plan one task and return its id.
    fn task(&self, intent: &str, task: Value) -> String {
        let p = serde_json::json!({"intent": intent, "tasks": [task]});
        let o = self.stdin(&["plan"], &p.to_string());
        let v: Value = serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)));
        v["tasks"][0]["id"].as_str().unwrap().to_string()
    }
}

/// int-35atjd#ac1: check ids are stored bare whatever form plan gets,
/// unknown ones are refused, and verify asks for `<intent>#acN` once.
#[test]
fn check_ids_are_never_doubled() {
    let r = Repo::new("acids", 60);
    let (g, a, _b) = r.goal();
    let id = r.task(
        &a,
        serde_json::json!({"goal": "export", "files": ["src/x.rs"],
            "acs": [format!("{a}#ac1"), format!("{g}#{a}#ac2"), "ac1"]}),
    );
    std::fs::create_dir_all(r.root().join("src")).unwrap();
    std::fs::write(r.root().join("src/x.rs"), "fn x() {}\n").unwrap();
    let v = r.ktb(&["verify", &id], &[]);
    let f = v["failure"].as_str().unwrap();
    assert!(
        f.ends_with(&format!(
            "{a}#ac1, {a}#ac2 (put the id in the test name or a comment)"
        )),
        "{f}"
    );
    assert!(!f.contains(&format!("{a}#{a}")), "{f}");

    let p = serde_json::json!({"intent": a, "tasks": [{"goal": "more", "acs": ["ac9"]}]});
    let o = r.stdin(&["plan"], &p.to_string());
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("ac9 is not an acceptance check") && err.contains("ac1, ac2"),
        "{err}"
    );
}

/// int-35atjd#ac3: a check that needs a tool the machine lacks stops
/// the task at once and names the tool.
#[test]
fn missing_tool_stops_without_retry() {
    let r = Repo::new("notool", 60);
    let id = r.task(
        "",
        serde_json::json!({"goal": "build the docs", "files": ["doc.md"],
            "check": "ktb-no-such-tool-xyz -b html"}),
    );
    std::fs::write(r.root().join("doc.md"), "# docs\n").unwrap();
    let v = r.ktb(&["verify", &id], &[]);
    assert_eq!(v["next"], "stop", "{v}");
    let f = v["failure"].as_str().unwrap();
    assert!(
        f.starts_with("stopped: `ktb-no-such-tool-xyz` is not installed"),
        "{f}"
    );
}

/// int-35atjd#ac4: a docs task needs no test citing its checks; its
/// commit claims them and status counts the intent done.
#[test]
fn docs_task_claims_its_checks() {
    let r = Repo::new("docsac", 60);
    let a = r.intent("Changelog for 1.0", &[], "Why.\nac1: CHANGELOG lists 1.0\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "shape"]);
    let id = r.task(
        &a,
        serde_json::json!({"goal": "Add the 1.0 changelog entry", "kind": "docs",
            "files": ["CHANGELOG.md"], "acs": ["ac1"]}),
    );
    std::fs::write(r.root().join("CHANGELOG.md"), "# 1.0\n").unwrap();
    let v = r.ktb(&["verify", &id, "--commit"], &[]);
    assert_eq!(v["pass"], true, "{v}");
    let msg = r.git(&["log", "-1", "--format=%B"]);
    assert!(msg.contains(&format!("Ktesio-Checks: {a}#ac1\n")), "{msg}");
    let left = r.ktb(&["status", "--left"], &[]);
    let open: Vec<&str> = left["left"]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert!(!open.contains(&a.as_str()), "{left}");
}

/// int-280gd7#ac1: a part left unfinished is passed over; parts that don't
/// depend on it are still built, and the stop names the blocked part.
#[test]
fn goal_run_passes_over_a_blocked_part() {
    let r = Repo::new("skip", 60);
    let (g, a, b) = r.goal();
    let out = r.ktb(
        &["run", "--intent", &g, "--max-usd", "5"],
        &[("FAKE_SKIP", a.as_str())],
    );
    assert_eq!(out["pass"], false, "{out}");
    assert_eq!(ids(&out), vec![a.clone(), b.clone()], "{out}");
    assert_eq!(out["steps"][1]["done"], true, "{out}");
    let stopped = out["stopped"].as_str().unwrap();
    assert!(
        stopped.starts_with(&format!("{a} is not done after its session")),
        "{stopped}"
    );
}

/// int-280gd7#ac2: the cap counts every run of the goal, so a rerun can't
/// start it over; `--reset-spend` does.
#[test]
fn goal_cap_spans_reruns() {
    let r = Repo::new("rerun", 60);
    let (g, _a, _b) = r.goal();
    let run = |extra: &[&str]| {
        let mut a = vec!["run", "--intent", g.as_str(), "--max-usd", "0.6"];
        a.extend(extra);
        r.ktb(&a, &[("FAKE_NOOP", "1")])
    };
    let first = run(&[]);
    assert_eq!(first["steps"].as_array().unwrap().len(), 2, "{first}");
    let again = run(&[]);
    assert!(again["steps"].as_array().unwrap().is_empty(), "{again}");
    let why = again["stopped"].as_str().unwrap();
    assert!(
        why.contains("cost cap reached: $1.00 of $0.60") && why.contains("--reset-spend"),
        "{why}"
    );
    let reset = run(&["--reset-spend"]);
    assert_eq!(reset["steps"].as_array().unwrap().len(), 2, "{reset}");
    assert!(
        (reset["spent"]["usd"].as_f64().unwrap() - 1.0).abs() < 1e-9,
        "{reset}"
    );
    let shape = include_str!("../../ktesio-hosts/packages/skills/ktb-shape/SKILL.md");
    assert!(shape.contains("on an uncommitted tree, with tools the repo already has"));
}

/// int-3naq4k#ac2: a goal run lists the stashes its stopped tasks left.
#[test]
fn goal_run_lists_stashes() {
    let r = Repo::new("stash", 60);
    let (g, _a, _b) = r.goal();
    let out = r.ktb(
        &["run", "--intent", &g, "--max-usd", "20"],
        &[("FAKE_CHECK", "false")],
    );
    assert_eq!(out["pass"], false, "{out}");
    let st = out["stashes"][0].as_str().unwrap_or_default();
    let (sha, msg) = st.split_once(' ').unwrap_or_default();
    assert!(
        sha.len() == 40 && msg.starts_with("ktb: stopped tsk-"),
        "{out}"
    );
}

/// A goal run of `goal` that died while running: its row says running
/// with a cap question open, and a call it started is still open with
/// tokens and no cost.
fn plant_dead_run(r: &Repo, goal: &str, run: &str) {
    let c =
        ktesio_store::rusqlite::Connection::open(r.root().join(".ktesio/cache/index.db")).unwrap();
    c.execute(
        "INSERT INTO goal_runs(id, goal, at, max_usd, max_tokens, status, ask, ask_part, ask_at)
         VALUES(?1, ?2, 0, 5, 0, 'running', 'asking', ?2, 0)",
        [run, goal],
    )
    .unwrap();
    c.execute(
        "INSERT INTO spend(run, at, what, tokens, usd, open) VALUES(?1, 0, 'session', 800, NULL, 1)",
        [run],
    )
    .unwrap();
}

fn goal_run_row(r: &Repo, run: &str) -> (String, String, i64) {
    let c =
        ktesio_store::rusqlite::Connection::open(r.root().join(".ktesio/cache/index.db")).unwrap();
    c.query_row(
        "SELECT status, ask, (SELECT sum(open) FROM spend WHERE run=?1) FROM goal_runs WHERE id=?1",
        [run],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )
    .unwrap()
}

/// int-xnc5a1#ac4: the open call of a goal run that died counts against
/// the next run's USD cap as unreported, so the next run stops with
/// "reported no cost" instead of starting a session; the dead run is
/// marked error with its question cleared, its spend closed and the
/// groups its pids file lists killed, and status asks nothing for it.
#[cfg(unix)]
#[test]
fn dead_run_stops_the_cap_and_is_reconciled() {
    let r = Repo::new("deadrun", 60);
    let (g, _a, _b) = r.goal();
    r.ktb(&["sync"], &[]);
    plant_dead_run(&r, &g, "run-dead");
    let cache = r.root().join(".ktesio/cache");
    // The dead owner's lock file stays behind, free.
    drop(
        ktesio_model::lock_file(&cache.join("run-dead.lock"), std::time::Duration::ZERO)
            .unwrap()
            .unwrap(),
    );
    let mut agent = {
        use std::os::unix::process::CommandExt as _;
        Command::new("sleep")
            .arg("60")
            .process_group(0)
            .spawn()
            .unwrap()
    };
    ktesio_model::signal::list(&cache.join("run-dead.pids"), agent.id());
    let st = r.ktb(&["status"], &[]);
    assert!(
        !st["next"]["cmd"]
            .as_str()
            .unwrap_or("")
            .contains("--answer"),
        "{st}"
    );
    let out = r.ktb(&["run", "--intent", &g, "--max-usd", "5"], &[]);
    assert!(out["steps"].as_array().unwrap().is_empty(), "{out}");
    assert!(
        out["stopped"]
            .as_str()
            .unwrap()
            .contains("reported no cost"),
        "{out}"
    );
    assert_eq!(out["spent"]["usd_partial"], true, "{out}");
    assert_eq!(
        goal_run_row(&r, "run-dead"),
        ("error".into(), String::new(), 0)
    );
    assert!(!cache.join("run-dead.pids").exists());
    assert!(!cache.join("run-dead.lock").exists());
    let run = out["run"].as_str().unwrap();
    assert!(!cache.join(format!("{run}.lock")).exists());
    let t0 = std::time::Instant::now();
    while agent.try_wait().unwrap().is_none() {
        assert!(t0.elapsed().as_secs() < 5, "the dead run's agent lived on");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// int-xnc5a1#ac4: a goal run that runs beside this one, its owner alive,
/// is left running, and its open call still counts as unreported.
#[test]
fn dead_run_check_leaves_a_live_run_alone() {
    let r = Repo::new("liverun", 60);
    let (g, _a, _b) = r.goal();
    r.ktb(&["sync"], &[]);
    plant_dead_run(&r, &g, "run-live");
    let lock = r.root().join(".ktesio/cache/run-live.lock");
    let held = ktesio_model::lock_file(&lock, std::time::Duration::ZERO)
        .unwrap()
        .unwrap();
    let out = r.ktb(&["run", "--intent", &g, "--max-usd", "5"], &[]);
    assert!(
        out["stopped"]
            .as_str()
            .unwrap()
            .contains("reported no cost"),
        "{out}"
    );
    assert_eq!(
        goal_run_row(&r, "run-live"),
        ("running".into(), "asking".into(), 1)
    );
    let st = r.ktb(&["status"], &[]);
    assert!(
        st["next"]["cmd"]
            .as_str()
            .unwrap_or("")
            .contains("--answer"),
        "{st}"
    );
    drop(held);
}
