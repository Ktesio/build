//! A task the plan gave kind `check` proves something and changes nothing
//! (run every lane after a merge, say). Verify passes it on its checks and
//! marks it done without a commit. Every other planned task that changed
//! nothing still fails (dec-6sjths).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised, its only
    /// repo command `true`.
    fn new(name: &str) -> Repo {
        Repo::with(name, "[verify]\ncommands = [\"true\"]\n")
    }
    /// The same with `verify` set to `cfg`.
    fn with(name: &str, verify: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-checktask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        let cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap_or_default();
        r.put(
            "ktesio.toml",
            &format!("{cfg}\n[index]\nmodel = \"off\"\n\n{verify}"),
        );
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
        // `bin` holds stand-in tools, such as a `cargo` that only echoes.
        let path = format!(
            "{}:{}:{}",
            self.dir.join("bin").display(),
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
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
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
    /// Plan one task; its id.
    fn plan(&self, task: Value) -> String {
        let p = self.ok(&["plan", "--json"], &json!({ "tasks": [task] }).to_string());
        p["tasks"][0]["id"].as_str().unwrap().to_string()
    }
    /// `verify --commit`, whatever its exit code.
    fn verify(&self, task: &str) -> Value {
        let o = self.run(&["verify", task, "--commit", "--json"], "");
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
            panic!(
                "{e}: {}{}",
                String::from_utf8_lossy(&o.stderr),
                String::from_utf8_lossy(&o.stdout)
            )
        })
    }
    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"]).trim().to_string()
    }
    fn status(&self, task: &str) -> String {
        let db =
            ktesio_store::rusqlite::Connection::open(self.root().join(".ktesio/cache/index.db"))
                .unwrap();
        db.query_row("SELECT status FROM tasks WHERE id=?1", [task], |r| r.get(0))
            .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn check_task_with_no_change_is_done_without_a_commit() {
    // int-dfqkdr#ac1: no change, its check passed: done, nothing committed.
    let r = Repo::new("done");
    let id = r.plan(
        json!({"goal": "Run every lane after the merge", "kind": "check",
        "check": "test -f src/a.txt"}),
    );
    let before = r.head();
    let v = r.verify(&id);
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(v["sha"].as_str().unwrap_or(""), "", "{v}");
    assert!(
        v["ran"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["cmd"] == "test -f src/a.txt" && x["ok"] == true),
        "its check ran: {v}"
    );
    assert!(
        v["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str().unwrap().contains("nothing to commit")),
        "{v}"
    );
    assert_eq!(r.head(), before, "no commit");
    assert_eq!(r.status(&id), "done");
}

#[test]
fn check_task_whose_check_fails_is_not_done() {
    // int-dfqkdr#ac2: the check still has to pass.
    let r = Repo::new("fails");
    let id = r.plan(
        json!({"goal": "Run every lane after the merge", "kind": "check",
        "check": "test -f src/missing.txt"}),
    );
    let v = r.verify(&id);
    assert_eq!(v["pass"], false, "{v}");
    assert_ne!(r.status(&id), "done");
}

#[test]
fn other_kinds_that_change_nothing_still_fail() {
    // int-dfqkdr#ac3: only a kind the plan gave as `check`; a test task,
    // or a goal that only reads like a check, still fails with no change.
    for (name, task) in [
        (
            "test",
            json!({"goal": "Run every lane after the merge", "kind": "test",
                "check": "true"}),
        ),
        (
            "guessed",
            json!({"goal": "Check every lane after the merge", "check": "true"}),
        ),
    ] {
        let r = Repo::new(name);
        let id = r.plan(task);
        let v = r.verify(&id);
        assert_eq!(v["pass"], false, "{name}: {v}");
        assert!(
            v["failure"].as_str().unwrap().contains("work is missing"),
            "{name}: {v}"
        );
    }
}

#[test]
fn check_task_that_changed_files_commits_them() {
    // int-dfqkdr#ac3: with changes it is verified and committed like
    // any task.
    let r = Repo::new("changed");
    let id = r.plan(
        json!({"goal": "Run every lane after the merge", "kind": "check",
        "check": "true", "files": ["src/a.txt"]}),
    );
    r.put("src/a.txt", "two\n");
    let before = r.head();
    let v = r.verify(&id);
    assert_eq!(v["pass"], true, "{v}");
    assert_ne!(r.head(), before, "committed: {v}");
}

#[test]
fn check_task_with_work_in_files_it_does_not_name_is_not_done() {
    // int-dfqkdr#ac3: a change outside the files a check task names is not
    // "no change": it still fails as work left out.
    let r = Repo::new("unnamed");
    let id = r.plan(
        json!({"goal": "Run every lane after the merge", "kind": "check",
        "check": "true", "files": ["src/a.txt"]}),
    );
    r.put("src/b.txt", "new\n");
    let before = r.head();
    let v = r.verify(&id);
    assert_eq!(v["pass"], false, "{v}");
    assert!(
        v["failure"].as_str().unwrap().contains("work is missing"),
        "{v}"
    );
    assert_eq!(r.head(), before);
    assert_ne!(r.status(&id), "done");
}

#[test]
fn check_task_runs_the_whole_cargo_workspace() {
    // int-dfqkdr#ac1: with nothing changed, a detected `cargo test` runs for
    // every crate, not for none (a change's crates scope it otherwise).
    let r = Repo::with("cargo", "");
    let fake = r.dir.join("bin/cargo");
    std::fs::create_dir_all(fake.parent().unwrap()).unwrap();
    std::fs::write(&fake, "#!/bin/sh\necho \"stand-in cargo $*\"\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    r.put("Cargo.toml", "[workspace]\nmembers = [\"crates/x\"]\n");
    r.put(
        "crates/x/Cargo.toml",
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
    );
    r.put("crates/x/src/lib.rs", "pub fn x() {}\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "crates"]);
    let id = r.plan(
        json!({"goal": "Run every lane after the merge", "kind": "check",
        "check": "true"}),
    );
    let v = r.verify(&id);
    assert_eq!(v["pass"], true, "{v}");
    assert!(
        v["ran"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["cmd"] == "cargo test --quiet" && x["ok"] == true),
        "the whole workspace: {v}"
    );
    assert_eq!(r.status(&id), "done");
}
