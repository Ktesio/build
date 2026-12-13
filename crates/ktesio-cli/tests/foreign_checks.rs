//! `plan` keeps each task's acceptance ids to the plan's own intent: an id
//! that names another intent is refused, never kept as this intent's check.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-foreign-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No vectors are needed here, and no test may fetch a model.
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str]) {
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
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn intent(&self, title: &str, body: &str) -> String {
        let v = self.ok(&["record", "intent", "--title", title, "--json"], body);
        v["id"].as_str().unwrap().to_string()
    }
    /// One chore task under `intent` citing `acs`.
    fn plan(&self, intent: &str, acs: &[String]) -> Output {
        let p = json!({"intent": intent, "tasks": [
            {"goal": "mark the old work done", "kind": "chore", "acs": acs, "check": "true"}
        ]});
        self.run(&["plan", "--json"], &p.to_string())
    }
    /// The acceptance ids stored for every planned task.
    fn stored(&self) -> Vec<String> {
        let db = Connection::open(self.root().join(".ktesio/cache/index.db")).unwrap();
        let mut q = db.prepare("SELECT acs FROM tasks ORDER BY id").unwrap();
        q.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-4yanya#ac1: an id of another intent is refused, also when the
/// plan's intent has a check of the same number, and the message says
/// where that check belongs and how to mark finished work done.
#[test]
fn another_intents_check_is_refused() {
    let r = Repo::new("refused");
    let a = r.intent("Old A", "Old work A.\nac1: A works\nac2: A logs\n");
    let b = r.intent("Old B", "Old work B.\nac1: B works\nac6: B six\n");

    for ac in ["ac6", "ac1"] {
        let o = r.plan(&a, &[format!("{b}#{ac}")]);
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{b}#{ac}: {err}");
        assert!(
            err.contains(&format!("{b}#{ac} names {b}, not {a}"))
                && err.contains(&format!("plan it under {b}"))
                && err.contains(&format!("ktb record intent --supersedes {b} --state done")),
            "{err}"
        );
    }
    // A restated intent is named by its current id.
    let b2 = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            &b,
            "--state",
            "on-hold",
            "--json",
        ],
        "",
    );
    let b2 = b2["id"].as_str().unwrap();
    let err = r.plan(&a, &[format!("{b}#ac1")]).stderr;
    let err = String::from_utf8_lossy(&err);
    assert!(
        err.contains(&format!("names {b2}, not {a}"))
            && err.contains(&format!("--supersedes {b2} --state done")),
        "{err}"
    );
    // An id that is no intent gets no command to run.
    for bad in ["int-zzzzzz", "x; rm -rf ."] {
        let o = r.plan(&a, &[format!("{bad}#ac1")]);
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{bad}: {err}");
        assert!(
            err.contains(&format!("names {bad}, which is not an intent in this repo"))
                && !err.contains("--supersedes"),
            "{err}"
        );
    }
    // A refused plan stores nothing, so no commit claims A's ac1 for B.
    assert!(r.stored().is_empty(), "{:?}", r.stored());
}

/// int-4yanya#ac2: ids naming the plan's intent, or the intent it
/// restated, are kept bare as before.
#[test]
fn the_plans_own_intent_is_kept_bare() {
    let r = Repo::new("own");
    let a = r.intent("Old A", "Old work A.\nac1: A works\nac2: A logs\n");
    let o = r.plan(&a, &[format!("{a}#ac1"), "ac2".into()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));

    let now = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            &a,
            "--state",
            "in-progress",
            "--json",
        ],
        "",
    );
    let now = now["id"].as_str().unwrap();
    let o = r.plan(now, &[format!("{a}#ac2")]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));

    // The same task for the restated intent re-plans the open slice, which
    // followed the restatement (int-teqmv9#ac6): its ids are kept bare.
    assert_eq!(r.stored(), vec![r#"["ac2"]"#]);
}
