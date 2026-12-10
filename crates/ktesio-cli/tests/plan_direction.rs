//! End-to-end: a call's `direction` is true or false. The ktb-build skill
//! says so, and plan's refusal of anything else names the field (#254).

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        std::fs::write(r.root().join("a.txt"), "a\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pipe = child.stdin.take().unwrap();
        // ktb may stop reading once it has refused the input.
        let _ = pipe.write_all(stdin.as_bytes());
        drop(pipe);
        child.wait_with_output().unwrap()
    }
    /// A plan of one task and one call whose `direction` is `d`, or none.
    fn input(d: Option<Value>) -> Value {
        let mut call = json!({"text": "Show the fee on the receipt", "confidence": 0.9});
        if let Some(d) = d {
            call["direction"] = d;
        }
        json!({
            "tasks": [{"goal": "Add a", "files": ["a.txt"], "check": "true"}],
            "calls": [call]
        })
    }
    /// `ktb plan --json` with `input`: success, and stdout or stderr.
    fn plan(&self, input: &Value) -> (bool, String) {
        let o = self.run(&["plan", "--json"], &input.to_string());
        let out = if o.status.success() {
            &o.stdout
        } else {
            &o.stderr
        };
        (
            o.status.success(),
            String::from_utf8_lossy(out).into_owned(),
        )
    }
    /// The MCP `plan` tool called with `args`: whether it was an error, and
    /// its text.
    fn mcp_plan(&self, args: &Value) -> (bool, String) {
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "clientInfo": {"name": "t"}}});
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "plan", "arguments": args}});
        let o = self.run(&["mcp"], &format!("{init}\n{call}\n"));
        let reply = String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|v| v["id"] == 2)
            .unwrap_or_else(|| panic!("no reply: {o:?}"));
        let r = &reply["result"];
        (
            r["isError"] == true,
            r["content"][0]["text"].as_str().unwrap_or("").to_string(),
        )
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-ns7hfw#ac1
#[test]
fn the_skill_says_direction_is_true_or_false() {
    let skill = ktesio_hosts::SKILLS
        .iter()
        .find(|(n, _)| *n == "ktb-build")
        .unwrap()
        .1;
    assert!(
        skill.contains(
            "`direction` is true if it changes scope or user-facing behaviour, else false"
        ),
        "{skill}"
    );
}

/// int-ns7hfw#ac2
#[test]
fn plan_names_direction_when_it_refuses_one() {
    let r = Repo::new("plan-direction-refused");
    for (given, shown) in [
        (json!("ux"), "\"ux\""),
        (json!(1), "1"),
        (Value::Null, "null"),
    ] {
        let input = Repo::input(Some(given));
        let want = format!(
            "a call's direction is true (it changes scope or user-facing behaviour) or false, not {shown}"
        );
        let (ok, err) = r.plan(&input);
        assert!(!ok && err.contains(&want), "{err}");
        let (bad, text) = r.mcp_plan(&input);
        assert!(bad && text.contains(&want), "{text}");
    }
}

/// int-ns7hfw#ac3
#[test]
fn true_false_or_none_plans_as_before() {
    let r = Repo::new("plan-direction-ok");
    for d in [Some(json!(true)), Some(json!(false)), None] {
        let input = Repo::input(d.clone());
        let (ok, out) = r.plan(&input);
        assert!(ok, "{d:?}: {out}");
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["tasks"].as_array().unwrap().len(), 1, "{v}");
        let (bad, text) = r.mcp_plan(&input);
        assert!(!bad, "{d:?}: {text}");
    }
}
