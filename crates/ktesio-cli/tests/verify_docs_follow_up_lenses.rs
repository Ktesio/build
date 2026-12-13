//! A follow-up of docs and records alone is reviewed for what it changes,
//! not for the risk of the code its task planned (#268).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-docs-lenses-{name}-{}", std::process::id()));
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
        r.put("src/auth.rs", "fn login() {}\n");
        r.put("src/util.rs", "fn util() {}\n");
        r.put("docs/guide.md", "Guide\n");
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
    /// A record, its body on stdin.
    fn record(&self, args: &[&str]) {
        let mut a = vec!["record"];
        a.extend(args);
        a.push("--json");
        self.ok(&a, "Why: so.");
    }
    /// `verify --commit`; its `review` as (when, lenses).
    fn review(&self, task: &str) -> (String, Vec<String>) {
        let v = self.ok(&["verify", task, "--commit", "--json"], "");
        assert_eq!(v["next"], "done", "{v}");
        let r = &v["review"];
        (
            r["when"].as_str().unwrap().to_string(),
            r["lenses"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l.as_str().unwrap().to_string())
                .collect(),
        )
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A done task over `src/auth.rs`, which a decision tags `security`; its
/// review is the task's, with the security lens.
fn done(r: &Repo) -> String {
    r.record(&[
        "decision",
        "--title",
        "Sessions expire",
        "--path",
        "src/auth.rs",
        "--tag",
        "security",
    ]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "the decision"]);
    let p = r.plan(json!({"tasks": [{"goal": "Expire sessions", "files": ["src/auth.rs"]}]}));
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/auth.rs", "fn login() { expire() }\n");
    let (when, lenses) = r.review(&t);
    assert_eq!(when, "task");
    assert!(lenses.iter().any(|l| l == "security"), "{lenses:?}");
    t
}

const DOCS: [&str; 3] = ["correctness", "adversarial", "consistency"];

/// int-1n2931#ac1: a follow-up that changes a guide and adds a lesson gets
/// what a docs task over them gets: no task-time review, no security lens.
#[test]
fn a_docs_and_records_follow_up_gets_docs_lenses() {
    let r = Repo::new("docs");
    let t = done(&r);
    r.put("docs/guide.md", "Guide: sessions expire.\n");
    r.record(&["lesson", "--title", "Say when sessions expire"]);
    // Staged: outside the task's files, they are its own only so.
    r.git(&["add", "-A"]);
    let (when, lenses) = r.review(&t);
    assert_eq!(
        (when.as_str(), lenses),
        ("slice", DOCS.map(String::from).to_vec())
    );

    // The same files as a docs task of their own get the same.
    let p = r.plan(json!({"tasks": [
        {"goal": "Document expiry", "files": ["docs/guide.md"], "kind": "docs"}
    ]}));
    r.put("docs/guide.md", "Guide: sessions expire after a day.\n");
    let (when, lenses) = r.review(p["tasks"][0]["id"].as_str().unwrap());
    assert_eq!(
        (when.as_str(), lenses),
        ("slice", DOCS.map(String::from).to_vec())
    );
}

/// int-1n2931#ac2: a follow-up that touches code as well, even code its
/// task did not plan, keeps the task's review.
#[test]
fn a_follow_up_with_code_keeps_the_tasks_review() {
    let r = Repo::new("code");
    let t = done(&r);
    r.put("docs/guide.md", "Guide: sessions expire.\n");
    r.put("src/util.rs", "fn util() { log() }\n");
    r.git(&["add", "-A"]);
    let (when, lenses) = r.review(&t);
    assert_eq!(when, "task");
    assert!(lenses.iter().any(|l| l == "security"), "{lenses:?}");
}

/// int-1n2931#ac2: prose under a path a decision tags `security` keeps that
/// tag in a follow-up of its own.
#[test]
fn tagged_prose_keeps_its_own_review() {
    let r = Repo::new("tagged");
    let t = done(&r);
    r.record(&[
        "decision",
        "--title",
        "Payment docs are checked",
        "--path",
        "docs/guide.md",
        "--tag",
        "security",
    ]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "tag the guide"]);
    r.put("docs/guide.md", "Guide: refunds take a week.\n");
    r.git(&["add", "-A"]);
    let (when, lenses) = r.review(&t);
    assert_eq!(when, "task");
    assert!(lenses.iter().any(|l| l == "security"), "{lenses:?}");
}

/// int-1n2931#ac2: a task's first verify that changes only prose still
/// takes the tags of the code it planned.
#[test]
fn a_first_verify_of_prose_keeps_the_planned_tags() {
    let r = Repo::new("first");
    r.record(&[
        "decision",
        "--title",
        "Sessions expire",
        "--path",
        "src/auth.rs",
        "--tag",
        "security",
    ]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "the decision"]);
    let p = r.plan(json!({"tasks": [
        {"goal": "Expire sessions", "files": ["src/auth.rs", "docs/guide.md"]}
    ]}));
    r.put("docs/guide.md", "Guide: sessions expire.\n");
    let (when, lenses) = r.review(p["tasks"][0]["id"].as_str().unwrap());
    assert_eq!(when, "task");
    assert!(lenses.iter().any(|l| l == "security"), "{lenses:?}");
}
