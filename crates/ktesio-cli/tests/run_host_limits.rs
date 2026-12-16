//! A rate limit or a spent quota that Codex or Copilot meets part way
//! through an attempt is the host's failure, not the model's (int-7kc2k6).
//!
//! The events are what the real CLIs printed on 2026-12-16 (Codex 0.177.4,
//! Copilot 1.0.84-4, each with its own retries) when a local stand-in for
//! their model API answered the first request with a tool call and every
//! later one with the error named here. No account was used. Ids, times and
//! events that say nothing of the error are left out.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use ktesio_store::rusqlite::Connection;
use serde_json::Value;

const CODEX_START: &str = r#"{"type":"thread.started","thread_id":"01a27d38-0000-7000-8000-000000000000"}
{"type":"turn.started"}
{"type":"item.started","item":{"id":"item_1","type":"command_execution","command":"/bin/zsh -lc 'echo hi'","aggregated_output":"","exit_code":null,"status":"in_progress"}}
{"type":"item.completed","item":{"id":"item_1","type":"command_execution","command":"/bin/zsh -lc 'echo hi'","aggregated_output":"hi\n","exit_code":0,"status":"completed"}}
"#;

const COPILOT_START: &str = r#"{"type":"assistant.turn_start","data":{"turnId":"0"}}
{"type":"assistant.message","data":{"model":"m1","content":"","toolRequests":[{"toolCallId":"call_1","name":"bash","arguments":{"command":"echo hi","description":"say hi"},"type":"function","intentionSummary":"say hi"}],"turnId":"0"}}
{"type":"assistant.turn_end","data":{"turnId":"0"}}
{"type":"assistant.turn_start","data":{"turnId":"1"}}
{"type":"assistant.turn_end","data":{"turnId":"1"}}
"#;

const COPILOT_END: &str = r#"{"type":"assistant.idle","data":{},"ephemeral":true}
{"type":"result","exitCode":1,"usage":{"premiumRequests":0,"totalApiDurationMs":5,"sessionDurationMs":6099,"codeChanges":{"linesAdded":0,"linesRemoved":0,"filesModified":[]}}}
"#;

/// Codex's events for a turn that failed with `msg`, after one retry.
fn codex(msg: &str) -> String {
    let line = |v: Value| format!("{v}\n");
    [
        CODEX_START.to_string(),
        line(
            serde_json::json!({"type": "error", "message": format!("Reconnecting... 1/1 ({msg})")}),
        ),
        line(serde_json::json!({"type": "error", "message": msg})),
        line(serde_json::json!({"type": "turn.failed", "error": {"message": msg}})),
    ]
    .concat()
}

