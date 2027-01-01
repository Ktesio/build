//! Headless adapters: run one task on a host's CLI at a given model and
//! effort, and read back the real token use (and cost, when the host
//! reports it). Claude Code: `claude -p --output-format stream-json`.
//! Codex: `codex exec --json`. OpenCode: `opencode run --format json`. Any
//! other host: a command from `[run] cmd` that gets the prompt on stdin.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ktesio_model::{Error, Result, Tier};
use serde::Serialize;
use serde_json::Value;

/// Tools a headless Claude Code task may use without a prompt.
const CLAUDE_TOOLS: &str = "Read Edit Write Glob Grep Bash";

/// Commands a headless session may not run: they change the machine
/// outside the repo (system packages, global installs, toolchains). Passed
/// as deny rules to hosts that take them; Codex runs in its workspace-write
/// sandbox instead.
pub const DENY: &[&str] = &[
    "sudo",
    "brew install",
    "brew reinstall",
    "brew upgrade",
    "brew uninstall",
    "brew tap",
    "brew link",
    "port install",
    "apt install",
    "apt-get install",
    "dnf install",
    "yum install",
    "pacman -S",
    "snap install",
    "npm install -g",
    "npm install --global",
    "npm i -g",
    "pnpm add -g",
    "yarn global",
    "pip install --user",
    "pip3 install --user",
    "pipx install",
    "uv tool install",
    "cargo install",
    "go install",
    "gem install",
    "rustup toolchain",
    "rustup default",
    "rustup update",
    "rustup override",
    "rustup component",
    "rustup target",
    "mise use -g",
    "mise use --global",
    "asdf global",
];

#[derive(Clone, Debug, Default, Serialize)]
pub struct Usage {
    /// Preserve the provider for each request across Codex session changes.
    #[serde(skip)]
    pub provider: String,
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
    /// Stopped for taking too long or for changing no file (a looping agent).
    pub stuck: bool,
    /// The host's last message, cut to 2,000 bytes.
    pub reply: String,
    /// An error the host itself reported (an OpenCode `error` event the run
    /// did not recover from), cut to 500 bytes; empty when none.
    pub error: String,
    pub usage: Usage,
    /// Separate API model totals when a session used more than one.
    #[serde(skip)]
    pub model_usage: Vec<Usage>,
    pub ms: u64,
    /// Ended because ktb caught SIGINT, SIGTERM or SIGHUP
    /// ([`ktesio_model::signal::caught`]) while it ran.
    pub interrupted: bool,
    /// The host failed, not the model: it exited without success having
    /// produced no output tokens and changed nothing in the work tree, or
    /// it reported an error from its model API with a status ([`api_error`]),
    /// also in a result it lingered after. Never set for a call that was
    /// stopped, timed out or interrupted.
    pub host_failed: bool,
    /// With `host_failed`: the line by which the host's CLI refused the
    /// command line ktb gave it ([`refused_flag`]), so a later try fails the
    /// same way. Empty otherwise.
    pub refused: String,
}

/// Names a file where [`exec`] lists the process group of each child it
/// starts; set by a goal run for the session it starts.
pub const PIDS_ENV: &str = ktesio_model::signal::GOAL_PIDS_ENV;

/// The process groups (on Windows, the processes) a pids file lists
/// ([`ktesio_model::signal::list`]) that may be signalled: a line `pid
/// start` whose pid still names the process that started then, is above 1,
/// fits a `pid_t` and is not this process, its parent (the shell or agent
/// that started ktb) or either one's group. The file sits in the repo,
/// where an agent can write, and `kill -- -1` reaches every process of the
/// user, `-0` ktb's own group. A line with no start time, as older builds
/// wrote, says nothing about who has the pid now.
pub fn listed_groups(text: &str) -> Vec<u32> {
    let (others, _) = listed_alive(text, ktesio_model::signal::started);
    others.into_iter().map(|(n, _)| n).collect()
}

/// A line of a pids file: a pid and when its process started.
type Line = (u32, u64);

/// The lines of [`listed_groups`], then those it leaves out only because
/// they are ktb's own or its parent's; `started` gives a pid's start now.
fn listed_alive(text: &str, started: impl Fn(u32) -> Option<u64>) -> (Vec<Line>, Vec<Line>) {
    let own = ktesio_model::signal::protected();
    text.lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let pid = f.next()?.parse::<u32>().ok()?;
            let at = f.next()?.parse::<u64>().ok()?;
            f.next().is_none().then_some((pid, at))
        })
        .filter(|(n, at)| *n > 1 && *n <= i32::MAX as u32 && started(*n) == Some(*at))
        .partition(|(n, _)| !own.contains(n))
}

/// How long what [`kill_listed`] ends gets to be gone after SIGTERM, and
/// again after SIGKILL.
const GONE: Duration = Duration::from_secs(2);

/// What [`kill_listed`] found running.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Left {
    /// Process groups it ended.
    pub ended: usize,
    /// Those this ktb runs in itself (the goal session that started it),
    /// which only a ktb outside them can end. They stay on the list.
    pub kept: usize,
}

/// End the process groups a pids file lists ([`listed_groups`]; on Windows
/// each process with its tree) and wait until they are gone. SIGTERM comes
/// first, on which git takes its `index.lock` away. The file is removed,
/// unless something on it has to stay ([`Left::kept`]). [`exec`] takes each
/// child off the list once it is reaped, so what is left, once the run that
/// wrote it is gone, are orphans.
pub fn kill_listed(file: &Path) -> Left {
    use ktesio_model::signal;
    let _lock = signal::lock_pids(file);
    let text = if file.is_symlink() {
        // Not ktb's: only the link goes.
        String::new()
    } else {
        std::fs::read_to_string(file).unwrap_or_default()
    };
    let (others, own) = listed_alive(&text, signal::started);
    let mut here: Vec<i32> = others
        .iter()
        .map(|(n, _)| {
            if cfg!(windows) {
                *n as i32
            } else {
                -(*n as i32)
            }
        })
        .collect();
    let end = |here: &mut Vec<i32>, sig| {
        here.iter().for_each(|t| {
            signal::kill(*t, sig);
        });
        let asked = Instant::now();
        loop {
            here.retain(|t| signal::kill(*t, signal::PROBE));
            if here.is_empty() || asked.elapsed() >= GONE {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // Windows has no SIGTERM, and PROBE finds nothing there.
    if !cfg!(windows) {
        end(&mut here, signal::SIGTERM);
    }
    end(&mut here, signal::SIGKILL);
    let keep: String = own.iter().map(|(n, at)| format!("{n} {at}\n")).collect();
    let _ = if keep.is_empty() {
        std::fs::remove_file(file)
    } else {
        ktesio_model::write_atomic(file, keep.as_bytes())
    };
    Left {
        ended: others.len(),
        kept: own.len(),
    }
}

/// What a [`Watcher`] tells a running call to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Watch {
    Go,
    /// End it now, as at its time limit; its usage so far still counts.
    Stop,
}

/// Called every [`WATCH_EVERY`] while a call runs, with its usage so far
/// (Claude streams and `ktesio-usage:` lines, read once per complete line
/// as it arrives; zero for hosts that report at the end) and its process
/// group. Time spent inside the call (a paused session waiting for an
/// answer, say) doesn't count toward the call's time limit or stall.
pub type Watcher<'a> = &'a mut dyn FnMut(&Usage, u32) -> Watch;

pub const WATCH_EVERY: Duration = Duration::from_secs(2);

/// A wait-loop pause longer than this, ktb's own look at the work tree
/// aside, means the process itself was stopped; it doesn't count toward
/// limits.
const GAP: Duration = Duration::from_secs(5);

/// How long one attempt may run.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub timeout_s: u64,
    /// Seconds without a file change before the attempt counts as stuck; 0 = off.
    pub stall_s: u64,
    /// The call runs a nested `ktb run` (a goal session): interrupted, its
    /// group gets [`NEST_GRACE`] to end, not [`TERM_GRACE`].
    pub nests: bool,
}

/// What runs a task: a known host or a custom command.
#[derive(Clone, Debug)]
pub enum Runner {
    Claude,
    Codex {
        /// Where to look for profiles when the repo configures Codex tiers.
        home: Option<std::path::PathBuf>,
    },
    Copilot,
    /// The ZCode CLI command: `zcode`, or `node <app>/zcode.cjs`.
    Zcode(Vec<String>),
    Opencode,
    Gemini,
    Aider,
    Cmd(String),
}

/// The environment variable `opencode run` reads an inline config from.
const OPENCODE_CONFIG_ENV: &str = "OPENCODE_CONFIG_CONTENT";

/// The inline OpenCode config a headless run gets: one bash deny rule per
/// [`DENY`] entry (dec-1zy47j). A user config already in the environment
/// (`existing`, a JSON object) keeps its other keys; our deny rules win over
/// its bash rules. Unset, empty or not an object: our config alone.
fn opencode_config(existing: Option<&str>) -> String {
    let mut root: serde_json::Map<String, Value> = existing
        .filter(|s| !s.trim().is_empty())
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default();
    let (mut perm, mut bash) = match root.remove("permission") {
        Some(Value::Object(p)) => {
            let bash = match p.get("bash") {
                Some(Value::Object(b)) => b.clone(),
                Some(Value::String(s)) => {
                    serde_json::Map::from_iter([("*".to_string(), Value::from(s.as_str()))])
                }
                _ => serde_json::Map::new(),
            };
            (p, bash)
        }
        _ => (serde_json::Map::new(), serde_json::Map::new()),
    };
    // OpenCode takes the last matching rule: move ours to the end so no
    // earlier user wildcard can follow and win.
    for c in DENY {
        let k = format!("{c} *");
        bash.shift_remove(&k);
        bash.insert(k, Value::from("deny"));
    }
    perm.insert("bash".into(), Value::Object(bash));
    root.insert("permission".into(), Value::Object(perm));
    Value::Object(root).to_string()
}

/// In an argv: replaced by the prompt (the host takes it as an argument,
/// not on stdin).
const PROMPT_ARG: &str = "\u{0}prompt";
/// In an argv: replaced by a fresh file the host writes its usage to.
const USAGE_ARG: &str = "\u{0}usage";

/// The longest prompt a host gets as an argument. Linux takes 128 KiB in
/// one argument; Windows 32,767 characters in the whole command line.
const ARG_PROMPT: usize = if cfg!(windows) { 16 << 10 } else { 96 << 10 };

/// A prompt on disk while a host that takes it no other way runs.
struct PromptFile(std::path::PathBuf);

impl Drop for PromptFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Put the prompt into an argv: in place of [`PROMPT_ARG`], or, past
/// [`ARG_PROMPT`], as `runner` takes a long one (dec-wrbz5y). Copilot and
/// OpenCode read it from stdin when the command line has none. ZCode reads
/// no stdin, so its argument names a file in `root`'s cache, which the
/// caller keeps until the call ends. Whether the prompt goes on stdin.
fn place_prompt(
    runner: &Runner,
    argv: &mut Vec<String>,
    root: &Path,
    prompt: &str,
) -> Result<(bool, Option<PromptFile>)> {
    let Some(i) = argv.iter().position(|a| a == PROMPT_ARG) else {
        return Ok((true, None));
    };
    if prompt.len() <= ARG_PROMPT {
        argv[i] = prompt.to_string();
        return Ok((false, None));
    }
    if matches!(runner, Runner::Copilot | Runner::Opencode) {
        // With the `-p` or `--` before it.
        argv.drain(i - 1..=i);
        return Ok((true, None));
    }
    let f = root.join(format!(".ktesio/cache/prompt-{}.md", std::process::id()));
    let failed = |e| Error::env(format!("{}: {e}", f.display()));
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(failed)?;
    }
    let _ = std::fs::remove_file(&f);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&f)
        .map_err(failed)?;
    file.write_all(prompt.as_bytes()).map_err(failed)?;
    argv[i] = format!(
        "Your task is in the file {}. Read all of it first, in parts if it is long, then do what it says. Do not change that file.",
        f.display()
    );
    Ok((false, Some(PromptFile(f))))
}

/// Why a host did not start.
fn spawn_error(bin: &str, on_stdin: bool, prompt: &str, e: &std::io::Error) -> Error {
    // Windows says ERROR_FILENAME_EXCED_RANGE, which has no kind of its own.
    let too_long = e.kind() == std::io::ErrorKind::ArgumentListTooLong
        || (cfg!(windows) && e.raw_os_error() == Some(206));
    Error::env(if !too_long {
        format!("{bin}: {e} (is it installed and on PATH?)")
    } else if on_stdin {
        format!("{bin}: its arguments and environment are too long for this system: {e}")
    } else {
        format!(
            "{bin}: prompt too long: its {} bytes, the other arguments and the environment are more than this system takes: {e}",
            prompt.len()
        )
    })
}

/// The host's binary: `KTESIO_<HOST>_BIN` when set (an absolute path that
/// survives a shell that resets PATH), else the name on PATH.
fn bin(name: &str) -> String {
    std::env::var(format!("KTESIO_{}_BIN", name.to_ascii_uppercase()))
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| name.to_string())
}

fn codex_model(model: &str) -> Option<&str> {
    (!model.is_empty() && model != "default").then_some(model)
}

impl Runner {
    /// Only a repo with Codex tiers can opt into user-level tier profiles.
    pub fn codex(cfg: &ktesio_model::Config) -> Self {
        let home = cfg
            .tiers
            .get("codex")
            .and_then(|_| crate::Env::from_process().host_home(crate::Host::Codex));
        Self::Codex { home }
    }

    /// Codex starts in the repo root. Resolve its home in ktb's working
    /// directory first, with the last child override taking precedence.
    fn launch_argv(
        &self,
        tier_name: &str,
        tier: &Tier,
        env: &[(&str, String)],
    ) -> Result<(Vec<String>, Option<std::path::PathBuf>)> {
        let Self::Codex { home } = self else {
            return Ok((self.argv(tier_name, tier), None));
        };
        let path = env
            .iter()
            .rev()
            .find(|(k, _)| *k == "CODEX_HOME")
            .map(|(_, v)| std::ffi::OsString::from(v))
            .or_else(|| std::env::var_os("CODEX_HOME"));
        let Some(path) = path.filter(|p| !p.is_empty()) else {
            return Ok((self.argv(tier_name, tier), None));
        };
        let path = std::path::absolute(path)?;
        // A home alone doesn't enable profiles in a repo without Codex tiers.
        let runner = Self::Codex {
            home: home.as_ref().map(|_| path.clone()),
        };
        Ok((runner.argv(tier_name, tier), Some(path)))
    }

