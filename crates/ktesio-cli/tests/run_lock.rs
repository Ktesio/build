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

/// Stand-in for `[run] cmd`. Every attempt appends its task to work.txt;
/// the first task's attempt then says it started and waits for `go`.
const CMD: &str = r#"#!/bin/sh
cat > /dev/null
echo "$KTESIO_TASK" >> work.txt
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
    /// `ktb run SLICE` in the background, once its first attempt started.
    fn start(&self, slice: &str) -> Child {
        let ch = self.cmd(&["run", slice]).spawn().unwrap();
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

fn task(goal: &str) -> Value {
    json!({"goal": goal, "files": ["work.txt"], "check": "test -f work.txt"})
}

fn kept(id: &str, goal: &str) -> Value {
    json!({"id": id, "goal": goal, "files": ["work.txt"], "check": "test -f work.txt"})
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
    let p = r.plan(json!({"tasks": [task("one"), task("two")]}));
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
/// Either one is `removed`; the run neither aborts nor stops on verify,
/// runs the rest and passes, and the slice ends done.
#[test]
fn a_task_removed_by_a_re_plan_lets_the_run_finish() {
    for drop_running in [false, true] {
        let r = Repo::new(if drop_running { "running" } else { "ahead" });
        let p = r.plan(json!({"tasks": [task("one"), task("two"), task("three")]}));
        let slice = p["slice"].as_str().unwrap();
        let ids: Vec<String> = p["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect();
        let ch = r.start(slice);
        let (keep, gone) = if drop_running {
            (vec![kept(&ids[1], "two"), kept(&ids[2], "three")], &ids[0])
        } else {
            (vec![kept(&ids[0], "one"), kept(&ids[2], "three")], &ids[1])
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
        } else {
            assert!(removed["attempts"].as_array().unwrap().is_empty(), "{v}");
        }
        let db = Connection::open(r.root().join(".ktesio/cache/index.db")).unwrap();
        let st: String = db
            .query_row("SELECT status FROM slices WHERE id=?1", [slice], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(st, "done");
    }
}
