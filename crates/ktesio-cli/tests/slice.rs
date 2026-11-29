//! Plan and verify end to end on a real git repo: what a task's commit
//! holds, how a failure reads, verify's settings, and re-planning.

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
        let dir = std::env::temp_dir().join(format!("ktesio-slice-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        r.put("src/a.txt", "one\n");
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
            .env("HOME", self.dir.join("home"))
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
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    fn committed(&self) -> Vec<String> {
        self.git(&["show", "--name-only", "--format=", "HEAD"])
            .lines()
            .filter(|l| !l.starts_with(".ktesio/"))
            .map(str::to_string)
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ids(plan: &Value) -> Vec<String> {
    plan["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect()
}

/// int-e4tm0h#ac1: drafts that were lying around before the slice stay out
/// of its commits; the task's own new files go in.
#[test]
fn untracked_drafts_stay_out_of_a_task_commit() {
    let r = Repo::new("untracked");
    r.put("drafts/october.md", "a design draft\n");
    r.put("fixture.json", "{}\n");
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt", "fixture.json"], "check": "test -f src/b.txt"}
    ]}));
    let t = &ids(&p)[0];
    r.put("src/b.txt", "two\n");
    r.put("src/b_test.txt", "new, and not in the plan\n");
    let v = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(
        r.committed(),
        ["fixture.json", "src/b.txt", "src/b_test.txt"],
        "{v}"
    );
    assert!(
        v["flags"].to_string().contains("drafts/october.md"),
        "the file left out is named: {v}"
    );
    assert!(r.root().join("drafts/october.md").is_file());
    // The draft is not a change either: the done task has nothing new.
    let again = r.ok(&["verify", t, "--commit", "--json"], "");
    assert_eq!(again["outcome"], 0, "{again}");
}

/// int-e4tm0h#ac1: with no plan to tell whose an untracked file is, a
/// commit stops before anything runs; staging says which ones belong.
#[test]
fn untracked_files_stop_an_unplanned_commit() {
    let r = Repo::new("unplanned");
    r.put("notes.md", "mine\n");
    r.put("src/c.txt", "three\n");
    let o = r.run(&["verify", "add c", "--commit", "--json"], "");
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("notes.md") && err.contains("src/c.txt") && err.contains("--tracked"),
        "{err}"
    );
    assert_eq!(r.git(&["log", "--oneline"]).lines().count(), 1);
    // Without --commit nothing is at stake, so nothing stops.
    assert_eq!(r.ok(&["verify", "add c", "--json"], "")["pass"], true);
    r.git(&["add", "src/c.txt"]);
    let v = r.ok(&["verify", "add c", "--commit", "--tracked", "--json"], "");
    assert_eq!(r.committed(), ["src/c.txt"], "{v}");
    assert!(v["flags"].to_string().contains("notes.md"), "{v}");
    assert!(r.git(&["status", "--porcelain"]).contains("?? notes.md"));
}

/// int-e4tm0h#ac2: the failure line from the middle of a long run is in the
/// reply, and the reply names the file that holds the whole output.
#[test]
fn failure_names_the_failing_line_and_the_full_log() {
    let r = Repo::new("failure");
    let noise = r#"i=0; while [ $i -lt 120 ]; do echo "test t$i ... ok"; i=$((i+1)); done"#;
    let check = format!("{noise}; echo 'test mid ... FAILED'; {noise}; exit 1");
    let p = r.plan(json!({"tasks": [{"goal": "Add b", "files": ["src/b.txt"], "check": check}]}));
    let t = &ids(&p)[0];
    r.put("src/b.txt", "two\n");
    let v = r.out(&["verify", t, "--json"], "");
    assert_eq!(v["pass"], false, "{v}");
    let f = v["failure"].as_str().unwrap();
    assert!(f.contains("test mid ... FAILED"), "{f}");
    assert!(f.lines().count() <= 43, "{f}");
    let log = format!(".ktesio/cache/logs/{t}.log");
    assert!(f.contains(&format!("full log: {log}")), "{f}");
    let saved = std::fs::read_to_string(r.root().join(&log)).unwrap();
    assert_eq!(saved.lines().count(), 242, "command line + every output line");
    // The log is cache, never part of a change.
    assert!(!r.git(&["status", "--porcelain"]).contains("logs/"));
}

/// int-e4tm0h#ac3: `[verify]` settings give the checks their environment
/// and switch the detected commands off.
#[test]
fn settings_set_env_and_drop_detected_commands() {
    let r = Repo::new("settings");
    // Detected, this would run `npm run --silent test` and fail.
    r.put("package.json", r#"{"scripts":{"test":"exit 1"}}"#);
    let mut cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
    cfg.push_str("\n[verify]\ndetect = false\ndetach = false\nenv = { KTB_LANE = \"ci\" }\n");
    r.put("ktesio.toml", &cfg);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "settings"]);
    let p = r.plan(json!({"tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test \"$KTB_LANE\" = ci"}
    ]}));
    r.put("src/b.txt", "two\n");
    let v = r.ok(&["verify", &ids(&p)[0], "--json"], "");
    assert_eq!(v["ran"].as_array().unwrap().len(), 1, "only the task check: {v}");
    assert!(v.get("flags").is_none(), "{v}");
}