    /// A profile can belong to another repo. Check just the two settings
    /// the task controls, leaving any other manual settings alone.
    pub fn codex_profile_matches(&self, tier: &str, model: &str, effort: &str) -> bool {
        #[derive(serde::Deserialize)]
        struct Profile {
            model: Option<String>,
            model_reasoning_effort: String,
        }

        let Self::Codex { home: Some(home) } = self else {
            return false;
        };
        if !matches!(tier, "fast" | "balanced" | "deep") {
            return false;
        }
        let path = home.join(format!("ktb-{tier}.config.toml"));
        if !path.is_file() {
            return false;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return false;
        };
        toml::from_str::<Profile>(&text).is_ok_and(|p| {
            p.model.as_deref() == codex_model(model) && p.model_reasoning_effort == effort
        })
    }

    /// The argv for one task on this tier.
    pub fn argv(&self, tier_name: &str, t: &Tier) -> Vec<String> {
        let s = |x: &str| x.to_string();
        match self {
            Runner::Claude => {
                // Streamed, so a killed attempt still shows the tokens it used.
                let mut v = vec![
                    bin("claude"),
                    s("-p"),
                    s("--output-format"),
                    s("stream-json"),
                    s("--verbose"),
                ];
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
                    s("--disallowedTools"),
                ]);
                v.extend(DENY.iter().map(|c| format!("Bash({c}:*)")));
                v
            }
            Runner::Codex { .. } => {
                let mut v = vec![
                    bin("codex"),
                    s("exec"),
                    s("--json"),
                    s("--sandbox"),
                    s("workspace-write"),
                ];
                if self.codex_profile_matches(tier_name, &t.model, &t.effort) {
                    v.extend([s("--profile"), format!("ktb-{tier_name}")]);
                } else {
                    if let Some(model) = codex_model(&t.model) {
                        v.extend([s("-m"), s(model)]);
                    }
                    if !t.effort.is_empty() {
                        v.extend([s("-c"), format!("model_reasoning_effort={}", t.effort)]);
                    }
                }
                v.push(s("-"));
                v
            }
            Runner::Copilot => {
                let mut v = vec![
                    bin("copilot"),
                    s("-p"),
                    s(PROMPT_ARG),
                    s("--output-format"),
                    s("json"),
                    s("--usage-output-file"),
                    s(USAGE_ARG),
                ];
                if !t.model.is_empty() && t.model != "default" {
                    v.extend([s("--model"), t.model.clone()]);
                }
                if !t.effort.is_empty() {
                    v.extend([s("--effort"), t.effort.clone()]);
                }
                // The pack is in the prompt; nothing may wait on a person.
                v.extend([
                    s("--allow-all-tools"),
                    s("--no-ask-user"),
                    s("--disable-builtin-mcps"),
                    s("--no-auto-update"),
                ]);
                for c in DENY {
                    v.extend([s("--deny-tool"), format!("shell({c})")]);
                }
                v
            }
            // No model or effort flag: ZCode runs its own model.
            Runner::Zcode(cli) => {
                let mut v = cli.clone();
                v.extend([s("-p"), s(PROMPT_ARG), s("--json"), s("--mode"), s("yolo")]);
                v
            }
            // A private server (`--standalone`), so the run reads the deny
            // list from its own environment (dec-1zy47j); `--auto` approves
            // every other permission.
            Runner::Opencode => {
                let mut v = vec![
                    bin("opencode"),
                    s("run"),
                    s("--standalone"),
                    s("--archived"),
                    s("--format"),
                    s("json"),
                    s("--auto"),
                ];
                if !t.model.is_empty() && t.model != "default" {
                    // A model that already names an effort (`#`) takes none.
                    let m = if t.effort.is_empty() || t.model.contains('#') {
                        t.model.clone()
                    } else {
                        format!("{}#{}", t.model, t.effort)
                    };
                    v.extend([s("--model"), m]);
                }
                // `--` ends the options, so a prompt that starts with `-` is
                // the message (opencode 2.4.5 accepts it this way).
                v.extend([s("--"), s(PROMPT_ARG)]);
                v
            }
            Runner::Gemini => {
                let mut v = vec![
                    bin("gemini"),
                    s("-p"),
                    s(PROMPT_ARG),
                    s("--output-format"),
                    s("stream-json"),
                    s("--approval-mode"),
                    s("yolo"),
                ];
                if !t.model.is_empty() && t.model != "default" {
                    v.extend([s("--model"), t.model.clone()]);
                }
                v
            }
            Runner::Aider => {
                let mut v = vec![
                    bin("aider"),
                    s("--message"),
                    s(PROMPT_ARG),
                    s("--yes-always"),
                    s("--no-auto-commits"),
                    s("--no-stream"),
                ];
                if !t.model.is_empty() && t.model != "default" {
                    v.extend([s("--model"), t.model.clone()]);
                }
                v
            }
            Runner::Cmd(c) => vec![s("sh"), s("-c"), c.clone()],
        }
    }

    /// Environment the host needs beyond the caller's.
    pub fn env(&self) -> Vec<(&'static str, String)> {
        match self {
            Runner::Opencode => {
                let existing = std::env::var(OPENCODE_CONFIG_ENV).ok();
                let usable = existing.as_deref().is_none_or(|s| {
                    s.trim().is_empty()
                        || serde_json::from_str::<Value>(s).is_ok_and(|v| v.is_object())
                });
                if !usable {
                    eprintln!(
                        "ktb: {OPENCODE_CONFIG_ENV} is not a plain JSON object; this OpenCode run gets only ktb's deny rules"
                    );
                }
                vec![(OPENCODE_CONFIG_ENV, opencode_config(existing.as_deref()))]
            }
            _ => Vec::new(),
        }
    }

    pub fn key(&self) -> &str {
        match self {
            Runner::Claude => "claude",
            Runner::Codex { .. } => "codex",
            Runner::Copilot => "copilot",
            Runner::Zcode(_) => "zcode",
            Runner::Opencode => "opencode",
            Runner::Gemini => "gemini",
            Runner::Aider => "aider",
            Runner::Cmd(_) => "cmd",
        }
    }
}

fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

/// Claude Code's result object (`json`, or the last event of `stream-json`).
/// With no result (the run was killed), usage is summed over the assistant
/// messages streamed so far, and the cost is unknown.
pub fn parse_claude(stdout: &str) -> (bool, String, Usage) {
    let result = stdout
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v.get("type").and_then(Value::as_str) == Some("result"))
        .or_else(|| serde_json::from_str(stdout).ok());
    let Some(v) = result else {
        return (false, String::new(), claude_partial(stdout));
    };
    let us = &v["usage"];
    let usage = Usage {
        provider: String::new(),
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

#[cfg(test)]
#[test]
fn separate_model_totals_or_leave_unknown() {
    let line = r#"{"type":"result","modelUsage":{"a":{"inputTokens":7,"outputTokens":2},"b":{"inputTokens":3,"outputTokens":4,"cacheReadInputTokens":5}}}"#;
    let mut u = Usage {
        input: 10,
        output: 6,
        cache_read: 5,
        ..Default::default()
    };
    let split = claude_models(line, &u);
    assert_eq!(split.len(), 2);
    assert_eq!(split.iter().map(Usage::total).sum::<u64>(), 21);
    u.output += 1;
    let unknown = claude_models(line, &u);
    assert_eq!(unknown.len(), 1);
    assert!(unknown[0].model.is_empty());
}

// Never price a mixed session at its most frequent model's rate.
fn claude_models(stdout: &str, total: &Usage) -> Vec<Usage> {
    let unknown = || {
        vec![Usage {
            model: String::new(),
            ..total.clone()
        }]
    };
    let Some(result) = stdout
        .lines()
        .rev()
        .filter_map(|s| serde_json::from_str::<Value>(s).ok())
        .find(|v| v["type"] == "result")
    else {
        return unknown();
    };
    let Some(models) = result["modelUsage"].as_object() else {
        return unknown();
    };
    if models.len() == 1 {
        return Vec::new();
    }
    let split: Vec<_> = models
        .iter()
        .map(|(model, v)| Usage {
            provider: String::new(),
            input: u(v, "inputTokens"),
            output: u(v, "outputTokens"),
            cache_read: u(v, "cacheReadInputTokens"),
            cache_write: u(v, "cacheCreationInputTokens"),
            usd: None,
            model: model.clone(),
        })
        .collect();
    let sum = |f: fn(&Usage) -> u64| split.iter().map(f).try_fold(0_u64, u64::checked_add);
    if sum(|v| v.input) == Some(total.input)
        && sum(|v| v.output) == Some(total.output)
        && sum(|v| v.cache_read) == Some(total.cache_read)
        && sum(|v| v.cache_write) == Some(total.cache_write)
    {
        split
    } else {
        unknown()
    }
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
                let part = codex_tokens(us, false);
                usage.input += part.input;
                usage.cache_read += part.cache_read;
                usage.cache_write += part.cache_write;
                usage.output += part.output;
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

/// The first `n` bytes of `s`, cut at a char boundary.
fn head(s: &str, n: usize) -> &str {
    let mut i = n.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

/// Each message of a Claude stream: its model and last usage, by id.
type ClaudeMsgs = std::collections::BTreeMap<String, (String, Usage)>;

/// Tokens of a Claude stream that never reached its result: each message's
/// last usage, by message id.
fn claude_partial(stdout: &str) -> Usage {
    let mut msgs = ClaudeMsgs::new();
    for l in stdout.lines() {
        if let Ok(v) = serde_json::from_str::<Value>(l) {
            claude_note(&mut msgs, &v);
        }
    }
    claude_sum(&msgs)
}

/// Keep the usage of one Claude stream event, if it is an assistant message.
fn claude_note(msgs: &mut ClaudeMsgs, v: &Value) {
    if v.get("type").and_then(Value::as_str) != Some("assistant") {
        return;
    }
    let m = &v["message"];
    let us = &m["usage"];
    let id = m["id"].as_str().unwrap_or("").to_string();
    msgs.insert(
        id,
        (
            m["model"].as_str().unwrap_or("").to_string(),
            Usage {
                input: u(us, "input_tokens"),
                output: u(us, "output_tokens"),
                cache_read: u(us, "cache_read_input_tokens"),
                cache_write: u(us, "cache_creation_input_tokens"),
                ..Default::default()
            },
        ),
    );
}

/// The messages' tokens summed; the model is the one with most output.
fn claude_sum(msgs: &ClaudeMsgs) -> Usage {
    let mut out = Usage::default();
    let mut by_model: std::collections::BTreeMap<&str, u64> = Default::default();
    for (model, x) in msgs.values() {
        out.input += x.input;
        out.output += x.output;
        out.cache_read += x.cache_read;
        out.cache_write += x.cache_write;
        *by_model.entry(model).or_default() += x.output;
    }
    out.model = by_model
        .into_iter()
        .filter(|(m, _)| !m.is_empty())
        .max_by_key(|(_, n)| *n)
        .map(|(m, _)| m.to_string())
        .unwrap_or_default();
    out
}

/// Usage so far of a running call, read one output line at a time as the
/// line arrives, so a [`Watcher`]'s read costs the same however much the
/// call has printed. Only hosts that report usage as they go have one; a
/// line counts once its newline arrives.
enum Tally {
    /// Claude's stream: each message's last usage ([`claude_partial`]).
    Claude(ClaudeMsgs),
    /// A custom runner's last `ktesio-usage:` line ([`cmd_usage`]).
    Cmd(Usage),
}

impl Tally {
    fn new(runner: &Runner) -> Option<Self> {
        match runner {
            Runner::Claude => Some(Tally::Claude(ClaudeMsgs::new())),
            Runner::Cmd(_) => Some(Tally::Cmd(Usage::default())),
            _ => None,
        }
    }

    /// Take in one line, its newline included.
    fn feed(&mut self, line: &[u8]) {
        let line = String::from_utf8_lossy(line);
        let line = line.strip_suffix('\n').unwrap_or(&line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        match self {
            // Only an assistant message counts: a line without the word is
            // not parsed, which skips the tool output that makes up most of
            // a stream.
            Tally::Claude(msgs) => {
                if line.contains("\"assistant\"")
                    && let Ok(v) = serde_json::from_str::<Value>(line)
                {
                    claude_note(msgs, &v);
                }
            }
            Tally::Cmd(last) => {
                if let Some(x) = usage_line(line) {
                    *last = x;
                }
            }
        }
    }

    fn usage(&self) -> Usage {
        match self {
            Tally::Claude(msgs) => claude_sum(msgs),
            Tally::Cmd(last) => last.clone(),
        }
    }
}

/// Copilot CLI `--output-format json` events: the last `result` event's
/// exit code, and the last assistant message. Usage is in the usage file.
pub fn parse_copilot(stdout: &str) -> (bool, String, Usage) {
    let mut ok = false;
    let mut reply = String::new();
    for l in stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else {
            continue;
        };
        match v["type"].as_str().unwrap_or("") {
            "result" => ok = v["exitCode"].as_i64() == Some(0),
            "assistant.message" => {
                if let Some(c) = v["data"]["content"]
                    .as_str()
                    .or_else(|| v["content"].as_str())
                {
                    reply = c.to_string();
                }
            }
            _ => {}
        }
    }
    (ok, reply, Usage::default())
}

/// Copilot's `--usage-output-file`: tokens summed over `modelMetrics`.
pub fn copilot_usage(text: &str) -> Usage {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let mut out = Usage::default();
    let mut top = (0u64, String::new());
    if let Some(m) = v["modelMetrics"].as_object() {
        for (name, x) in m {
            let us = &x["usage"];
            out.input += u(us, "inputTokens");
            out.output += u(us, "outputTokens");
            out.cache_read += u(us, "cacheReadTokens");
            out.cache_write += u(us, "cacheWriteTokens");
            if u(us, "outputTokens") >= top.0 {
                top = (u(us, "outputTokens"), name.clone());
            }
        }
    }
    out.model = v["currentModel"]
        .as_str()
        .map(str::to_string)
        .unwrap_or(top.1);
    out
}

/// OpenCode `run --format json` events: the reply is the text of the
/// `text` events, one per line, and usage is summed over the `step_finish`
/// events (reasoning counts as output). No `step_finish`: unmetered.
/// The bool is whether an `error` event came: the reply is then that
/// error's message, since the attempt failed whatever its exit code.
pub fn parse_opencode(stdout: &str) -> (String, Usage, bool) {
    let mut reply = String::new();
    let mut errors: Vec<String> = Vec::new();
    let mut usage = Usage::default();
    let mut usd = None::<f64>;
    for l in stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else {
            continue;
        };
        let p = &v["part"];
        match v["type"].as_str().unwrap_or("") {
            "text" => {
                if let Some(t) = p["text"].as_str() {
                    if !reply.is_empty() {
                        reply.push('\n');
                    }
                    reply.push_str(t);
                }
            }
            "error" => {
                let e = &v["error"];
                let msg = e["data"]["message"]
                    .as_str()
                    .or_else(|| e["message"].as_str())
                    .or_else(|| e["type"].as_str())
                    .unwrap_or("opencode reported an error");
                errors.push(msg.to_string());
            }
            "step_finish" => {
                // A step finished after the error: the run recovered.
                errors.clear();
                let tk = &p["tokens"];
                usage.input = usage.input.saturating_add(u(tk, "input"));
                usage.output = usage
                    .output
                    .saturating_add(u(tk, "output").saturating_add(u(tk, "reasoning")));
                usage.cache_read = usage.cache_read.saturating_add(u(&tk["cache"], "read"));
                usage.cache_write = usage.cache_write.saturating_add(u(&tk["cache"], "write"));
                if let Some(c) = p["cost"].as_f64().filter(|c| c.is_finite() && *c >= 0.0) {
                    usd = Some(usd.unwrap_or(0.0) + c);
                }
            }
            _ => {}
        }
    }
    usage.usd = usd;
    if !errors.is_empty() {
        return (errors.join("\n"), usage, true);
    }
    (reply.trim().to_string(), usage, false)
}

/// A host whose JSON output has no fixed shape yet (ZCode): the last text
/// it printed, and the last usage object found, by common key names.
fn parse_loose(stdout: &str) -> (String, Usage) {
    let mut reply = String::new();
    let mut usage = Usage::default();
    for l in stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else {
            continue;
        };
        for k in ["result", "text", "content", "message"] {
            if let Some(t) = v[k].as_str() {
                reply = t.to_string();
            }
        }
        let us = if v["usage"].is_object() {
            &v["usage"]
        } else {
            &v
        };
        let pick = |a: &str, b: &str| u(us, a).max(u(us, b));
        let found = Usage {
            provider: String::new(),
            input: pick("inputTokens", "input_tokens"),
            output: pick("outputTokens", "output_tokens"),
            cache_read: pick("cacheReadTokens", "cache_read_input_tokens"),
            cache_write: pick("cacheWriteTokens", "cache_creation_input_tokens"),
            model: v["model"].as_str().unwrap_or("").to_string(),
            usd: None,
        };
        if found.total() > 0 {
            usage = found;
        }
    }
    if reply.is_empty() {
        reply = stdout.trim().to_string();
    }
    (reply, usage)
}

/// Gemini CLI `stream-json` output: `message` events (assistant reply) and
/// final `result` event with `status` + `stats` (`input_tokens`,
/// `output_tokens`, `cached`).
pub fn parse_gemini(stdout: &str) -> (bool, String, Usage) {
    let mut ok = true;
    let mut reply = String::new();
    let mut usage = Usage::default();
    for l in stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else {
            continue;
        };
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
        if ty == "message"
            && v.get("role").and_then(Value::as_str) == Some("assistant")
            && let Some(c) = v.get("content").and_then(Value::as_str)
        {
            reply.push_str(c);
        } else if ty == "init"
            && let Some(m) = v.get("model").and_then(Value::as_str)
        {
            usage.model = m.to_string();
        } else if ty == "result" {
            ok = v.get("status").and_then(Value::as_str) == Some("success");
            if let Some(r) = v.get("result").and_then(Value::as_str)
                && reply.is_empty()
            {
                reply = r.to_string();
            }
            let st = if v["stats"].is_object() {
                &v["stats"]
            } else if v["usage"].is_object() {
                &v["usage"]
            } else {
                &v
            };
            let pick = |a: &str, b: &str| u(st, a).max(u(st, b));
            let found = Usage {
                provider: String::new(),
                input: pick("input_tokens", "inputTokens"),
                output: pick("output_tokens", "outputTokens"),
                cache_read: pick("cached", "cached_tokens"),
                cache_write: 0,
                usd: st.get("cost_usd").and_then(Value::as_f64),
                model: st
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| usage.model.clone()),
            };
            if found.total() > 0 || !found.model.is_empty() {
                usage = found;
            }
        } else if ty == "error" {
            ok = false;
            if let Some(m) = v.get("message").and_then(Value::as_str) {
                reply = m.to_string();
            }
        }
    }
    if reply.is_empty() {
        reply = stdout
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .to_string();
    }
    (ok, reply, usage)
}

