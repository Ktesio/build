//! Exercise a real stopped prerequisite with a local host that logs every start.
#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use ktesio_store::rusqlite::{Connection, types::Value as SqlValue};
use serde_json::{Value, json};

struct Chain {
    dir: PathBuf,
    slice: String,
    ids: Vec<String>,
}

impl Drop for Chain {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Chain {
    fn planned(name: &str, with_d: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("ktb-chain-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut r = Self {
            dir,
            slice: String::new(),
            ids: Default::default(),
        };
        for d in ["repo", "home", "apps"] {
            fs::create_dir(r.dir.join(d)).unwrap();
        }
        r.git(&["init", "-q"]);
        r.git(&["config", "user.name", "Test"]);
        r.git(&["config", "user.email", "test@example.com"]);
        r.git(&["config", "commit.gpgSign", "false"]);
        fs::write(
            r.dir.join("repo/ktesio.toml"),
            r#"
[index]
model = "off"
[run]
cmd = "sh host.sh"
"#,
        )
        .unwrap();
        r.ktb(&["init", "--host", "claude"], "", 0);
        fs::write(
            r.dir.join("repo/host.sh"),
            r#"
cat >/dev/null
echo "$KTESIO_TASK_IDX" >> ../calls
echo "$KTESIO_TASK" >> "f$KTESIO_TASK_IDX"
echo "ktesio-usage: 100 0.01"
"#,
        )
        .unwrap();
        fs::write(r.dir.join("repo/other.txt"), "original").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        let mut tasks = vec![
            json!({"goal":"Add A", "files":["f0"], "check":"test -f ../ready"}),
            json!({"goal":"Add B", "files":["f1"], "check":"test -f f0", "depends":[0]}),
            json!({"goal":"Add C", "files":["f2"], "check":"test -f f1", "depends":[1]}),
        ];
        if with_d {
            tasks
                .push(json!({"goal":"Add D", "files":["f3"], "check":"test -f f2", "depends":[2]}));
        }
        let plan = json!({"tasks": tasks});
        let p = r.ktb(&["plan"], &plan.to_string(), 0);
        r.slice = p["slice"].as_str().unwrap().into();
        r.ids = p["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().into())
            .collect();
        r
    }

    fn stopped(name: &str, whole_slice: bool) -> Self {
        let r = Self::planned(name, false);
        let target = if whole_slice { &r.slice } else { &r.ids[0] };
        let v = r.ktb(&["run", target], "", 1);
        assert_eq!(v["tasks"][0]["status"], "stopped", "{v}");
        fs::write(r.dir.join("calls"), "").unwrap();
        r
    }

    fn command(&self, exe: &str) -> Command {
        let mut c = Command::new(exe);
        c.current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1");
        c
    }

    fn git(&self, args: &[&str]) -> String {
        let o = self.command("git").args(args).output().unwrap();
        assert!(o.status.success(), "{args:?} {o:?}");
        String::from_utf8(o.stdout).unwrap()
    }

    fn ktb(&self, args: &[&str], input: &str, code: i32) -> Value {
        let mut child = self
            .command(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(code), "{args:?} {o:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.dir.join("calls")).unwrap()
    }

    fn db(&self) -> Connection {
        Connection::open(self.dir.join("repo/.ktesio/cache/index.db")).unwrap()
    }

    // Include task attempts, tiers and tokens, but ignore rebuildable caches.
    fn state(&self) -> [Vec<Vec<SqlValue>>; 4] {
        let db = self.db();
        ["tasks", "slices", "outcomes", "spend"].map(|table| {
            let mut q = db
                .prepare(&format!("SELECT * FROM {table} ORDER BY id"))
                .unwrap();
            let columns = q.column_count();
            q.query_map([], |row| (0..columns).map(|i| row.get(i)).collect())
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        })
    }

    fn git_state(&self) -> [String; 4] {
        [
            self.git(&["rev-parse", "HEAD"]),
            self.git(&["status", "--porcelain", "-uall"]),
            self.git(&["diff", "HEAD"]),
            self.git(&["stash", "list", "--format=%H"]),
        ]
    }
}

fn assert_statuses(v: &Value, want: &[&str]) {
    let rows = v["tasks"].as_array().unwrap();
    let statuses: Vec<_> = rows.iter().map(|t| t["status"].as_str().unwrap()).collect();
    assert_eq!(statuses, want, "{v}");
    for t in rows.iter().filter(|t| t["status"] == "skipped") {
        assert_eq!(t["attempts"], json!([]), "{v}");
    }
}

/// int-a77wpn#ac1
#[test]
fn two_previews_keep_run_state_and_git_unchanged() {
    // Stop only A so B and C are still planned when the preview sees them.
    let r = Chain::stopped("preview", false);
    fs::write(r.dir.join("repo/other.txt"), "local edit").unwrap();
    r.db()
        .execute(
            "INSERT INTO spend(run,at,what,tokens,usd) VALUES('prior',1,'task',100,0.01)",
            [],
        )
        .unwrap();
    let state = r.state();
    let git = r.git_state();
    for _ in 0..2 {
        let v = r.ktb(&["run", &r.slice, "--dry-run"], "", 0);
        assert_statuses(&v, &["planned", "skipped", "skipped"]);
        assert_eq!(r.state(), state);
        assert_eq!(r.git_state(), git);
        assert_eq!(r.calls(), "");
    }
}

/// int-a77wpn#ac2
#[test]
fn retry_runs_the_chain_once_with_or_without_preview() {
    for preview in [false, true] {
        let r = Chain::stopped("retry", true);
        if preview {
            let v = r.ktb(&["run", &r.slice, "--dry-run"], "", 0);
            assert_statuses(&v, &["planned", "skipped", "skipped"]);
        }
        fs::write(r.dir.join("ready"), "").unwrap();
        let v = r.ktb(&["run", &r.slice], "", 0);
        assert_statuses(&v, &["done", "done", "done"]);
        assert_eq!(v["pass"], true);
        assert_eq!(r.calls(), "0\n1\n2\n");
    }
}

/// int-a77wpn#ac2
#[test]
fn a_failed_or_paused_retry_keeps_both_dependents_blocked() {
    let r = Chain::stopped("blocked", true);
    let v = r.ktb(&["run", &r.slice], "", 1);
    assert_statuses(&v, &["stopped", "skipped", "skipped"]);
    assert_eq!(r.calls(), "0\n");

    // A check passes with an unrelated tracked edit, so verify holds the commit.
    fs::write(r.dir.join("ready"), "").unwrap();
    fs::write(r.dir.join("repo/other.txt"), "local edit").unwrap();
    let v = r.ktb(&["run", &r.slice], "", 1);
    assert_statuses(&v, &["paused", "skipped", "skipped"]);
    assert_eq!(r.calls(), "0\n0\n");
}

/// int-a77wpn#ac2
#[test]
fn targeting_a_dependent_cannot_bypass_the_stopped_prerequisite() {
    let r = Chain::stopped("direct", false);
    for id in &r.ids[1..] {
        let v = r.ktb(&["run", id], "", 1);
        assert_statuses(&v, &["skipped"]);
        assert_eq!(r.calls(), "");
    }
}

/// int-a77wpn#ac2
#[test]
fn skipping_a_stopped_task_preserves_its_own_block_after_an_upstream_retry() {
    let r = Chain::planned("independent-stops", true);
    let [a, _, c, d] = r.ids.as_slice() else {
        panic!("expected four tasks")
    };
    // C fails its check before A has run. A then stops independently.
    for id in [c, a] {
        assert_statuses(&r.ktb(&["run", id], "", 1), &["stopped"]);
    }
    let calls = r.calls();
    assert_statuses(&r.ktb(&["run", c], "", 1), &["skipped"]);
    let status: String = r
        .db()
        .query_row("SELECT status FROM tasks WHERE id=?1", [c], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(status, "stopped");
    fs::write(r.dir.join("ready"), "").unwrap();
    assert_statuses(&r.ktb(&["run", a], "", 0), &["done"]);
    assert_statuses(&r.ktb(&["run", d], "", 1), &["skipped"]);
    assert_eq!(r.calls(), format!("{calls}0\n"));
}
