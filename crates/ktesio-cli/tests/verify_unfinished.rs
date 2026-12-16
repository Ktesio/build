//! Verify never commits inside a git operation somebody has not finished:
//! a rebase, cherry-pick, revert, am or stash pop stopped on a conflict.
//! The way out it names works, and `ktb run` pays for no agent meanwhile.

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
            // Not the machine's git settings: signing, hooks, rerere.
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-config"))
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

/// int-t08761#ac5, int-t08761#ac6: the same for a cherry-pick and an am.
#[test]
fn a_stopped_pick_or_am_gets_no_verify_commit() {
    let r = Repo::new("pick", &[]);
    r.stops(&["cherry-pick", "side~1"]);
    walks(&r, "a cherry-pick", &["cherry-pick", "--continue"]);

    let r = Repo::new("am", &[]);
    let patch = r.dir.join("patch");
    let mail = r.git(&["format-patch", "-1", "--stdout", "side~1"]);
    std::fs::write(&patch, mail + "\n\n").unwrap();
    r.stops(&["am", "-3", patch.to_str().unwrap()]);
    walks(&r, "a `git am`", &["am", "--continue"]);
}

/// int-t08761#ac5, int-t08761#ac6: a revert keeps nobody's author, so it is
/// refused while a path is unmerged and, of several, while one is still to
/// do: the last one's changes are the next commit's.
#[test]
fn a_stopped_revert_is_committed_once_resolved() {
    let r = Repo::new("revert", &[]);
    r.put("src/a.txt", "later\n");
    r.commit("later");
    r.stops(&["revert", "--no-edit", "HEAD~1"]);
    for args in [VERIFY, COMMIT] {
        r.paused(args, &["a revert", "src/a.txt", "git add"]);
    }
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/a.txt"]);
    let v = r.ok(COMMIT, "");
    assert_eq!(v["sha"], r.state().0, "{v}");
    assert!(r.git(&["status"]).contains("nothing to commit"));

    let r = Repo::new("reverts", &[]);
    r.put("src/z.txt", "later\n");
    r.commit("later z");
    r.put("src/a.txt", "later\n");
    r.commit("later a");
    r.stops(&["revert", "--no-edit", "HEAD~2", "HEAD~1"]);
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/a.txt"]);
    r.paused(COMMIT, &["a revert", "later z", "`git revert --continue`"]);
    r.git(&["revert", "--continue"]);
    assert_eq!(r.git(&["show", "HEAD:src/z.txt"]), "start");
}

/// int-t08761#ac6: `git revert --no-commit` stops on nothing and leaves its
/// commit to the caller, as does one dropped from the tree by hand.
#[test]
fn a_clean_revert_left_uncommitted_is_verifys_to_commit() {
    let r = Repo::new("clean-revert", &[]);
    r.put("src/z.txt", "later\n");
    r.commit("later");
    r.git(&["revert", "--no-commit", "HEAD"]);
    assert!(r.at.join(".git/REVERT_HEAD").exists());
    let v = r.ok(COMMIT, "");
    assert_eq!(v["sha"], r.state().0, "{v}");
    assert_eq!(r.git(&["show", "HEAD:src/z.txt"]), "start");

    r.git(&["revert", "--no-commit", "HEAD", "HEAD~1"]);
    r.git(&["restore", "--staged", "--worktree", "."]);
    assert!(r.at.join(".git/REVERT_HEAD").exists());
    r.put("src/a.txt", "other\n");
    let v = r.ok(COMMIT, "");
    assert_eq!(v["sha"], r.state().0, "{v}");
}

/// int-t08761#ac20: `--quit` also drops the picks not made yet, so the
/// advice names them and the command that makes them after.
#[test]
fn the_advice_names_the_picks_quit_drops() {
    let r = Repo::new("rest", &[]);
    r.git(&["checkout", "-q", "side"]);
    r.put("src/p.txt", "p\n");
    r.commit("add p");
    r.git(&["checkout", "-q", "main"]);
    let t = plans_a(&r);
    let task = ["verify", t.as_str(), "--commit", "--json"];
    r.stops(&["cherry-pick", "side~2", "side~1", "side"]);
    r.paused(&task, &["2 commit(s) not picked yet", "more", "add p"]);
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/a.txt"]);
    r.paused(COMMIT, &["2 commit(s) not picked yet", "add p"]);
    let v: Value = serde_json::from_slice(&r.run(&task, "").stdout).unwrap();
    let why = v["failure"].as_str().unwrap().to_string();
    assert_eq!(takes_the_advice(&r, &task), "git cherry-pick --quit");
    assert_eq!(r.ok(&task, "")["next"], "done");
    let again = why
        .split('`')
        .find(|c| c.starts_with("git cherry-pick ") && !c.contains(" --"))
        .unwrap_or_else(|| panic!("no way to the rest in {why}"));
    r.git(&again.split(' ').skip(1).collect::<Vec<_>>());
    assert!(r.at.join("src/s.txt").exists() && r.at.join("src/p.txt").exists());
}

