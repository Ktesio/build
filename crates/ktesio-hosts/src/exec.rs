//! Headless adapters: run one task on a host's CLI at a given model and
//! effort, and read back the real token use (and cost, when the host
//! reports it). Claude Code: `claude -p --output-format json`. Codex:
//! `codex exec --json`. Any other host: a command from `[run] cmd` that
//! gets the prompt on stdin.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ktesio_model::{Error, Result, Tier};
use serde::Serialize;
use serde_json::Value;

/// Tools a headless Claude Code task may use without a prompt.
const CLAUDE_TOOLS: &str = "Read Edit Write Glob Grep Bash";

#[derive(Clone, Debug, Default, Serialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Reported by the host (Claude Code); None when it reports none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usd: Option<f64>,
    /// The model that actually ran, when the host says.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
}

impl Usage {
    /// Every token the task moved, cached or not.
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ExecOut {
    pub ok: bool,
    /// The host's last message, cut to 2,000 bytes.
    pub reply: String,
    pub usage: Usage,
    pub ms: u64,
}

/// What runs a task: a known host or a custom command.
#[derive(Clone, Debug)]
pub enum Runner {
    Claude,
    Codex { profile: bool },
    Cmd(String),
}

impl Runner {
    /// The argv for one task on this tier.
    pub fn argv(&self, tier_name: &str, t: &Tier) -> Vec<String> {
        let s = |x: &str| x.to_string();
        match self {
            Runner::Claude => {
                let mut v = vec![s("claude"), s("-p"), s("--output-format"), s("json")];
                if !t.model.is_empty() && t.model != "default" {
                    v.extend([s("--model"), t.model.clone()]);
                }
                if !t.effort.is_empty() {
                    v.extend([s("--effort"), t.effort.clone()]);
                }
                // The pack is in the prompt, so no MCP servers are needed;
                // nothing may wait on a permission prompt.
                v.extend([
                    s("--permission-mode"),
                    s("acceptEdits"),
                    s("--permission-prompts"),
                    s("none"),
                    s("--allowedTools"),
                    s(CLAUDE_TOOLS),
                    s("--strict-mcp-config"),
                    s("--no-session-persistence"),
                ]);
                v
            }
            Runner::Codex { profile } => {
                let mut v = vec![
                    s("codex"),
                    s("exec"),
                    s("--json"),
                    s("--sandbox"),
                    s("workspace-write"),
                ];
                if *profile {
                    v.extend([s("--profile"), format!("kb-{tier_name}")]);
                } else {
                    if !t.model.is_empty() && t.model != "default" {
                        v.extend([s("-m"), t.model.clone()]);
                    }
                    if !t.effort.is_empty() {
                        v.extend([s("-c"), format!("model_reasoning_effort={}", t.effort)]);
                    }
                }
                v.push(s("-"));
                v
            }
            Runner::Cmd(c) => vec![s("sh"), s("-c"), c.clone()],
        }
    }

    pub fn key(&self) -> &str {
        match self {
            Runner::Claude => "claude",
            Runner::Codex { .. } => "codex",
            Runner::Cmd(_) => "cmd",
        }
    }
}

fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

/// Claude Code's `--output-format json` result object.
pub fn parse_claude(stdout: &str) -> (bool, String, Usage) {
    let v: Value = stdout
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str(l).ok())
        .or_else(|| serde_json::from_str(stdout).ok())
        .unwrap_or(Value::Null);
    let us = &v["usage"];
    let usage = Usage {
        input: u(us, "input_tokens"),
        output: u(us, "output_tokens"),
        cache_read: u(us, "cache_read_input_tokens"),
        cache_write: u(us, "cache_creation_input_tokens"),
        usd: v.get("total_cost_usd").and_then(Value::as_f64),
        model: v
            .get("modelUsage")
            .and_then(Value::as_object)
            .and_then(|m| {
                m.iter()
                    .max_by_key(|(_, x)| u(x, "outputTokens"))
                    .map(|(k, _)| k.clone())
            })
            .unwrap_or_default(),
    };
    let ok = v.get("type").and_then(Value::as_str) == Some("result")
        && v.get("is_error").and_then(Value::as_bool) == Some(false);
    let reply = v
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    (ok, reply, usage)
}

/// Codex `exec --json` events: usage is summed over `turn.completed`.
pub fn parse_codex(stdout: &str) -> (bool, String, Usage) {
    let mut usage = Usage::default();
    let mut reply = String::new();
    let mut done = false;
    let mut failed = false;
    for l in stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else {
            continue;
        };
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "turn.completed" => {
                let us = &v["usage"];
                let cached = u(us, "cached_input_tokens");
                usage.input += u(us, "input_tokens").saturating_sub(cached);
                usage.cache_read += cached;
                usage.cache_write += u(us, "cache_write_input_tokens");
                usage.output += u(us, "output_tokens");
                done = true;
            }
            "turn.failed" | "error" => failed = true,
            "item.completed" if v["item"]["type"] == "agent_message" => {
                reply = v["item"]["text"].as_str().unwrap_or("").to_string();
            }
            _ => {}
        }
    }
    (done && !failed, reply, usage)
}

