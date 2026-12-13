//! `verify --commit --message`: the caller's commit message, with the
//! Ktesio trailers still added, from the command line and over MCP.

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
            std::env::temp_dir().join(format!("ktesio-message-{name}-{}", std::process::id()));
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
    /// The last commit's whole message.
    fn message(&self) -> String {
        self.git(&["log", "-1", "--format=%B"])
    }
    /// The last commit's trailers, as git parses them.
    fn trailers(&self) -> Vec<String> {
        self.git(&["log", "-1", "--format=%(trailers:only,unfold)"])
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }
    /// One planned task that changes `src/a.txt`; its id and slice.
    fn task(&self) -> (String, String) {
        let p = self.plan(json!({"tasks": [
            {"goal": "Change a", "files": ["src/a.txt"], "check": "true"},
            {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"}
        ]}));
        (
            p["tasks"][0]["id"].as_str().unwrap().to_string(),
            p["slice"].as_str().unwrap().to_string(),
        )
    }
}

/// The lenses verify gives for a change to `src/a.txt`, as its trailer.
const REVIEW: &str = "Ktesio-Review: correctness, adversarial, consistency";

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-74q2qm#ac1, int-5fdy3m#ac1: the message given is the commit's, its
/// first line the subject, and the task's trailers follow it.
#[test]
fn a_message_replaces_the_subject_and_keeps_the_trailers() {
    let r = Repo::new("flag");
    let (t, slice) = r.task();
    r.put("src/a.txt", "two\n");
    let v = r.ok(
        &[
            "verify",
            &t,
            "--commit",
            "--message",
            "Say what a is",
            "--json",
        ],
        "",
    );
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(
        r.message().trim_end(),
        format!("Say what a is\n\nKtesio-Task: {t}\nKtesio-Slice: {slice}\n{REVIEW}")
    );

    // A review fix on the done task, with `-m` as in git and a body.
    r.put("src/a.txt", "three\n");
    let v = r.ok(
        &[
            "verify",
            &t,
            "--commit",
            "-m",
            "Fix the review findings in a\n\nThe second line was wrong.",
            "--json",
        ],
        "",
    );
    assert!(v["flags"].to_string().contains("follow-up"), "{v}");
    assert_eq!(
        r.message().trim_end(),
        format!(
            "Fix the review findings in a\n\nThe second line was wrong.\n\nKtesio-Task: {t}\nKtesio-Slice: {slice}\n{REVIEW}"
        )
    );
    assert_eq!(
        r.trailers(),
        [
            format!("Ktesio-Task: {t}"),
            format!("Ktesio-Slice: {slice}"),
            REVIEW.to_string()
        ]
    );

    // Without a message the commit is written as before.
    r.put("src/a.txt", "four\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert!(r.message().contains("Change a"), "{}", r.message());
}

/// int-74q2qm#ac1, int-5fdy3m#ac1: `--message -` reads the message from stdin, and trailers
/// it ends with share one block with verify's, so git reads them all.
#[test]
fn a_message_on_stdin_keeps_its_own_trailers() {
    let r = Repo::new("stdin");
    let (t, slice) = r.task();
    r.put("src/a.txt", "two\n");
    let msg =
        "Rename a's only line\n\nIt said one.\n\nAssisted-by: Claude Code (claude-fable-5-2)\n";
    r.ok(&["verify", &t, "--commit", "--message", "-", "--json"], msg);
    assert_eq!(
        r.trailers(),
        [
            "Assisted-by: Claude Code (claude-fable-5-2)".to_string(),
            format!("Ktesio-Task: {t}"),
            format!("Ktesio-Slice: {slice}"),
            REVIEW.to_string(),
        ]
    );
    assert!(
        r.message()
            .starts_with("Rename a's only line\n\nIt said one.\n\nAssisted-by: "),
        "{}",
        r.message()
    );
    // A subject with a colon is not taken for a trailer block.
    r.put("src/a.txt", "three\n");
    r.ok(
        &[
            "verify",
            &t,
            "--commit",
            "-m",
            "Fix: the line again",
            "--json",
        ],
        "",
    );
    assert!(
        r.message()
            .starts_with("Fix: the line again\n\nKtesio-Task: "),
        "{}",
        r.message()
    );
    let o = r.run(
        &["verify", &t, "--commit", "--message", "-", "--json"],
        " \n",
    );
    assert_eq!(o.status.code(), Some(2), "an empty stdin is no message");
}

/// int-74q2qm#ac2, int-5fdy3m#ac1: the MCP `verify` tool takes the same `message`, and its
/// schema says so.
#[test]
fn mcp_verify_takes_a_message() {
    let tools = ktesio_mcp::tools();
    let verify = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "verify")
        .unwrap();
    assert_eq!(
        verify["inputSchema"]["properties"]["message"]["type"], "string",
        "{verify}"
    );

    let r = Repo::new("mcp");
    let (t, slice) = r.task();
    r.put("src/a.txt", "two\n");
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "verify",
        "arguments": {"task": t, "commit": true, "message": "Say what a is, over MCP"}
    }});
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_string(),
        call.to_string(),
    ]
    .join("\n");
    let o = r.run(&["mcp"], &input);
    assert!(o.status.success());
    let reply: Value =
        serde_json::from_str(String::from_utf8_lossy(&o.stdout).lines().last().unwrap()).unwrap();
    let out: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(out["next"], "done", "{reply}");
    assert_eq!(
        r.message().trim_end(),
        format!("Say what a is, over MCP\n\nKtesio-Task: {t}\nKtesio-Slice: {slice}\n{REVIEW}")
    );
}

