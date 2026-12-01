//! A goal written where plan's `intent` id goes is refused with the command
//! that records it, ready to paste: quoted for a shell and with stdin closed,
//! so it finishes in an agent's shell. Its id then plans the slice.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-plan-free-intent-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        // No vectors are needed here, and no test may fetch a model.
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        let o = r.run(&["init", "--host", "claude", "--json"], "");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        std::fs::write(r.root().join("README.md"), "Retention\n").unwrap();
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
        assert!(o.status.success(), "git {args:?}");
    }
    /// `program` with the test's environment: `ktb` first on PATH.
    fn command(&self, program: &str) -> Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new(program);
        c.current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self
            .command(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    /// Run `line` in `sh` with stdin an open pipe never written nor closed,
    /// as in an agent's shell; kill it if it is not done in time.
    fn sh_stdin_open(&self, line: &str) -> String {
        let mut child: Child = self.command("sh").args(["-c", line]).spawn().unwrap();
        let held = child.stdin.take().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{line} still waiting on stdin after 20 s");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let (mut out, mut err) = (String::new(), String::new());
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
        assert!(status.success(), "{line}: {err}");
        out
    }
    fn mcp(&self, tool: &str, args: Value) -> Value {
        let msgs = [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":args}}),
        ];
        let input: String = msgs.iter().map(|m| format!("{m}\n")).collect();
        let o = self.run(&["mcp"], &input);
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .find(|v| v["id"] == 2)
            .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const GOAL: &str = "fix the docs' retention\n  section";

fn plan_json(intent: &str) -> String {
    json!({"intent": intent, "tasks": [{"goal": "t", "files": ["README.md"]}]}).to_string()
}

/// The suggested command: the line of the refusal that starts with it.
fn command_in(msg: &str) -> String {
    msg.lines()
        .map(str::trim)
        .find(|l| l.starts_with("ktb record intent --title "))
        .unwrap_or_else(|| panic!("no record command in: {msg}"))
        .to_string()
}

/// int-tj5tjn#ac1: the refusal of a free-text intent names the command; run
/// as pasted (stdin held open), it records the intent with the text as its
/// title, and plan takes the id it prints.
#[test]
fn free_text_intent_names_the_record_command() {
    let r = Repo::new("cli");
    let o = r.run(&["plan", "--json"], &plan_json(GOAL));
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    let line = command_in(&err);
    assert_eq!(
        line, r"ktb record intent --title 'fix the docs'\'' retention section' < /dev/null",
        "{err}"
    );

    let out: Value = serde_json::from_str(&r.sh_stdin_open(&line)).unwrap();
    let id = out["id"].as_str().unwrap().to_string();
    let text = std::fs::read_to_string(r.root().join(out["path"].as_str().unwrap())).unwrap();
    assert!(
        text.contains("title = \"fix the docs' retention section\""),
        "{text}"
    );

    // Padded with spaces, the id is still the record's.
    let o = r.run(&["plan", "--json"], &plan_json(&format!(" {id} ")));
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["slice"].as_str().is_some_and(|s| !s.is_empty()), "{v}");
}

/// int-tj5tjn#ac1: shell syntax in the goal is only title text: the pasted
/// line records it as written and does nothing else. A one-word goal that
/// opens like a record kind ("integrate") is a goal too.
#[test]
fn goal_text_is_quoted_whole() {
    let r = Repo::new("quote");
    let goal = r#"a $(touch x) `touch y` "q" \\ ; | & # *"#;
    let o = r.run(&["plan", "--json"], &plan_json(goal));
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    let out: Value = serde_json::from_str(&r.sh_stdin_open(&command_in(&err))).unwrap();
    let rec = std::fs::read_to_string(r.root().join(out["path"].as_str().unwrap())).unwrap();
    let title: String = rec
        .lines()
        .find_map(|l| l.strip_prefix("title = "))
        // A TOML literal string ('...') holds the text as is.
        .map(
            |t| match t.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')) {
                Some(lit) => lit.to_string(),
                None => serde_json::from_str::<String>(t).unwrap(),
            },
        )
        .unwrap();
    assert_eq!(title, goal, "{rec}");
    assert!(!r.root().join("x").exists() && !r.root().join("y").exists());

    let o = r.run(&["plan", "--json"], &plan_json("integrate"));
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert_eq!(
        command_in(&err),
        "ktb record intent --title 'integrate' < /dev/null"
    );
}

/// int-tj5tjn#ac2: the plan tool gives the same refusal over MCP.
#[test]
fn free_text_intent_over_mcp() {
    let r = Repo::new("mcp");
    let args: Value = serde_json::from_str(&plan_json(GOAL)).unwrap();
    let reply = r.mcp("plan", args);
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    let msg = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        command_in(msg),
        r"ktb record intent --title 'fix the docs'\'' retention section' < /dev/null"
    );
}

/// int-tj5tjn#ac3: an id no record has is not a goal: no command to record
/// it, the message as before.
#[test]
fn unknown_id_keeps_its_message() {
    let r = Repo::new("id");
    let o = r.run(&["plan", "--json"], &plan_json("int-zzzzzz"));
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("unknown intent int-zzzzzz: pass an intent record id"),
        "{err}"
    );
    assert!(!err.contains("--title"), "{err}");
    // A mistyped id (too short) is still an id, not a goal.
    let o = r.run(&["plan", "--json"], &plan_json("int-abc"));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("unknown intent int-abc: pass"), "{err}");
    assert!(!err.contains("--title"), "{err}");
}