fn copilot(data: &str) -> String {
    format!("{COPILOT_START}{{\"type\":\"session.error\",\"data\":{data}}}\n{COPILOT_END}")
}

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A committed repo on `host`, a stand-in that changes the task's file,
    /// prints `tmp/out` and exits 1.
    fn new(name: &str, host: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-limits-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo/.ktesio", "home", "tmp", "bin", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        exe::write_exe(
            r.dir.join("bin").join(host),
            "#!/bin/sh\ncat > /dev/null\necho half >> work.txt\necho x >> \"$FAKE_TMP/calls\"\ncat \"$FAKE_TMP/out\"\nexit 1\n",
        );
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        let tiers: String = ["fast", "balanced", "deep"]
            .iter()
            .map(|t| format!("{t} = {{ model = \"default\", effort = \"\" }}\n"))
            .collect();
        std::fs::write(
            r.dir.join("repo/ktesio.toml"),
            format!("[index]\nmodel = \"off\"\n\n[tiers.{host}]\n{tiers}"),
        )
        .unwrap();
        std::fs::write(r.dir.join("repo/.ktesio/.gitignore"), "cache/\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }

    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.dir.join("repo"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", self.dir.join("home"))
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}");
    }

    fn ktb(&self, args: &[&str], stdin: &str) -> Value {
        let mut ch = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/.ktesio"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.dir.join("bin").display()),
            )
            .env("FAKE_TMP", self.dir.join("tmp"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = ch.wait_with_output().unwrap();
        serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)))
    }

    /// Run one task, whose check never passes, on a host that prints `out`:
    /// the reply, how often the host started and how many outcomes count.
    fn run(&self, host: &str, out: &str) -> (Value, usize, i64) {
        std::fs::write(self.dir.join("tmp/out"), out).unwrap();
        let p =
            r#"{"tasks":[{"goal":"write the work file","files":["work.txt"],"check":"false"}]}"#;
        let slice = self.ktb(&["plan"], p)["slice"]
            .as_str()
            .unwrap()
            .to_string();
        let v = self.ktb(&["run", &slice, "--host", host], "");
        let calls = std::fs::read_to_string(self.dir.join("tmp/calls")).unwrap();
        let db = Connection::open(self.dir.join("repo/.ktesio/cache/index.db")).unwrap();
        let n = db
            .query_row("SELECT count(*) FROM outcomes", [], |r| r.get(0))
            .unwrap();
        (v, calls.lines().count(), n)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-7kc2k6#ac12: after work in the tree, each of these stops the run at
/// its first attempt, quotes the host, and counts no outcome.
#[test]
fn a_rate_limit_part_way_is_the_hosts_failure() {
    let mut cases: Vec<(&str, String, String)> = [
        // 429, the retries used up.
        "exceeded retry limit, last status: 429 Too Many Requests",
        // 429 `usage_limit_reached` on a ChatGPT plan.
        "You’ve hit your usage limit. Upgrade to Pro (https://chatgpt.com/explore/pro), visit https://chatgpt.com/settings/usage to purchase more credits or try again at Jan 15th, 2027 9:00 AM.",
        // 429 `insufficient_quota` on an API key.
        "Quota exceeded. Check your plan and billing details.",
        "Your workspace is out of credits. Ask your workspace owner to refill in order to continue.",
        "You hit your spend cap set by the owner of your workspace. Ask an owner to increase your spend cap to continue.",
        // `rate_limit_exceeded` inside a stream that had started.
        "rate limit exceeded: Rate limit reached for m1 on tokens per min (TPM): Limit 30000, Used 30000. Please try again in 0.2s.",
        // 503 and 500.
        "unexpected status 503 Service Unavailable: Service unavailable, url: http://127.0.0.1:18401/v1/responses",
        "Selected model is at capacity. Please try a different model.",
        "We’re currently experiencing high demand, which may cause temporary errors.",
    ]
    .into_iter()
    .map(|m| ("codex", codex(m), m.to_string()))
    .collect();
    let limited = "Failed to get response from the AI model; retried 5 times (total retry wait time: 5.37 seconds) Last error: 429 Rate limit reached for m1 in organization org-x on tokens per min (TPM): Limit 30000, Used 30000, Requested 900. Please try again in 1.8s.";
    cases.push((
        "copilot",
        copilot(&format!(
            r#"{{"errorType":"rate_limit","message":"{limited}","statusCode":429}}"#
        )),
        limited.into(),
    ));
    cases.push((
        "copilot",
        copilot(r#"{"errorType":"query","message":"402 Insufficient credits","statusCode":402}"#),
        "402 Insufficient credits".into(),
    ));
    for (i, (host, out, says)) in cases.iter().enumerate() {
        let r = Repo::new(&format!("stop-{i}"), host);
        let (v, calls, outcomes) = r.run(host, out);
        assert_eq!(v["stopped"], format!("host unavailable: {says}"), "{v}");
        assert_eq!(v["tasks"][0]["status"], "unavailable", "{v}");
        assert_eq!((calls, outcomes), (1, 0), "{v}");
        let s = r.ktb(&["status"], "");
        let slice = v["slice"].as_str().unwrap();
        assert_eq!(s["next"]["cmd"], format!("ktb run {slice}"), "{s}");
    }
}

/// int-7kc2k6#ac12: what the host got over, and what a bigger model could
/// pass, still counts as an attempt.
#[test]
fn other_errors_still_count_as_attempts() {
    let retried = "{\"type\":\"error\",\"message\":\"Reconnecting... 1/1 (exceeded retry limit, last status: 429 Too Many Requests)\"}\n";
    let usage = "{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":10,\"cached_input_tokens\":0,\"cache_write_input_tokens\":0,\"output_tokens\":5,\"reasoning_output_tokens\":0}}\n";
    let error = "{\"type\":\"session.error\",\"data\":{\"errorType\":\"rate_limit\",\"message\":\"429\",\"statusCode\":429}}\n";
    for (i, (host, out)) in [
        ("codex", format!("{CODEX_START}{retried}{usage}")),
        (
            "codex",
            codex(
                "Codex ran out of room in the model's context window. Start a new thread or clear earlier history before retrying.",
            ),
        ),
        // The session went on after its error.
        ("copilot", format!("{error}{COPILOT_START}{COPILOT_END}")),
        // A sub-agent's error.
        (
            "copilot",
            format!(
                "{COPILOT_START}{}{COPILOT_END}",
                error.replace("{\"type\"", "{\"agentId\":\"a1\",\"type\"")
            ),
        ),
    ]
    .iter()
    .enumerate()
    {
        let r = Repo::new(&format!("count-{i}"), host);
        let (v, calls, outcomes) = r.run(host, out);
        assert!(v.get("stopped").is_none(), "{v}");
        assert!(calls > 1 && outcomes > 0, "{calls} {outcomes} {v}");
    }
}
