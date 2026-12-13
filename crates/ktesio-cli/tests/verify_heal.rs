//! A task whose commit landed but whose run state was lost (a crash
//! between the commit and the state writes): verifying it again marks it
//! done from its own `Ktesio-Task:` trailer on HEAD, with no attempt added
//! and nothing run, instead of failing it as "work missing".

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ktesio_store::rusqlite::{Connection, params};
use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one check, one planned task over `src/a.txt` and
    /// that task's change in the tree. Returns the task id too.
    fn new(name: &str) -> (Repo, String) {
        let dir = std::env::temp_dir().join(format!("ktesio-heal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        let o = r.run(&["init", "--host", "claude", "--json"]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        // No vectors are needed here, and no test may fetch a model.
        r.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [\"true\"]\n",
        );
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        let f = r.dir.join("plan.json");
        std::fs::write(
            &f,
            r#"{"tasks": [{"goal": "Change a", "files": ["src/a.txt"]}]}"#,
        )
        .unwrap();
        let o = r.run(&["plan", "--file", &f.display().to_string(), "--json"]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        let id = v["tasks"][0]["id"].as_str().unwrap().to_string();
        r.put("src/a.txt", "two\n");
        (r, id)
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
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// `verify <task> --commit --json`, as JSON.
    fn verify(&self, task: &str) -> Value {
        let o = self.run(&["verify", task, "--commit", "--json"]);
        let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
        assert!(
            o.status.success(),
            "{v} {}",
            String::from_utf8_lossy(&o.stderr)
        );
        v
    }
    fn db(&self) -> Connection {
        Connection::open(self.root().join(".ktesio/cache/index.db")).unwrap()
    }
    /// The task's status and attempts, and how many outcomes name it.
    fn state(&self, task: &str) -> (String, i64, i64) {
        let c = self.db();
        let (status, attempts) = c
            .query_row(
                "SELECT status, attempts FROM tasks WHERE id=?1",
                [task],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let outcomes = c
            .query_row("SELECT count(*) FROM outcomes WHERE task=?1", [task], |r| {
                r.get(0)
            })
            .unwrap();
        (status, attempts, outcomes)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-7j94kj#ac4: the task's row goes back to `running` after its commit
/// landed, as when the state writes were lost. Verifying it again passes
/// with the same sha, runs nothing, adds no attempt and no second outcome
/// for that sha, and marks it done.
#[test]
fn lost_state_heals_from_the_trailer() {
    let (r, t) = Repo::new("running");
    let first = r.verify(&t);
    let sha = first["sha"].as_str().unwrap().to_string();
    assert!(!sha.is_empty(), "{first}");
    let (_, attempts, outcomes) = r.state(&t);
    r.db()
        .execute("UPDATE tasks SET status='running' WHERE id=?1", [&t])
        .unwrap();

    let v = r.verify(&t);
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(v["sha"].as_str(), Some(sha.as_str()), "{v}");
    assert_eq!(v["ran"].as_array().map_or(0, Vec::len), 0, "{v}");
    // The review the lost reply would have asked for is asked for again.
    assert!(
        v["review"]["lenses"]
            .as_array()
            .is_some_and(|l| l.iter().any(|x| x == "correctness")),
        "{v}"
    );
    assert_eq!(r.state(&t), ("done".into(), attempts, outcomes));
    assert_eq!(r.git(&["rev-parse", "HEAD"]).trim(), sha);
}

/// int-7j94kj#ac4: with every write after the commit lost (the row
/// still `planned`, no outcome), the heal adds the one pass outcome for
/// that sha and no attempt; a later verify adds no second one.
#[test]
fn all_state_lost_gets_one_outcome() {
    let (r, t) = Repo::new("all");
    let sha = r.verify(&t)["sha"].as_str().unwrap().to_string();
    let c = r.db();
    c.execute("DELETE FROM outcomes WHERE task=?1", [&t])
        .unwrap();
    c.execute(
        "UPDATE tasks SET status='planned', attempts=0 WHERE id=?1",
        [&t],
    )
    .unwrap();
    drop(c);

    let v = r.verify(&t);
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(v["sha"].as_str(), Some(sha.as_str()), "{v}");
    assert_eq!(r.state(&t), ("done".into(), 0, 1));
    let kept: String = r
        .db()
        .query_row(
            "SELECT sha FROM outcomes WHERE task=?1 AND pass=1",
            params![t],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(kept, sha);
    r.verify(&t);
    assert_eq!(r.state(&t).2, 1);
}

/// int-7j94kj#ac4: a commit a `Ktesio-Reverted:` trailer on HEAD names is
/// no proof the work is there: the task is not healed from it and fails
/// as missing work, as before.
#[test]
fn a_reverted_commit_does_not_heal() {
    let (r, t) = Repo::new("reverted");
    let sha = r.verify(&t)["sha"].as_str().unwrap().to_string();
    r.git(&["revert", "--no-commit", "HEAD"]);
    r.git(&[
        "commit",
        "-qm",
        &format!("revert: change a\n\nKtesio-Reverted: {}", &sha[..12]),
    ]);
    r.db()
        .execute("UPDATE tasks SET status='running' WHERE id=?1", [&t])
        .unwrap();

    let o = r.run(&["verify", &t, "--commit", "--json"]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    assert_eq!(v["pass"], false, "{v}");
    assert!(
        v["failure"]
            .as_str()
            .unwrap_or("")
            .contains("work is missing"),
        "{v}"
    );
    assert_ne!(r.state(&t).0, "done");
}

/// int-7j94kj#ac4: a plain `git revert` (no Ktesio trailer, as ktb
/// suggests after a part is killed) undoes the work too: no heal.
#[test]
fn a_plain_revert_does_not_heal() {
    let (r, t) = Repo::new("plain");
    r.verify(&t);
    r.git(&["revert", "--no-edit", "HEAD"]);
    r.db()
        .execute("UPDATE tasks SET status='running' WHERE id=?1", [&t])
        .unwrap();

    let o = r.run(&["verify", &t, "--commit", "--json"]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    assert_eq!(v["pass"], false, "{v}");
    assert_ne!(r.state(&t).0, "done");
}

/// int-7j94kj#ac4: the state writes after a commit land together or not
/// at all. A trigger fails the task's update after its outcome was
/// written: the commit stands, the reply names the state error, and no
/// outcome is left behind. The next verify heals the task from its
/// trailer with one outcome.
#[test]
fn state_after_a_commit_lands_in_one_transaction() {
    let (r, t) = Repo::new("tx");
    r.db()
        .execute_batch(
            "CREATE TRIGGER no_update BEFORE UPDATE ON tasks BEGIN SELECT RAISE(ABORT, 'state lost'); END;",
        )
        .unwrap();
    let v = r.verify(&t);
    let sha = v["sha"].as_str().unwrap_or("").to_string();
    assert!(!sha.is_empty(), "{v}");
    assert!(
        v["index_error"]
            .as_str()
            .unwrap_or("")
            .contains("state lost"),
        "{v}"
    );
    assert_eq!(r.state(&t), ("planned".into(), 0, 0));

    r.db().execute_batch("DROP TRIGGER no_update;").unwrap();
    let v = r.verify(&t);
    assert_eq!(v["sha"].as_str(), Some(sha.as_str()), "{v}");
    assert_eq!(r.state(&t), ("done".into(), 0, 1));
}
