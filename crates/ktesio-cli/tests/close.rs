//! When a slice stops being work: its last task is verified, `plan` closes
//! it, or what is left in it are copies an older build's re-plan made.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-close-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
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
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    /// Run, require success, parse stdout as JSON.
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    /// `status`'s next step, as (cmd, why).
    fn next(&self) -> (String, String) {
        let st = self.ok(&["status", "--json"], "");
        (
            st["next"]["cmd"].as_str().unwrap().to_string(),
            st["next"]["why"].as_str().unwrap().to_string(),
        )
    }
    /// The run state, as a later command will find it.
    fn db(&self) -> Connection {
        Connection::open(self.root().join(".ktesio/cache/index.db")).unwrap()
    }
    fn slice_status(&self, slice: &str) -> String {
        self.db()
            .query_row("SELECT status FROM slices WHERE id=?1", [slice], |r| {
                r.get(0)
            })
            .unwrap()
    }
    /// The slice's tasks as (id, status), in plan order.
    fn tasks(&self, slice: &str) -> Vec<(String, String)> {
        let db = self.db();
        let mut q = db
            .prepare("SELECT id, status FROM tasks WHERE slice=?1 ORDER BY idx, id")
            .unwrap();
        q.query_map([slice], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
    /// A second row for `task` at its own position, as a re-plan by ktb
    /// 0.0.4 and earlier left one.
    fn copy_task(&self, task: &str, id: &str, status: &str, attempts: i64) {
        let n = self
            .db()
            .execute(
                "INSERT INTO tasks(id, slice, idx, goal, files, chk, depends, kind, tier, asms, acs, grp, attempts, status)
                 SELECT ?2, slice, idx, goal, files, chk, depends, kind, tier, asms, acs, grp, ?4, ?3
                 FROM tasks WHERE id=?1",
                ktesio_store::rusqlite::params![task, id, status, attempts],
            )
            .unwrap();
        assert_eq!(n, 1, "{task} is a task");
    }
    /// Make the next command that writes run state tidy it again, as the
    /// first command of a new ktb does on a cache an older one made.
    fn as_left_by_an_older_ktb(&self, slices: &[&str]) {
        let db = self.db();
        db.execute("DELETE FROM meta WHERE k='tidy_slices'", [])
            .unwrap();
        for s in slices {
            db.execute("UPDATE slices SET status='open' WHERE id=?1", [s])
                .unwrap();
        }
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ids(plan: &Value) -> Vec<String> {
    plan["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect()
}

fn slice_of(plan: &Value) -> String {
    plan["slice"].as_str().unwrap().to_string()
}

/// int-mhzq7e#ac1: a slice whose tasks are done, beside planned and failed
/// copies of them from an older build's re-plans, is not offered as work,
/// and the copies are removed once the run state is next written.
#[test]
fn copies_of_done_tasks_are_not_work() {
    let r = Repo::new("copies");
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"},
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt", "depends": [0]}
    ]}));
    let (slice, t) = (slice_of(&p), ids(&p));
    for (task, file) in [(&t[0], "src/b.txt"), (&t[1], "src/c.txt")] {
        r.put(file, "new\n");
        let v = r.ok(&["verify", task, "--commit", "--json"], "");
        assert_eq!(v["next"], "done", "{v}");
    }
    // What ktb 0.0.4 left: each re-plan added a planned row for a task
    // that was already done, and a failed attempt stayed beside its redo.
    r.copy_task(&t[0], "tsk-copy00", "planned", 0);
    r.copy_task(&t[1], "tsk-copy01", "planned", 0);
    r.copy_task(&t[1], "tsk-copy02", "failed", 1);
    r.as_left_by_an_older_ktb(&[&slice]);

    // `status` only reads: the copies are still there and are not counted.
    let (cmd, why) = r.next();
    assert!(
        !cmd.starts_with("ktb run"),
        "nothing to resume: {cmd} ({why})"
    );
    assert_eq!(r.tasks(&slice).len(), 5);

    // The first command that writes run state removes them and finishes
    // the slice; the done tasks keep their ids.
    r.ok(&["sync", "--json"], "");
    assert_eq!(
        r.tasks(&slice),
        [(t[0].clone(), "done".into()), (t[1].clone(), "done".into())]
    );
    assert_eq!(r.slice_status(&slice), "done");
}

/// int-mhzq7e#ac1: of the copies of a task that never finished, the one
/// tried most is the task; `status` counts it once.
#[test]
fn copies_of_an_unfinished_task_count_once() {
    let r = Repo::new("unfinished");
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"},
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt"}
    ]}));
    let (slice, t) = (slice_of(&p), ids(&p));
    r.copy_task(&t[0], "tsk-copy00", "failed", 2);
    r.as_left_by_an_older_ktb(&[&slice]);
    let (cmd, why) = r.next();
    assert_eq!(cmd, format!("ktb run {slice}"));
    assert!(why.starts_with("1 planned task(s)"), "{why}");

    r.ok(&["sync", "--json"], "");
    assert_eq!(
        r.tasks(&slice),
        [
            ("tsk-copy00".to_string(), "failed".to_string()),
            (t[1].clone(), "planned".into())
        ]
    );
    assert_eq!(r.slice_status(&slice), "open");
    // Tasks of a current plan are never copies: two with one goal at
    // different positions both stay.
    let two = r.plan(json!({"tasks": [
        {"goal": "Add a note", "files": ["src/d.txt"], "check": "true"},
        {"goal": "Add a note", "files": ["src/e.txt"], "check": "true"}
    ]}));
    r.as_left_by_an_older_ktb(&[]);
    r.ok(&["sync", "--json"], "");
    assert_eq!(r.tasks(&slice_of(&two)).len(), 2);
}

