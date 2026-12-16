//! Verify never commits inside a git operation somebody has not finished:
//! a rebase, cherry-pick, revert, am or stash pop stopped on a conflict.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
    /// Where commands run: the repo, or a linked worktree of it.
    at: PathBuf,
}

impl Repo {
    /// Branches `main` and `side`, each changing `src/a.txt` its own way,
    /// with `side` two commits ahead; `main` is checked out. `init` goes to
    /// `git init`.
    fn new(name: &str, init: &[&str]) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-unfinished-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo {
            at: dir.join("repo"),
            dir,
        };
        r.git(&[&["init", "-q", "-b", "main"], init].concat());
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // The check passes whatever the files hold: conflict markers too.
        r.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [\"true\"]\n",
        );
        r.put("src/a.txt", "start\n");
        r.put("src/z.txt", "start\n");
        r.commit("start");
        r.git(&["checkout", "-qb", "side"]);
        r.put("src/a.txt", "side\n");
        r.commit("side");
        r.put("src/s.txt", "side\n");
        r.commit("more");
        r.git(&["checkout", "-q", "main"]);
        r.put("src/a.txt", "main\n");
        r.commit("main");
        r
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.at.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn try_git(&self, args: &[&str]) -> Output {
        Command::new("git")
            .args(args)
            .current_dir(&self.at)
            .env("GIT_EDITOR", "true")
            .output()
            .unwrap()
    }
    fn git(&self, args: &[&str]) -> String {
        let o = self.try_git(args);
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    /// Run a git that must stop on a conflict.
    fn stops(&self, args: &[&str]) {
        assert!(!self.try_git(args).status.success(), "git {args:?} went on");
        assert!(
            !self.git(&["ls-files", "-u"]).is_empty(),
            "git {args:?} left no conflict"
        );
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// HEAD and the index, conflict stages included.
    fn state(&self) -> (String, String) {
        (
            self.git(&["rev-parse", "HEAD"]),
            self.git(&["ls-files", "-s"]),
        )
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
            .current_dir(&self.at)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .envs(std::env::var_os("SYSTEMROOT").map(|v| ("SYSTEMROOT", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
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
    /// Verify must pause, naming each of `words`, with nothing run, no
    /// outcome stored and HEAD and the index as they were.
    fn paused(&self, args: &[&str], words: &[&str]) {
        let before = self.state();
        let o = self.run(args, "");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
        let said = format!("{args:?}: {v}{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(o.status.code(), Some(1), "{said}");
        assert_eq!((&v["pass"], &v["next"]), (&json!(false), &json!("pause")));
        assert_eq!((&v["ran"], &v["outcome"]), (&json!([]), &json!(0)));
        let why = v["failure"].as_str().unwrap();
        for w in words {
            assert!(why.contains(w), "no {w:?} in {said}");
        }
        assert_eq!(self.state(), before, "{said}");
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const VERIFY: &[&str] = &["verify", "fix a", "--json"];
const COMMIT: &[&str] = &["verify", "fix a", "--commit", "--tracked", "--json"];

/// Stops `op` on a conflict in `src/a.txt` and walks it to its end: refused
/// while unmerged, refused a commit once added, finished by `finish` (the
/// command the reply names).
fn walks(r: &Repo, name: &str, finish: &[&str]) {
    let named = format!("`git {}`", finish.join(" "));
    for args in [VERIFY, COMMIT] {
        r.paused(args, &[name, "src/a.txt", &named]);
    }
    r.put("src/a.txt", "both\n");
    // Edited but not added: still unmerged, so still the operation's.
    r.paused(COMMIT, &[name, "src/a.txt"]);
    r.git(&["add", "src/a.txt"]);
    r.paused(COMMIT, &[name, &named, "without `--commit`"]);
    let v = r.ok(VERIFY, "");
    assert_eq!(v["pass"], true, "a resolved tree is checked: {v}");
    let log = |r: &Repo| r.git(&["log", "--format=%B"]);
    r.git(finish);
    assert!(!log(r).contains("Ktesio-"), "{}", log(r));
    r.put("src/z.txt", "after\n");
    let v = r.ok(COMMIT, "");
    assert_eq!(v["sha"], r.state().0, "{v}");
}

/// int-t08761#ac5, int-t08761#ac6: a rebase stopped on a conflict, by
/// either backend, in the repo and in a linked worktree.
#[test]
fn a_stopped_rebase_gets_no_verify_commit() {
    for (n, backend) in ["--merge", "--apply"].iter().enumerate() {
        let mut r = Repo::new(&format!("rebase{n}"), &[]);
        if n == 0 {
            r.git(&["checkout", "-q", "side"]);
        } else {
            let wt = r.dir.join("linked");
            r.git(&["worktree", "add", "-q", wt.to_str().unwrap(), "side"]);
            r.at = wt;
        }
        r.stops(&["rebase", backend, "main"]);
        walks(&r, "a rebase", &["rebase", "--continue"]);
    }
}

/// int-t08761#ac5, int-t08761#ac6: the same for a cherry-pick, a revert
/// and an am.
#[test]
fn a_stopped_pick_revert_or_am_gets_no_verify_commit() {
    let r = Repo::new("pick", &[]);
    r.stops(&["cherry-pick", "side~1"]);
    walks(&r, "a cherry-pick", &["cherry-pick", "--continue"]);

    let r = Repo::new("revert", &[]);
    r.put("src/a.txt", "later\n");
    r.commit("later");
    r.stops(&["revert", "--no-edit", "HEAD~1"]);
    walks(&r, "a revert", &["revert", "--continue"]);

    let r = Repo::new("am", &[]);
    let patch = r.dir.join("patch");
    let mail = r.git(&["format-patch", "-1", "--stdout", "side~1"]);
    std::fs::write(&patch, mail + "\n\n").unwrap();
    r.stops(&["am", "-3", patch.to_str().unwrap()]);
    walks(&r, "a `git am`", &["am", "--continue"]);
}

/// int-t08761#ac5: a stash pop leaves no operation behind, only its
/// unmerged paths: once each is added, the change is the task's to commit.
#[test]
fn a_stash_pop_conflict_is_settled_first() {
    let r = Repo::new("stash", &[]);
    r.git(&["checkout", "-q", "side"]);
    r.put("src/a.txt", "stashed\n");
    r.git(&["stash", "-q"]);
    r.git(&["checkout", "-q", "main"]);
    r.stops(&["stash", "pop"]);
    for args in [VERIFY, COMMIT] {
        r.paused(args, &["git stash pop", "src/a.txt", "git add"]);
    }
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/a.txt"]);
    let v = r.ok(COMMIT, "");
    assert_eq!(v["sha"], r.state().0, "{v}");
    assert_eq!(r.git(&["show", "HEAD:src/a.txt"]), "both");
}

/// int-t08761#ac5: a path with no markers to find (deleted on one side,
/// added on both) is unmerged all the same, and a planned task paused over
/// it has no attempt counted.
#[test]
fn a_conflict_without_markers_counts() {
    let r = Repo::new("sides", &[]);
    r.git(&["checkout", "-q", "side"]);
    r.git(&["rm", "-q", "src/z.txt"]);
    r.put("src/new.txt", "side\n");
    r.commit("drop z, add new");
    r.git(&["checkout", "-q", "main"]);
    r.put("src/z.txt", "main\n");
    r.put("src/new.txt", "main\n");
    r.commit("change z, add new");
    let p = r.ok(
        &["plan", "--json"],
        &json!({"tasks": [{"goal": "Change z", "files": ["src/z.txt"]}]}).to_string(),
    );
    let t = p["tasks"][0]["id"].as_str().unwrap();
    r.stops(&["cherry-pick", "side"]);
    let status = r.git(&["status", "--porcelain"]);
    assert!(
        status.contains("UD src/z.txt") && status.contains("AA src/new.txt"),
        "{status}"
    );
    r.paused(
        &["verify", t, "--commit", "--json"],
        &["a cherry-pick", "src/z.txt", "src/new.txt"],
    );
}

/// int-t08761#ac6: a rebase stopped with no commit of its own pending (an
/// `exec` that failed here) takes a commit, as git means it to.
#[test]
fn a_rebase_stopped_between_commits_takes_one() {
    let r = Repo::new("between", &[]);
    r.git(&["checkout", "-q", "side"]);
    let o = r.try_git(&["rebase", "-x", "false", "HEAD~1"]);
    assert!(!o.status.success(), "the exec stops it");
    r.put("src/z.txt", "between\n");
    let v = r.ok(COMMIT, "");
    assert_eq!(v["sha"], r.state().0, "{v}");
    r.git(&["rebase", "--continue"]);
}

/// int-t08761#ac6: a repo whose refs are in a reftable keeps the picked
/// commit there, not in a file. Skipped where git has no reftable.
#[test]
fn a_reftable_repo_names_its_cherry_pick() {
    let dir = std::env::temp_dir().join(format!("ktesio-unfinished-probe-{}", std::process::id()));
    let probe = Repo {
        at: dir.clone(),
        dir,
    };
    let o = Command::new("git")
        .args(["init", "-q", "--ref-format=reftable"])
        .arg(&probe.at)
        .output()
        .unwrap();
    if !o.status.success() {
        return;
    }
    let r = Repo::new("reftable", &["--ref-format=reftable"]);
    r.stops(&["cherry-pick", "side~1"]);
    walks(&r, "a cherry-pick", &["cherry-pick", "--continue"]);
}
