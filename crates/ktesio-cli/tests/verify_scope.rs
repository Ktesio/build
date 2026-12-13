//! What a planned task's commit holds when other tasks or sessions share
//! the checkout: the task's own files and its slice's records, nothing else.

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
        let dir = std::env::temp_dir().join(format!("ktesio-scope-{name}-{}", std::process::id()));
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

/// int-x69hgp#ac1, int-x69hgp#ac2: two tasks run in one checkout while
/// another session works in it too. The task verified first commits its own
/// file and its slice's records; its sibling's edit, the other session's
/// files and records, and a file nobody planned stay out and are named.
/// int-fgx9yp#ac3: none of them is a tracked edit outside the slice, which
/// would hold the commit.
#[test]
fn a_task_commits_only_its_own_changes() {
    let r = Repo::new("own");
    let ours = r.ok(
        &["record", "intent", "--title", "Two letters", "--json"],
        "ac1: a and b change.",
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let theirs = r.ok(
        &["record", "intent", "--title", "A design", "--json"],
        "ac1: the design reads well.",
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "intents"]);
    let t = r.plan(json!({"intent": ours, "tasks": [
        {"goal": "Change a", "files": ["src/a.txt"]},
        {"goal": "Add b", "files": ["src/b.txt"]}
    ]}));

    // This task's work, and the records its slice wrote.
    r.put("src/a.txt", "two\n");
    let linked = r.record(&[
        "decision",
        "--title",
        "a holds two",
        "--link",
        &format!("implements:{ours}"),
    ]);
    let about = r.record(&["lesson", "--title", "a is short", "--path", "src/a.txt"]);
    // The sibling task, still running.
    r.put("src/b.txt", "b\n");
    // Another session: a new file, its own records.
    r.put("docs/draft.md", "new\n");
    let other = r.record(&[
        "decision",
        "--title",
        "Designs are short",
        "--link",
        &format!("implements:{theirs}"),
        "--path",
        "docs",
        // A folder that holds this task's file does not make it this slice's.
        "--path",
        "src",
    ]);
    let bare = r.record(&["decision", "--title", "Nobody's"]);
    // A file this task needed but did not name.
    r.put("src/a_test.txt", "test\n");

    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    let mut want = vec!["src/a.txt".to_string(), linked.clone(), about.clone()];
    want.sort();
    let mut got = r.committed();
    got.sort();
    assert_eq!(got, want, "{v}");
    let mut out = vec![
        "docs/draft.md".to_string(),
        "src/a_test.txt".into(),
        "src/b.txt".into(),
        other.clone(),
        bare.clone(),
    ];
    out.sort();
    assert_eq!(left_out(&v), out, "{v}");
    let flags = v["flags"].to_string();
    assert!(
        flags.contains("src/a_test.txt") && flags.contains("git add"),
        "the reply says how to include one: {flags}"
    );

    // The file the task needed goes in once it is staged, as a follow-up;
    // the running sibling's file still does not.
    r.git(&["add", "src/a_test.txt"]);
    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/a_test.txt"], "{v}");

    // The sibling commits its own file and nothing else.
    let v = r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/b.txt"], "{v}");
    let status = r.git(&["status", "--porcelain"]);
    for p in ["docs/draft.md", &other, &bare] {
        assert!(
            status.contains(p),
            "{p} is still the other session's: {status}"
        );
    }
}

/// int-x69hgp#ac3: a task whose changes are all outside its files fails and
/// says so; a task with no files, free text and a done task's slice review
/// fixes commit as before.
#[test]
fn unnamed_changes_fail_or_commit_as_before() {
    let r = Repo::new("unnamed");
    let t = r.plan(json!({"tasks": [
        {"goal": "Change c", "files": ["src/c.txt"]},
        {"goal": "Change a", "files": ["src/a.txt"]}
    ]}));
    r.put("docs/design.md", "changed instead\n");
    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    let failure = v["failure"].as_str().unwrap_or_default();
    assert!(
        failure.contains("no changes")
            && failure.contains("docs/design.md")
            && failure.contains("git add"),
        "{v}"
    );
    assert_eq!(r.git(&["log", "--oneline"]).lines().count(), 1);
    // int-fgx9yp#ac1: left in the tree, it would hold the commits below.
    r.git(&["checkout", "docs/design.md"]);

    // Both tasks done; a review fix to the first task's file goes in on the
    // last task, as the slice's.
    r.put("src/c.txt", "c\n");
    r.ok(&["verify", &t[0], "--commit", "--json"], "");
    r.put("src/a.txt", "a\n");
    r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/a.txt"]);
    r.put("src/c.txt", "c, reviewed\n");
    let v = r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/c.txt"], "{v}");

    // A task that names no files commits every change, as before.
    let t = r.plan(json!({"tasks": [{"goal": "Tidy up"}]}));
    r.put("docs/design.md", "changed instead\n");
    r.put("src/a.txt", "tidy\n");
    r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(r.committed(), ["docs/design.md", "src/a.txt"]);

    // So does free text with only tracked changes.
    r.put("src/a.txt", "free\n");
    r.put("docs/design.md", "free\n");
    let v = r.ok(&["verify", "Edit two files", "--commit", "--json"], "");
    assert_eq!(r.committed(), ["docs/design.md", "src/a.txt"], "{v}");
    assert!(v.get("left_out").is_none(), "{v}");
}

/// int-x69hgp#ac1: a task's own deletions go in, staged or not, and a
/// commit that fails leaves nothing staged for the next task to claim.
#[test]
fn deletions_go_in_and_a_failed_commit_unstages() {
    let r = Repo::new("deletions");
    r.put("src/old.txt", "old\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "old"]);
    // int-fgx9yp#ac3: the first task runs alone; the next two side by
    // side, so the sibling's tracked edit does not hold this commit.
    let t = r.plan(json!({"tasks": [
        {"goal": "Set up", "files": ["src/setup.txt"]},
        {"goal": "Drop two files", "files": ["src/a.txt", "src/old.txt"]},
        {"goal": "Change the design", "files": ["docs/design.md"]}
    ]}));
    std::fs::remove_file(r.root().join("src/a.txt")).unwrap();
    r.git(&["rm", "-q", "src/old.txt"]);
    r.put("docs/design.md", "the sibling's\n");

    // A hook that refuses the commit: nothing stays staged.
    let hook = r.root().join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let o = r.run(&["verify", &t[1], "--commit", "--json"], "");
    assert!(!o.status.success());
    assert_eq!(
        r.git(&["diff", "--cached", "--name-only"]),
        "src/old.txt\n",
        "the index is as it was"
    );
    std::fs::remove_file(&hook).unwrap();

    let v = r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/a.txt", "src/old.txt"], "{v}");
    assert_eq!(left_out(&v), ["docs/design.md"], "{v}");
}