/// int-mhzq7e#ac2: verifying a slice's last task finishes the slice, and a
/// re-plan that adds a task opens it again.
#[test]
fn a_slice_is_done_with_its_last_task() {
    let r = Repo::new("last");
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"},
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt"}
    ]}));
    let (slice, t) = (slice_of(&p), ids(&p));
    r.put("src/b.txt", "new\n");
    r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(r.slice_status(&slice), "open", "one task is left");
    r.put("src/c.txt", "new\n");
    r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(r.slice_status(&slice), "done");
    // A bare `ktb run` no longer finds it.
    let o = r.run(&["run", "--dry-run", "--json"], "");
    assert_eq!(o.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("no open slice"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    // A review fix on a done task still goes in.
    r.put("src/c.txt", "fixed\n");
    let v = r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert!(v["flags"].to_string().contains("follow-up"), "{v}");
    assert_eq!(r.slice_status(&slice), "done");

    let again = r.plan(json!({"slice": slice, "amend": true, "tasks": [
        {"goal": "Add d", "files": ["src/d.txt"], "check": "test -f src/d.txt"}
    ]}));
    assert_eq!(r.slice_status(&slice), "open");
    let (cmd, why) = r.next();
    assert_eq!(cmd, format!("ktb run {slice}"));
    assert!(why.starts_with("1 planned task(s)"), "{why}");
    r.put("src/d.txt", "new\n");
    r.ok(&["verify", &ids(&again)[2], "--commit", "--json"], "");
    assert_eq!(r.slice_status(&slice), "done");
}

/// int-mhzq7e#ac3: `status` names the way out of a slice that is not worth
/// resuming, and closing it drops the unfinished tasks and keeps the rest.
#[test]
fn close_drops_what_is_left() {
    let r = Repo::new("close");
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"},
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt"},
        {"goal": "Add d", "files": ["src/d.txt"], "check": "test -f src/d.txt"}
    ]}));
    let (slice, t) = (slice_of(&p), ids(&p));
    r.put("src/b.txt", "new\n");
    r.ok(&["verify", &t[0], "--commit", "--json"], "");
    // The second task fails once; the third never runs.
    let v = r.run(&["verify", &t[1], "--json"], "");
    assert_eq!(v.status.code(), Some(1));
    let (cmd, why) = r.next();
    assert_eq!(cmd, format!("ktb run {slice}"));
    assert!(
        why.contains(&format!("`ktb plan --close {slice}`")),
        "{why}"
    );

    // Nothing but the slice goes with close.
    let o = r.run(
        &["plan", "--json"],
        &json!({"slice": slice, "close": true, "tasks": [{"goal": "Add e"}]}).to_string(),
    );
    assert_eq!(o.status.code(), Some(2));
    let o = r.run(&["plan", "--close", "slc-000000", "--json"], "");
    assert_eq!(o.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("unknown slice"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(r.tasks(&slice).len(), 3, "a refused close changes nothing");

    let c = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(c["status"], "closed", "{c}");
    assert_eq!(c["dropped"], json!([t[1], t[2]]), "{c}");
    assert_eq!(r.tasks(&slice), [(t[0].clone(), "done".to_string())]);
    assert_eq!(r.slice_status(&slice), "closed");
    let (cmd, _) = r.next();
    assert!(!cmd.starts_with("ktb run"), "{cmd}");
    // The done task is still known: verify answers for it.
    let v = r.ok(&["verify", &t[0], "--json"], "");
    assert!(v["flags"].to_string().contains("already verified"), "{v}");

    // The same as plan input, the form an MCP host sends; closing twice
    // is not an error.
    let c = r.ok(
        &["plan", "--json"],
        &json!({"slice": slice, "close": true}).to_string(),
    );
    assert_eq!(c["status"], "closed", "{c}");
    assert!(c.get("dropped").is_none(), "{c}");
}

/// int-mhzq7e#ac3: a re-plan says which unfinished tasks it left out.
#[test]
fn replan_names_the_tasks_it_drops() {
    let r = Repo::new("dropped");
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"},
        {"goal": "Add c", "files": ["src/c.txt"], "check": "test -f src/c.txt"}
    ]}));
    let t = ids(&p);
    assert!(p.get("dropped").is_none(), "{p}");
    let again = r.plan(json!({"slice": p["slice"], "tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"}
    ]}));
    assert_eq!(ids(&again), [t[0].clone()]);
    assert_eq!(again["dropped"], json!([t[1]]), "{again}");
}
