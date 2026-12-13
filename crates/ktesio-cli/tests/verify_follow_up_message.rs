//! What verify's commit says when the goal does not describe the commit:
//! a subject cut inside code, and follow-ups of fixes or records on a done
//! task (#249).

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
        let dir =
            std::env::temp_dir().join(format!("ktesio-follow-msg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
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
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    /// The last commit's subject.
    fn subject(&self) -> String {
        self.git(&["log", "-1", "--format=%s"]).trim().to_string()
    }
    /// The last commit's body, trailers included.
    fn body(&self) -> String {
        self.git(&["log", "-1", "--format=%b"])
    }
    /// A trailer of the last commit, as git parses it.
    fn trailer(&self, key: &str) -> String {
        self.git(&[
            "log",
            "-1",
            &format!("--format=%(trailers:key={key},valueonly)"),
        ])
        .trim()
        .to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The goal heronis.run planned: the cut fell inside its code span.
const CODE_GOAL: &str = "In ktesio.toml's [verify] section add `commands = [\"mise run type-check\", \"mise run lint\"]` so verify runs the lanes";

/// A task over `src/`, verified and committed: its id.
fn done(r: &Repo, goal: &str) -> String {
    let p = r.plan(json!({"tasks": [
        {"goal": goal, "files": ["src/"], "check": "true"}
    ]}));
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/a.txt", "two\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    t
}

/// int-jvm7xw#ac1
#[test]
fn a_cut_never_ends_inside_code() {
    let r = Repo::new("code");
    done(&r, CODE_GOAL);
    assert_eq!(r.subject(), "In ktesio.toml's [verify] section add");
    assert!(
        r.body().starts_with(&format!("{CODE_GOAL}\n\n")),
        "{}",
        r.body()
    );
}

/// int-jvm7xw#ac2, int-jvm7xw#ac3
#[test]
fn a_follow_up_body_gives_the_goal_as_the_tasks() {
    let r = Repo::new("fix");
    let t = done(&r, "Add the invitation flow");
    for i in 0..4 {
        r.put(&format!("src/f{i}.ts"), "fixed\n");
    }
    let v = r.ok(&["verify", &t, "--commit", "--json"], "");
    assert!(v["flags"].to_string().contains("follow-up"), "{v}");
    // Four files: none is named, not one of them and a count.
    assert_eq!(r.subject(), "Follow-up fix: Add the invitation flow");
    assert!(
        r.body().starts_with(&format!(
            "Follow-up to {t}, which was done before this commit. The task's goal:\n\nAdd the invitation flow\n\nKtesio-Task: {t}\n"
        )),
        "{}",
        r.body()
    );
    assert_eq!(r.trailer("Ktesio-Task"), t);

    // One file is named, and the body says the same.
    r.put("src/f1.ts", "fixed again\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Follow-up fix in f1.ts: Add the invitation flow"
    );
    assert!(
        r.body().starts_with(&format!("Follow-up to {t}, ")),
        "{}",
        r.body()
    );
}

/// The records `ktb record decision` writes for the task's files.
fn decide(r: &Repo, title: &str) -> String {
    let v = r.ok(
        &[
            "record",
            "decision",
            "--title",
            title,
            "--path",
            "src/a.txt",
            "--json",
        ],
        "Why: one place.",
    );
    v["id"].as_str().unwrap().to_string()
}

/// int-jvm7xw#ac4
#[test]
fn records_alone_are_named_by_their_titles() {
    let r = Repo::new("records");
    let t = done(&r, CODE_GOAL);
    let a = decide(&r, "Lanes run under mise so CI and local agree");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Record a decision: Lanes run under mise so CI and local agree"
    );
    let body = r.body();
    assert!(
        body.starts_with(&format!(
            "- {a}: Lanes run under mise so CI and local agree\n\nKtesio-Task: {t}\n"
        )),
        "{body}"
    );
    assert!(!body.contains("ktesio.toml"), "no goal: {body}");

    // Two, by title; a cut keeps whole titles in the body.
    let b = decide(&r, "Type-check runs before lint");
    let c = decide(&r, "Lint reads the generated types");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Record 2 decisions: Lint reads the generated types"
    );
    let body = r.body();
    assert!(
        body.starts_with(&format!(
            "- {c}: Lint reads the generated types\n- {b}: Type-check runs before lint\n\n"
        )),
        "{body}"
    );
    assert_eq!(r.trailer("Ktesio-Task"), t);
}

/// int-jvm7xw#ac4: with Conventional Commits the records are the scope.
#[test]
fn conventional_records_take_the_records_scope() {
    let r = Repo::new("conv");
    for s in [
        "feat: one",
        "fix: two",
        "docs: three",
        "chore: four",
        "feat: five",
    ] {
        r.git(&["commit", "-q", "--allow-empty", "-m", s]);
    }
    let t = done(&r, "Add the invitation flow");
    assert_eq!(r.subject(), "feat: add the invitation flow");
    decide(&r, "Lanes run under mise so CI and local agree");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "docs(records): lanes run under mise so CI and local agree"
    );
}
