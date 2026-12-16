//! A planned task's commit holds only the paths verify took as its own:
//! what a sibling task stages, before verify or while its checks run, stays
//! staged and out of the commit (#266).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str, check: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-staged-{name}-{}", std::process::id()));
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
            &format!("{cfg}\n[index]\nmodel = \"off\"\n\n[verify]\ncommands = [{check:?}]\n"),
        );
        r.put("src/a.txt", "one\n");
        r.put("src/b.txt", "bee\n");
        r.put("src/gone.txt", "gone\n");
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

/// A setup task, then A over `src/a.txt` and `src/kept.txt` and B over
/// `src/b.txt` and `src/new.txt`, side by side in one group.
fn side_by_side(r: &Repo) -> (String, String) {
    let t = r.plan(json!({"tasks": [
        {"goal": "Set up", "files": ["src/setup.txt"]},
        {"goal": "Change a", "files": ["src/a.txt", "src/kept.txt"], "depends": [0]},
        {"goal": "Change b", "files": ["src/b.txt", "src/new.txt"], "depends": [0]}
    ]}));
    (t[1].clone(), t[2].clone())
}

/// The paths the index holds that HEAD does not.
fn staged(r: &Repo) -> Vec<String> {
    r.git(&["diff", "--cached", "--name-only"])
        .lines()
        .map(str::to_string)
        .collect()
}

/// int-nw3fv5#ac1: the sibling writes and stages its new file while A's
/// checks run (the check itself does it here). A's commit, under a message
/// of its own, holds A's change and its rename, the old name's deletion
/// too, only; the sibling's file stays staged, is named in `left_out` and
/// flagged, and B's verify commits it.
#[test]
fn a_change_staged_while_the_checks_run_stays_out() {
    let r = Repo::new("during", "echo new > src/new.txt && git add src/new.txt");
    let (a, b) = side_by_side(&r);
    r.put("src/a.txt", "two\n");
    r.git(&["mv", "src/gone.txt", "src/kept.txt"]);
    let v = r.ok(
        &[
            "verify",
            &a,
            "--commit",
            "-m",
            "Change a\n\nCo-Authored-By: T <t@example.com>",
            "--json",
        ],
        "",
    );
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(
        r.git(&["show", "--name-status", "--no-renames", "--format=", "HEAD"]),
        "M\tsrc/a.txt\nD\tsrc/gone.txt\nA\tsrc/kept.txt\n",
        "{v}"
    );
    assert_eq!(staged(&r), ["src/new.txt"], "{v}");
    assert!(left_out(&v).contains(&"src/new.txt".to_string()), "{v}");
    assert!(
        v["flags"]
            .to_string()
            .contains("staged while the checks ran"),
        "{v}"
    );
    let msg = r.git(&["log", "-1", "--format=%B"]);
    assert!(
        msg.starts_with("Change a\n\nCo-Authored-By: T <t@example.com>\nKtesio-Task: "),
        "{msg}"
    );
    let left: Vec<_> = std::fs::read_dir(r.root().join(".git"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("KTESIO_"))
        .collect();
    assert!(left.is_empty(), "the message file is removed: {left:?}");

    // The sibling's verify commits its own file.
    r.put("src/b.txt", "bee two\n");
    let v = r.ok(&["verify", &b, "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/b.txt", "src/new.txt"], "{v}");
    assert!(staged(&r).is_empty(), "{v}");
}

/// int-nw3fv5#ac2: the sibling staged its file before A's verify started.
/// It is the sibling's, as its `files` say: A leaves it staged and names
/// it, and B's verify commits it.
#[test]
fn a_siblings_staged_file_is_the_siblings() {
    let r = Repo::new("before", "true");
    let (a, b) = side_by_side(&r);
    r.put("src/a.txt", "two\n");
    r.put("src/b.txt", "bee two\n");
    r.git(&["add", "src/b.txt"]);
    let v = r.ok(&["verify", &a, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.committed(), ["src/a.txt"], "{v}");
    assert_eq!(left_out(&v), ["src/b.txt"], "{v}");
    assert_eq!(staged(&r), ["src/b.txt"], "{v}");

    let v = r.ok(&["verify", &b, "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/b.txt"], "{v}");
}

/// int-nw3fv5#ac3: a file staged by hand that no sibling names is still
/// the task's (dec-jknh7p), and goes in with its own change.
#[test]
fn a_file_staged_by_hand_still_goes_in() {
    let r = Repo::new("hand", "true");
    let (a, _) = side_by_side(&r);
    r.put("src/a.txt", "two\n");
    r.put("src/a_test.txt", "test\n");
    r.git(&["add", "src/a_test.txt"]);
    let v = r.ok(&["verify", &a, "--commit", "--json"], "");
    assert_eq!(r.committed(), ["src/a.txt", "src/a_test.txt"], "{v}");
    assert!(left_out(&v).is_empty(), "{v}");
    assert!(staged(&r).is_empty(), "{v}");
}

/// int-nw3fv5#ac1: a path under the task's own `files` staged while its
/// checks run is still its own, a path staged by hand before it started
/// too, though a sibling's `files` are `**`, which names no file; another
/// path staged meanwhile stays staged.
#[test]
fn the_tasks_own_paths_staged_late_go_in() {
    let r = Repo::new(
        "scope",
        "echo late > src/a/late.txt && echo o > src/other.txt && git add src/a/late.txt src/other.txt",
    );
    let t = r.plan(json!({"tasks": [
        {"goal": "Set up", "files": ["src/setup.txt"]},
        {"goal": "Change a", "files": ["src/a/"], "depends": [0]},
        {"goal": "Change all", "files": ["**"], "depends": [0]}
    ]}));
    r.put("src/a/one.txt", "one\n");
    r.put("src/a_test.txt", "test\n");
    r.git(&["add", "src/a_test.txt"]);
    let v = r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(
        r.committed(),
        ["src/a/late.txt", "src/a/one.txt", "src/a_test.txt"],
        "{v}"
    );
    assert_eq!(staged(&r), ["src/other.txt"], "{v}");
}

/// int-t08761#ac6: a stopped cherry-pick's commit is its own, so a task
/// gets none inside it. Ended with `--quit`, the changes it left are the
/// task's to commit like any other, and what it staged stays staged.
#[test]
fn a_stopped_cherry_pick_is_not_the_tasks_to_commit() {
    let r = Repo::new("pick", "true");
    let (a, _) = side_by_side(&r);
    r.git(&["checkout", "-qb", "side"]);
    r.put("src/a.txt", "side\n");
    r.put("src/new.txt", "picked\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "side"]);
    let pick = r.git(&["rev-parse", "HEAD"]);
    r.git(&["checkout", "-q", "-"]);
    r.put("src/a.txt", "main\n");
    r.git(&["commit", "-qam", "main"]);
    let o = Command::new("git")
        .args(["cherry-pick", pick.trim()])
        .current_dir(r.root())
        .output()
        .unwrap();
    assert!(!o.status.success(), "the pick stops on a.txt");
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/a.txt"]);
    let o = r.run(&["verify", &a, "--commit", "--json"], "");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!((&v["pass"], &v["next"]), (&json!(false), &json!("pause")));
    assert_eq!(r.git(&["log", "-1", "--format=%s"]).trim(), "main", "{v}");
    r.git(&["cherry-pick", "--quit"]);
    let v = r.ok(&["verify", &a, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.committed(), ["src/a.txt"], "{v}");
    assert_eq!(staged(&r), ["src/new.txt"], "{v}");
}
