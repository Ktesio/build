//! A slice built in one worktree, reviewed from another: the slice, its
//! tasks and the review lenses verify chose are read from the branch's
//! commit trailers, since run state stays in the planning checkout's cache.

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
            "ktesio-branch-review-{name}-{}",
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
    /// The trailers of the commit at `rev`, as git parses them.
    fn trailers(&self, rev: &str) -> Vec<String> {
        self.git(
            &self.root(),
            &["log", "-1", "--format=%(trailers:only,unfold)", rev],
        )
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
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

/// int-5fdy3m#ac1: each task's commit names the lenses its verify gave,
/// after the slice's own trailers.
#[test]
fn each_commit_names_its_lenses() {
    let r = Repo::new("trailer");
    let (slice, _, tasks, reviews) = build(&r, &[]);
    let lenses = |v: &Value| -> String {
        v.as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap())
            .collect::<Vec<_>>()
            .join(", ")
    };
    assert_eq!(lenses(&reviews[0]), "correctness, adversarial, consistency");
    assert!(lenses(&reviews[1]).contains("ux"), "{}", reviews[1]);
    for (rev, i) in [("HEAD~1", 0), ("HEAD", 1)] {
        let t = r.trailers(rev);
        let at = |p: &str| t.iter().position(|l| l.starts_with(p));
        assert!(
            t.contains(&format!("Ktesio-Review: {}", lenses(&reviews[i]))),
            "{t:?}"
        );
        assert!(t.contains(&format!("Ktesio-Task: {}", tasks[i])), "{t:?}");
        assert!(t.contains(&format!("Ktesio-Slice: {slice}")), "{t:?}");
        assert!(at("Ktesio-Slice:") < at("Ktesio-Review:"), "{t:?}");
    }
}

/// int-5fdy3m#ac2, int-5fdy3m#ac3: a second worktree of the branch, with
/// no run state of its own, sees the slice, its intent, its tasks and the
/// lenses of all of them; the default branch shows no review.
#[test]
fn a_second_worktree_sees_the_slice_and_its_lenses() {
    let r = Repo::new("worktree");
    let (slice, intent, tasks, _) = build(&r, &[]);
    let root = r.root();
    // Leave the branch, so the review worktree can check it out.
    r.git(&root, &["switch", "-q", "main"]);
    let wt = r.dir.join("review");
    r.git(
        &root,
        &["worktree", "add", "-q", wt.to_str().unwrap(), "feat"],
    );
    assert!(!wt.join(".ktesio/cache").exists(), "no run state there");

    let s = r.ok(&wt, &["status", "--json"], "");
    assert_eq!(s["review"]["slice"], slice.as_str(), "{s}");
    assert_eq!(s["review"]["intent"], intent.as_str(), "{s}");
    assert_eq!(s["review"]["tasks"], json!(tasks), "{s}");
    assert_eq!(
        s["review"]["lenses"],
        json!(["correctness", "adversarial", "ux", "copy", "consistency"]),
        "{s}"
    );

    // The default branch has nothing to review.
    let s = r.ok(&root, &["status", "--json"], "");
    assert!(s.get("review").is_none(), "{s}");

    // `run` there names the slice's tasks and lenses instead of "no tasks".
    let o = r.run(&wt, &["run", &slice, "--dry-run", "--json"], "");
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr).into_owned() + &String::from_utf8_lossy(&o.stdout);
    for want in [
        format!("slice {slice} has no tasks in this checkout's run state"),
        format!("2 of its task(s) committed ({}, {})", tasks[0], tasks[1]),
        "review lenses: correctness, adversarial, ux, copy, consistency".to_string(),
    ] {
        assert!(err.contains(&want), "{want}: {err}");
    }
}

/// int-5fdy3m#ac2: a tracker line with no colon (`Refs ABC-12`) in the
/// trailer block, which git then reads as no trailers at all, still leaves
/// the branch's slice and lenses readable.
#[test]
fn a_tracker_line_keeps_the_review() {
    let r = Repo::new("tracker");
    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[trackers]\ntrailers = true\n",
    );
    let (slice, intent, tasks, _) = build(&r, &["--ref", "ABC-12"]);
    let body = r.git(&r.root(), &["log", "-1", "--format=%B"]);
    assert!(body.contains("\nRefs ABC-12\n"), "{body}");
    assert!(
        r.trailers("HEAD").is_empty(),
        "git reads no trailers: {body}"
    );
    let s = r.ok(&r.root(), &["status", "--json"], "");
    assert_eq!(s["review"]["slice"], slice.as_str(), "{s}");
    assert_eq!(s["review"]["intent"], intent.as_str(), "{s}");
    assert_eq!(s["review"]["tasks"], json!(tasks), "{s}");
    assert_eq!(
        s["review"]["lenses"],
        json!(["correctness", "adversarial", "ux", "copy", "consistency"]),
        "{s}"
    );
}

/// int-5fdy3m#ac2: the default branch is found as `origin/HEAD` in a clone
/// (its refs packed), HEAD may be detached, and a repo with none of the
/// default-branch refs gives no `review` rather than every slice ever made.
#[test]
fn the_default_branch_decides_what_counts() {
    let r = Repo::new("bases");
    let (slice, _, tasks, _) = build(&r, &[]);
    let root = r.root();
    let review = |at: &Path| r.ok(at, &["status", "--json"], "")["review"].clone();

    // A clone on the branch, with no local main: origin/HEAD is the base.
    let clone = r.dir.join("clone");
    // The remote's HEAD is its default branch, as on a forge.
    r.git(&root, &["switch", "-q", "main"]);
    r.git(&r.dir, &["clone", "-q", root.to_str().unwrap(), "clone"]);
    r.git(&clone, &["switch", "-q", "feat"]);
    r.git(&clone, &["branch", "-q", "-D", "main"]);
    let v = review(&clone);
    assert_eq!(v["slice"], slice.as_str(), "{v}");
    assert_eq!(v["tasks"], json!(tasks), "{v}");

    // A detached HEAD at the branch's tip.
    r.git(&root, &["switch", "-q", "--detach", "feat"]);
    assert_eq!(review(&root)["slice"], slice.as_str());

    // The default branch named otherwise: nothing to tell it by.
    r.git(&root, &["switch", "-q", "feat"]);
    r.git(&root, &["branch", "-m", "main", "trunk"]);
    let v = review(&root);
    assert!(v.is_null(), "{v}");
}
