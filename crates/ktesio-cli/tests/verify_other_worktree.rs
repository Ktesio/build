//! A slice built in one worktree, its review fixes verified from another:
//! `verify` takes a task the branch's commits name though this checkout
//! never planned it (#272). Cites int-4scabw.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo on `main` with one commit, Ktesio Build initialised and
    /// one intent recorded.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-verify-elsewhere-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        let root = r.root();
        r.git(&root, &["init", "-q", "-b", "main"]);
        r.git(&root, &["config", "user.email", "t@example.com"]);
        r.git(&root, &["config", "user.name", "T"]);
        r.ok(&root, &["init", "--host", "claude", "--json"], "");
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.txt", "one\n");
        r.git(&root, &["add", "-A"]);
        r.git(&root, &["commit", "-qm", "start"]);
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
    fn git(&self, at: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(at)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn run(&self, at: &Path, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(at)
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
    fn ok(&self, at: &Path, args: &[&str], stdin: &str) -> Value {
        let o = self.run(at, args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A slice of two tasks built on branch `feat` in the first worktree: its
/// id, intent, task ids and each verify's lenses. `extra` goes on the
/// `record intent` line (a tracker `--ref`).
fn build(r: &Repo, extra: &[&str]) -> (String, String, Vec<String>, Vec<Value>) {
    let root = r.root();
    let mut args = vec!["record", "intent", "--title", "Show a greeting", "--json"];
    args.extend(extra);
    let rec = r.ok(&root, &args, "The app greets people.\n");
    let intent = rec["id"].as_str().unwrap().to_string();
    r.git(&root, &["add", "-A"]);
    r.git(&root, &["commit", "-qm", "intent"]);
    r.git(&root, &["switch", "-q", "-c", "feat"]);
    let p = r.ok(
        &root,
        &["plan", "--json"],
        &json!({"intent": intent, "tasks": [
            {"goal": "Change a", "files": ["src/a.txt"], "check": "true"},
            {"goal": "Add the greeting screen", "files": ["src/App.tsx"], "check": "true"}
        ]})
        .to_string(),
    );
    let slice = p["slice"].as_str().unwrap().to_string();
    let tasks: Vec<String> = p["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect();
    let mut reviews = Vec::new();
    for (t, (file, text)) in tasks.iter().zip([
        ("src/a.txt", "two\n"),
        ("src/App.tsx", "export const Hi = () => \"Hello\";\n"),
    ]) {
        r.put(file, text);
        let v = r.ok(&root, &["verify", t, "--commit", "--json"], "");
        assert_eq!(v["next"], "done", "{v}");
        reviews.push(v["review"]["lenses"].clone());
    }
    (slice, intent, tasks, reviews)
}

/// Run state rows of the checkout at `at`: its tasks and outcomes.
fn state(at: &Path) -> (Vec<(String, String, i64)>, i64) {
    let c = ktesio_store::rusqlite::Connection::open(at.join(".ktesio/cache/index.db")).unwrap();
    let mut q = c
        .prepare("SELECT id, status, attempts FROM tasks ORDER BY id")
        .unwrap();
    let tasks = q
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let n = c
        .query_row("SELECT count(*) FROM outcomes", [], |r| r.get(0))
        .unwrap();
    (tasks, n)
}

/// The branch `feat` checked out in a second worktree, `review`, with the
/// first one moved back to `main`.
fn second_worktree(r: &Repo) -> PathBuf {
    let root = r.root();
    r.git(&root, &["switch", "-q", "main"]);
    let wt = r.dir.join("review");
    r.git(
        &root,
        &["worktree", "add", "-q", wt.to_str().unwrap(), "feat"],
    );
    wt
}

/// int-4scabw#ac1, int-4scabw#ac2, int-4scabw#ac3: in a worktree that
/// never planned the slice, verify on the task `status` names commits the
/// fix as a follow-up with the task's trailers, scoped to the files the
/// slice's commits changed, and the planning checkout's run state is left
/// as it was.
#[test]
fn a_review_fix_is_verified_in_another_worktree() {
    let r = Repo::new("follow-up");
    let root = r.root();
    r.put("notes.txt", "keep\n");
    r.git(&root, &["add", "-A"]);
    r.git(&root, &["commit", "-qm", "notes"]);
    let (slice, intent, tasks, _) = build(&r, &[]);
    let wt = second_worktree(&r);
    let before = state(&root);

    let s = r.ok(&wt, &["status", "--json"], "");
    let last = s["review"]["tasks"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last, json!(tasks[1]), "{s}");
    let last = last.as_str().unwrap();

    // A fix to a file the slice changed, and an edit that is not the
    // slice's: only the first goes in.
    std::fs::write(wt.join("src/a.txt"), "three\n").unwrap();
    std::fs::write(wt.join("notes.txt"), "someone else's\n").unwrap();
    let v = r.ok(&wt, &["verify", last, "--commit", "--json"], "");
    assert_eq!(
        (&v["pass"], &v["next"]),
        (&json!(true), &json!("done")),
        "{v}"
    );
    let flags = v["flags"].to_string();
    assert!(flags.contains("follow-up fix on a done task"), "{v}");
    assert!(flags.contains("not in this checkout's run state"), "{v}");
    assert_eq!(v["left_out"], json!(["notes.txt"]), "{v}");

    let files = r.git(&wt, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.trim(), "src/a.txt");
    let msg = r.git(&wt, &["log", "-1", "--format=%B"]);
    for want in [
        format!("Ktesio-Task: {last}"),
        format!("Ktesio-Slice: {slice}"),
        format!("Ktesio-Intent: {intent}"),
        format!("Follow-up to {last}"),
        "Add the greeting screen".to_string(),
    ] {
        assert!(msg.contains(&want), "{want}: {msg}");
    }
    // Nothing of the planning checkout's run state moved.
    assert_eq!(state(&root), before);
    // Nor is anything planned or counted here.
    assert_eq!(state(&wt), (Vec::new(), 0));
}

/// int-4scabw#ac4: a task the branch's own commits don't name is still
/// unknown: another id, or one whose commits are already on `main`.
#[test]
fn only_the_branch_own_tasks_are_taken() {
    let r = Repo::new("near-miss");
    let root = r.root();
    let (_, _, tasks, _) = build(&r, &[]);
    let wt = second_worktree(&r);
    std::fs::write(wt.join("src/a.txt"), "three\n").unwrap();
    let o = r.run(&wt, &["verify", "tsk-zzzzzz", "--commit", "--json"], "");
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("unknown task tsk-zzzzzz"), "{err}");

    // Merged to main, the slice is no branch's review any more.
    r.git(&root, &["merge", "-q", "--ff-only", "feat"]);
    let other = r.dir.join("other");
    r.git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "other",
            other.to_str().unwrap(),
            "main",
        ],
    );
    std::fs::write(other.join("src/a.txt"), "four\n").unwrap();
    let o = r.run(&other, &["verify", &tasks[0], "--commit", "--json"], "");
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains(&format!("unknown task {}", tasks[0])), "{err}");
}
