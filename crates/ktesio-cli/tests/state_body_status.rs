//! `ktb record intent --supersedes ID --state S` keeps the old body, so the
//! body's own status lines take the new state, the reply says the body was
//! kept and how to give another, and an option the form does not take is
//! refused with that other form. stdin is still never read.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A folder with `ktesio.toml` and `.ktesio/`: enough for `record`.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-state-body-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        // No vectors are needed here, and no test may fetch a model.
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn spawn(&self, args: &[&str]) -> Child {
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
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }
    /// Run with `stdin` written and closed. A child that reads no stdin may
    /// exit first, so a broken pipe is fine.
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self.spawn(args);
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    /// [`Repo::run`], requiring success; stdout parsed.
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// Run with stdin an open pipe that is never written nor closed, as in
    /// an agent's shell. Kill the child if it is not done in time, so a hang
    /// fails the test instead of stalling it.
    fn ok_stdin_open(&self, args: &[&str]) -> Value {
        let mut child = self.spawn(args);
        let held = child.stdin.take().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                drop(held);
                panic!("{args:?} still waiting on stdin after 10 s");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut out = String::new();
        let mut err = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        drop(held);
        assert!(status.success(), "{args:?}: {err}");
        serde_json::from_str(&out).unwrap()
    }
    fn intent_file(&self, id: &str) -> String {
        std::fs::read_to_string(self.root().join(format!(".ktesio/intents/{id}.md"))).unwrap()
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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const BODY: &str = "Why A.\n\nStatus: open\n**Status:** backlog\n\n```\nStatus: in-code\n```\nac1: a works\nac2: a logs\n";

/// int-v51f0b#ac1, int-v51f0b#ac2: with stdin held open, `--state done`
/// returns, the kept body's status lines read `done`, and the reply says
/// the body was kept and how to give another one, which works as written.
#[test]
fn state_sets_the_kept_body_status_and_says_so() {
    let r = Repo::new("lines");
    let v = r.ok(
        &[
            "record", "intent", "--title", "Part A", "--tag", "deferred", "--json",
        ],
        BODY,
    );
    let a = v["id"].as_str().unwrap().to_string();

    let v = r.ok_stdin_open(&[
        "record",
        "intent",
        "--supersedes",
        &a,
        "--state",
        "done",
        "--json",
    ]);
    let done = v["id"].as_str().unwrap().to_string();
    let text = r.intent_file(&done);
    for want in [
        "status-done",
        "deferred",
        "Why A.\n\nStatus: done\n**Status:** done\n\n```\nStatus: in-code\n```\nac1: a works\nac2: a logs",
    ] {
        assert!(text.contains(want), "no {want:?} in {text}");
    }
    assert!(!text.contains("Status: open"), "{text}");
    assert!(!text.contains("backlog"), "{text}");
    assert_eq!(v["body"], "kept", "{v}");
    assert_eq!(v["status_lines"], 2, "{v}");
    let hint = v["hint"].as_str().unwrap();
    let general = format!("ktb record intent --supersedes {done} --title T");
    assert!(hint.contains(&general), "{hint}");
    for want in ["--tag deferred", "--tag status-done", "< body"] {
        assert!(hint.contains(want), "no {want} in {hint}");
    }

    // A body sent on stdin is still not read.
    let v = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            &done,
            "--state",
            "in-progress",
            "--json",
        ],
        "Status: done (2026-12-02). Fixed by x.\n",
    );
    let doing = v["id"].as_str().unwrap().to_string();
    let text = r.intent_file(&doing);
    assert!(text.contains("Status: in-progress\n"), "{text}");
    assert!(!text.contains("Fixed by x"), "{text}");

    // The hint's command, with a title and the body on stdin, takes it.
    let hint = v["hint"].as_str().unwrap();
    let line = hint.split_once("again: ").unwrap().1;
    let mut args: Vec<&str> = line
        .trim_end_matches("< body")
        .split_whitespace()
        .skip(1)
        .map(|w| if w == "T" { "Part A, resolved" } else { w })
        .collect();
    args.push("--json");
    let v = r.ok(
        &args,
        "Status: done (2026-12-02). Fixed by x.\nac1: a works\n",
    );
    let text = r.intent_file(v["id"].as_str().unwrap());
    for want in [
        "Fixed by x",
        "status-in-progress",
        "deferred",
        &format!("supersedes = [\"{doing}\"]"),
    ] {
        assert!(text.contains(want), "no {want:?} in {text}");
    }
}

/// int-v51f0b#ac3: an option `--state` does not take names the form that
/// does, and writes nothing.
#[test]
fn state_refuses_what_it_would_drop_and_names_the_general_form() {
    let r = Repo::new("refuse");
    let v = r.ok(&["record", "intent", "--title", "Part B", "--json"], BODY);
    let b = v["id"].as_str().unwrap().to_string();
    for extra in [["--tag", "status-done"], ["--link", "touches:int-000000"]] {
        let mut args = vec!["record", "intent", "--supersedes", &b, "--state", "done"];
        args.extend(extra);
        let o = r.run(&args, "");
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(
            err.contains(&format!("unknown option {}", extra[0]))
                && err.contains("ktb record intent --supersedes ID --title T --tag ... < body"),
            "{err}"
        );
    }
    let n = std::fs::read_dir(r.root().join(".ktesio/intents"))
        .unwrap()
        .count();
    assert_eq!(n, 1, "a refused restate wrote a record");
}

/// int-v51f0b#ac4: a restated intent whose status lines changed is the same
/// intent, so what tests cited under its old id still counts.
#[test]
fn restated_status_lines_keep_cited_checks() {
    let r = Repo::new("cited");
    r.git(&["init", "-q"]);
    r.git(&["config", "user.email", "t@example.com"]);
    r.git(&["config", "user.name", "T"]);
    let v = r.ok(&["record", "intent", "--title", "Part C", "--json"], BODY);
    let c = v["id"].as_str().unwrap().to_string();
    std::fs::create_dir_all(r.root().join("tests")).unwrap();
    std::fs::write(r.root().join("tests/c.rs"), format!("// {c}#ac1\n")).unwrap();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "init"]);

    let held = r.ok_stdin_open(&[
        "record",
        "intent",
        "--supersedes",
        &c,
        "--state",
        "on-hold",
        "--json",
    ]);
    let held = held["id"].as_str().unwrap().to_string();
    assert!(r.intent_file(&held).contains("Status: on-hold\n"));
    let v = r.ok(&["status", "--left", "--json"], "");
    let i = v["left"]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == held.as_str())
        .unwrap_or_else(|| panic!("no {held} in {v}"));
    assert_eq!(i["state"], "held", "{v}");
    assert_eq!(i["acs"], "1/2", "{v}");
}