/// Parse an Aider token count like `1.2k`, `500`, `1,234`, `2.5M`.
fn parse_aider_count(s: &str) -> Option<u64> {
    let s = s.trim().replace(',', "");
    if let Some(v) = s.strip_suffix('k').or_else(|| s.strip_suffix('K')) {
        return v.parse::<f64>().ok().map(|n| (n * 1_000.0).round() as u64);
    }
    if let Some(v) = s.strip_suffix('m').or_else(|| s.strip_suffix('M')) {
        return v
            .parse::<f64>()
            .ok()
            .map(|n| (n * 1_000_000.0).round() as u64);
    }
    s.parse::<u64>().ok()
}

/// Aider headless output: parses `Tokens: <N> sent, <M> received. Cost: $<X> message, $<Y> session.`
/// (plus any `ktesio-usage:` line) and returns the assistant output.
pub fn parse_aider(stdout: &str) -> (String, Usage) {
    let (reply, mut usage) = cmd_usage(stdout);
    for l in stdout.lines() {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix("Tokens:") {
            let mut input = 0u64;
            let mut output = 0u64;
            for part in rest.split([',', '.']) {
                let p = part.trim();
                if let Some(n) = p.strip_suffix("sent") {
                    if let Some(v) = parse_aider_count(n) {
                        input = v;
                    }
                } else if let Some(n) = p.strip_suffix("received") {
                    if let Some(v) = parse_aider_count(n) {
                        output = v;
                    }
                }
            }
            if input > 0 || output > 0 {
                usage.input = usage.input.saturating_add(input);
                usage.output = usage.output.saturating_add(output);
            }
            if let Some((_, cost_part)) = rest.split_once("Cost:") {
                if let Some((_, after_dollar)) = cost_part.split_once('$') {
                    let num = after_dollar
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_end_matches([',', '.']);
                    if let Ok(usd) = num.parse::<f64>() {
                        usage.usd = Some(usage.usd.unwrap_or(0.0) + usd);
                    }
                }
            }
        }
    }
    (reply, usage)
}

/// ZCode's CLI, bundled inside the macOS app rather than put on PATH.
pub fn zcode_cli(env: &crate::Env) -> Option<std::path::PathBuf> {
    let p = env
        .apps
        .as_ref()?
        .join("ZCode.app/Contents/Resources/glm/zcode.cjs");
    p.is_file().then_some(p)
}

/// What a Codex run's session log (`$CODEX_HOME/sessions/**/rollout-*-<thread>.jsonl`)
/// says: the model that ran (`turn_context`, which no `exec --json` event
/// names) and the last cumulative token count, which a killed run never
/// reports on stdout.
pub fn codex_rollout_usage(stdout: &str, codex_home: &Path) -> Option<Usage> {
    Some(codex_rollout(stdout, codex_home)?.usage)
}

fn codex_rollout(stdout: &str, codex_home: &Path) -> Option<CodexTrace> {
    let thread = stdout.lines().find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        (v["type"] == "thread.started")
            .then(|| v["thread_id"].as_str().map(str::to_string))
            .flatten()
    })?;
    let file = codex_usage_file(codex_home, &thread)?;
    codex_trace(std::io::BufReader::new(std::fs::File::open(file).ok()?), 0).ok()
}

fn codex_tokens(u: &Value, add_reasoning: bool) -> Usage {
    let read = u["cached_input_tokens"].as_u64().unwrap_or(0);
    let write = u["cache_write_input_tokens"].as_u64().unwrap_or(0);
    let extra = if add_reasoning {
        u["reasoning_output_tokens"].as_u64().unwrap_or(0)
    } else {
        0
    };
    Usage {
        input: u["input_tokens"]
            .as_u64()
            .unwrap_or(0)
            .saturating_sub(read)
            .saturating_sub(write),
        cache_read: read,
        cache_write: write,
        output: u["output_tokens"]
            .as_u64()
            .unwrap_or(0)
            .saturating_add(extra),
        ..Default::default()
    }
}

#[derive(Default)]
pub struct CodexTrace {
    pub usage: Usage,
    pub requests: Vec<(u64, Usage)>,
}

impl CodexTrace {
    fn reconciles(&self, usage: &Usage) -> bool {
        let sum = |f: fn(&Usage) -> u64| {
            self.requests
                .iter()
                .map(|(_, r)| f(r))
                .try_fold(0_u64, u64::checked_add)
        };
        !self.requests.is_empty()
            && sum(|u| u.input) == Some(usage.input)
            && sum(|u| u.output) == Some(usage.output)
            && sum(|u| u.cache_read) == Some(usage.cache_read)
            && sum(|u| u.cache_write) == Some(usage.cache_write)
    }
}

/// Read only model and token metadata. The cumulative total identifies a
/// repeated telemetry event. Individual rows preserve model and context tiers.
pub fn codex_trace(reader: impl std::io::BufRead, start: u64) -> std::io::Result<CodexTrace> {
    let since = format!(
        "{}T{:02}:{:02}:{:02}",
        ktesio_model::date(start),
        start / 3600 % 24,
        start / 60 % 60,
        start % 60
    );
    let mut trace = CodexTrace::default();
    let mut provider: Option<String> = None;
    let mut model = String::new();
    let mut mixed = false;
    let mut seen = std::collections::BTreeSet::new();
    for line in reader.lines() {
        let line = line?;
        if !["\"turn_context\"", "\"session_meta\"", "\"token_count\""]
            .iter()
            .any(|k| line.contains(k))
        {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let p = &v["payload"];
        match v["type"].as_str() {
            Some("session_meta") => {
                let next = p["model_provider"].as_str().unwrap_or_default();
                if provider.as_deref().is_some_and(|previous| previous != next) {
                    mixed = true;
                    model.clear();
                }
                provider = Some(next.into());
            }
            Some("turn_context") => {
                let next = p["model"].as_str().unwrap_or_default();
                mixed |= !model.is_empty() && model != next;
                model = next.into();
            }
            Some("event_msg") if p["type"] == "token_count" => {
                let info = &p["info"];
                let total = &info["total_token_usage"];
                if !total.is_object() {
                    continue;
                }
                trace.usage = codex_tokens(total, false);
                let Some(n) = total["total_tokens"].as_u64() else {
                    continue;
                };
                if !seen.insert(n) {
                    continue;
                }
                if start > 0
                    && v["timestamp"].as_str().is_none_or(|t| {
                        !t.ends_with('Z') || t.get(..19).is_none_or(|s| s < since.as_str())
                    })
                {
                    continue;
                }
                let u = &info["last_token_usage"];
                let mut row = codex_tokens(u, info["last_usage_includes_reasoning"] == false);
                if u["input_tokens"].as_u64()
                    == row
                        .input
                        .checked_add(row.cache_read)
                        .and_then(|v| v.checked_add(row.cache_write))
                    && u["output_tokens"].is_u64()
                {
                    row.model = model.clone();
                }
                row.provider = provider.clone().unwrap_or_default();
                trace.requests.push((n, row));
            }
            _ => {}
        }
    }
    if !mixed {
        trace.usage.model = model;
        trace.usage.provider = provider.unwrap_or_default();
    }
    Ok(trace)
}

/// Resolve only the requested Codex thread, never a project-supplied path.
pub fn codex_usage_file(home: &Path, thread: &str) -> Option<std::path::PathBuf> {
    if thread.len() != 36
        || !thread.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return None;
    }
    let sessions = home.canonicalize().ok()?.join("sessions");
    if !sessions.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let file = find_file(&sessions, &format!("-{thread}.jsonl"), 4)?;
    let path = file.canonicalize().ok()?;
    (path == file && path.starts_with(sessions) && path.is_file()).then_some(path)
}

fn find_file(dir: &Path, suffix: &str, depth: u32) -> Option<std::path::PathBuf> {
    let mut dirs = Vec::new();
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            dirs.push(p);
        } else if kind.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(suffix))
        {
            return Some(p);
        }
    }
    // Newest first: session folders are named by date.
    dirs.sort();
    dirs.into_iter()
        .rev()
        .filter(|_| depth > 0)
        .find_map(|d| find_file(&d, suffix, depth - 1))
}