fn clip(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let mut e = n;
    while !s.is_char_boundary(e) {
        e -= 1;
    }
    s[..e].to_string()
}

/// Run one task: prompt on stdin, in `root`, killed after `timeout_s`.
pub fn exec(
    runner: &Runner,
    root: &Path,
    tier_name: &str,
    tier: &Tier,
    prompt: &str,
    timeout_s: u64,
    env: &[(&str, String)],
) -> Result<ExecOut> {
    let t0 = Instant::now();
    let argv = runner.argv(tier_name, tier);
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        c.env(k, v);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c
        .spawn()
        .map_err(|e| Error::env(format!("{}: {e} (is it installed and on PATH?)", argv[0])))?;
    let mut stdin = child.stdin.take().expect("piped");
    let p = prompt.to_string();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(p.as_bytes());
    });
    let mut so = child.stdout.take().expect("piped");
    let mut se = child.stderr.take().expect("piped");
    let ro = std::thread::spawn(move || {
        let mut b = String::new();
        let _ = so.read_to_string(&mut b);
        b
    });
    let re = std::thread::spawn(move || {
        let mut b = String::new();
        let _ = se.read_to_string(&mut b);
        b
    });
    let limit = Duration::from_secs(timeout_s.max(1));
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if t0.elapsed() >= limit {
            #[cfg(unix)]
            {
                let _ = Command::new("kill")
                    .args(["-s", "KILL", "--", &format!("-{}", child.id())])
                    .stderr(Stdio::null())
                    .status();
            }
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = writer.join();
    let stdout = ro.join().unwrap_or_default();
    let stderr = re.join().unwrap_or_default();
    let exited_ok = status.is_some_and(|s| s.success());
    let (ok, reply, usage) = match runner {
        Runner::Claude => parse_claude(&stdout),
        Runner::Codex { .. } => parse_codex(&stdout),
        Runner::Cmd(_) => (exited_ok, stdout.trim().to_string(), Usage::default()),
    };
    let mut reply = reply;
    if status.is_none() {
        reply = format!("timed out after {timeout_s} s");
    } else if !exited_ok && reply.is_empty() {
        reply = stderr
            .lines()
            .rev()
            .take(20)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
    }
    Ok(ExecOut {
        ok: ok && exited_ok,
        reply: clip(&reply, 2000),
        usage,
        ms: t0.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_json() {
        let out = r#"{"type":"result","subtype":"success","is_error":false,"result":"Ok.","total_cost_usd":0.00607787,"usage":{"input_tokens":2,"cache_creation_input_tokens":29150,"cache_read_input_tokens":24467,"output_tokens":6},"modelUsage":{"claude-haiku-5-5":{"outputTokens":6}}}"#;
        let (ok, reply, u) = parse_claude(out);
        assert!(ok);
        assert_eq!(reply, "Ok.");
        assert_eq!(
            (u.input, u.output, u.cache_read, u.cache_write),
            (2, 6, 24467, 29150)
        );
        assert_eq!(u.usd, Some(0.00607787));
        assert_eq!(u.model, "claude-haiku-5-5");
        assert_eq!(u.total(), 53625);
    }

    #[test]
    fn codex_jsonl() {
        let out = "{\"type\":\"thread.started\",\"thread_id\":\"x\"}\n{\"type\":\"turn.started\"}\n{\"type\":\"item.completed\",\"item\":{\"id\":\"item_0\",\"type\":\"agent_message\",\"text\":\"Ok\"}}\n{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":15014,\"cached_input_tokens\":14000,\"cache_write_input_tokens\":0,\"output_tokens\":3,\"reasoning_output_tokens\":2}}\n";
        let (ok, reply, u) = parse_codex(out);
        assert!(ok);
        assert_eq!(reply, "Ok");
        assert_eq!((u.input, u.cache_read, u.output), (1014, 14000, 3));
        assert_eq!(u.usd, None);
    }

    #[test]
    fn argv_per_host() {
        let t = Tier::new("haiku", "low");
        let a = Runner::Claude.argv("fast", &t).join(" ");
        assert!(
            a.starts_with("claude -p --output-format json --model haiku --effort low"),
            "{a}"
        );
        let t = Tier::new("default", "high");
        let a = Runner::Codex { profile: false }.argv("deep", &t).join(" ");
        assert_eq!(
            a,
            "codex exec --json --sandbox workspace-write -c model_reasoning_effort=high -"
        );
        let a = Runner::Codex { profile: true }.argv("deep", &t).join(" ");
        assert_eq!(
            a,
            "codex exec --json --sandbox workspace-write --profile kb-deep -"
        );
    }

    #[test]
    fn custom_command() {
        let d = std::env::temp_dir();
        let out = exec(
            &Runner::Cmd("cat; echo \" $KT_X\"".into()),
            &d,
            "fast",
            &Tier::new("m", "low"),
            "hello",
            5,
            &[("KT_X", "y".into())],
        )
        .unwrap();
        assert!(out.ok);
        assert_eq!(out.reply, "hello y");
    }
}