/// int-t08761#ac6, int-t08761#ac13: `--no-commit` over several commits puts
/// them all in one, and `--continue` can't go on from a conflict there. Git
/// keeps no `CHERRY_PICK_HEAD` for it, so the list says what is missing. The
/// commands named bring in the rest and end in verify's commit.
#[test]
fn a_pick_of_several_without_commits_is_not_cut_short() {
    let r = Repo::new("no-commit", &[]);
    r.git(&["checkout", "-q", "side"]);
    r.put("src/p.txt", "p\n");
    r.commit("add p");
    r.git(&["checkout", "-q", "main"]);
    let t = plans_a(&r);
    let task = ["verify", t.as_str(), "--commit", "--json"];
    for args in [COMMIT, &task] {
        r.stops(&["cherry-pick", "-n", "side~2", "side~1", "side"]);
        r.paused(args, &["a cherry-pick", "src/a.txt", "more", "add p"]);
        r.put("src/a.txt", "both\n");
        r.git(&["add", "src/a.txt"]);
        r.paused(args, &["2 commit(s) not picked yet", "more", "add p"]);
        let v: Value = serde_json::from_slice(&r.run(args, "").stdout).unwrap();
        let why = v["failure"].as_str().unwrap().to_string();
        assert!(!why.contains("--continue"), "{why}");
        assert_eq!(takes_the_advice(&r, args), "git cherry-pick --quit");
        let rest = why
            .split('`')
            .find(|c| c.starts_with("git cherry-pick --no-commit "))
            .unwrap_or_else(|| panic!("no way to the rest in {why}"));
        r.git(&rest.split(' ').skip(1).collect::<Vec<_>>());
        let v = r.ok(args, "");
        assert_eq!(v["sha"], r.state().0, "{v}");
        assert_eq!(r.git(&["show", "HEAD:src/a.txt"]), "both");
        assert_eq!(r.git(&["show", "HEAD:src/p.txt"]), "p");
        if args == COMMIT {
            r.git(&["reset", "-q", "--hard", "HEAD~1"]);
        }
    }

    // The last one's conflict leaves nothing out.
    let r = Repo::new("no-commit-last", &[]);
    r.stops(&["cherry-pick", "-n", "side", "side~1"]);
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/a.txt"]);
    let v = r.ok(COMMIT, "");
    assert_eq!(r.git(&["show", "HEAD:src/s.txt"]), "side", "{v}");
}

