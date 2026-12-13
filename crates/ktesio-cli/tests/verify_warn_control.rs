//! A test that is red by design (a build guard that passes once a key is
//! set at deploy time) runs as a `control` with severity `warn`. Verify
//! reports its failure and names it in the commit as `Ktesio-Warn`, for a
//! task and for a merge: an accepted failure is recorded, never silent.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit, Ktesio Build initialised and `true` as
    /// its only repo command.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-warnctl-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q", "-b", "main"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        let cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap_or_default();
        r.put(
            "ktesio.toml",
            &format!("{cfg}\n[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"true\"]\n"),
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
    /// A control whose check passes once `key.txt` exists, committed.
    fn control(&self, severity: &str) -> String {
        self.control_for("Build guard waits for the site key", "key.txt", severity)
    }
    fn control_for(&self, title: &str, file: &str, severity: &str) -> String {
        let check = format!("test -f {file}");
        let v = self.ok(
            &[
                "record",
                "control",
                "--title",
                title,
                "--check",
                &check,
                "--severity",
                severity,
                "--json",
            ],
            "Red until the key is set at deploy time.\n",
        );
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "control"]);
        v["id"].as_str().unwrap().to_string()
    }
    fn plan(&self, task: Value) -> String {
        let p = self.ok(&["plan", "--json"], &json!({ "tasks": [task] }).to_string());
        p["tasks"][0]["id"].as_str().unwrap().to_string()
    }
    fn verify(&self, args: &[&str]) -> Value {
        let o = self.run(&[&["verify"], args, &["--commit", "--json"]].concat(), "");
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
            panic!(
                "{e}: {}{}",
                String::from_utf8_lossy(&o.stderr),
                String::from_utf8_lossy(&o.stdout)
            )
        })
    }
    /// The `Ktesio-Warn` trailers of HEAD's commit.
    fn warn_trailers(&self) -> Vec<String> {
        self.git(&[
            "log",
            "-1",
            "--format=%(trailers:key=Ktesio-Warn,valueonly)",
        ])
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn flagged(v: &Value, id: &str) -> bool {
    v["flags"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f.as_str().unwrap().contains(&format!("control {id}")))
}

#[test]
fn failed_warn_control_is_named_in_the_task_commit() {
    // int-ph5ytn#ac1: reported in flags and as a trailer beside the
    // task's own.
    let r = Repo::new("task");
    let ctl = r.control("warn");
    let id = r.plan(json!({"goal": "Change a", "files": ["src/a.txt"], "check": "true"}));
    r.put("src/a.txt", "two\n");
    let v = r.verify(&[&id]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(flagged(&v, &ctl), "{v}");
    assert_eq!(r.warn_trailers(), std::slice::from_ref(&ctl));
    let task = r.git(&[
        "log",
        "-1",
        "--format=%(trailers:key=Ktesio-Task,valueonly)",
    ]);
    assert_eq!(task.trim(), id, "one trailer block");
}

#[test]
fn each_failed_warn_control_is_named_under_a_message_of_its_own() {
    // int-ph5ytn#ac1: two failed controls give two trailers, and a message
    // that ends in its own trailers keeps them in the same block.
    let r = Repo::new("two");
    let a = r.control("warn");
    let b = r.control_for("Payments sandbox answers", "sandbox.txt", "warn");
    let id = r.plan(json!({"goal": "Change a", "files": ["src/a.txt"], "check": "true"}));
    r.put("src/a.txt", "two\n");
    let o = r.run(
        &[
            "verify",
            &id,
            "--commit",
            "-m",
            "Change a by hand\n\nAssisted-by: someone",
            "--json",
        ],
        "",
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut got = r.warn_trailers();
    got.sort();
    let mut want = vec![a, b];
    want.sort();
    assert_eq!(got, want);
    let task = r.git(&[
        "log",
        "-1",
        "--format=%(trailers:key=Ktesio-Task,valueonly)",
    ]);
    assert_eq!(task.trim(), id);
    let by = r.git(&[
        "log",
        "-1",
        "--format=%(trailers:key=Assisted-by,valueonly)",
    ]);
    assert_eq!(by.trim(), "someone");
}

#[test]
fn failed_warn_control_is_named_in_a_merge_commit() {
    // int-ph5ytn#ac2: a merge keeps git's message and gains the trailer.
    let r = Repo::new("merge");
    let ctl = r.control("warn");
    r.git(&["checkout", "-q", "-b", "side"]);
    r.put("src/c.txt", "side\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "side work"]);
    r.git(&["checkout", "-q", "main"]);
    r.put("src/d.txt", "main\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "main work"]);
    r.git(&["merge", "-q", "--no-commit", "--no-ff", "side"]);
    let v = r.verify(&["merge"]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(flagged(&v, &ctl), "{v}");
    assert!(
        r.git(&["log", "-1", "--format=%s"])
            .starts_with("Merge branch 'side'")
    );
    assert_eq!(
        r.git(&["log", "-1", "--format=%p"])
            .split_whitespace()
            .count(),
        2
    );
    assert_eq!(r.warn_trailers(), [ctl]);
}

#[test]
fn passing_warn_control_writes_no_trailer_and_error_control_blocks() {
    // int-ph5ytn#ac3: a passing control leaves no trailer; one with
    // severity `error` still fails and commits nothing.
    let r = Repo::new("near");
    r.control("warn");
    r.put("key.txt", "set\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "key"]);
    let id = r.plan(json!({"goal": "Change a", "files": ["src/a.txt"], "check": "true"}));
    r.put("src/a.txt", "two\n");
    let v = r.verify(&[&id]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(r.warn_trailers().is_empty());

    let r = Repo::new("error");
    r.control("error");
    let id = r.plan(json!({"goal": "Change a", "files": ["src/a.txt"], "check": "true"}));
    r.put("src/a.txt", "two\n");
    let before = r.git(&["rev-parse", "HEAD"]);
    let v = r.verify(&[&id]);
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(r.git(&["rev-parse", "HEAD"]), before);
}
