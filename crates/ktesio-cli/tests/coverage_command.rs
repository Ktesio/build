//! A coverage floor needs both a successful command and a usable measurement.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    fn new(name: &str, command: &str) -> (Self, String) {
        let dir = std::env::temp_dir().join(format!("ktb-coverage-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let r = Self(dir);
        r.git(&["init", "-q"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "user.email", "t@example.com"]);
        fs::write(r.0.join(".gitignore"), ".ktesio/cache/\n").unwrap();
        fs::write(
            r.0.join("ktesio.toml"),
            format!(
                r#"
[index]
model = "off"
[verify]
detect = false
timeout_s = {timeout}
[[verify.rules]]
path = "a.txt"
coverage = 80.0
coverage_cmd = {command:?}
"#,
                timeout = if name == "timeout" { 1 } else { 15 }
            ),
        )
        .unwrap();
        fs::write(r.0.join("a.txt"), "one\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        let plan = r.tool(
            "plan",
            json!({"tasks": [{
                "goal": "Change a", "files": ["a.txt"], "check": "test -f a.txt"
            }]}),
        );
        fs::write(r.0.join("a.txt"), "two\n").unwrap();
        (r, plan["tasks"][0]["id"].as_str().unwrap().to_owned())
    }

    fn tool(&self, name: &str, arguments: Value) -> Value {
        let reply = ktesio_mcp::Server::new(self.0.clone())
            .handle(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": name, "arguments": arguments}
            }))
            .unwrap();
        assert_ne!(reply["result"]["isError"], true, "{reply}");
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn cli(&self, task: &str, code: i32) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .current_dir(&self.0)
            .args(["verify", task, "--commit", "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn status(&self, task: &str) -> String {
        let db = Connection::open(self.0.join(".ktesio/cache/index.db")).unwrap();
        db.query_row("SELECT status FROM tasks WHERE id=?1", [task], |row| {
            row.get(0)
        })
        .unwrap()
    }

    fn assert_only_task_check_cached(&self) {
        let db = Connection::open(self.0.join(".ktesio/cache/index.db")).unwrap();
        let count: i64 = db
            .query_row("SELECT count(*) FROM verify_cache", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}

// int-adt741#ac1, int-adt741#ac2: retry the same change through MCP after the CLI.
// Only the ordinary task check can be reused.
fn blocked(name: &str, command: &str, reason: &str) {
    let (r, task) = Repo::new(name, command);
    let head = r.git(&["rev-parse", "HEAD"]);
    for retry in [false, true] {
        let v = if retry {
            r.tool("verify", json!({"task": task, "commit": true}))
        } else {
            r.cli(&task, 1)
        };
        assert_eq!(v["pass"], false, "{v}");
        assert_ne!(v["next"], "done", "{v}");
        assert!(v.get("sha").is_none(), "{v}");
        assert!(v["failure"].as_str().unwrap().contains(reason), "{v}");
        let ran = &v["ran"][1];
        assert_eq!(ran["cmd"], command, "{v}");
        assert_eq!(
            ran["why"], "[[verify.rules]] coverage floor for a.txt",
            "{v}"
        );
        assert_ne!(ran["cached"], true, "{v}");
        r.assert_only_task_check_cached();
        if retry {
            assert_eq!(v["ran"][0]["cached"], true, "{v}");
        }
        assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
        assert_ne!(r.status(&task), "done");
    }
}

/// int-adt741#ac1
#[test]
fn a_high_number_cannot_rescue_a_failed_command() {
    blocked("exit", "echo 99%; exit 1", "coverage command failed");
}

/// int-adt741#ac1
#[test]
fn a_high_number_cannot_rescue_a_timeout() {
    blocked("timeout", "echo 99%; sleep 5", "coverage command timed out");
}

/// int-adt741#ac1: the task check succeeds, but the same command run for
/// coverage produces no measurement.
#[test]
fn a_cached_task_check_cannot_satisfy_the_floor() {
    blocked("shared", "test -f a.txt", "no percentage");
}

/// int-adt741#ac1
#[test]
fn only_a_finite_percentage_in_range_can_pass() {
    for (name, value) in [
        ("high", "101"),
        ("negative", "-1"),
        ("nan", "NaN"),
        ("infinite", "inf"),
    ] {
        blocked(name, &format!("echo {value}%"), "invalid percentage");
    }
}

/// int-adt741#ac1
#[test]
fn the_final_percentage_must_be_present_and_well_formed() {
    blocked("missing", "echo no-data", "no percentage");
    blocked("malformed", "echo 99% total 8x%", "invalid percentage");
    blocked("low", "echo 99% total 79.9999999999%", "under");
}

/// int-adt741#ac2
#[test]
fn a_successful_last_percentage_at_or_above_the_floor_commits() {
    for (name, value) in [("cli", "80.0"), ("mcp", "80.0"), ("maximum", "100")] {
        let (r, task) = Repo::new(name, &format!("echo 10% total {value}% lines"));
        let v = if name == "cli" {
            r.cli(&task, 0)
        } else {
            r.tool("verify", json!({"task": task, "commit": true}))
        };
        assert_eq!(v["pass"], true, "{v}");
        assert_eq!(v["next"], "done", "{v}");
        assert_eq!(v["sha"], r.git(&["rev-parse", "HEAD"]), "{v}");
        assert_eq!(r.status(&task), "done");
    }
}

/// int-adt741#ac1: never use the head of a capped log as a final result.
#[test]
fn the_final_measurement_must_survive_log_truncation() {
    // The total falls between the saved head and tail of the log.
    let cmd = r#"echo 99%; dd if=/dev/zero bs=1200000 count=1 2>/dev/null; echo; echo 42%; dd if=/dev/zero bs=4500000 count=1 2>/dev/null; echo"#;
    blocked("capped", cmd, "no percentage");
    let (r, task) = Repo::new("capped-total", &format!("{cmd}; echo 85%"));
    let v = r.cli(&task, 0);
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(v["sha"], r.git(&["rev-parse", "HEAD"]), "{v}");
}
