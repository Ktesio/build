//! `ktb record intent --supersedes ID --state S` takes its body from the old
//! record, so it reads nothing from stdin: an agent's shell leaves stdin an
//! open pipe that never closes, and a read to its end would never return.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A folder with `ktesio.toml` and `.ktesio/`: enough for `record`.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-state-{name}-{}", std::process::id()));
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
    /// Run with `stdin` written and closed; require success, parse stdout.
    /// A child that reads no stdin may exit first, so a broken pipe is fine.
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let mut child = self.spawn(args);
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let o = child.wait_with_output().unwrap();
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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-wfxgwb#ac1, int-wfxgwb#ac2: `--state` finishes with stdin held open,
/// and the restated intent keeps the old body.
#[test]
fn state_reads_nothing_from_an_open_stdin() {
    let r = Repo::new("open");
    let v = r.ok(
        &["record", "intent", "--title", "Part A", "--json"],
        "Why A.\nac1: a works\n",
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
        "title = \"Part A\"",
        "status-done",
        &format!("supersedes = [\"{a}\"]"),
        "Why A.\nac1: a works",
    ] {
        assert!(text.contains(want), "no {want} in {text}");
    }

    // `--title` still replaces the title; the body stays the old one.
    let v = r.ok_stdin_open(&[
        "record",
        "intent",
        "--supersedes",
        &done,
        "--state",
        "open",
        "--title",
        "Part A, renamed",
        "--json",
    ]);
    let open = v["id"].as_str().unwrap().to_string();
    let text = r.intent_file(&open);
    for want in [
        "title = \"Part A, renamed\"",
        "status-open",
        "Why A.\nac1: a works",
    ] {
        assert!(text.contains(want), "no {want} in {text}");
    }
    assert!(!text.contains("status-done"), "{text}");
}

/// int-wfxgwb#ac1, int-wfxgwb#ac2: a body sent on stdin is not read; the
/// restated intent keeps the old one.
#[test]
fn state_keeps_the_old_body_over_stdin() {
    let r = Repo::new("body");
    let v = r.ok(
        &["record", "intent", "--title", "Part B", "--json"],
        "Why B.\nac1: b works\n",
    );
    let b = v["id"].as_str().unwrap().to_string();
    let v = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            &b,
            "--state",
            "on-hold",
            "--json",
        ],
        "Another body.\nac1: something else\n",
    );
    let held = v["id"].as_str().unwrap().to_string();
    let text = r.intent_file(&held);
    assert!(text.contains("Why B.\nac1: b works"), "{text}");
    assert!(!text.contains("Another body"), "{text}");
}
