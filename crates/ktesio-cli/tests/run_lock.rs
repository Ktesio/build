//! One `ktb run` per checkout, and a run that outlives a re-plan of its
//! slice: a second run exits at once on the run lock, and a task a re-plan
//! drops while the run goes on is `removed`, not a crash or a verify error.
#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

/// Stand-in for `[run] cmd`. Every attempt appends its task to its own
/// file, f<idx>.txt; the first task's attempt then says it started and
/// waits for `go`.
const CMD: &str = r#"#!/bin/sh
cat > /dev/null
echo "$KTESIO_TASK" >> "f$KTESIO_TASK_IDX.txt"
if [ "$KTESIO_TASK_IDX" = 0 ]; then
  : > "$FAKE_TMP/started"
  i=0; while [ ! -f "$FAKE_TMP/go" ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done
fi
echo "ktesio-usage: 100 0.01"
"#;

struct Repo {
    dir: PathBuf,
    path: String,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-runlock-{name}-{}", std::process::id()));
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
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        let o = r.run(&["init", "--host", "claude"]);
        assert!(o.status.success(), "{}", err(&o));
        std::fs::write(
            r.root().join("ktesio.toml"),
            format!(
                "[index]\nmodel = \"off\"\n\n[run]\ncmd = \"sh {}\"\nstall_s = 300\n",
                r.dir.join("cmd.sh").display()
            ),
        )
        .unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "config"]);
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
    fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).output().unwrap()
    }
    fn plan(&self, p: Value) -> Value {
        let mut ch = self.cmd(&["plan"]).stdin(Stdio::piped()).spawn().unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(p.to_string().as_bytes())
            .unwrap();
        json(ch.wait_with_output().unwrap())
    }
    /// `ktb run TARGET` in the background, once its first attempt started.
    fn start(&self, target: &str) -> Child {
        let ch = self.cmd(&["run", target]).spawn().unwrap();
        let t0 = Instant::now();
        while !self.dir.join("tmp/started").exists() {
            assert!(
                t0.elapsed() < Duration::from_secs(60),
                "the first attempt never started"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        ch
    }
    /// Let the held attempt finish and read the run's reply.
    fn finish(&self, ch: Child) -> (Option<i32>, Value) {
        std::fs::write(self.dir.join("tmp/go"), "").unwrap();
        let o = ch.wait_with_output().unwrap();
        (o.status.code(), json(o))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn json(o: Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
        panic!(
            "status {:?}: {}{}",
            o.status.code(),
            String::from_utf8_lossy(&o.stdout),
            err(&o)
        )
    })
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

impl Repo {
    fn out(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn slice_status(&self, slice: &str) -> String {
        let db = Connection::open(self.root().join(".ktesio/cache/index.db")).unwrap();
        db.query_row("SELECT status FROM slices WHERE id=?1", [slice], |r| {
            r.get(0)
        })
        .unwrap()
    }
}

/// The task at plan index `i`: it writes and checks its own file.
fn task(i: usize, goal: &str) -> Value {
    let f = format!("f{i}.txt");
    json!({"goal": goal, "files": [&f], "check": format!("test -f {f}")})
}

fn kept(id: &str, i: usize, goal: &str) -> Value {
    let mut t = task(i, goal);
    t["id"] = json!(id);
    t
}

fn task_ids(p: &Value) -> Vec<String> {
    p["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect()
}

fn statuses(v: &Value) -> Vec<(String, String)> {
    v["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["id"].as_str().unwrap().to_string(),
                t["status"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// int-xnc5a1#ac6: a second `ktb run` in one checkout exits at once with
/// a lock error that names the holder, while the first one runs; a dry
/// run, which starts nothing, still answers. The first run then finishes.
#[test]
fn second_run_in_a_checkout_exits_on_the_lock() {
    let r = Repo::new("second");
    let p = r.plan(json!({"tasks": [task(0, "one"), task(1, "two")]}));
    let slice = p["slice"].as_str().unwrap();
    let first = r.start(slice);

    let t0 = Instant::now();
    let o = r.run(&["run", slice]);
    let took = t0.elapsed();
    assert_eq!(o.status.code(), Some(3), "{}", err(&o));
    let e = err(&o);
    assert!(
        e.contains("another `ktb run`")
            && e.contains(&format!("(pid {})", first.id()))
            && e.contains(".ktesio/cache/run.lock"),
        "{e}"
    );
    assert!(took < Duration::from_secs(10), "it waited {took:?}");
    let dry = r.run(&["run", slice, "--dry-run"]);
    assert_eq!(dry.status.code(), Some(0), "{}", err(&dry));

    let (code, v) = r.finish(first);
    assert_eq!(code, Some(0), "{v}");
    assert_eq!(v["pass"], true, "{v}");
    // The lock went with the run: the next one takes it.
    let o = r.run(&["run", slice]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
}

/// int-xnc5a1#ac6: a re-plan while the run goes on drops a task it hasn't
/// reached, then (in a second repo) the task whose attempt is running.
/// Each task writes its own file. Either one is `removed`; the run neither
/// aborts nor stops on verify, runs the rest and passes, and the slice ends
/// done. The running task's work is stashed, so the next task's commit
/// neither holds on it nor takes it in.
#[test]
fn a_task_removed_by_a_re_plan_lets_the_run_finish() {
    for drop_running in [false, true] {
        let r = Repo::new(if drop_running { "running" } else { "ahead" });
        let p = r.plan(json!({"tasks": [task(0, "one"), task(1, "two"), task(2, "three")]}));
        let slice = p["slice"].as_str().unwrap();
        let ids = task_ids(&p);
        let ch = r.start(slice);
        let (keep, gone) = if drop_running {
            (
                vec![kept(&ids[1], 1, "two"), kept(&ids[2], 2, "three")],
                &ids[0],
            )
        } else {
            (
                vec![kept(&ids[0], 0, "one"), kept(&ids[2], 2, "three")],
                &ids[1],
            )
        };
        let re = r.plan(json!({"slice": slice, "tasks": keep}));
        assert!(
            re["dropped"]
                .as_array()
                .is_some_and(|d| d.iter().any(|x| x == gone.as_str())),
            "{re}"
        );

        let (code, v) = r.finish(ch);
        assert_eq!(code, Some(0), "{v}");
        assert_eq!(v["pass"], true, "{v}");
        assert!(v.get("stopped").is_none(), "{v}");
        let want: Vec<(String, String)> = ids
            .iter()
            .map(|id| {
                let s = if id == gone { "removed" } else { "done" };
                (id.clone(), s.to_string())
            })
            .collect();
        assert_eq!(statuses(&v), want, "{v}");
        let removed = &v["tasks"][if drop_running { 0 } else { 1 }];
        if drop_running {
            assert_eq!(
                removed["attempts"][0]["failure"], "removed by a re-plan",
                "{v}"
            );
            // The stash is named by its commit's sha: the one this run made.
            assert_eq!(
                removed["stash"].as_str().unwrap_or_default(),
                r.out(&["rev-parse", "stash@{0}"]).trim(),
                "{v}"
            );
            assert!(
                r.out(&["stash", "list"])
                    .contains(&format!("ktb: removed {gone}")),
                "{}",
                r.out(&["stash", "list"])
            );
            assert!(!r.root().join("f0.txt").exists());
            assert_eq!(r.out(&["ls-files", "f0.txt"]), "");
        } else {
            assert!(removed["attempts"].as_array().unwrap().is_empty(), "{v}");
            assert!(removed.get("stash").is_none(), "{v}");
        }
        let committed = if drop_running {
            ["f1.txt", "f2.txt"]
        } else {
            ["f0.txt", "f2.txt"]
        };
        for f in committed {
            assert_eq!(r.out(&["ls-files", f]).trim(), f);
        }
        assert_eq!(
            r.out(&["status", "--porcelain", "--", ".", ":(exclude).ktesio"]),
            ""
        );
        assert_eq!(r.slice_status(slice), "done");
    }
}

/// int-xnc5a1#ac6: a re-plan mid-run that only adds a task leaves the run
/// without a pass and the slice open for the next run; a single-task run
/// whose task a re-plan drops doesn't pass either, and a re-plan that
/// closes the slice keeps it closed.
#[test]
fn a_re_plan_that_adds_or_closes_does_not_pass_the_run() {
    // Adds a task: the run finishes its own, the slice stays open.
    let r = Repo::new("adds");
    let p = r.plan(json!({"tasks": [task(0, "one"), task(1, "two")]}));
    let slice = p["slice"].as_str().unwrap();
    let ids = task_ids(&p);
    let ch = r.start(slice);
    let re = r.plan(json!({"slice": slice, "tasks": [
        kept(&ids[0], 0, "one"), kept(&ids[1], 1, "two"), task(2, "three")
    ]}));
    assert_eq!(re["tasks"].as_array().map(Vec::len), Some(3), "{re}");
    let (code, v) = r.finish(ch);
    assert_eq!(code, Some(1), "{v}");
    assert_eq!(v["pass"], false, "{v}");
    let done: Vec<(String, String)> = ids.iter().map(|i| (i.clone(), "done".into())).collect();
    assert_eq!(statuses(&v), done, "{v}");
    assert_eq!(r.slice_status(slice), "open");
    drop(r);

    // Single-task run of a task a re-plan drops.
    let r = Repo::new("single");
    let p = r.plan(json!({"tasks": [task(0, "one"), task(1, "two")]}));
    let slice = p["slice"].as_str().unwrap();
    let ids = task_ids(&p);
    let ch = r.start(&ids[0]);
    r.plan(json!({"slice": slice, "tasks": [kept(&ids[1], 1, "two")]}));
    let (code, v) = r.finish(ch);
    assert_eq!(code, Some(1), "{v}");
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(
        statuses(&v),
        vec![(ids[0].clone(), "removed".into())],
        "{v}"
    );
    drop(r);

    // Closes the slice mid-run: the running task is removed and the slice
    // stays closed.
    let r = Repo::new("close");
    let p = r.plan(json!({"tasks": [task(0, "one"), task(1, "two")]}));
    let slice = p["slice"].as_str().unwrap();
    let ch = r.start(slice);
    let o = r.run(&["plan", "--close", slice]);
    assert!(o.status.success(), "{}", err(&o));
    let (code, v) = r.finish(ch);
    assert_eq!(code, Some(1), "{v}");
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(v["tasks"][0]["status"], "removed", "{v}");
    assert_eq!(r.slice_status(slice), "closed");
}
