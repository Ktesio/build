//! `verify --commit` holds a planned task's commit when the checks passed
//! with a tracked change in the tree that the commit would leave out, so
//! a verified commit never lacks what its checks ran on (int-fgx9yp).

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
        let dir = std::env::temp_dir().join(format!("ktesio-held-{name}-{}", std::process::id()));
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
            &format!("{cfg}\n[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"true\"]\n"),
        );
        r.put("src/a.txt", "one\n");
        r.put("docs/design.md", "a design\n");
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
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    /// Run and parse stdout as JSON, whatever the exit code.
    fn out(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
            panic!(
                "{args:?}: {}{}",
                String::from_utf8_lossy(&o.stderr),
                String::from_utf8_lossy(&o.stdout)
            )
        })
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
    fn record(&self, args: &[&str]) -> String {
        let mut a = vec!["record"];
        a.extend(args);
        a.push("--json");
        let v = self.ok(&a, "Why.");
        v["path"].as_str().unwrap().to_string()
    }
    fn plan(&self, v: Value) -> Vec<String> {
        let p = self.ok(&["plan", "--json"], &v.to_string());
        p["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect()
    }
    /// The paths HEAD's commit changed.
    fn committed(&self) -> Vec<String> {
        self.git(&["show", "--name-only", "--format=", "HEAD"])
            .lines()
            .map(str::to_string)
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn left_out(v: &Value) -> Vec<String> {
    v["left_out"]
        .as_array()
        .map(|a| a.iter().map(|p| p.as_str().unwrap().to_string()).collect())
        .unwrap_or_default()
}

fn head(r: &Repo) -> String {
    r.git(&["rev-parse", "HEAD"])
}

/// int-fgx9yp#ac1, int-fgx9yp#ac2: a check that passes only with a file outside the
/// task's `files` holds the commit; staging the file commits both, and the
/// checks that passed are not run again.
#[test]
fn a_tracked_change_left_out_holds_the_commit() {
    let r = Repo::new("held");
    r.put("src/b.txt", "one\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "b"]);
    let t = r.plan(json!({"tasks": [
        {"goal": "Change a", "files": ["src/a.txt"], "check": "grep -q two src/b.txt"}
    ]}));
    r.put("src/a.txt", "two\n");
    r.put("src/b.txt", "two\n");
    let before = head(&r);

    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(v["next"], "pause", "{v}");
    assert!(v.get("sha").is_none(), "{v}");
    assert_eq!(head(&r), before, "nothing committed");
    assert_eq!(
        r.git(&["diff", "--cached", "--name-only"]),
        "",
        "nothing staged"
    );
    assert_eq!(left_out(&v), ["src/b.txt"], "{v}");
    let failure = v["failure"].as_str().unwrap_or_default();
    assert!(failure.contains("src/b.txt"), "{v}");
    assert!(failure.contains("`git add`"), "{v}");
    assert!(failure.contains("git commit -F -"), "{v}");
    assert!(failure.contains(&format!("Ktesio-Task: {}", t[0])), "{v}");
    assert_eq!(v["outcome"], 0, "a hold is no attempt: {v}");
    assert!(r.git(&["status", "--porcelain"]).contains("src/b.txt"));

    r.git(&["add", "src/b.txt"]);
    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.committed(), ["src/a.txt", "src/b.txt"], "{v}");
    let ran = v["ran"].as_array().unwrap();
    assert!(
        !ran.is_empty() && ran.iter().all(|x| x["cached"] == true),
        "passed checks come from the cache: {v}"
    );
}

/// int-fgx9yp#ac1: a task of a later group is not running yet, so its
/// files do not excuse a hold.
#[test]
fn a_later_tasks_file_still_holds_the_commit() {
    let r = Repo::new("later");
    let t = r.plan(json!({"tasks": [
        {"goal": "Change a", "files": ["src/a.txt"]},
        {"goal": "Change the design", "files": ["./docs/design.md"], "depends": [0]}
    ]}));
    r.put("src/a.txt", "two\n");
    r.put("docs/design.md", "done early\n");
    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "pause", "{v}");
    assert!(
        v["failure"]
            .as_str()
            .unwrap_or_default()
            .contains("docs/design.md"),
        "{v}"
    );
}

/// int-fgx9yp#ac3: a commit of records alone is not held over another
/// session's tracked edit.
#[test]
fn a_records_commit_is_not_held() {
    let r = Repo::new("records");
    let t = r.plan(json!({"tasks": [
        {"goal": "Write the decision", "kind": "docs", "files": [".ktesio/decisions"], "check": "true"}
    ]}));
    r.record(&["decision", "--title", "Rows stay short"]);
    r.put("docs/design.md", "another session's\n");
    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(left_out(&v), ["docs/design.md"], "{v}");
}

/// int-fgx9yp#ac3: a new file, a record the slice did not write and a running
/// sibling's file stay out as before and do not hold the commit; nor does
/// a verify without `--commit`.
#[test]
fn other_left_out_changes_still_commit() {
    let r = Repo::new("other");
    let bare = r.record(&["decision", "--title", "Nobody's"]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "a record"]);
    // The first task runs alone; the next two run side by side.
    let t = r.plan(json!({"tasks": [
        {"goal": "Set up", "files": ["src/setup.txt"]},
        {"goal": "Change a", "files": ["src/a.txt"]},
        {"goal": "Change the design", "files": ["docs/design.md"]}
    ]}));
    r.put("src/a.txt", "two\n");
    r.put("docs/design.md", "the sibling's\n");
    r.put("docs/draft.md", "new\n");
    // Another session edits a committed record.
    let text = std::fs::read_to_string(r.root().join(&bare)).unwrap();
    r.put(
        &bare,
        &format!(
            "{text}
And more.
"
        ),
    );

    let v = r.ok(&["verify", &t[1], "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    let v = r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.committed(), ["src/a.txt"], "{v}");
    let mut want = vec![
        "docs/design.md".to_string(),
        "docs/draft.md".into(),
        bare.clone(),
    ];
    want.sort();
    assert_eq!(left_out(&v), want, "{v}");
}

/// int-fgx9yp#ac4: a fix on a done task that also edits a file outside the
/// slice's tasks is held too, and goes in once staged.
#[test]
fn a_follow_up_fix_is_held_the_same_way() {
    let r = Repo::new("follow-up");
    let t = r.plan(json!({"tasks": [{"goal": "Change a", "files": ["src/a.txt"]}]}));
    r.put("src/a.txt", "two\n");
    r.ok(&["verify", &t[0], "--commit", "--json"], "");
    let before = head(&r);

    r.put("src/a.txt", "two, reviewed\n");
    r.put("docs/design.md", "fixed alongside\n");
    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(v["next"], "pause", "{v}");
    assert_eq!(head(&r), before, "nothing committed");
    assert!(
        v["failure"]
            .as_str()
            .unwrap_or_default()
            .contains("docs/design.md"),
        "{v}"
    );

    r.git(&["add", "docs/design.md"]);
    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(r.committed(), ["docs/design.md", "src/a.txt"], "{v}");
}