/// int-t08761#ac6, int-t08761#ac20: a list left by a pick or revert whose
/// stopped commit was made by hand is not a later single one's: a revert
/// beside left picks is verify's, and what a pick's `--quit` drops is named
/// with the command its own lines say.
#[test]
fn a_list_left_behind_keeps_its_own_verb() {
    let r = Repo::new("left-picks", &[]);
    r.put("src/z.txt", "later\n");
    r.commit("later z");
    r.stops(&["cherry-pick", "side~1", "side"]);
    r.put("src/a.txt", "both\n");
    r.commit("by hand");
    r.git(&["revert", "-n", "HEAD~1"]);
    let v = r.ok(COMMIT, "");
    assert_eq!(v["sha"], r.state().0, "{v}");
    r.git(&["cherry-pick", "--continue"]);
    assert_eq!(r.git(&["show", "HEAD:src/s.txt"]), "side");
    assert_eq!(r.git(&["show", "HEAD:src/z.txt"]), "start");

    let r = Repo::new("left-reverts", &[]);
    r.put("src/z.txt", "later\n");
    r.commit("later z");
    r.put("src/a.txt", "later\n");
    r.commit("later a");
    r.stops(&["revert", "--no-edit", "HEAD~2", "HEAD~1"]);
    r.put("src/a.txt", "both\n");
    r.commit("by hand");
    r.stops(&["cherry-pick", "side~1"]);
    r.put("src/a.txt", "picked\n");
    r.git(&["add", "src/a.txt"]);
    r.paused(
        COMMIT,
        &[
            "a cherry-pick",
            "not reverted yet",
            "later z",
            "run `git revert ",
        ],
    );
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

/// int-t08761#ac6, int-t08761#ac13: at an `edit` stop the rebase owes no
/// commit, so a revert or a pick made there is settled as anywhere else. A
/// conflict stop owes one, a `fixup`'s too, whatever is staged on top.
#[test]
fn a_revert_at_an_edit_stop_is_verifys_to_commit() {
    let stops = |name: &str, script: &str, rev: &str| {
        let r = Repo::new(name, &[]);
        r.put("src/z.txt", "later\n");
        r.commit("later z");
        r.put("src/a.txt", "x\n");
        r.commit("x");
        r.put("src/a.txt", "y\n");
        r.commit("y");
        let edit = format!("sequence.editor=sed -i.bak -e '{script}'");
        r.try_git(&["-c", &edit, "rebase", "-i", rev]);
        assert!(r.at.join(".git/rebase-merge").exists(), "{name}: no stop");
        r
    };
    let first = "1s/^pick/edit/";
    let r = stops("edit-revert", first, "HEAD~2");
    let p = r.ok(
        &["plan", "--json"],
        &json!({"tasks": [{"goal": "Undo later z", "files": ["src/z.txt"]}]}).to_string(),
    );
    r.git(&["revert", "-n", "HEAD~1"]);
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(
        (&v["next"], &v["sha"]),
        (&json!("done"), &json!(r.state().0))
    );
    r.git(&["rebase", "--continue"]);
    assert_eq!(r.git(&["show", "HEAD:src/z.txt"]), "start");
    assert_eq!(r.git(&["show", "HEAD:src/a.txt"]), "y");

    let r = stops("edit-pick", first, "HEAD~2");
    let t = plans_a(&r);
    let task = ["verify", t.as_str(), "--commit", "--json"];
    r.stops(&["cherry-pick", "side~1"]);
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/a.txt"]);
    r.paused(&task, &["a cherry-pick"]);
    assert_eq!(takes_the_advice(&r, &task), "git cherry-pick --quit");
    assert_eq!(r.ok(&task, "")["next"], "done");
    assert!(r.at.join(".git/rebase-merge").exists());

    // `y` without `x` under it conflicts.
    for (name, script) in [("owed-pick", "2d"), ("owed-fixup", "2d;3s/^pick/fixup/")] {
        let r = stops(name, script, "HEAD~3");
        r.put("src/a.txt", "both\n");
        r.git(&["add", "src/a.txt"]);
        r.git(&["revert", "-n", "main~2"]);
        r.paused(COMMIT, &["a rebase", "`git rebase --continue`"]);
    }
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

/// Plans one task over `src/a.txt` and returns its id.
fn plans_a(r: &Repo) -> String {
    let p = r.ok(
        &["plan", "--json"],
        &json!({"tasks": [{"goal": "Port the side change", "files": ["src/a.txt"]}]}).to_string(),
    );
    p["tasks"][0]["id"].as_str().unwrap().into()
}

/// The first git command the reply to `args` names, run as printed.
fn takes_the_advice(r: &Repo, args: &[&str]) -> String {
    let v: Value = serde_json::from_slice(&r.run(args, "").stdout).unwrap();
    let why = v["failure"].as_str().unwrap_or_else(|| panic!("{v}"));
    let cmd = why
        .split('`')
        .find(|c| c.starts_with("git ") && c.contains(" --"))
        .unwrap_or_else(|| panic!("no command in {why}"));
    r.git(&cmd.split(' ').skip(1).collect::<Vec<_>>());
    cmd.into()
}

/// int-t08761#ac13: what a planned task is told leads to its own commit:
/// `--continue` would leave it with no work to show.
#[test]
fn the_advice_to_a_planned_task_ends_in_its_commit() {
    let r = Repo::new("advice", &[]);
    let t = plans_a(&r);
    let task = ["verify", t.as_str(), "--commit", "--json"];
    r.stops(&["cherry-pick", "side~1"]);
    r.paused(&task, &["src/a.txt", "`git cherry-pick --quit`"]);
    r.put("src/a.txt", "both\n");
    r.git(&["add", "src/a.txt"]);
    r.paused(&task, &["a cherry-pick", "not the task's"]);
    assert_eq!(takes_the_advice(&r, &task), "git cherry-pick --quit");
    let v = r.ok(&task, "");
    assert_eq!(
        (&v["next"], &v["sha"]),
        (&json!("done"), &json!(r.state().0))
    );
    assert!(r.git(&["log", "-1", "--format=%B"]).contains(&t));

    // A revert nothing conflicted in is the task's to commit at once.
    let r = Repo::new("advice-revert", &[]);
    let t = plans_a(&r);
    r.git(&["revert", "-n", "HEAD"]);
    let v = r.ok(&["verify", t.as_str(), "--commit", "--json"], "");
    assert_eq!(
        (&v["next"], &v["sha"]),
        (&json!("done"), &json!(r.state().0))
    );

    // A rebase has no such way out: its commits stay its own.
    let r = Repo::new("advice-rebase", &[]);
    r.git(&["checkout", "-q", "side"]);
    let t = plans_a(&r);
    r.stops(&["rebase", "main"]);
    let task = ["verify", t.as_str(), "--commit", "--json"];
    r.paused(&task, &["`git rebase --continue`", "not this task's"]);
}

/// int-t08761#ac6: a merge that `rebase -r` makes again is the rebase's
/// commit, under its first author, not one for verify to conclude.
#[test]
fn a_merge_made_again_by_a_rebase_is_the_rebases() {
    let r = Repo::new("rebase-r", &[]);
    r.git(&["checkout", "-qb", "topic", "main~1"]);
    r.put("src/a.txt", "topic\n");
    r.commit("topic");
    assert!(!r.try_git(&["merge", "-q", "side"]).status.success());
    r.put("src/a.txt", "topic and side\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "join", "--author", "Orig <o@example.com>"]);
    // A new base without conflicts of its own, so only the merge stops.
    r.git(&["checkout", "-qb", "base", "main~1"]);
    r.put("src/base.txt", "base\n");
    r.commit("base");
    r.git(&["checkout", "-q", "topic"]);
    let o = r.try_git(&["rebase", "-q", "-r", "base"]);
    assert!(!o.status.success(), "the merge stops it");
    assert!(r.at.join(".git/MERGE_HEAD").exists(), "on a merge");

    r.paused(COMMIT, &["a rebase", "src/a.txt"]);
    r.put("src/a.txt", "topic and side\n");
    r.git(&["add", "-A"]);
    r.paused(COMMIT, &["a rebase", "`git rebase --continue`"]);
    r.git(&["rebase", "--continue"]);
    let log = r.git(&["log", "--format=%an %s"]);
    assert!(log.contains("Orig join"), "{log}");
}

/// int-t08761#ac14: a git operation left half way ends the run before
/// another agent is paid for, and the slice waits for it, open.
#[test]
fn a_run_stops_at_an_operation_nobody_finished() {
    let r = Repo::new("run", &[]);
    let (host, started) = (r.dir.join("host.sh"), r.dir.join("started"));
    std::fs::write(
        &host,
        format!(
            "cat >/dev/null\necho x >>'{0}'\nif [ -e '{0}.pick' ]; then rm '{0}.pick'; git cherry-pick side~1 >/dev/null 2>&1; exit 0; fi\necho work >\"src/t$KTESIO_TASK_IDX.txt\"\necho did it\n",
            started.display()
        ),
    )
    .unwrap();
    let cfg = std::fs::read_to_string(r.at.join("ktesio.toml")).unwrap();
    r.put(
        "ktesio.toml",
        &format!("{cfg}\n[run]\ncmd = \"sh {}\"\n", host.display()),
    );
    r.commit("run");
    let tasks: Vec<Value> = (0..3)
        .map(|n| json!({"goal": format!("Write t{n}"), "files": [format!("src/t{n}.txt"), "src/a.txt"]}))
        .collect();
    r.ok(&["plan", "--json"], &json!({ "tasks": tasks }).to_string());
    let agents = || std::fs::read_to_string(&started).map_or(0, |t| t.lines().count());
    let run = || -> Value {
        let o = r.run(&["run", "--json"], "");
        let said = String::from_utf8_lossy(&o.stderr).into_owned();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{said}"))
    };
    let stopped = |v: &Value| {
        assert_eq!(v["pass"], false, "{v}");
        assert!(
            v["stopped"]
                .as_str()
                .unwrap_or_default()
                .starts_with("a cherry-pick"),
            "{v}"
        );
        assert_eq!(v["tasks"].as_array().unwrap().len(), 1, "{v}");
        assert_eq!(v["tasks"][0]["status"], "paused", "{v}");
    };

    // It is there before the run: no agent starts, and the way out is the
    // pick's own commit, as no task made it.
    r.stops(&["cherry-pick", "side~1"]);
    let v = run();
    stopped(&v);
    let why = v["stopped"].as_str().unwrap();
    assert!(
        why.contains("`git cherry-pick --continue`") && !why.contains("--quit"),
        "{why}"
    );
    assert_eq!(agents(), 0);
    r.git(&["cherry-pick", "--abort"]);

    // The first agent leaves it: no second one starts.
    std::fs::write(r.dir.join("started.pick"), "").unwrap();
    stopped(&run());
    assert_eq!(agents(), 1);
    r.git(&["cherry-pick", "--abort"]);

    // Dropped, a bare `ktb run` finds the slice and does the rest.
    let v = run();
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(agents(), 4);
}

/// int-t08761#ac6, int-t08761#ac14: an agent told not to commit reverts with
/// `git revert --no-commit`: its task is committed, and the run goes on.
#[test]
fn a_run_commits_a_revert_its_agent_left_uncommitted() {
    let r = Repo::new("run-revert", &[]);
    let host = r.dir.join("host.sh");
    std::fs::write(
        &host,
        "cat >/dev/null\nif [ \"$KTESIO_TASK_IDX\" = 0 ]; then git revert --no-commit HEAD; else echo work >src/two.txt; fi\necho did it\n",
    )
    .unwrap();
    let cfg = std::fs::read_to_string(r.at.join("ktesio.toml")).unwrap();
    r.put(
        "ktesio.toml",
        &format!("{cfg}\n[run]\ncmd = \"sh {}\"\n", host.display()),
    );
    r.commit("run");
    r.put("src/z.txt", "bad\n");
    r.commit("bad");
    r.ok(
        &["plan", "--json"],
        &json!({"tasks": [
            {"goal": "Undo bad", "files": ["src/z.txt"]},
            {"goal": "Write two", "files": ["src/two.txt"], "depends": [0]}
        ]})
        .to_string(),
    );
    let v = r.ok(&["run", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(r.git(&["show", "HEAD:src/z.txt"]), "start");
    assert_eq!(r.git(&["show", "HEAD:src/two.txt"]), "work");
}

/// int-t08761#ac14: before an agent starts, a revert of files the task
/// doesn't name is somebody's own, conflict resolved or none hit: it is not
/// folded into the task's commit. One of the task's own files, as a paused
/// task's resolved one, is its work, and so is what this run's agent left
/// before another attempt.
#[test]
fn a_run_leaves_a_persons_revert_alone() {
    let r = Repo::new("persons-revert", &[]);
    let host = r.dir.join("host.sh");
    std::fs::write(
        &host,
        "cat >/dev/null\nif [ -e ../slip ]; then rm ../slip; git revert -n HEAD; : >../broken; exit 0; fi\nrm -f ../broken\necho x >>../started\necho work >>src/two.txt\necho did it\n",
    )
    .unwrap();
    r.put(
        "ktesio.toml",
        &format!(
            "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [\"test ! -e ../broken\"]\n\n[run]\ncmd = \"sh {}\"\n",
            host.display()
        ),
    );
    r.commit("run");
    r.put("src/z.txt", "bad\n");
    r.commit("bad");
    let plan = |files: &[&str]| {
        r.ok(
            &["plan", "--json"],
            &json!({"tasks": [{"goal": "Write two", "files": files}]}).to_string(),
        );
    };
    let run = || -> Value {
        let o = r.run(&["run", "--json"], "");
        let said = String::from_utf8_lossy(&o.stderr).into_owned();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{said}"))
    };
    let held = || {
        let before = r.state();
        let v = run();
        let why = v["stopped"].as_str().unwrap_or_default();
        assert!(
            why.contains("src/z.txt") && why.contains("`git revert --continue`"),
            "{v}"
        );
        assert_eq!(v["tasks"][0]["status"], "paused", "{v}");
        assert!(!r.dir.join("started").exists(), "{v}");
        assert_eq!(r.state(), before, "{v}");
    };
    plan(&["src/two.txt"]);
    r.git(&["revert", "-n", "HEAD"]);
    held();
    r.git(&["revert", "--abort"]);
    r.put("src/z.txt", "later\n");
    r.commit("later");
    r.stops(&["revert", "--no-edit", "HEAD~1"]);
    r.put("src/z.txt", "both\n");
    r.git(&["add", "src/z.txt"]);
    held();
    r.git(&["revert", "--continue"]);
    assert_eq!(run()["pass"], true);
    assert_eq!(
        r.git(&["show", "--format=", "--name-only", "HEAD"]),
        "src/two.txt"
    );

    // The task's own file.
    plan(&["src"]);
    r.git(&["revert", "-n", "HEAD~1"]);
    let v = run();
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(r.git(&["show", "HEAD:src/z.txt"]), "later");

    // The agent's own, when its first attempt failed the check.
    r.put("src/z.txt", "worse\n");
    r.commit("worse");
    plan(&["src/two.txt"]);
    std::fs::write(r.dir.join("slip"), "").unwrap();
    let v = run();
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(
        v["tasks"][0]["attempts"].as_array().unwrap().len(),
        2,
        "{v}"
    );
}