/// A cheap fingerprint of the working tree's changes: changed paths with
/// their size and modified time. None when `root` is not a git work tree
/// or git gave no answer within `most`, after which it is stopped.
/// Read-only: `--no-optional-locks` keeps git from taking `.git/index.lock`
/// to refresh the index while the agent may be running git itself.
fn tree_print(root: &Path, most: Duration) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let args = [
        "--no-optional-locks",
        "status",
        "--porcelain",
        "-uall",
        "-z",
    ];
    let o = ktesio_model::git_start(root, &args)
        .and_then(|g| g.output_in(most))
        .ok()?;
    if !o.status.success() {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in o.stdout.split(|b| *b == 0).filter(|e| e.len() > 3) {
        let path = String::from_utf8_lossy(&e[3..]);
        if path.contains("__pycache__/")
            || path.ends_with(".pyc")
            || path.contains(".pytest_cache/")
        {
            continue;
        }
        e.hash(&mut h);
        if let Ok(m) = std::fs::metadata(root.join(path.as_ref())) {
            m.len().hash(&mut h);
            m.modified().ok().hash(&mut h);
        }
    }
    Some(h.finish())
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

/// The longest one look at the work tree may take ([`tree_print`]).
const LOOK: Duration = Duration::from_secs(30);

/// How long a Claude run may linger after its result event before it is ended.
const LINGER: Duration = Duration::from_secs(30);

/// How long a Claude run gets to report after SIGTERM.
#[cfg(unix)]
const TERM_GRACE: Duration = Duration::from_secs(10);

/// How long an interrupted goal session's group gets after SIGTERM: more
/// than [`TERM_GRACE`], so a nested `ktb run` that gives its own agent the
/// whole grace still settles its state and prints its reply.
#[cfg(unix)]
const NEST_GRACE: Duration = Duration::from_secs(15);

/// How long the output readers get to finish once the host is gone. A
/// process that left the host's group can hold its pipes open for ever.
const JOIN_GRACE: Duration = Duration::from_secs(5);

/// The longest output line a [`Tally`] reads: no usage line comes near it,
/// and a longer one kept whole would hold the output twice.
const LINE_CAP: usize = 16 << 20;

/// Add `part` to the line being read; past [`LINE_CAP`], unless the line
/// may be Claude's result event (`all`), it is left out and `cut` set.
fn keep(line: &mut Vec<u8>, cut: &mut bool, part: &[u8], all: bool) {
    if all || (!*cut && line.len() + part.len() <= LINE_CAP) {
        line.extend_from_slice(part);
    } else {
        *cut = true;
    }
}

/// Whether a line of Claude's stream is its result event.
fn result_event(line: &[u8]) -> bool {
    let line = String::from_utf8_lossy(line);
    line.contains("\"result\"")
        && serde_json::from_str::<Value>(&line)
            .is_ok_and(|v| v.get("type").and_then(Value::as_str) == Some("result"))
}

/// Run one task in `root`. Killed after `timeout_s`, or
/// after `stall_s` without any file in the work tree changing.
pub fn exec(
    runner: &Runner,
    root: &Path,
    tier_name: &str,
    tier: &Tier,
    prompt: &str,
    lim: Limits,
    env: &[(&str, String)],
) -> Result<ExecOut> {
    exec_watched(runner, root, tier_name, tier, prompt, lim, env, None)
}

/// [`exec`] with a [`Watcher`]. An error means the host never started, so
/// the call cost nothing; whatever happens later is in the [`ExecOut`].
#[allow(clippy::too_many_arguments)]
pub fn exec_watched(
    runner: &Runner,
    root: &Path,
    tier_name: &str,
    tier: &Tier,
    prompt: &str,
    lim: Limits,
    env: &[(&str, String)],
    mut watch: Option<Watcher>,
) -> Result<ExecOut> {
    let timeout_s = lim.timeout_s;
    let t0 = Instant::now();
    let (mut argv, codex_home) = runner.launch_argv(tier_name, tier, env)?;
    let (on_stdin, _prompt_file) = place_prompt(runner, &mut argv, root, prompt)?;
    let usage_file = argv.iter().any(|a| a == USAGE_ARG).then(|| {
        static USAGE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = USAGE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "ktesio-usage-{}-{}-{}.json",
            std::process::id(),
            seq,
            t0.elapsed().as_nanos() ^ (prompt.len() as u128)
        ))
    });
    for a in argv.iter_mut() {
        if a == USAGE_ARG {
            *a = usage_file.as_ref().expect("set").display().to_string();
        }
    }
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in runner.env() {
        c.env(k, v);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    if let Some(home) = &codex_home {
        c.env("CODEX_HOME", home);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    // The tree as the host found it, read before it starts, to tell a host
    // that failed before doing anything from a model that failed at the work.
    let before = tree_print(root, LOOK);
    let mut child = c
        .spawn()
        .map_err(|e| spawn_error(&argv[0], on_stdin, prompt, &e))?;
    // List this process group (on Windows, this process and its tree), so
    // it can be ended even if this process is killed first. A goal session
    // goes on the list its own agents are told to use.
    let pids = env
        .iter()
        .find(|(k, _)| *k == PIDS_ENV)
        .map(|(_, f)| std::path::PathBuf::from(f))
        .or_else(ktesio_model::signal::pids_file);
    if let Some(f) = &pids {
        ktesio_model::signal::list(f, child.id());
    }
    let mut stdin = child.stdin.take().expect("piped");
    let p = if on_stdin {
        prompt.to_string()
    } else {
        String::new()
    };
    // Never joined: a leftover that holds stdin without reading it would
    // hold the call.
    std::thread::spawn(move || {
        let _ = stdin.write_all(p.as_bytes());
    });
    let mut so = child.stdout.take().expect("piped");
    let mut se = child.stderr.take().expect("piped");
    // A Claude run can keep running after its result event, for example
    // waiting on a shell it moved to the background. Note when the result
    // arrives so the wait below can end it.
    let result_seen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = result_seen.clone();
    let watch_result = matches!(runner, Runner::Claude);
    // Output so far. Bytes go in as they arrive, so a last line without its
    // newline is kept even when a leftover holds the pipe past the grace
    // below.
    let out = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let out_w = out.clone();
    // Usage so far for the watcher, taken in line by line by the reader.
    let tally = watch
        .is_some()
        .then(|| Tally::new(runner))
        .flatten()
        .map(|t| std::sync::Arc::new(std::sync::Mutex::new(t)));
    let tally_w = tally.clone();
    let ro = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        // The line being read, kept while looking for the result or
        // tallying usage, and whether part of it was left out.
        let mut line = Vec::new();
        let mut cut = false;
        loop {
            let n = match so.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            let mut rest = &buf[..n];
            let mut tally = tally_w.as_ref().and_then(|t| t.lock().ok());
            let looking = || watch_result && !seen.load(std::sync::atomic::Ordering::Relaxed);
            while tally.is_some() || looking() {
                let Some(i) = rest.iter().position(|&b| b == b'\n') else {
                    keep(&mut line, &mut cut, rest, looking());
                    break;
                };
                keep(&mut line, &mut cut, &rest[..=i], looking());
                rest = &rest[i + 1..];
                if looking() && result_event(&line) {
                    seen.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if let Some(t) = tally.as_mut().filter(|_| !cut) {
                    t.feed(&line);
                }
                line.clear();
                cut = false;
            }
            drop(tally);
            if let Ok(mut b) = out_w.lock() {
                b.extend_from_slice(&buf[..n]);
            }
        }
    });
    let err = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let err_w = err.clone();
    let re = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            let n = match se.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if let Ok(mut b) = err_w.lock() {
                b.extend_from_slice(&buf[..n]);
            }
        }
    });
    let limit = Duration::from_secs(timeout_s.max(1));
    let stall = Duration::from_secs(lim.stall_s);
    let every = Duration::from_secs(10).min(stall.max(Duration::from_secs(1)));
    let mut print = if lim.stall_s > 0 { before } else { None };
    let (mut changed_at, mut looked_at) = (Instant::now(), Instant::now());
    let mut stalled = false;
    let mut lingered = false;
    let linger = std::env::var("KTESIO_LINGER_S")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(Duration::from_secs)
        .unwrap_or(LINGER);
    let mut result_at: Option<Instant> = None;
    // Time spent inside the watcher, left out of the limits.
    let mut held = Duration::ZERO;
    let mut watched_at = Instant::now();
    let mut stopped = false;
    // A signal the caller's trap caught: the call ends as when stopped,
    // asked to finish first whatever the host (dec-ncqyzv).
    let mut interrupted = false;
    let mut ticked_at = Instant::now();
    let status = loop {
        // No child to wait for: it is gone, and how it ended is not known.
        let Ok(ended) = child.try_wait() else {
            break None;
        };
        if let Some(s) = ended {
            // What the host left in its group ends with it (dec-87gedg).
            #[cfg(unix)]
            ktesio_model::signal::kill(
                -(child.id().min(i32::MAX as u32) as i32),
                ktesio_model::signal::SIGKILL,
            );
            break Some(s);
        }
        // This process was stopped (a paused goal session, a sleeping
        // laptop): the gap is not the call's time.
        let gap = ticked_at.elapsed();
        ticked_at = Instant::now();
        if gap > GAP {
            held += gap;
            changed_at += gap;
            result_at = result_at.map(|t| t + gap);
        }
        if let Some(w) = watch.as_mut() {
            if watched_at.elapsed() >= WATCH_EVERY {
                let so_far = tally
                    .as_ref()
                    .and_then(|t| t.lock().ok().map(|t| t.usage()))
                    .unwrap_or_default();
                let t = Instant::now();
                let verdict = w(&so_far, child.id());
                let spent = t.elapsed();
                held += spent;
                changed_at += spent;
                watched_at = Instant::now();
                ticked_at = watched_at;
                if verdict == Watch::Stop {
                    stopped = true;
                }
            }
        }
        if result_at.is_none() && result_seen.load(std::sync::atomic::Ordering::Relaxed) {
            result_at = Some(Instant::now());
        }
        if result_at.is_some_and(|t| t.elapsed() >= linger) {
            lingered = true;
        }
        if print.is_some() && looked_at.elapsed() >= every {
            looked_at = Instant::now();
            let most = every.min(LOOK);
            let now = tree_print(root, most);
            if now.is_some() && now != print {
                print = now;
                changed_at = Instant::now();
            } else if now.is_some() && changed_at.elapsed() >= stall {
                // No answer is not "no change": the time limit stays.
                stalled = true;
            }
            // ktb's own work, so it counts as the call's time; only what
            // is past the look's limit can be a pause of this process.
            ticked_at += looked_at.elapsed().min(most + GAP);
        }
        if ktesio_model::signal::caught().is_some() {
            interrupted = true;
        }
        if lingered
            || stalled
            || stopped
            || interrupted
            || t0.elapsed().saturating_sub(held) >= limit
        {
            #[cfg(unix)]
            {
                // Claude prints its result event on SIGTERM: ask first, so a
                // run that finished but never exited still reports. An
                // interrupted call is asked too, so a nested `ktb run` in
                // it settles its own state.
                let pgid = -(child.id().min(i32::MAX as u32) as i32);
                let mut gone = false;
                if watch_result || interrupted {
                    let _ = Command::new("kill")
                        .args(["-s", "TERM", "--", &format!("-{}", child.id())])
                        .stderr(Stdio::null())
                        .status();
                    // Interrupted, the whole group must end, not only its
                    // leader: a nested `ktb run` in it settles first.
                    let grace = if interrupted && lim.nests {
                        NEST_GRACE
                    } else {
                        TERM_GRACE
                    };
                    let asked = Instant::now();
                    let mut reaped = false;
                    while asked.elapsed() < grace {
                        reaped = reaped || child.try_wait().ok().flatten().is_some();
                        if reaped
                            && (!interrupted
                                || !ktesio_model::signal::kill(pgid, ktesio_model::signal::PROBE))
                        {
                            gone = interrupted;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
                if !gone {
                    let _ = Command::new("kill")
                        .args(["-s", "KILL", "--", &format!("-{}", child.id())])
                        .stderr(Stdio::null())
                        .status();
                }
            }
            // No groups on Windows: end the host's whole tree, which
            // `child.kill` alone leaves running (dec-yc1myj).
            #[cfg(windows)]
            ktesio_model::signal::kill(
                child.id().min(i32::MAX as u32) as i32,
                ktesio_model::signal::SIGKILL,
            );
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if let Some(f) = &pids {
        // Reaped: take it off the list.
        ktesio_model::signal::unlist(f, child.id());
    }
    // A reader still running past the grace serves a process that left the
    // host's group; it is left to finish on its own.
    let joined = Instant::now();
    while !(ro.is_finished() && re.is_finished()) && joined.elapsed() < JOIN_GRACE {
        std::thread::sleep(Duration::from_millis(20));
    }
    let stdout =
        String::from_utf8_lossy(&out.lock().unwrap_or_else(|e| e.into_inner())).into_owned();
    let stderr =
        String::from_utf8_lossy(&err.lock().unwrap_or_else(|e| e.into_inner())).into_owned();
    // Ended by us after its result: the run itself finished.
    let exited_ok = lingered || status.is_some_and(|s| s.success());
    let mut host_error = String::new();
    let (ok, reply, mut usage) = match runner {
        Runner::Claude => parse_claude(&stdout),
        Runner::Codex { .. } => parse_codex(&stdout),
        Runner::Copilot => {
            let (ok, reply, _) = parse_copilot(&stdout);
            let u = usage_file
                .as_ref()
                .and_then(|f| std::fs::read_to_string(f).ok())
                .map(|t| copilot_usage(&t))
                .unwrap_or_default();
            (ok, reply, u)
        }
        Runner::Zcode(_) => {
            let (reply, u) = parse_loose(&stdout);
            (exited_ok, reply, u)
        }
        Runner::Opencode => {
            let (reply, u, errored) = parse_opencode(&stdout);
            if errored {
                host_error = clip(&reply, 500);
            }
            (exited_ok && !errored, reply, u)
        }
        Runner::Gemini => {
            let (ok, reply, u) = parse_gemini(&stdout);
            (ok && exited_ok, reply, u)
        }
        Runner::Aider => {
            let (reply, u) = parse_aider(&stdout);
            (exited_ok, reply, u)
        }
        Runner::Cmd(_) => {
            let (reply, u) = cmd_usage(&stdout);
            (exited_ok, reply, u)
        }
    };
    if matches!(runner, Runner::Claude) && (lingered || status.is_some()) && usage.total() == 0 {
        // No result event and no usage: keep enough to diagnose it.
        eprintln!(
            "ktb: claude reported no usage; start of its output:\n{}\n-- stderr:\n{}",
            ktesio_model::printable(head(&stdout, 2048)),
            ktesio_model::printable(head(&stderr, 1024))
        );
    }
    // Ended by us, yet it reported success: it had finished and hung.
    let lingered = lingered
        || (watch_result
            && status.is_none()
            && ok
            && result_seen.load(std::sync::atomic::Ordering::Relaxed));
    if let Some(f) = &usage_file {
        let _ = std::fs::remove_file(f);
    }
    let mut model_usage = Vec::new();
    if matches!(runner, Runner::Codex { .. }) {
        let home = codex_home.or_else(|| crate::Env::from_process().host_home(crate::Host::Codex));
        if let Some(trace) = home.and_then(|h| codex_rollout(&stdout, &h)) {
            if usage.total() == 0 {
                usage = trace.usage.clone();
            }
            if trace.reconciles(&usage) {
                model_usage = trace.requests.into_iter().map(|(_, u)| u).collect();
            }
            usage.provider = trace.usage.provider;
            usage.model = trace.usage.model;
        }
    }
    let mut reply = reply;
    if interrupted && !lingered {
        reply = "interrupted".into();
    } else if stopped && !lingered {
        reply = "stopped by its run".into();
    } else if stalled && !lingered {
        reply = format!("stuck: no file changed in {} s", lim.stall_s);
    } else if status.is_none() && !lingered {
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
    let ok = ok && (exited_ok || lingered);
    // A host that exited on its own without success: an API error with a
    // status, or no model output and no change, is the host's failure. One
    // ended after its result lingered still reported that result.
    let mut host_failed = false;
    let mut refused = String::new();
    if !ok && (status.is_some() || lingered) && !stopped && !interrupted {
        if let Some(e) = api_error(runner, &stdout) {
            if host_error.is_empty() {
                host_error = clip(&e, 500);
            }
            host_failed = true;
        } else if !lingered {
            // A custom runner reports one total, kept as input.
            let produced = match runner {
                Runner::Cmd(_) => usage.total(),
                _ => usage.output,
            };
            host_failed = produced == 0 && before.is_some() && tree_print(root, LOOK) == before;
            if host_failed && !matches!(runner, Runner::Cmd(_)) {
                refused = refused_flag(&argv, &stdout, &stderr).unwrap_or_default();
            }
        }
    }
    if matches!(runner, Runner::Claude) && usage.total() > 0 {
        model_usage = claude_models(&stdout, &usage);
    }
    Ok(ExecOut {
        model_usage,
        ok,
        stuck: status.is_none() && !lingered && !stopped && !interrupted,
        reply: clip(&reply, 2000),
        error: host_error,
        usage,
        ms: t0.elapsed().saturating_sub(held).as_millis() as u64,
        interrupted,
        host_failed,
        refused,
    })
}

/// The line of stderr that says the host's CLI does not know a flag it got,
/// or a value of one, as Claude Code 2.1, Codex 0.177, Copilot 1.0, ZCode
/// 0.18 and OpenCode 2.5 word it. Only from a host that printed no event:
/// later, such a line is about a command its agent ran. Requires the named
/// flag to be one ktb actually put in `argv`, in the position the phrase
/// expects, so an auth or config error that happens to mention another flag
/// or `--` is not mistaken for a CLI version mismatch.
fn refused_flag(argv: &[String], stdout: &str, stderr: &str) -> Option<String> {
    const BEFORE: [&str; 4] = [
        "unknown option",
        "unexpected argument",
        "unrecognized flag",
        "unsupported ",
    ];
    if stdout
        .lines()
        .any(|l| serde_json::from_str::<Value>(l).is_ok_and(|v| v.is_object()))
    {
        return None;
    }
    let flags: Vec<String> = argv
        .iter()
        .skip(1)
        .filter_map(|a| {
            let name = a.split('=').next().unwrap_or("");
            let rest = name.trim_start_matches('-');
            (name.starts_with('-') && rest.starts_with(|c: char| c.is_ascii_alphanumeric()))
                .then(|| name.to_ascii_lowercase())
        })
        .collect();
    if flags.is_empty() {
        return None;
    }
    let sep = |b: u8| !b.is_ascii_alphanumeric() && b != b'-' && b != b'_';
    let l = stderr.lines().map(str::trim).find(|l| {
        let low = l.to_ascii_lowercase();
        let bytes = low.as_bytes();
        flags.iter().any(|f| {
            let mut from = 0;
            while let Some(rel) = low[from..].find(f.as_str()) {
                let start = from + rel;
                let end = start + f.len();
                let left_ok = start == 0 || sep(bytes[start - 1]);
                let right_ok = end == bytes.len() || sep(bytes[end]);
                if left_ok && right_ok {
                    let before_ok = BEFORE.iter().any(|s| low[..start].contains(s));
                    let invalid_for = low[..start]
                        .find("invalid value")
                        .is_some_and(|p| low[p..start].contains(" for "));
                    let is_invalid = low[end..].contains("is invalid");
                    if before_ok || invalid_for || is_invalid {
                        return true;
                    }
                }
                from = end;
            }
            false
        })
    })?;
    Some(clip(l, 300))
}

/// How Codex's `turn.failed` message starts when its model API refused or
/// failed the request: `exec --json` carries no status or code of its own.
/// Printed by Codex 0.177.4 for a 429, a spent plan, quota, credit or cap,
/// and a 5xx (dec-y6gddb). Not here: a request that is itself at fault,
/// such as one with a full context window.
const CODEX_API_ERRORS: [&str; 9] = [
    "exceeded retry limit, last status: ",
    "rate limit exceeded: ",
    "unexpected status ",
    "You\u{2019}ve hit your usage limit",
    "Quota exceeded.",
    "Your workspace is out of credits.",
    "You hit your spend cap ",
    "Selected model is at capacity.",
    "We\u{2019}re currently experiencing high demand",
];

/// An error the host says its model API returned, which no later step
/// recovered from: a Claude Code result with `is_error` that has an
/// `api_error_status` or whose text starts with "API Error", an OpenCode
/// `error` event named `APIError` or carrying a `statusCode`, a Codex
/// `turn.failed` with one of [`CODEX_API_ERRORS`], or a Copilot
/// `session.error` about a rate limit or a quota or with a `statusCode`.
fn api_error(runner: &Runner, stdout: &str) -> Option<String> {
    let events = stdout
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok());
    match runner {
        Runner::Claude => {
            let v = events
                .rev()
                .find(|v| v.get("type").and_then(Value::as_str) == Some("result"))?;
            let text = v.get("result").and_then(Value::as_str).unwrap_or("");
            let status = v.get("api_error_status").and_then(Value::as_u64);
            (v.get("is_error").and_then(Value::as_bool) == Some(true)
                && (status.is_some() || text.trim_start().starts_with("API Error")))
            .then(|| match status {
                Some(s) if !text.contains(&s.to_string()) => format!("API error {s}: {text}"),
                _ => text.to_string(),
            })
        }
        Runner::Opencode => {
            let mut last = None;
            for v in events {
                match v["type"].as_str().unwrap_or("") {
                    "error" => {
                        let e = &v["error"];
                        let status = e["data"]["statusCode"].as_u64();
                        if status.is_some() || e["name"].as_str() == Some("APIError") {
                            let msg = e["data"]["message"]
                                .as_str()
                                .or_else(|| e["message"].as_str())
                                .unwrap_or("API error");
                            last = Some(match status {
                                Some(s) => format!("API error {s}: {msg}"),
                                None => msg.to_string(),
                            });
                        }
                    }
                    "step_finish" => last = None,
                    _ => {}
                }
            }
            last
        }
        Runner::Codex { .. } => {
            // An `error` event alone may be a retry ("Reconnecting...").
            let mut last = None;
            for v in events {
                match v["type"].as_str().unwrap_or("") {
                    "turn.failed" => last = v["error"]["message"].as_str().map(str::to_string),
                    "turn.completed" => last = None,
                    _ => {}
                }
            }
            last.filter(|m| CODEX_API_ERRORS.iter().any(|s| m.starts_with(s)))
        }
        Runner::Copilot => {
            let mut last = None;
            // A sub-agent's events carry its id: its parent may go on.
            for v in events.filter(|v| v["agentId"].is_null()) {
                match v["type"].as_str().unwrap_or("") {
                    "session.error" => {
                        let e = &v["data"];
                        let kind = e["errorType"].as_str().unwrap_or("");
                        let status = e["statusCode"].as_u64();
                        let msg = e["message"].as_str().unwrap_or(kind);
                        last = (kind != "context_limit"
                            && (status.is_some() || matches!(kind, "rate_limit" | "quota")))
                        .then(|| match status {
                            Some(s) if !msg.contains(&s.to_string()) => {
                                format!("API error {s}: {msg}")
                            }
                            _ => msg.to_string(),
                        });
                    }
                    "assistant.message" => last = None,
                    _ => {}
                }
            }
            last
        }
        Runner::Gemini => stdout.lines().rev().find_map(|l| {
            let v: Value = serde_json::from_str(l).ok()?;
            if v["type"].as_str() == Some("error") {
                let msg = v["message"].as_str()?;
                if msg.contains("429")
                    || msg.contains("500")
                    || msg.contains("503")
                    || msg.contains("quota")
                    || msg.contains("rate limit")
                {
                    return Some(msg.to_string());
                }
            }
            None
        }),
        Runner::Zcode(_) | Runner::Aider | Runner::Cmd(_) => None,
    }
}

/// A custom runner reports usage on a line `ktesio-usage: TOKENS [USD]`,
/// TOKENS being the call's total; the last such line wins, even from a run
/// that was killed. A cost that is negative or not finite is unreported.
fn cmd_usage(stdout: &str) -> (String, Usage) {
    let mut u = Usage::default();
    let mut reply = Vec::new();
    for l in stdout.lines() {
        match usage_line(l) {
            Some(x) => u = x,
            None => reply.push(l),
        }
    }
    (reply.join("\n").trim().to_string(), u)
}

/// The usage a `ktesio-usage: TOKENS [USD]` line reports; None for any
/// other line.
fn usage_line(l: &str) -> Option<Usage> {
    let v = l.trim().strip_prefix("ktesio-usage:")?;
    let mut w = v.split_whitespace();
    Some(Usage {
        input: w.next().and_then(|t| t.parse().ok()).unwrap_or(0),
        usd: w
            .next()
            .and_then(|t| t.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-ctxn13#ac1, int-xnc5a1#ac9, int-7kc2k6#ac4: a pids line counts
    /// only while its pid names the process that started when it says: not
    /// one started since (after a crash, a reboot or a tree kill), not one
    /// gone, not a line with no start time. And never ktb's own pid or
    /// group, nor its parent's, nor what `kill -- -1` or `-0` would reach.
    #[test]
    fn listed_groups_skip_what_is_not_the_process_listed() {
        let own = ktesio_model::signal::protected();
        let mut free = (40_000u32..).filter(|n| !own.contains(n));
        let (a, b) = (free.next().unwrap(), free.next().unwrap());
        let mut text = format!(
            "{b} 8\n{a}\n{a} 7 1\n1 5\n0 5\n-1 5\nabc 5\n\n{a} x\n2147483648 5\n99999999999 5\n {a} 7 \n"
        );
        for p in own {
            text.push_str(&format!("{p} 5\n"));
        }
        let started = |p: u32| match p {
            p if p == a => Some(7),
            p if p == b => Some(99),
            _ => Some(5),
        };
        let (others, kept) = listed_alive(&text, started);
        assert_eq!(others, [(a, 7)]);
        // A container's first process may be the parent, or its group 0.
        let mine: Vec<Line> = own.iter().filter(|p| **p > 1).map(|p| (*p, 5)).collect();
        assert_eq!(kept, mine);
        assert_eq!(listed_alive(&text, |_| None), (vec![], vec![]), "all gone");
    }

    /// int-ctxn13#ac1, int-7kc2k6#ac4: `kill_listed` ends a listed agent's
    /// group and nothing that `1` or `0` would reach (this test process
    /// included).
    #[cfg(unix)]
    #[test]
    fn kill_listed_ends_only_the_listed_agent() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        let mut sleeper = Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let dir = std::env::temp_dir().join(format!("ktesio-kill-listed-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("run.pids");
        std::fs::write(&file, format!("1 5\n0 5\n{}\n", sleeper.id())).unwrap();
        ktesio_model::signal::list(&file, sleeper.id());
        assert_eq!(kill_listed(&file), Left { ended: 1, kept: 0 });
        let status = sleeper.wait().unwrap();
        assert_eq!(status.signal(), Some(15), "{status:?}");
        assert!(!file.exists(), "the list is removed");
    }

    /// int-7kc2k6#ac3: one that ignores SIGTERM is killed all the same.
    #[cfg(unix)]
    #[test]
    fn kill_listed_ends_what_ignores_sigterm() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        let dir = std::env::temp_dir().join(format!("ktesio-kill-deaf-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let (file, up) = (dir.join("run.pids"), dir.join("up"));
        let mut deaf = Command::new("sh")
            .args(["-c", "trap '' TERM; : > \"$0\"; sleep 30"])
            .arg(&up)
            .process_group(0)
            .spawn()
            .unwrap();
        let t = Instant::now();
        while !up.exists() {
            assert!(t.elapsed() < Duration::from_secs(20), "sh never started");
            std::thread::sleep(Duration::from_millis(10));
        }
        ktesio_model::signal::list(&file, deaf.id());
        assert_eq!(kill_listed(&file), Left { ended: 1, kept: 0 });
        let status = deaf.wait().unwrap();
        assert_eq!(status.signal(), Some(9), "{status:?}");
    }

    /// int-7kc2k6#ac5: what ktb runs in is not ended, and stays listed for
    /// a ktb that can.
    #[test]
    fn kill_listed_keeps_the_line_of_its_own_session() {
        let dir = std::env::temp_dir().join(format!("ktesio-kill-own-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("run.pids");
        ktesio_model::signal::list(&file, std::process::id());
        let line = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("1 5\n{line}")).unwrap();
        assert_eq!(kill_listed(&file), Left { ended: 0, kept: 1 });
        assert_eq!(std::fs::read_to_string(&file).unwrap(), line);
    }

    /// int-xnc5a1#ac9: a reaped pid comes off a pids file whether its line
    /// holds a start time or not (an older build's), and no other pid does.
    #[test]
    fn unlist_takes_off_that_pid_only() {
        let dir = std::env::temp_dir().join(format!("ktesio-unlist-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("run.pids");
        std::fs::write(&file, "12\n12 345\n123\n123 12\n").unwrap();
        ktesio_model::signal::unlist(&file, 12);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "123\n123 12\n");
        let me = std::process::id();
        ktesio_model::signal::list(&file, me);
        let t = std::fs::read_to_string(&file).unwrap();
        let last = t.lines().last().unwrap().to_string();
        assert_eq!(
            last.split_whitespace().next(),
            Some(me.to_string().as_str())
        );
        assert_eq!(last.split_whitespace().count(), 2);
        ktesio_model::signal::unlist(&file, me);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "123\n123 12\n");
    }

    /// int-0kt6cz#ac1: hosts that take deny rules get one per DENY entry.
    #[test]
    fn headless_sessions_deny_machine_wide_installs() {
        let t = Tier::new("haiku", "low");
        let claude = Runner::Claude.argv("fast", &t);
        let i = claude
            .iter()
            .position(|a| a == "--disallowedTools")
            .unwrap();
        assert!(claude[i + 1..].contains(&"Bash(brew install:*)".to_string()));
        assert!(claude[i + 1..].contains(&"Bash(sudo:*)".to_string()));
        assert_eq!(claude.len() - i - 1, DENY.len(), "deny rules come last");
        let copilot = Runner::Copilot.argv("fast", &t);
        let denied: Vec<&String> = copilot
            .windows(2)
            .filter(|w| w[0] == "--deny-tool")
            .map(|w| &w[1])
            .collect();
        assert_eq!(denied.len(), DENY.len());
        assert!(denied.contains(&&"shell(cargo install)".to_string()));
    }

    #[test]
    fn custom_runner_usage_line() {
        let (reply, u) =
            super::cmd_usage("did it\nktesio-usage: 10 0.5\nktesio-usage: 1200 0.25\n");
        assert_eq!(
            (reply.as_str(), u.input, u.usd),
            ("did it", 1200, Some(0.25))
        );
        let (_, u) = super::cmd_usage("ktesio-usage: 7\n");
        assert_eq!((u.input, u.usd), (7, None));
        for bad in ["-5", "-inf", "inf", "NaN", "x"] {
            let (_, u) = super::cmd_usage(&format!("ktesio-usage: 7 {bad}\n"));
            assert_eq!(u.usd, None, "{bad}");
        }
        let (_, u) = super::cmd_usage("ktesio-usage: -7 0.1\n");
        assert_eq!(u.input, 0);
    }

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
    fn claude_stream_killed() {
        let out = concat!(
            r#"{"type":"system","subtype":"init","session_id":"s"}"#,
            "\n",
            r#"{"type":"assistant","message":{"id":"m1","model":"claude-sonnet-5-5","usage":{"input_tokens":3,"cache_creation_input_tokens":100,"cache_read_input_tokens":0,"output_tokens":1}}}"#,
            "\n",
            r#"{"type":"assistant","message":{"id":"m1","model":"claude-sonnet-5-5","usage":{"input_tokens":3,"cache_creation_input_tokens":100,"cache_read_input_tokens":0,"output_tokens":40}}}"#,
            "\n",
            r#"{"type":"user","message":{"content":[]}}"#,
            "\n",
            r#"{"type":"assistant","message":{"id":"m2","model":"claude-sonnet-5-5","usage":{"input_tokens":2,"cache_creation_input_tokens":10,"cache_read_input_tokens":100,"output_tokens":5}}}"#,
            "\n"
        );
        let (ok, reply, u) = parse_claude(out);
        assert!(!ok);
        assert_eq!(reply, "");
        assert_eq!(
            (u.input, u.output, u.cache_read, u.cache_write),
            (5, 45, 100, 110)
        );
        assert_eq!(u.usd, None);
        assert_eq!(u.model, "claude-sonnet-5-5");
        // A finished stream reads its result event.
        let done = format!(
            "{out}{}\n",
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Ok.","total_cost_usd":0.01,"usage":{"input_tokens":5,"output_tokens":45},"modelUsage":{}}"#
        );
        let (ok, reply, u) = parse_claude(&done);
        assert!(ok);
        assert_eq!(reply, "Ok.");
        assert_eq!(u.usd, Some(0.01));
        // Taken in line by line, as a watched call reads it, the stream
        // adds up the same.
        let mut t = Tally::new(&Runner::Claude).unwrap();
        for l in out.split_inclusive('\n') {
            t.feed(l.as_bytes());
        }
        let u = t.usage();
        assert_eq!(
            (u.input, u.output, u.cache_read, u.cache_write),
            (5, 45, 100, 110)
        );
        assert_eq!(u.model, "claude-sonnet-5-5");
    }

    /// A tally line longer than `LINE_CAP` is left out for good until its
    /// newline, unless it may be Claude's result event, which is kept whole.
    #[test]
    fn a_line_past_the_cap_is_left_out_unless_it_may_be_the_result() {
        let (mut line, mut cut) = (Vec::new(), false);
        keep(&mut line, &mut cut, &vec![b'x'; LINE_CAP], false);
        assert!(!cut);
        keep(&mut line, &mut cut, b"y", false);
        // Left out for good: a later part that fits doesn't join it.
        line.truncate(LINE_CAP - 1);
        keep(&mut line, &mut cut, b"\n", false);
        assert!(cut);
        assert_eq!(line.len(), LINE_CAP - 1);
        let (mut line, mut cut) = (vec![b'x'; LINE_CAP], false);
        keep(&mut line, &mut cut, b"\n", true);
        assert!(!cut);
        assert_eq!(line.len(), LINE_CAP + 1);
    }

    /// int-xnc5a1#ac8: a custom runner's usage, taken in line by line, is
    /// what the whole output reads as: the last `ktesio-usage:` line wins,
    /// CRLF endings included. Hosts that report at the end have no tally.
    #[test]
    fn a_tally_reads_usage_lines_as_the_whole_output_does() {
        let out = "work\r\nktesio-usage: 10 0.5\r\nmore\nktesio-usage: 1200 0.25\nend\n";
        let mut t = Tally::new(&Runner::Cmd(String::new())).unwrap();
        for l in out.split_inclusive('\n') {
            t.feed(l.as_bytes());
        }
        let (whole, line) = (cmd_usage(out).1, t.usage());
        assert_eq!((line.input, line.usd), (whole.input, whole.usd));
        assert_eq!((line.input, line.usd), (1200, Some(0.25)));
        assert!(Tally::new(&Runner::Copilot).is_none());
        assert!(Tally::new(&Runner::Codex { home: None }).is_none());
    }

    #[test]
    fn codex_rollout_after_kill() {
        let home = std::env::temp_dir().join(format!("kt-codex-{}", std::process::id()));
        let _rm = Rm(home.clone());
        let day = home.join("sessions/2026/11/27");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(
            day.join("rollout-2026-11-27T08-00-00-01a27d38-0000-7000-8000-000000000001.jsonl"),
            concat!(
                r#"{"type":"turn_context","payload":{"model":"glm-5.3-flash","effort":"medium"}}"#,
                "\n",
                r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":900,"output_tokens":7}}}}"#,
                "\n",
                r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":5000,"cached_input_tokens":4500,"output_tokens":20}}}}"#,
                "\n",
                r#"{"type":"event_msg","payload":{"type":"token_count","info":null}}"#,
                "\n"
            ),
        )
        .unwrap();
        let out = "{\"type\":\"thread.started\",\"thread_id\":\"01a27d38-0000-7000-8000-000000000001\"}\n{\"type\":\"turn.started\"}\n";
        let (ok, _, u0) = parse_codex(out);
        assert!(!ok);
        assert_eq!(u0.total(), 0);
        let u = codex_rollout_usage(out, &home).unwrap();
        assert_eq!((u.input, u.cache_read, u.output), (500, 4500, 20));
        assert_eq!(u.model, "glm-5.3-flash");
        let id = "01a27d38-0000-7000-8000-000000000001";
        for bad in ["", "000000000001", "glitch"] {
            assert!(codex_rollout_usage(&out.replace(id, bad), &home).is_none());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let file = codex_usage_file(&home, id).unwrap();
            let other = home.join("elsewhere");
            std::fs::rename(&file, &other).unwrap();
            symlink(&other, &file).unwrap();
            assert!(codex_rollout_usage(out, &home).is_none());
            std::fs::remove_file(&file).unwrap();
            let moved = home.join("moved");
            std::fs::rename(&day, &moved).unwrap();
            std::fs::rename(&other, moved.join(file.file_name().unwrap())).unwrap();
            symlink(&moved, &day).unwrap();
            assert!(codex_rollout_usage(out, &home).is_none());
        }
    }

    #[test]
    fn stall_stops_an_idle_agent() {
        let d = std::env::temp_dir().join(format!("kt-stall-{}", std::process::id()));
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let g = |a: &[&str]| {
            Command::new("git")
                .args(a)
                .current_dir(&d)
                .output()
                .unwrap()
        };
        g(&["init", "-q"]);
        let t0 = Instant::now();
        let out = exec(
            &Runner::Cmd("sleep 30".into()),
            &d,
            "fast",
            &Tier::new("m", "low"),
            "",
            Limits {
                timeout_s: 30,
                stall_s: 1,
                nests: false,
            },
            &[],
        )
        .unwrap();
        assert!(!out.ok && out.stuck);
        assert!(out.reply.starts_with("stuck"), "{}", out.reply);
        assert!(t0.elapsed() < Duration::from_secs(10));
    }

    /// int-ed2rw5#ac5: the stall probe is read-only. A tracked file whose
    /// stat data is stale would make a plain `git status` refresh and
    /// rewrite `.git/index`; the probe must leave it as it was.
    #[test]
    fn stall_probe_leaves_the_index_alone() {
        let d = std::env::temp_dir().join(format!("kt-probe-{}", std::process::id()));
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        // Setup git ignores the user's config, so a global signing key,
        // hook path or init template can't fail or slow the commit.
        // tree_print itself runs as it does in production.
        let g = |a: &[&str]| {
            let o = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(["-c", "commit.gpgsign=false"])
                .args(a)
                .env("GIT_CONFIG_GLOBAL", d.join(".git/none"))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .current_dir(&d)
                .output()
                .unwrap();
            assert!(o.status.success(), "{a:?}: {o:?}");
        };
        g(&["init", "-q"]);
        std::fs::write(d.join("a.txt"), "one\n").unwrap();
        g(&["add", "a.txt"]);
        g(&["commit", "-q", "-m", "a"]);
        // Same content, new mtime: the index's stat data for a.txt is stale.
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        let f = std::fs::File::options()
            .write(true)
            .open(d.join("a.txt"))
            .unwrap();
        f.set_modified(old).unwrap();
        drop(f);
        let index = d.join(".git/index");
        let back = old - Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(&index)
            .unwrap()
            .set_modified(back)
            .unwrap();
        let before = std::fs::read(&index).unwrap();
        let p1 = tree_print(&d, LOOK);
        let p2 = tree_print(&d, LOOK);
        assert!(p1.is_some() && p1 == p2);
        assert_eq!(std::fs::metadata(&index).unwrap().modified().unwrap(), back);
        assert_eq!(std::fs::read(&index).unwrap(), before);
        assert!(!d.join(".git/index.lock").exists());
    }

    #[test]
    fn copilot_json() {
        let out = concat!(
            r#"{"type":"session.tools_updated","data":{"model":"deepseek-v4-pro"}}"#,
            "\n",
            r#"{"type":"assistant.message","data":{"model":"deepseek-v4-pro","content":"ok"}}"#,
            "\n",
            r#"{"type":"result","sessionId":"s","exitCode":0,"usage":{"premiumRequests":0}}"#,
            "\n"
        );
        let (ok, reply, _) = parse_copilot(out);
        assert!(ok);
        assert_eq!(reply, "ok");
        let u = copilot_usage(
            r#"{"totalPremiumRequestCost":0,"modelMetrics":{"deepseek-v4-pro":{"usage":{"inputTokens":14680,"outputTokens":27,"cacheReadTokens":5,"cacheWriteTokens":0}}},"currentModel":"deepseek-v4-pro"}"#,
        );
        assert_eq!((u.input, u.output, u.cache_read), (14680, 27, 5));
        assert_eq!(u.model, "deepseek-v4-pro");
        let a = Runner::Copilot
            .argv("fast", &Tier::new("gpt-x", "low"))
            .join(" ");
        assert!(
            a.contains("--model gpt-x --effort low --allow-all-tools"),
            "{a}"
        );
    }

    #[test]
    fn prompt_as_argument() {
        // A runner that takes the prompt as an argument gets nothing on stdin.
        let r = Runner::Zcode(vec![
            "sh".into(),
            "-c".into(),
            "printf '%s|' \"$1\"; cat; echo".into(),
            "x".into(),
        ]);
        let out = exec(
            &r,
            &std::env::temp_dir(),
            "fast",
            &Tier::new("m", "low"),
            "hi",
            Limits {
                timeout_s: 5,
                stall_s: 0,
                nests: false,
            },
            &[],
        )
        .unwrap();
        assert!(out.ok);
        assert_eq!(out.reply, "-p|");
    }

    #[test]
    fn codex_requests_discard_duplicate_events_and_reconcile_nonzero_writes() {
        let a = serde_json::json!({"input_tokens":20,"cached_input_tokens":9,"cache_write_input_tokens":3,"output_tokens":4});
        let done = serde_json::json!({"type":"turn.completed","usage":a}).to_string();
        let (_, _, usage) = parse_codex(&format!("{done}\n{done}"));
        assert_eq!(
            (
                usage.input,
                usage.cache_read,
                usage.cache_write,
                usage.output
            ),
            (16, 18, 6, 8)
        );
        let turn = |m: &str| serde_json::json!({"type":"turn_context","payload":{"model":m}});
        let tick = |n: u64| serde_json::json!({"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":24*n,"input_tokens":20*n,"cached_input_tokens":9*n,"cache_write_input_tokens":3*n,"output_tokens":4*n},"last_token_usage":a}}});
        let meta =
            |p: &str| serde_json::json!({"type":"session_meta","payload":{"model_provider":p}});
        let lines = [
            meta("first"),
            turn("one"),
            tick(1),
            tick(1),
            meta("second"),
            turn("two"),
            tick(2),
        ]
        .map(|v| v.to_string())
        .join("\n");
        let trace = codex_trace(lines.as_bytes(), 0).unwrap();
        assert_eq!(trace.requests.len(), 2);
        assert!(trace.usage.model.is_empty());
        assert_eq!(trace.usage.total(), 48);
        assert!(trace.reconciles(&usage));
        assert_eq!(trace.requests[0].1.model, "one");
        assert_eq!(trace.requests[1].1.model, "two");
        assert!(trace.usage.provider.is_empty());
        assert_eq!(trace.requests[0].1.provider, "first");
        assert_eq!(trace.requests[1].1.provider, "second");
        assert!(!trace.reconciles(&Usage::default()));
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

    /// int-4kh72e#ac1, int-4kh72e#ac2: the child's home wins, even without tiers.
    #[test]
    fn codex_child_home_controls_profile_lookup() {
        let tier = Tier::new("default", "medium");
        let home = std::env::temp_dir().join(ktesio_model::new_id("codex-child"));
        let _rm = Rm(home.clone());
        std::fs::create_dir(&home).unwrap();
        std::fs::write(
            home.join("ktb-balanced.config.toml"),
            "model_reasoning_effort = 'medium'",
        )
        .unwrap();
        let runner = Runner::Codex {
            home: Some(home.join("other")),
        };
        let env = [("CODEX_HOME", home.display().to_string())];
        let (args, dir) = runner.launch_argv("balanced", &tier, &env).unwrap();
        assert_eq!(dir.as_ref(), Some(&home));
        assert!(args.contains(&"--profile".to_string()));
        let bare = Runner::Codex { home: None };
        let (args, dir) = bare.launch_argv("balanced", &tier, &env).unwrap();
        assert_eq!(dir, Some(home));
        assert_eq!(args, bare.argv("balanced", &tier));

        let env = [("CODEX_HOME", "profiles".into())];
        let (_, dir) = bare.launch_argv("balanced", &tier, &env).unwrap();
        assert_eq!(
            dir.unwrap(),
            std::env::current_dir().unwrap().join("profiles")
        );
    }

    #[test]
    fn argv_per_host() {
        let t = Tier::new("haiku", "low");
        let a = Runner::Claude.argv("fast", &t).join(" ");
        assert!(
            a.starts_with(
                "claude -p --output-format stream-json --verbose --model haiku --effort low"
            ),
            "{a}"
        );
        let t = Tier::new("default", "high");
        let a = Runner::Codex { home: None }.argv("deep", &t).join(" ");
        assert_eq!(
            a,
            "codex exec --json --sandbox workspace-write -c model_reasoning_effort=high -"
        );
        let home = std::env::temp_dir().join(ktesio_model::new_id("codex-profile"));
        std::fs::create_dir(&home).unwrap();
        let _rm = Rm(home.clone());
        let path = home.join("ktb-deep.config.toml");
        let codex = Runner::Codex { home: Some(home) };
        std::fs::write(&path, "model_reasoning_effort = 'high'\nmodel = [").unwrap();
        assert_eq!(codex.argv("deep", &t).join(" "), a);
        std::fs::write(&path, "model_reasoning_effort = 'high'").unwrap();
        let a = codex.argv("deep", &t).join(" ");
        assert_eq!(
            a,
            "codex exec --json --sandbox workspace-write --profile ktb-deep -"
        );
    }

    /// int-rxnxk1#ac1: `opencode run` on a private server, the prompt as
    /// its message, a model only when the tier sets one.
    #[test]
    fn opencode_argv() {
        let base = "opencode run --standalone --archived --format json --auto";
        let a = Runner::Opencode.argv("fast", &Tier::new("default", "low"));
        assert_eq!(a.last().map(String::as_str), Some(PROMPT_ARG));
        assert_eq!(a[a.len() - 2], "--", "{a:?}");
        assert_eq!(a[..a.len() - 2].join(" "), base);
        let a = Runner::Opencode.argv("deep", &Tier::new("acme/m", "high"));
        assert_eq!(
            a[..a.len() - 2].join(" "),
            format!("{base} --model acme/m#high")
        );
        let a = Runner::Opencode.argv("deep", &Tier::new("acme/m", ""));
        assert!(a.join(" ").contains("--model acme/m "), "{a:?}");
        assert_eq!(Runner::Opencode.key(), "opencode");
    }

    /// int-rxnxk1#ac1: a model that already names an effort gets no second
    /// `#effort`; the `--` comes before the prompt even for a prompt that
    /// starts with `-`.
    #[test]
    fn opencode_model_with_hash_and_dash_prompt() {
        let a = Runner::Opencode.argv("deep", &Tier::new("acme/m#low", "high"));
        assert!(a.join(" ").contains("--model acme/m#low --"), "{a:?}");
        assert!(!a.join(" ").contains("#high"), "{a:?}");
        let a = Runner::Opencode.argv("deep", &Tier::new("acme/m", "high"));
        assert!(a.join(" ").contains("--model acme/m#high --"), "{a:?}");
    }

    /// int-rxnxk1#ac1: the inline config merges into a user's config that
    /// is already in the environment.
    #[test]
    fn opencode_config_merge() {
        let ours = |c: &Value| c["permission"]["bash"]["sudo *"] == "deny";
        // Unset, empty, not an object: our config alone.
        for existing in [None, Some(""), Some("  "), Some("[1,2]"), Some("nope")] {
            let v: Value = serde_json::from_str(&opencode_config(existing)).unwrap();
            assert_eq!(v.as_object().unwrap().len(), 1, "{v}");
            assert!(ours(&v), "{v}");
        }
        // A preset object keeps its other keys and its own bash rules.
        let preset = r#"{"model":"x/y","permission":{"edit":"allow","bash":{"ls *":"allow","sudo *":"allow"}}}"#;
        let v: Value = serde_json::from_str(&opencode_config(Some(preset))).unwrap();
        assert_eq!(v["model"], "x/y");
        assert_eq!(v["permission"]["edit"], "allow");
        assert_eq!(v["permission"]["bash"]["ls *"], "allow");
        assert_eq!(v["permission"]["bash"]["sudo *"], "deny", "ours wins");
        assert!(ours(&v));
        // A string bash value becomes the catch-all, ours still win.
        let v: Value =
            serde_json::from_str(&opencode_config(Some(r#"{"permission":{"bash":"ask"}}"#)))
                .unwrap();
        assert_eq!(v["permission"]["bash"]["*"], "ask");
        assert!(ours(&v));
        // A non-object permission is replaced by ours.
        let v: Value =
            serde_json::from_str(&opencode_config(Some(r#"{"permission":"allow"}"#))).unwrap();
        assert_eq!(
            v["permission"]["bash"].as_object().unwrap().len(),
            DENY.len()
        );
        assert!(v["permission"]["bash"].get("*").is_none());
    }

    /// int-rxnxk1#ac1: OpenCode takes the last matching rule, so ours sit
    /// after any user rule, even one that named the same command first.
    #[test]
    fn opencode_config_denies_come_last() {
        let preset = r#"{"permission":{"bash":{"sudo *":"allow","*":"allow"}}}"#;
        let v: Value = serde_json::from_str(&opencode_config(Some(preset))).unwrap();
        let keys: Vec<&String> = v["permission"]["bash"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(keys[0], "*", "{keys:?}");
        assert_eq!(keys.len(), DENY.len() + 1);
        assert!(
            keys[1..]
                .iter()
                .all(|k| v["permission"]["bash"][k.as_str()] == "deny")
        );
    }

    /// int-rxnxk1#ac1: an error the run went on from (a step finished after
    /// it) does not fail it.
    #[test]
    fn opencode_recovered_error() {
        let out = concat!(
            r#"{"type":"error","error":{"message":"rate limited, retrying"}}"#,
            "\n",
            r#"{"type":"text","part":{"text":"done"}}"#,
            "\n",
            r#"{"type":"step_finish","part":{"tokens":{"input":3,"output":2}}}"#,
            "\n"
        );
        let (reply, u, errored) = parse_opencode(out);
        assert!(!errored);
        assert_eq!(reply, "done");
        assert_eq!(u.total(), 5);
    }

    /// int-rxnxk1#ac1: an `error` event fails the attempt, and its message
    /// is the reply; the bool says it came.
    #[test]
    fn opencode_error_event() {
        let out = concat!(
            r#"{"type":"error","timestamp":1796688330479,"sessionID":"ses_x","error":{"type":"provider.no-route","message":"Model unavailable: nosuch/model"}}"#,
            "\n"
        );
        let (reply, _, errored) = parse_opencode(out);
        assert!(errored);
        assert_eq!(reply, "Model unavailable: nosuch/model");
        let nested = r#"{"type":"error","error":{"type":"x","data":{"message":"deep one"}}}"#;
        assert_eq!(parse_opencode(nested).0, "deep one");
        let bare = r#"{"type":"error","error":{"type":"provider.broken"}}"#;
        assert_eq!(parse_opencode(bare).0, "provider.broken");
        let (reply, _, errored) = parse_opencode(r#"{"type":"text","part":{"text":"fine"}}"#);
        assert!(!errored);
        assert_eq!(reply, "fine");
    }

    /// int-rxnxk1#ac2: separate text events are joined by a newline, and
    /// summed tokens saturate instead of overflowing.
    #[test]
    fn opencode_text_newlines_and_saturation() {
        let out = concat!(
            r#"{"type":"text","part":{"text":"first"}}"#,
            "\n",
            r#"{"type":"text","part":{"text":"second"}}"#,
            "\n",
            r#"{"type":"step_finish","part":{"tokens":{"input":18446744073709551615,"output":1}}}"#,
            "\n",
            r#"{"type":"step_finish","part":{"tokens":{"input":5,"output":1}}}"#,
            "\n"
        );
        let (reply, u, errored) = parse_opencode(out);
        assert!(!errored);
        assert_eq!(reply, "first\nsecond");
        assert_eq!(u.input, u64::MAX);
        assert_eq!(u.output, 2);
    }

    /// int-rxnxk1#ac1, dec-1zy47j: one bash deny rule per DENY entry, in
    /// the inline config the run gets.
    #[test]
    fn opencode_deny_rules() {
        let env = Runner::Opencode.env();
        assert_eq!(env.len(), 1);
        assert_eq!(env[0].0, "OPENCODE_CONFIG_CONTENT");
        let v: Value = serde_json::from_str(&env[0].1).unwrap();
        let bash = v["permission"]["bash"].as_object().unwrap();
        assert_eq!(bash.len(), DENY.len());
        assert_eq!(bash["brew install *"], "deny");
        assert_eq!(bash["sudo *"], "deny");
        assert!(Runner::Claude.env().is_empty());
    }

    /// int-rxnxk1#ac2, int-rxnxk1#ac3: text events make the reply,
    /// step_finish events are summed; none is unmetered.
    #[test]
    fn opencode_json() {
        let out = concat!(
            r#"{"type":"step_start","timestamp":1,"sessionID":"ses_x","part":{"type":"step-start"}}"#,
            "\n",
            r#"{"type":"text","timestamp":2,"sessionID":"ses_x","part":{"type":"text","text":"ok"}}"#,
            "\n",
            r#"{"type":"step_finish","timestamp":3,"sessionID":"ses_x","part":{"type":"step-finish","reason":"tool-calls","cost":0.25,"tokens":{"input":100,"output":3,"reasoning":21,"cache":{"read":1408,"write":7}}}}"#,
            "\n",
            "not json\n",
            r#"{"type":"text","timestamp":4,"sessionID":"ses_x","part":{"type":"text","text":" then done"}}"#,
            "\n",
            r#"{"type":"step_finish","timestamp":5,"sessionID":"ses_x","part":{"type":"step-finish","reason":"stop","cost":0.5,"tokens":{"input":18233,"output":3,"reasoning":0,"cache":{"read":2,"write":0}}}}"#,
            "\n"
        );
        let (reply, u, errored) = parse_opencode(out);
        assert!(!errored);
        assert_eq!(reply, "ok\n then done");
        assert_eq!(
            (u.input, u.output, u.cache_read, u.cache_write),
            (18333, 27, 1410, 7)
        );
        assert_eq!(u.usd, Some(0.75));
        let (reply, u, _) = parse_opencode(&out[..out.find("\n").unwrap() + 1]);
        assert_eq!(reply, "");
        assert_eq!((u.total(), u.usd), (0, None), "no step_finish: unmetered");
    }

    /// SIGKILLs a leftover process when the test ends, failing or not.
    #[cfg(unix)]
    struct Reap(std::path::PathBuf);

    #[cfg(unix)]
    impl Drop for Reap {
        fn drop(&mut self) {
            if let Some(pid) = read_pid(&self.0) {
                ktesio_model::signal::kill(pid, ktesio_model::signal::SIGKILL);
            }
        }
    }

    #[cfg(unix)]
    fn read_pid(f: &Path) -> Option<i32> {
        std::fs::read_to_string(f).ok()?.trim().parse().ok()
    }

    /// Whether `pid` runs: a zombie counts as gone, since its parent, not
    /// the test, reaps it.
    #[cfg(unix)]
    fn alive(pid: i32) -> bool {
        if Path::new("/proc/self").exists() {
            return std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
                let state = s.rsplit_once(") ").map(|(_, r)| r.chars().next());
                !matches!(state, Some(Some('Z' | 'X')))
            });
        }
        Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .is_ok_and(|o| {
                let s = String::from_utf8_lossy(&o.stdout);
                let s = s.trim();
                !s.is_empty() && !s.starts_with('Z')
            })
    }

    /// Runs `script` as a custom host in `d`; its reply and the time exec
    /// took.
    #[cfg(unix)]
    fn run_host(d: &Path, script: &str) -> (ExecOut, Duration) {
        let t0 = Instant::now();
        let out = exec(
            &Runner::Cmd(script.into()),
            d,
            "fast",
            &Tier::new("m", "low"),
            "",
            Limits {
                timeout_s: 120,
                stall_s: 0,
                nests: false,
            },
            &[],
        )
        .unwrap();
        (out, t0.elapsed())
    }

    /// int-xnc5a1#ac3: a host that exits leaving a background process in
    /// its group has that process killed, and exec returns at once instead
    /// of waiting on the pipe the leftover still holds.
    #[cfg(unix)]
    #[test]
    fn a_host_that_exits_takes_its_leftovers_with_it() {
        let d = std::env::temp_dir().join(format!("kt-leftover-{}", std::process::id()));
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let pidf = d.join("bg.pid");
        let _reap = Reap(pidf.clone());
        let script = format!("echo done; sleep 30 & echo $! > '{}'", pidf.display());
        let (out, took) = run_host(&d, &script);
        assert!(out.ok, "{}", out.reply);
        assert_eq!(out.reply, "done");
        assert!(took < Duration::from_secs(6), "took {took:?}");
        let pid = read_pid(&pidf).expect("the host wrote its leftover's pid");
        let t = Instant::now();
        while alive(pid) && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!alive(pid), "the leftover sleep {pid} still runs");
    }

    /// Runs a host that prints with `say` and leaves a leftover in its own
    /// group holding stdout; checks the reply is `done`, exec stopped
    /// waiting within the grace and the leftover was left alone.
    #[cfg(unix)]
    fn held_pipe(tag: &str, say: &str) {
        if Command::new("perl").arg("-e1").status().is_err() {
            eprintln!("skipped: no perl to start a process in its own group");
            return;
        }
        let d = std::env::temp_dir().join(format!("kt-held-{tag}-{}", std::process::id()));
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let pidf = d.join("bg.pid");
        let _reap = Reap(pidf.clone());
        let f = pidf.display();
        // The leftover writes its pid once it leads its own group; the host
        // waits for that, so the group kill cannot catch it first.
        let script = format!(
            "{say}; perl -e 'setpgrp(0, 0); open my $f, \">\", $ARGV[0]; print $f $$; close $f; sleep 30' '{f}' & \
             while [ ! -s '{f}' ]; do sleep 0.1; done"
        );
        let (out, took) = run_host(&d, &script);
        assert!(out.ok, "{}", out.reply);
        assert_eq!(out.reply, "done");
        assert!(took < Duration::from_secs(12), "took {took:?}");
        let pid = read_pid(&pidf).expect("the leftover wrote its pid");
        assert!(
            alive(pid),
            "a process outside the host's group is left alone"
        );
    }

    /// int-xnc5a1#ac3: a leftover that left the host's group keeps its
    /// output pipe open, yet exec stops waiting on it after a few seconds.
    #[cfg(unix)]
    #[test]
    fn the_wait_on_a_held_pipe_is_bounded() {
        held_pipe("pipe", "echo done");
    }

    /// int-xnc5a1#ac3: output that ends without a newline still reaches the
    /// reply when a leftover holds the pipe past the wait.
    #[cfg(unix)]
    #[test]
    fn a_last_line_without_newline_survives_a_held_pipe() {
        held_pipe("tail", "printf done");
    }

    /// CPU time the calling thread has used.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn thread_cpu() -> Duration {
        #[repr(C)]
        struct Ts {
            s: i64,
            ns: i64,
        }
        unsafe extern "C" {
            // POSIX: a clock id and a timespec to fill; -1 on a bad id.
            fn clock_gettime(id: i32, ts: *mut Ts) -> i32;
        }
        #[cfg(target_os = "macos")]
        const THREAD_CPU: i32 = 16;
        #[cfg(target_os = "linux")]
        const THREAD_CPU: i32 = 3;
        let mut t = Ts { s: 0, ns: 0 };
        // SAFETY: `t` is a valid, writable timespec for the call.
        assert_eq!(unsafe { clock_gettime(THREAD_CPU, &mut t) }, 0);
        Duration::new(t.s as u64, t.ns as u32)
    }

    /// int-xnc5a1#ac8: a watched call's usage is read once per output line
    /// as it arrives, so a watcher tick costs the same after 20 MB of output
    /// as after none: the calling thread, which runs the watcher, no longer
    /// re-reads everything printed so far every tick.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_watched_call_reads_its_usage_once_per_line() {
        let d = std::env::temp_dir().join(format!("kt-watch-{}", std::process::id()));
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let script = "yes 'a line of agent output, with nothing to count' | head -n 435000; \
                      echo 'ktesio-usage: 50'; sleep 7";
        let mut ticks: Vec<(u64, Duration)> = Vec::new();
        let mut w = |u: &Usage, _: u32| {
            ticks.push((u.input, thread_cpu()));
            Watch::Go
        };
        let out = exec_watched(
            &Runner::Cmd(script.into()),
            &d,
            "fast",
            &Tier::new("m", "low"),
            "",
            Limits {
                timeout_s: 120,
                stall_s: 0,
                nests: false,
            },
            &[],
            Some(&mut w),
        )
        .unwrap();
        assert!(out.ok);
        assert_eq!(out.usage.input, 50);
        let counted: Vec<_> = ticks.iter().filter(|(n, _)| *n == 50).collect();
        assert!(counted.len() >= 2, "ticks: {ticks:?}");
        let spent = counted[counted.len() - 1].1 - counted[0].1;
        let per_tick = spent / (counted.len() - 1) as u32;
        assert!(
            per_tick < Duration::from_millis(15),
            "{per_tick:?} of CPU per watcher tick"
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
            Limits {
                timeout_s: 5,
                stall_s: 0,
                nests: false,
            },
            &[("KT_X", "y".into())],
        )
        .unwrap();
        assert!(out.ok);
        assert_eq!(out.reply, "hello y");
    }

    /// int-xnc5a1#ac5: a host that exits without success, no output and no
    /// change is the host's failure; one that changed a file, or reported
    /// tokens, failed at the work.
    #[cfg(unix)]
    #[test]
    fn a_host_that_fails_before_any_work_is_a_host_failure() {
        let d = std::env::temp_dir().join(format!("kt-hostfail-{}", std::process::id()));
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let git = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&d)
            .status()
            .unwrap();
        assert!(git.success());
        std::fs::write(d.join("kept.txt"), "a change made before the call\n").unwrap();
        let (out, _) = run_host(&d, "echo 'quota reached' >&2; exit 1");
        assert!(!out.ok && out.host_failed, "{out:?}");
        assert_eq!(out.reply, "quota reached");
        let (out, _) = run_host(&d, "echo done > work.txt; exit 1");
        assert!(!out.ok && !out.host_failed, "a change is work: {out:?}");
        let (out, _) = run_host(&d, "echo 'ktesio-usage: 50'; exit 1");
        assert!(!out.ok && !out.host_failed, "tokens are work: {out:?}");
        let (out, _) = run_host(&d, "exit 0");
        assert!(out.ok && !out.host_failed, "{out:?}");
    }

    /// int-xnc5a1#ac5: an API error with a status is the host's failure,
    /// whatever was done before it; one a later step recovered from is not.
    #[test]
    fn api_errors_with_a_status_are_read() {
        let claude = r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: 529 Overloaded","usage":{"output_tokens":40}}"#;
        assert_eq!(
            api_error(&Runner::Claude, claude).as_deref(),
            Some("API Error: 529 Overloaded")
        );
        let status =
            r#"{"type":"result","is_error":true,"api_error_status":429,"result":"Rate limited"}"#;
        assert_eq!(
            api_error(&Runner::Claude, status).as_deref(),
            Some("API error 429: Rate limited")
        );
        let model = r#"{"type":"result","is_error":true,"result":"I could not finish the task"}"#;
        assert_eq!(api_error(&Runner::Claude, model), None);
        let fine = r#"{"type":"result","is_error":false,"result":"API Error: none"}"#;
        assert_eq!(api_error(&Runner::Claude, fine), None);
        let open = r#"{"type":"error","error":{"name":"APIError","data":{"message":"Too many requests","statusCode":429}}}"#;
        assert_eq!(
            api_error(&Runner::Opencode, open).as_deref(),
            Some("API error 429: Too many requests")
        );
        let recovered = format!(
            "{open}\n{}",
            r#"{"type":"step_finish","part":{"tokens":{"input":3,"output":2}}}"#
        );
        assert_eq!(api_error(&Runner::Opencode, &recovered), None);
        let route = r#"{"type":"error","error":{"type":"provider.no-route","message":"Model unavailable"}}"#;
        assert_eq!(api_error(&Runner::Opencode, route), None);
        assert_eq!(api_error(&Runner::Codex { home: None }, claude), None);
    }

    /// int-7kc2k6#ac10: a symlink at `.ktesio/cache/prompt-<pid>.md` is
    /// replaced with a new file rather than followed, so a cloned repo
    /// cannot send the prompt to a path outside the checkout.
    #[cfg(unix)]
    #[test]
    fn place_prompt_replaces_a_symlink_instead_of_following_it() {
        let dir = std::env::temp_dir().join(format!("ktesio-prompt-link-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        let root = dir.join("repo");
        let cache = root.join(".ktesio/cache");
        std::fs::create_dir_all(&cache).unwrap();
        let outside = dir.join("outside.txt");
        std::fs::write(&outside, "keep\n").unwrap();
        let link = cache.join(format!("prompt-{}.md", std::process::id()));
        std::os::unix::fs::symlink(&outside, &link).unwrap();

        let runner = Runner::Zcode(vec!["zcode".into()]);
        let mut argv = runner.argv("fast", &Tier::new("default", ""));
        let prompt = "x".repeat(ARG_PROMPT + 1);
        let (on_stdin, pf) = place_prompt(&runner, &mut argv, &root, &prompt).unwrap();
        assert!(!on_stdin);
        assert!(pf.is_some());
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep\n");
        assert!(!link.is_symlink());
        assert_eq!(std::fs::read_to_string(&link).unwrap(), prompt);
        drop(pf);
        assert!(!link.exists());
    }

    /// int-7kc2k6#ac11: `unsupported --<flag>` matches when `<flag>` was in
    /// `argv`, and does not match an unrelated flag or bare `--`.
    #[test]
    fn refused_flag_matches_unsupported_prefix() {
        let argv = vec![
            "claude".to_string(),
            "--effort".to_string(),
            "high".to_string(),
        ];
        assert_eq!(
            refused_flag(&argv, "", "error: unsupported --effort\n").as_deref(),
            Some("error: unsupported --effort")
        );
        assert_eq!(
            refused_flag(&argv, "", "error: unsupported --other\n"),
            None
        );
    }

    /// How many `ping.exe` run now.
    #[cfg(windows)]
    fn pings() -> usize {
        let o = Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq ping.exe", "/FO", "CSV", "/NH"])
            .output()
            .expect("tasklist");
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| l.to_ascii_lowercase().starts_with("\"ping.exe\""))
            .count()
    }

    /// Windows tests that count `ping.exe` take this, one at a time.
    #[cfg(windows)]
    static PINGS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Fails unless the `ping.exe` count falls back to `n` within 10 s.
    #[cfg(windows)]
    fn pings_back_to(n: usize) {
        let t = Instant::now();
        while pings() > n {
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "ping outlived its tree"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// int-xnc5a1#ac9: on Windows a host stopped at its timeout is ended
    /// with its whole tree: the `ping` its shell started dies with it.
    #[cfg(windows)]
    #[test]
    fn windows_a_timed_out_host_takes_its_tree() {
        let _s = PINGS.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("kt-wintree-{}", std::process::id()));
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let before = pings();
        let mut seen = false;
        let mut watch = |_: &Usage, _: u32| {
            seen = seen || pings() > before;
            Watch::Go
        };
        let out = exec_watched(
            &Runner::Cmd("ping -n 60 127.0.0.1 >/dev/null; echo done".into()),
            &d,
            "fast",
            &Tier::new("m", "low"),
            "",
            // Long enough for the watcher to look several times (every
            // 2 s) while a cold `sh` starts; ping runs 60 s.
            Limits {
                timeout_s: 10,
                stall_s: 0,
                nests: false,
            },
            &[],
            Some(&mut watch),
        )
        .unwrap();
        assert!(!out.ok, "{}", out.reply);
        assert!(seen, "ping never started");
        pings_back_to(before);
    }

    /// int-xnc5a1#ac9: on Windows `kill_listed` ends each listed process
    /// with its tree, and leaves alone a listed pid whose start time is
    /// not that process's (it names another process).
    #[cfg(windows)]
    #[test]
    fn windows_kill_listed_ends_the_listed_tree() {
        let _s = PINGS.lock().unwrap_or_else(|e| e.into_inner());
        let before = pings();
        let mut c = Command::new("cmd")
            .args(["/C", "ping -n 60 127.0.0.1 >NUL & echo done"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let t = Instant::now();
        while pings() <= before {
            assert!(t.elapsed() < Duration::from_secs(20), "ping never started");
            std::thread::sleep(Duration::from_millis(50));
        }
        let dir = std::env::temp_dir().join(format!("kt-winlisted-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("run.pids");
        let pid = c.id();
        std::fs::write(&file, format!("{pid} 1\n{pid}\n")).unwrap();
        kill_listed(&file);
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            c.try_wait().unwrap().is_none(),
            "another start time: left alone"
        );
        assert!(pings() > before, "its tree is left alone too");
        assert!(!file.exists(), "the list is removed");
        std::fs::write(&file, "1\n0\n").unwrap();
        ktesio_model::signal::list(&file, pid);
        kill_listed(&file);
        let _ = c.wait();
        pings_back_to(before);
        assert!(!file.exists(), "the list is removed");
    }
}