/// int-74q2qm#ac3: a message with nothing to commit under it is refused
/// before any check runs.
#[test]
fn a_message_needs_a_commit_of_its_own() {
    let r = Repo::new("refused");
    let (t, _) = r.task();
    r.put("src/a.txt", "two\n");
    let o = r.run(&["verify", &t, "--message", "Say what a is", "--json"], "");
    assert_eq!(o.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("--commit"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let o = r.run(&["verify", &t, "--commit", "--message", "", "--json"], "");
    assert_eq!(o.status.code(), Some(2));
    let o = r.run(&["verify", &t, "--commit", "-m"], "");
    assert_eq!(o.status.code(), Some(2), "-m needs its value");
    assert_eq!(r.git(&["log", "-1", "--format=%s"]).trim(), "start");
    r.ok(&["verify", &t, "--commit", "--json"], "");
}

/// int-74q2qm#ac4: a merge in progress keeps git's message, or takes the
/// one given, with no trailers either way.
#[test]
fn a_merge_keeps_gits_message_or_takes_the_one_given() {
    let r = Repo::new("merge-message");
    let (t, _) = r.task();
    r.put("src/a.txt", "two\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    let merge = |branch: &str, file: &str| {
        r.git(&["checkout", "-q", "-b", branch, "HEAD~1"]);
        r.put(file, "side\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "side work"]);
        r.git(&["checkout", "-q", "-"]);
        r.git(&["merge", "-q", "--no-commit", "--no-ff", branch]);
    };

    merge("side", "src/c.txt");
    let v = r.ok(&["verify", "merge", "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    assert!(
        r.git(&["log", "-1", "--format=%s"])
            .starts_with("Merge branch 'side'"),
        "{}",
        r.message()
    );

    merge("other", "src/d.txt");
    let v = r.ok(
        &[
            "verify",
            "merge",
            "--commit",
            "-m",
            "Merge other: take its d\n\nWhy it was merged.",
            "--json",
        ],
        "",
    );
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(
        r.message().trim_end(),
        "Merge other: take its d\n\nWhy it was merged."
    );
    assert_eq!(
        r.git(&["rev-list", "--parents", "-n1", "HEAD"])
            .split_whitespace()
            .count(),
        3,
        "a merge commit"
    );
}
