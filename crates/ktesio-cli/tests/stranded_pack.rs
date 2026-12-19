//! Task packs and headless prompts must agree with the intent the slice was planned for.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const ORIGINAL: &str = "int-aaaaaa";
const OPPOSITE: &str = "ac1: Transfers are free.";
const REMOVED: &str = "ac2: Transfers appear on the statement.";

struct Repo {
    dir: PathBuf,
    task: String,
    slice: String,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Repo {
    fn planned(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-stranded-pack-{name}-{}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let mut r = Self {
            dir,
            task: String::new(),
            slice: String::new(),
        };
        let root = r.dir.join("repo");
        fs::create_dir_all(root.join(".ktesio/intents")).unwrap();
        fs::create_dir(r.dir.join("home")).unwrap();
        fs::write(
            root.join("ktesio.toml"),
            r#"
[index]
model = "off"
[run]
cmd = 'cat > "$HOME/host-prompt" && exit 1'
"#,
        )
        .unwrap();
        fs::write(root.join(".gitignore"), ".ktesio/cache/\n").unwrap();
        fs::write(root.join("fees.txt"), "Transfers\n").unwrap();
        fs::write(
            root.join(".ktesio/intents/int-aaaaaa.md"),
            r#"+++
id = "int-aaaaaa"
kind = "intent"
title = "Transfer fees"
created = "2026-12-01"
+++

ac1: Transfers cost one cent.
"#,
        )
        .unwrap();
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "t@example.com"],
            &["config", "user.name", "T"],
            &["add", "-A"],
            &["commit", "-qm", "start"],
        ] {
            let out = r.command("git").args(args).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
        }
        let plan = r.ok(&["plan"], &json!({
            "intent": ORIGINAL,
            "tasks": [{"goal": "Charge one cent", "files": ["fees.txt"], "check": "true", "acs": ["ac1"]}]
        }).to_string());
        r.task = plan["tasks"][0]["id"].as_str().unwrap().into();
        r.slice = plan["slice"].as_str().unwrap().into();
        r
    }

    fn command(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default());
        cmd
    }

    fn cli(&self, args: &[&str], body: &str) -> Output {
        let mut child = self
            .command(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(body.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn ok(&self, args: &[&str], body: &str) -> Value {
        let out = self.cli(args, body);
        assert!(out.status.success(), "{args:?}: {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn rewrite(&self, body: &str) -> String {
        self.ok(
            &[
                "record",
                "intent",
                "--supersedes",
                ORIGINAL,
                "--title",
                "New transfer rules",
            ],
            body,
        )["id"]
            .as_str()
            .unwrap()
            .into()
    }

    fn guidance(&self, message: &str, live: &str) {
        for want in [
            ORIGINAL,
            live,
            &format!("ktb plan --close {}", self.slice),
            &format!("plan {live}"),
        ] {
            assert!(message.contains(want), "missing {want:?} in {message}");
        }
    }

    fn refused(&self, out: Output, live: &str) {
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
        self.guidance(&String::from_utf8_lossy(&out.stderr), live);
    }
}

// int-62p65y#ac1
#[test]
fn cli_refuses_opposite_checks_before_the_first_pack() {
    let r = Repo::planned("cli-cold");
    let live = r.rewrite(OPPOSITE);
    r.refused(r.cli(&["pack", &r.task], ""), &live);
}

// int-62p65y#ac1
#[test]
fn cli_refuses_removed_checks_after_a_cache_hit() {
    let r = Repo::planned("cli-warm");
    let args = ["pack", &r.task];
    r.ok(&args, "");
    assert_eq!(r.ok(&args, "")["cached"], true);
    let live = r.rewrite(REMOVED);
    r.refused(r.cli(&args, ""), &live);
}

// int-62p65y#ac1: with no git the sync keeps the old generation and cache key.
#[test]
fn a_cached_pack_cannot_hide_a_rewrite_when_sync_skips_the_checkout() {
    let r = Repo::planned("no-git");
    let args = ["pack", &r.task];
    r.ok(&args, "");
    let live = r.rewrite(OPPOSITE);
    let out = r
        .command(env!("CARGO_BIN_EXE_ktb"))
        .args(args)
        .arg("--json")
        .env("PATH", r.dir.join("home"))
        .output()
        .unwrap();
    r.refused(out, &live);
}

// Keep one server alive across the rewrite, including its in-memory record cache.
fn mcp_rewrite(r: &Repo, warm: bool, body: &str) {
    let mut child = r
        .command(env!("CARGO_BIN_EXE_ktb"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut call = |id: u32, method: &str, params: Value| {
        let msg = json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params});
        writeln!(input, "{msg}").unwrap();
        let reply: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(reply["id"], id, "{reply}");
        reply["result"].clone()
    };
    call(
        0,
        "initialize",
        json!({"protocolVersion":"2025-06-18", "capabilities":{}, "clientInfo":{"name":"test","version":"1"}}),
    );
    let mut pack = |id| {
        call(
            id,
            "tools/call",
            json!({"name":"pack", "arguments":{"task":r.task}}),
        )
    };
    if warm {
        pack(1);
        let hit = pack(2);
        let out: Value = serde_json::from_str(hit["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(out["cached"], true, "{hit}");
    }
    let live = r.rewrite(body);
    let reply = pack(3);
    drop(input);
    assert!(child.wait().unwrap().success());
    assert_eq!(reply["isError"], true, "{reply}");
    r.guidance(reply["content"][0]["text"].as_str().unwrap(), &live);
}

// int-62p65y#ac1
#[test]
fn mcp_refuses_removed_checks_before_the_first_pack() {
    mcp_rewrite(&Repo::planned("mcp-cold"), false, REMOVED);
}

// int-62p65y#ac1
#[test]
fn mcp_refuses_opposite_checks_after_a_cache_hit() {
    mcp_rewrite(&Repo::planned("mcp-warm"), true, OPPOSITE);
}

// int-62p65y#ac2
#[test]
fn status_moves_and_amendments_keep_the_task_usable() {
    let r = Repo::planned("move");
    let args = ["pack", &r.task];
    r.ok(&args, "");
    let moved = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            ORIGINAL,
            "--state",
            "in-progress",
        ],
        "",
    );
    let citation = format!(
        "{}#ac1: Transfers cost one cent.",
        moved["id"].as_str().unwrap()
    );
    assert!(
        r.ok(&args, "")["pack"]
            .as_str()
            .unwrap()
            .contains(&citation)
    );
    assert_eq!(r.ok(&args, "")["cached"], true);
    r.ok(&["plan"], &json!({"slice":r.slice, "amend":true, "tasks":[{"id":r.task, "goal":"Collect the transfer fee"}]}).to_string());
    let out = r.ok(&args, "");
    let text = out["pack"].as_str().unwrap();
    assert!(
        text.contains("Collect the transfer fee") && text.contains(&citation),
        "{text}"
    );
}

// int-62p65y#ac2
#[test]
fn a_rewrite_stops_run_before_the_host_gets_a_prompt() {
    let r = Repo::planned("run");
    let live = r.rewrite(OPPOSITE);
    let out = r.cli(&["run", &r.slice], "");
    assert!(
        !r.dir.join("home/host-prompt").exists(),
        "host started: {out:?}"
    );
    r.refused(out, &live);
}
