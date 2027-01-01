//! `ktb run` end to end: slices and goals driven headless through stand-in
//! hosts. `[run] cmd` runs [`CMD`]; with no cmd, fake `claude`, `codex`,
//! `copilot` and `zcode` scripts ([`HOST`]) on PATH print each host's own
//! output format. Human screens are read through `script`, which gives
//! `ktb` a terminal.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

/// Stand-in for `[run] cmd`. A task attempt (KTESIO_TASK set) appends a line
/// to work.txt and reports usage; a goal session plans and runs tasks the
/// way `FAKE_SESSION` says.
const CMD: &str = r#"#!/bin/sh
prompt=$(cat)
if [ -n "$KTESIO_TASK" ]; then
  n=$(cat "$FAKE_TMP/n.$KTESIO_TASK" 2>/dev/null || echo 0); n=$((n+1)); echo "$n" > "$FAKE_TMP/n.$KTESIO_TASK"
  printf '%s\n' "$prompt" > "$FAKE_TMP/prompt.$KTESIO_TASK.$n"
  if [ -n "$FAKE_STALL" ] && [ "$n" = 1 ]; then mkdir -p __pycache__; : > __pycache__/x.pyc; sleep 5; exit 0; fi
  ids=$(printf '%s\n' "$prompt" | grep -o 'int-[0-9a-z]\{6\}#ac[0-9]*' | sort -u | sed 's|^|// |')
  if [ -n "$ids" ]; then mkdir -p tests; printf '%s\n' "$ids" >> tests/cited.rs; fi
  echo "$KTESIO_TASK" >> work.txt
  if [ -n "$FAKE_AGENT_HOLD" ]; then echo $$ > "$FAKE_TMP/agent.pid"; sleep "$FAKE_AGENT_HOLD"; fi
  if [ -n "$FAKE_NOCOST" ] || [ "$n" != 1 ]; then echo "ktesio-usage: 100"; else echo "ktesio-usage: 100 0.25"; fi
  exit 0
fi
printf '%s\n' "$prompt" > "$FAKE_TMP/session.$KTESIO_INTENT"
plan() { printf '%s' "$1" | ktb plan --json | sed -n 's/.*"slice":"\(slc-[0-9a-z]*\)".*/\1/p'; }
case "$FAKE_SESSION" in
capped)
  echo "ktesio-usage: 1000 0.5"
  slice=$(plan '{"tasks":[{"goal":"first","files":["work.txt"]},{"goal":"second","files":["work.txt"]}]}')
  echo "$slice" > "$FAKE_TMP/planned"
  i=0; while [ ! -f "$FAKE_TMP/go" ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done
  KTESIO_INTENT=elsewhere ktb run "$slice" --json > "$FAKE_TMP/run.out"
  echo "capped run done"
  ;;
kill)
  git commit -q --allow-empty -m "session work"
  slice=$(plan '{"tasks":[{"goal":"held","files":["work.txt"]}]}')
  ktb run "$slice" --json > "$FAKE_TMP/run.out" &
  i=0; while [ ! -s "$FAKE_TMP/agent.pid" ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done
  echo "ktesio-usage: 1000 0.5"
  wait
  sleep 20
  ;;
*)
  acs=$(printf '%s\n' "$prompt" | grep -o "$KTESIO_INTENT#ac[0-9]*" | sed 's/.*#//' | sort -u | sed 's/.*/"&"/' | paste -sd, -)
  slice=$(plan "{\"intent\":\"$KTESIO_INTENT\",\"tasks\":[{\"goal\":\"build $KTESIO_INTENT\",\"files\":[\"tests/cited.rs\",\"work.txt\"],\"acs\":[$acs]}]}")
  ktb run "$slice" --json > "$FAKE_TMP/run.out"
  echo "built $KTESIO_INTENT"
  echo "ktesio-usage: 1000 0.5"
  ;;
esac
"#;

/// Stand-in for the host CLIs, installed as `claude`, `codex`, `copilot`
/// and `zcode`. Each task attempt prints that host's output format, in the
/// mode `FAKE_MODE_<task index>` names (default `ok`).
const HOST: &str = r#"#!/bin/sh
name=$(basename "$0")
case $name in copilot|zcode) prompt=$2 ;; *) prompt=$(cat) ;; esac
printf '%s\n' "$prompt" > "$FAKE_TMP/$name.prompt"
if [ -z "$KTESIO_TASK" ]; then
  if [ -n "$FAKE_SUPERSEDE" ]; then
    printf 'Why.\n' | ktb record intent --title "Goal v2" --supersedes "$FAKE_SUPERSEDE" --json > "$FAKE_TMP/super.out"
  fi
  if [ -n "$FAKE_HOLD" ]; then sleep "$FAKE_HOLD"; fi
  echo '{"type":"result","is_error":false,"result":"session done","total_cost_usd":0.01,"usage":{"input_tokens":10,"output_tokens":5}}'
  exit 0
fi
eval mode=\${FAKE_MODE_$KTESIO_TASK_IDX:-ok}
if [ "$name.$mode" = claude.down ]; then
  echo '{"type":"result","subtype":"success","is_error":true,"result":"Claude AI usage limit reached","usage":{"input_tokens":0,"output_tokens":0}}'
  exit 1
fi
echo "$KTESIO_TASK" >> work.txt
case "$name.$mode" in
claude.ok)
  echo '{"type":"system","subtype":"init"}'
  echo '{"type":"result","is_error":false,"result":"changed work.txt","total_cost_usd":0.02,"usage":{"input_tokens":10,"output_tokens":20,"cache_read_input_tokens":3,"cache_creation_input_tokens":4},"modelUsage":{"claude-small":{"outputTokens":1},"claude-big":{"outputTokens":20}}}'
  ;;
claude.partial)
  echo 'warming up'
  echo '{"type":"assistant","message":{"id":"m1","model":"claude-a","usage":{"input_tokens":5,"output_tokens":7}}}'
  echo '{"type":"assistant","message":{"id":"m1","model":"claude-a","usage":{"input_tokens":5,"output_tokens":9}}}'
  echo '{"type":"assistant","message":{"id":"m2","model":"claude-b","usage":{"input_tokens":1,"output_tokens":2}}}'
  echo 'claude broke' >&2
  exit 3
  ;;
claude.silent)
  echo 'no json here'
  ;;
claude.apierr)
  echo '{"type":"result","subtype":"success","is_error":true,"api_error_status":529,"result":"API Error: 529 Overloaded","usage":{"input_tokens":10,"output_tokens":20}}'
  exit 1
  ;;
claude.lock)
  touch .git/index.lock
  echo '{"type":"result","is_error":false,"result":"changed work.txt","usage":{"input_tokens":10,"output_tokens":20}}'
  ;;
codex.ok)
  echo 'warming up'
  echo "{\"type\":\"thread.started\",\"thread_id\":\"01a27d38-0000-7000-8000-00000000000$KTESIO_TASK_IDX\"}"
  echo '{"type":"item.completed","item":{"type":"agent_message","text":"codex did it"}}'
  echo '{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":9}}'
  ;;
codex.killed)
  echo "{\"type\":\"thread.started\",\"thread_id\":\"01a27d38-0000-7000-8000-00000000000$KTESIO_TASK_IDX\"}"
  echo '{"type":"error","message":"boom"}'
  exit 1
  ;;
copilot.*)
  while [ $# -gt 0 ]; do [ "$1" = --usage-output-file ] && uf=$2; shift; done
  if [ "$mode" = current ]; then cur=',"currentModel":"gpt-cur"'; fi
  printf '{"modelMetrics":{"gpt-a":{"usage":{"inputTokens":10,"outputTokens":5,"cacheReadTokens":1,"cacheWriteTokens":2}},"gpt-b":{"usage":{"inputTokens":1,"outputTokens":50}}}%s}' "$cur" > "$uf"
  echo 'progress'
  echo '{"type":"assistant.message","data":{"content":"copilot did it"}}'
  echo '{"type":"assistant.message","content":"copilot is done"}'
  echo '{"type":"result","exitCode":0}'
  ;;
zcode.*)
  echo 'starting'
  echo '{"inputTokens":3,"outputTokens":1}'
  echo '{"type":"done","text":"zcode did it","usage":{"input_tokens":30,"output_tokens":3},"model":"glm-x"}'
  ;;
esac
"#;

/// Tiers for three hosts; zcode has none, so it gets the default tier.
const TIERS: &str = r#"
[tiers.claude]
fast = { model = "claude-fast", effort = "low" }
balanced = { model = "claude-balanced", effort = "medium" }
deep = { model = "claude-deep", effort = "high" }

[tiers.codex]
fast = { model = "codex-fast", effort = "low" }
balanced = { model = "codex-balanced", effort = "medium" }
deep = { model = "codex-deep", effort = "high" }

[tiers.copilot]
fast = { model = "copilot-fast", effort = "low" }
balanced = { model = "copilot-balanced", effort = "medium" }
deep = { model = "copilot-deep", effort = "high" }
"#;

struct Repo {
    dir: PathBuf,
    path: String,
}

impl Repo {
    /// A committed repo after `ktb init`, with [`TIERS`], the model off and
    /// `run` as the `[run]` table (with `cmd` set to [`CMD`] when `cmd`).
    fn new(name: &str, cmd: bool, run: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-runp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "tmp", "bin", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let ktb = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        let path = format!(
            "{}:{}:/usr/bin:/bin",
            dir.join("bin").display(),
            ktb.display()
        );
        let r = Repo { dir, path };
        for h in ["claude", "codex", "copilot", "zcode"] {
            let p = r.dir.join("bin").join(h);
            exe::write_exe(&p, HOST);
        }
        std::fs::write(r.dir.join("cmd.sh"), CMD).unwrap();
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        // A detached `git maintenance` or `gc` started by a commit would
        // write into the repo after the test removed it.
        r.git(&["config", "maintenance.auto", "false"]);
        r.git(&["config", "gc.auto", "0"]);
        std::fs::write(r.root().join("README.md"), "# app\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r.ktb(&["init", "--host", "claude"], &[]);
        let mut run = run.to_string();
        if cmd {
            run = format!("cmd = \"sh {}\"\n{run}", r.dir.join("cmd.sh").display());
        }
        r.config(&format!(
            "{TIERS}\n[index]\nmodel = \"off\"\n\n[run]\n{run}\n"
        ));
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    /// Replace ktesio.toml and commit it.
    fn config(&self, text: &str) {
        std::fs::write(self.root().join("ktesio.toml"), text).unwrap();
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "config"]);
    }
    fn git(&self, args: &[&str]) -> String {
        let mut git = Command::new("git");
        self.env(&mut git, &[]);
        let o = git.args(args).output().unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn env(&self, c: &mut Command, env: &[(&str, &str)]) {
        c.current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("PATH", &self.path)
            .env("FAKE_TMP", self.dir.join("tmp"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            c.env(k, v);
        }
    }
    fn cmd(&self, args: &[&str], env: &[(&str, &str)]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args).arg("--json").stdin(Stdio::null());
        self.env(&mut c, env);
        c
    }
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        self.cmd(args, env).output().unwrap()
    }
    fn ktb(&self, args: &[&str], env: &[(&str, &str)]) -> Value {
        json(self.run(args, env))
    }
    /// `ktb` on a terminal (through `script`), so it prints its human screen.
    fn tty(&self, args: &[&str], env: &[(&str, &str)]) -> Command {
        let ktb = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", ktb]).args(args);
        } else {
            let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
            let line: Vec<String> = std::iter::once(ktb)
                .chain(args.iter().copied())
                .map(q)
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        c.stdin(Stdio::null());
        self.env(&mut c, env);
        c
    }
    fn screen(&self, args: &[&str], env: &[(&str, &str)]) -> String {
        let o = self.tty(args, env).output().unwrap();
        String::from_utf8_lossy(&o.stdout)
            .replace('\r', "")
            .replace("^D\u{8}\u{8}", "")
    }
    fn stdin(&self, args: &[&str], input: &str) -> Output {
        let mut c = self.cmd(args, &[]);
        let mut ch = c.stdin(Stdio::piped()).spawn().unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        ch.wait_with_output().unwrap()
    }
    fn plan(&self, p: Value) -> Value {
        json(self.stdin(&["plan"], &p.to_string()))
    }
    fn intent(&self, title: &str, links: &[String], body: &str) -> String {
        let mut a = vec!["record", "intent", "--title", title];
        for l in links {
            a.push("--link");
            a.push(l);
        }
        let v = json(self.stdin(&a, body));
        v["id"].as_str().unwrap().to_string()
    }
    /// A goal over two parts, committed.
    fn goal(&self) -> (String, String, String) {
        let a = self.intent("Export CSV", &[], "Why.\nac1: a file\nac2: a header\n");
        let b = self.intent("Import CSV", &[], "Why.\nac1: rows load\n");
        let g = self.intent(
            "CSV round trip",
            &[format!("depends_on:{a}"), format!("depends_on:{b}")],
            "The goal.",
        );
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "shape"]);
        (g, a, b)
    }
    /// The open cap question, as `(run, state)`: `ktb run --answer` names
    /// both when it refuses a word.
    fn ask(&self) -> Option<(String, String)> {
        let o = self.run(&["run", "--answer", "probe"], &[]);
        let err = String::from_utf8_lossy(&o.stderr);
        if err.contains("no goal run is waiting") {
            return None;
        }
        let rest = &err[err.find("goal run ")? + 9..];
        let mut w = rest.split_whitespace();
        let run = w.next()?.to_string();
        w.next(); // is
        Some((run, w.next()?.to_string()))
    }
    fn wait_ask(&self, state: &str) -> String {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) {
            if let Some((run, s)) = self.ask() {
                if s == state {
                    return run;
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        panic!("the cap question never reached {state}");
    }
    /// Wait until the stand-in writes `f` in its tmp folder. Probing the
    /// cap question while a `ktb` there still starts up can fail that `ktb`
    /// with "index: database is locked", so tests probe only after this.
    fn wait_file(&self, f: &str) {
        let t0 = Instant::now();
        while self.tmp(f).trim().is_empty() {
            assert!(t0.elapsed() < Duration::from_secs(30), "{f} never written");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn tmp(&self, f: &str) -> String {
        std::fs::read_to_string(self.dir.join("tmp").join(f)).unwrap_or_default()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn json(o: Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
        panic!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    })
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn one(goal: &str) -> Value {
    json!({"tasks": [{"goal": goal, "files": ["work.txt"], "check": "test -f work.txt"}]})
}

/// A dry run prints each host's headless command for the planned tier,
/// and names what it can't run.
#[test]
fn dry_run_shows_each_hosts_command() {
    let r = Repo::new("dry", false, "");
    let p = r.plan(one("write the work file"));
    let slice = p["slice"].as_str().unwrap();
    let tier = p["tasks"][0]["tier"].as_str().unwrap().to_string();
    let dry = |host: &str, env: &[(&str, &str)]| {
        let v = r.ktb(&["run", slice, "--dry-run", "--host", host], env);
        assert_eq!(v["tasks"][0]["status"], "planned", "{v}");
        assert_eq!(v["runner"], host, "{v}");
        let a = &v["tasks"][0]["attempts"][0];
        assert!(a["tokens"].as_u64().unwrap() > 0, "{v}");
        (a["failure"].as_str().unwrap().to_string(), a.clone())
    };

    let (argv, a) = dry("claude", &[]);
    assert_eq!(a["model"], format!("claude-{tier}"));
    assert!(
        argv.starts_with(&format!(
            "claude -p --output-format stream-json --verbose --model claude-{tier} --effort "
        )) && argv.contains("--strict-mcp-config")
            && argv.contains("Bash(sudo:*)"),
        "{argv}"
    );

    let (argv, attempt) = dry("codex", &[]);
    assert!(
        argv.starts_with(&format!(
            "codex exec --json --sandbox workspace-write -m codex-{tier} -c model_reasoning_effort="
        )) && argv.ends_with(" -"),
        "{argv}"
    );
    // int-4kh72e#ac1: the selected tier needs both matching settings.
    let home = r.dir.join("home/.codex");
    std::fs::create_dir_all(&home).unwrap();
    let profile = home.join(format!("ktb-{tier}.config.toml"));
    std::fs::write(&profile, "").unwrap();
    assert_eq!(dry("codex", &[]).0, argv);
    std::fs::write(
        profile,
        format!(
            "model = 'codex-{tier}'\nmodel_reasoning_effort = {}",
            attempt["effort"]
        ),
    )
    .unwrap();
    let (argv, _) = dry("codex", &[]);
    assert!(
        argv.contains(&format!("--profile ktb-{tier} -")) && !argv.contains(" -m "),
        "{argv}"
    );

    let (argv, _) = dry("copilot", &[]);
    assert!(
        argv.starts_with("copilot -p ")
            && argv.contains("--usage-output-file")
            && argv.contains(&format!("--model copilot-{tier} --effort "))
            && argv.contains("--deny-tool shell(sudo)"),
        "{argv}"
    );

    // zcode has no tiers here: the default tier, and its own model.
    let (argv, a) = dry("zcode", &[]);
    assert!(
        argv.starts_with("zcode -p ") && argv.ends_with("--json --mode yolo"),
        "{argv}"
    );
    assert_eq!(
        (a["model"].as_str(), a["effort"].as_str()),
        (Some("default"), Some("medium"))
    );
    let bare = format!(
        "{}:/usr/bin:/bin",
        Path::new(env!("CARGO_BIN_EXE_ktb"))
            .parent()
            .unwrap()
            .display()
    );
    let o = r.run(
        &["run", slice, "--dry-run", "--host", "zcode"],
        &[("PATH", &bare)],
    );
    assert!(!o.status.success());
    assert!(
        err(&o).contains("zcode CLI not found; set [run] cmd"),
        "{}",
        err(&o)
    );
    let cjs = r
        .dir
        .join("apps/ZCode.app/Contents/Resources/glm/zcode.cjs");
    std::fs::create_dir_all(cjs.parent().unwrap()).unwrap();
    std::fs::write(&cjs, "").unwrap();
    let (argv, _) = dry("zcode", &[("PATH", &bare)]);
    assert!(
        argv.starts_with(&format!("node {} -p ", cjs.display())),
        "{argv}"
    );

    let o = r.run(&["run", slice, "--dry-run", "--host", "emacs"], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        err(&o).contains("no headless adapter for host \"emacs\""),
        "{}",
        err(&o)
    );

    let screen = r.screen(&["run", slice, "--dry-run", "--host", "claude"], &[]);
    assert!(
        screen.contains(&format!(
            "{} planned",
            p["tasks"][0]["id"].as_str().unwrap()
        )) && screen.contains(&format!("[{tier}"))
            && screen.contains("not all done · claude · ")
            && screen.contains("$0.000"),
        "{screen}"
    );
    // The command line is not a failure: a dry run lists no failure lines.
    assert!(!screen.contains("    claude -p"), "{screen}");

    // With no tiers, no cmd and no host in use, there is nothing to run on.
    r.config("[index]\nmodel = \"off\"\n");
    let o = r.run(&["run", slice, "--dry-run"], &[]);
    assert!(
        err(&o).contains("no host configured; run `ktb init`"),
        "{}",
        err(&o)
    );
}

/// `ktb run` takes a slice, a task or nothing (the newest open slice), and
/// says what's wrong with anything else.
#[test]
fn run_targets() {
    let r = Repo::new("targets", true, "");
    let o = r.run(&["run", "--dry-run"], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        err(&o).contains("no open slice; run `ktb plan` first"),
        "{}",
        err(&o)
    );

    let p = r.plan(json!({"tasks": [
        {"goal": "first part", "files": ["work.txt"]},
        {"goal": "second part", "files": ["other.txt"]}
    ]}));
    let slice = p["slice"].as_str().unwrap();
    let second = p["tasks"][1]["id"].as_str().unwrap();
    let v = r.ktb(&["run", "--dry-run"], &[]);
    assert_eq!(v["slice"], slice, "{v}");
    assert_eq!(v["runner"], "cmd", "{v}");
    assert_eq!(v["tasks"].as_array().unwrap().len(), 2, "{v}");
    let v = r.ktb(&["run", second, "--dry-run"], &[]);
    assert_eq!(v["slice"], slice, "{v}");
    let ids: Vec<&str> = v["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![second], "{v}");

    for (target, want) in [
        ("tsk-nope00", "unknown task tsk-nope00"),
        ("slc-nope00", "slice slc-nope00 has no tasks"),
        (
            "banana",
            "ktb run takes a slice id (slc-...) or a task id (tsk-...)",
        ),
    ] {
        let o = r.run(&["run", target, "--dry-run"], &[]);
        assert_eq!(o.status.code(), Some(2), "{target}");
        assert!(err(&o).contains(want), "{target}: {}", err(&o));
    }
}

/// A check that fails retries at the same tier with the failure in the
/// prompt, then passes and commits; `[run] host` picks the tiers a custom
/// runner gets.
#[test]
fn failed_check_retries_then_passes() {
    let r = Repo::new("retry", true, "host = \"codex\"");
    let p = r.plan(
        json!({"tasks": [{"goal": "write two lines", "files": ["work.txt"],
        "check": "test $(wc -l < work.txt) -ge 2"}]}),
    );
    let slice = p["slice"].as_str().unwrap();
    let id = p["tasks"][0]["id"].as_str().unwrap();
    let o = r.run(&["run", slice], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let v = json(o);
    assert_eq!(v["pass"], true, "{v}");
    let t = &v["tasks"][0];
    assert_eq!(t["status"], "done", "{v}");
    let at = t["attempts"].as_array().unwrap();
    assert_eq!(at.len(), 2, "{v}");
    assert_eq!(at[0]["ok"], false, "{v}");
    assert!(!at[0]["failure"].as_str().unwrap().is_empty(), "{v}");
    assert_eq!(at[1]["ok"], true, "{v}");
    assert_eq!(
        at[0]["tier"], at[1]["tier"],
        "a first failure retries at the same tier"
    );
    let tier = at[0]["tier"].as_str().unwrap();
    assert_eq!(at[0]["model"], format!("codex-{tier}"), "{v}");
    assert_eq!(v["tokens"], 200, "{v}");
    assert!((v["usd"].as_f64().unwrap() - 0.25).abs() < 1e-9, "{v}");
    assert_eq!(
        v["usd_partial"], true,
        "the second attempt reported no cost: {v}"
    );
    let sha = t["sha"].as_str().unwrap();
    assert_eq!(r.git(&["rev-parse", "HEAD"]).trim(), sha);

    let first = r.tmp(&format!("prompt.{id}.1"));
    assert!(
        first.contains(&format!("Task {id}: write two lines"))
            && first.contains("Files: work.txt")
            && first.contains("Done when this passes: `test $(wc -l < work.txt) -ge 2`")
            && !first.contains("previous attempt failed"),
        "{first}"
    );
    let second = r.tmp(&format!("prompt.{id}.2"));
    assert!(
        second.contains("The previous attempt failed verification. Fix this:"),
        "{second}"
    );
}

/// A task that keeps failing retries, escalates one tier, then stops: its
/// work is stashed and its dependents are skipped, while other branches
/// still run.
#[test]
fn stopped_task_escalates_stashes_and_skips_dependents() {
    let r = Repo::new("stop", true, "");
    let p = r.plan(json!({"tasks": [
        {"goal": "never passes", "files": ["work.txt"], "check": "false"},
        {"goal": "needs the first", "files": ["work.txt"], "depends": [0]},
        {"goal": "on its own", "files": ["work.txt"], "check": "test -f work.txt"}
    ]}));
    let slice = p["slice"].as_str().unwrap();
    let ids: Vec<&str> = (0..3)
        .map(|i| p["tasks"][i]["id"].as_str().unwrap())
        .collect();
    let o = r.run(&["run", slice], &[]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    let v = json(o);
    assert_eq!(v["pass"], false, "{v}");
    let task = |id: &str| {
        v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .unwrap_or_else(|| panic!("{id} missing: {v}"))
            .clone()
    };
    let a = task(ids[0]);
    assert_eq!(a["status"], "stopped", "{v}");
    let at = a["attempts"].as_array().unwrap();
    if a["attempts"][0]["tier"] != "deep" {
        assert_eq!(at.len(), 3, "{v}");
        assert_eq!(at[0]["tier"], at[1]["tier"], "{v}");
        assert_ne!(
            at[1]["tier"], at[2]["tier"],
            "the third attempt runs a tier up: {v}"
        );
    }
    assert!(at.iter().all(|x| x["ok"] == false), "{v}");
    let stash = r.git(&["stash", "list", "-1", "--format=%H %s"]);
    assert!(
        stash.starts_with(a["stash"].as_str().unwrap())
            && stash.contains(&format!("ktb: stopped {}", ids[0])),
        "{stash} {v}"
    );
    let b = task(ids[1]);
    assert_eq!(b["status"], "skipped", "{v}");
    assert!(b["attempts"].as_array().unwrap().is_empty(), "{v}");
    assert_eq!(task(ids[2])["status"], "done", "{v}");
    // The slice is closed as stopped: `ktb run` with no target finds none.
    let o = r.run(&["run", "--dry-run"], &[]);
    assert!(err(&o).contains("no open slice"), "{}", err(&o));
}

/// int-ed2rw5#ac4: two tasks stopped in one run each report their own
/// stash by its commit sha, not the position `stash@{0}` that the second
/// stash shifts; `git stash apply <sha>` restores each one.
#[test]
fn two_stopped_tasks_report_their_own_stash_sha() {
    let r = Repo::new("stashsha", true, "");
    let p = r.plan(json!({"tasks": [
        {"goal": "first never passes", "files": ["work.txt"], "check": "false"},
        {"goal": "second never passes", "files": ["work.txt"], "check": "false"}
    ]}));
    let slice = p["slice"].as_str().unwrap();
    let v = json(r.run(&["run", slice], &[]));
    let tasks = v["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2, "{v}");
    let mut shas = Vec::new();
    for t in tasks {
        assert_eq!(t["status"], "stopped", "{v}");
        let sha = t["stash"].as_str().unwrap_or_default().to_string();
        assert!(
            sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
            "stash is a commit sha: {v}"
        );
        let subject = r.git(&["log", "-1", "--format=%s", &sha]);
        assert!(
            subject.contains(&format!("ktb: stopped {}", t["id"].as_str().unwrap())),
            "{sha} is {subject}"
        );
        shas.push(sha);
    }
    assert_ne!(shas[0], shas[1], "{v}");
    r.git(&["stash", "apply", &shas[0]]);
    assert!(
        std::fs::read_to_string(r.root().join("work.txt"))
            .unwrap()
            .contains(tasks[0]["id"].as_str().unwrap()),
        "the first task's work is back"
    );
}

/// The human screen of a run: one line per task with its tiers, the last
/// failure under a stopped task, and the totals.
#[test]
fn run_prints_a_human_screen() {
    let r = Repo::new("human", true, "");
    let p = r.plan(json!({"tasks": [
        {"goal": "never passes", "files": ["work.txt"], "check": "false"},
        {"goal": "passes\nsecond line of the goal", "files": ["work.txt"], "check": "test -f work.txt"}
    ]}));
    let slice = p["slice"].as_str().unwrap();
    let screen = r.screen(&["run", slice], &[("FAKE_NOCOST", "1")]);
    let head = r.git(&["rev-parse", "HEAD"]);
    let line = |id: &str| {
        screen
            .lines()
            .find(|l| l.contains(id))
            .unwrap_or_else(|| panic!("{id}: {screen}"))
            .to_string()
    };
    let stopped = line(p["tasks"][0]["id"].as_str().unwrap());
    assert!(
        stopped.contains("stopped") && stopped.contains('✗'),
        "{screen}"
    );
    assert!(stopped.ends_with("never passes"), "{screen}");
    let done = line(p["tasks"][1]["id"].as_str().unwrap());
    assert!(
        done.contains("done") && done.contains(&head[..10]) && done.ends_with("passes"),
        "{screen}"
    );
    assert!(
        screen.lines().any(|l| l.starts_with("    ")),
        "failure lines: {screen}"
    );
    assert!(
        screen.contains("not all done · cmd · ") && screen.contains("cost not reported"),
        "{screen}"
    );
}

/// An assumption that has used its leash pauses the next task that builds
/// on it; the task that used it saw it in its prompt.
#[test]
fn spent_leash_pauses_the_next_task() {
    let r = Repo::new("leash", true, "");
    let p = r.plan(json!({
        "tasks": [
            {"goal": "write a", "files": ["work.txt"], "check": "test -f work.txt"},
            {"goal": "write b", "files": ["work.txt"], "check": "test -f work.txt"}
        ],
        "calls": [{"text": "Use plain text files for output", "confidence": 0.9,
            "recommend": "plain text", "options": ["plain text", "json"]}]
    }));
    let asm = p["calls"][0]["id"].as_str().unwrap().to_string();
    assert!(asm.starts_with("asm-"), "{p}");
    let f = r.root().join(format!(".ktesio/assumptions/{asm}.md"));
    let t = std::fs::read_to_string(&f).unwrap();
    let t: String = t
        .lines()
        .map(|l| {
            if l.starts_with("leash = ") {
                "leash = 1".to_string()
            } else {
                l.to_string()
            }
        })
        .map(|l| l + "\n")
        .collect();
    std::fs::write(&f, t).unwrap();
    let v = json(r.run(&["run", p["slice"].as_str().unwrap()], &[]));
    let first = p["tasks"][0]["id"].as_str().unwrap();
    assert_eq!(v["tasks"][0]["id"], first, "{v}");
    assert_eq!(v["tasks"][0]["status"], "done", "{v}");
    assert_eq!(v["tasks"][1]["status"], "paused", "{v}");
    let why = v["tasks"][1]["attempts"][0]["failure"].as_str().unwrap();
    assert!(
        why.starts_with(&format!(
            "paused: assumption {asm} (plain text) has used its leash of 1"
        )),
        "{why}"
    );
    let prompt = r.tmp(&format!("prompt.{first}.1"));
    assert!(
        prompt.contains(&format!("Assumed ({asm}): plain text")),
        "{prompt}"
    );
}

/// An attempt that changes no file for `stall_s` is stopped as stuck and
/// goes straight to the next tier; Python droppings don't count as change.
#[test]
fn stalled_attempt_escalates_at_once() {
    let r = Repo::new("stall", true, "stall_s = 1");
    let p = r.plan(one("write the work file"));
    let v = json(r.run(
        &["run", p["slice"].as_str().unwrap()],
        &[("FAKE_STALL", "1")],
    ));
    let t = &v["tasks"][0];
    assert_eq!(t["status"], "done", "{v}");
    let at = t["attempts"].as_array().unwrap();
    assert_eq!(at.len(), 2, "{v}");
    assert_eq!(at[0]["ok"], false, "{v}");
    assert!(
        at[0]["ms"].as_u64().unwrap() < 4500,
        "stopped before its sleep ended: {v}"
    );
    if at[0]["tier"] != "deep" {
        assert_ne!(
            at[0]["tier"], at[1]["tier"],
            "a stuck attempt skips the same-tier retry: {v}"
        );
    }
}

/// int-xnc5a1#ac5: a host failure (an error with no output tokens and no
/// change, or an API error with a status) stops the run: no outcome is
/// recorded, the task stays planned, and the reply is still printed. The
/// slice stays open, so `ktb status` still leads to it and the next bare
/// `ktb run` picks the task up again.
#[test]
fn host_failure_stops_the_run_and_leaves_the_task_planned() {
    let r = Repo::new("hostdown", false, "");
    let p = r.plan(json!({"tasks": [
        {"goal": "one", "files": ["work.txt"], "check": "test -f work.txt"},
        {"goal": "two", "files": ["work.txt"], "check": "test -f work.txt"}
    ]}));
    let slice = p["slice"].as_str().unwrap();
    let first = p["tasks"][0]["id"].as_str().unwrap();
    let db = || Connection::open(r.root().join(".ktesio/cache/index.db")).unwrap();
    let failed = || -> i64 {
        db().query_row("SELECT count(*) FROM outcomes WHERE pass=0", [], |r| {
            r.get(0)
        })
        .unwrap()
    };
    let status = |id: &str| -> String {
        db().query_row("SELECT status FROM tasks WHERE id=?1", [id], |r| r.get(0))
            .unwrap()
    };
    let mode = "FAKE_MODE_0";
    for (m, why) in [
        ("down", "host unavailable: Claude AI usage limit reached"),
        ("apierr", "host unavailable: API Error: 529 Overloaded"),
    ] {
        let o = r.run(&["run", "--host", "claude"], &[(mode, m)]);
        assert_eq!(o.status.code(), Some(1), "{}", err(&o));
        let v = json(o);
        assert_eq!(v["pass"], false, "{v}");
        assert_eq!(v["stopped"], why, "{v}");
        let tasks = v["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 1, "the run stops at the failure: {v}");
        assert_eq!(tasks[0]["id"], first, "{v}");
        assert_eq!(tasks[0]["status"], "unavailable", "{v}");
        let at = tasks[0]["attempts"].as_array().unwrap();
        assert_eq!(at.len(), 1, "no retry, no escalation: {v}");
        assert_eq!(at[0]["failure"], why, "{v}");
        assert_eq!(failed(), 0, "a host failure records no outcome");
        assert_eq!(status(first), "planned");
        let st = r.ktb(&["status"], &[]);
        assert_eq!(st["next"]["cmd"], format!("ktb run {slice}"), "{st}");
    }
    let screen = r.screen(&["run", slice, "--host", "claude"], &[(mode, "down")]);
    assert!(
        screen.contains("unavailable")
            && screen.contains("host unavailable: Claude AI usage limit reached")
            && screen.contains("run stopped: the host failed; the task is left to run again later"),
        "{screen}"
    );
    // The host is back: a bare run picks the task up.
    let v = json(r.run(&["run", "--host", "claude"], &[]));
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(
        v["tasks"][0]["attempts"].as_array().unwrap().len(),
        1,
        "{v}"
    );
    assert_eq!(failed(), 0);
}

/// An error from verify itself (git, locked by the host here) stops the
/// run with its reply: the task is `error`, `stopped` says why, and the
/// tasks after it don't start.
#[test]
fn verify_error_stops_the_run_with_its_reply() {
    let r = Repo::new("verifyerr", false, "");
    let p = r.plan(json!({"tasks": [
        {"goal": "one", "files": ["work.txt"], "check": "test -f work.txt"},
        {"goal": "two", "files": ["work.txt"], "check": "test -f work.txt"}
    ]}));
    let o = r.run(
        &["run", p["slice"].as_str().unwrap(), "--host", "claude"],
        &[("FAKE_MODE_0", "lock")],
    );
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    let v = json(o);
    assert_eq!(v["pass"], false, "{v}");
    assert!(
        v["stopped"]
            .as_str()
            .is_some_and(|s| s.starts_with("verify failed: ")),
        "{v}"
    );
    let tasks = v["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1, "the run stops at the error: {v}");
    assert_eq!(tasks[0]["status"], "error", "{v}");
    let at = tasks[0]["attempts"].as_array().unwrap();
    assert_eq!(at.len(), 1, "no retry: {v}");
    assert_eq!(at[0]["failure"], v["stopped"], "{v}");
}

/// Claude's stream: the result object's usage, cost and main model; a run
/// killed before its result counts the streamed messages; a run that
/// prints nothing usable says so on stderr. With no host given, the host
/// in use (CLAUDECODE) runs.
#[test]
fn claude_output_is_read() {
    let r = Repo::new("claude", false, "");
    let p = r.plan(json!({"tasks": [
        {"goal": "one", "files": ["work.txt"], "check": "test -f work.txt"},
        {"goal": "two", "files": ["work.txt"], "check": "test -f work.txt"},
        {"goal": "three", "files": ["work.txt"], "check": "test -f work.txt"}
    ]}));
    let o = r.run(
        &["run", p["slice"].as_str().unwrap()],
        &[
            ("CLAUDECODE", "1"),
            ("FAKE_MODE_1", "partial"),
            ("FAKE_MODE_2", "silent"),
        ],
    );
    let stderr = err(&o);
    let v = json(o);
    assert_eq!(v["runner"], "claude", "{v}");
    let at = |i: usize| v["tasks"][i]["attempts"][0].clone();
    assert_eq!(at(0)["tokens"], 37, "{v}");
    assert_eq!(at(0)["model"], "claude-big", "{v}");
    assert!((at(0)["usd"].as_f64().unwrap() - 0.02).abs() < 1e-9, "{v}");
    assert_eq!(at(1)["tokens"], 17, "each message's last usage: {v}");
    assert_eq!(at(1)["model"], "claude-a", "{v}");
    assert!(at(1).get("usd").is_none(), "{v}");
    assert_eq!(at(2)["tokens"], 0, "{v}");
    assert!(
        stderr.contains("ktb: claude reported no usage; start of its output:\nno json here"),
        "{stderr}"
    );
    assert_eq!(v["usd_partial"], true, "{v}");
    let prompt = r.tmp("claude.prompt");
    assert!(
        prompt.contains("--- context ---") && prompt.contains("Task tsk-"),
        "{prompt}"
    );
}

/// Codex's events: usage summed over turns with cached input split out,
/// the model from its session log; a killed run's tokens come from the log.
#[test]
fn codex_output_and_session_log_are_read() {
    let r = Repo::new("codex", false, "");
    let day = r.dir.join("home/.codex/sessions/2026/11/29");
    std::fs::create_dir_all(&day).unwrap();
    std::fs::create_dir_all(r.dir.join("home/.codex/sessions/2026/11/28")).unwrap();
    let log = |thread: &str, model: &str, input: u64, cached: u64, output: u64| {
        let total =
            json!({"input_tokens": input, "cached_input_tokens": cached, "output_tokens": output});
        let text = format!(
            "{}\nnot json\n{}\n{}\n",
            json!({"type": "session_meta", "payload": {}}),
            json!({"type": "turn_context", "payload": {"model": model}}),
            json!({"type": "event_msg", "payload": {"type": "token_count", "info": {"total_token_usage": total}}}),
        );
        std::fs::write(
            day.join(format!("rollout-2026-11-29T00-00-00-{thread}.jsonl")),
            text,
        )
        .unwrap();
    };
    log("01a27d38-0000-7000-8000-000000000000", "gpt-ran", 1, 0, 1);
    log(
        "01a27d38-0000-7000-8000-000000000001",
        "gpt-killed",
        50,
        10,
        5,
    );
    let p = r.plan(json!({"tasks": [
        {"goal": "one", "files": ["work.txt"], "check": "test -f work.txt"},
        {"goal": "two", "files": ["work.txt"], "check": "test -f work.txt"}
    ]}));
    let v = json(r.run(
        &["run", p["slice"].as_str().unwrap(), "--host", "codex"],
        &[("FAKE_MODE_1", "killed")],
    ));
    assert_eq!(v["runner"], "codex", "{v}");
    let at = |i: usize| v["tasks"][i]["attempts"][0].clone();
    // 60 input, 40 cached, 9 output from the events; the model from the log.
    assert_eq!(at(0)["tokens"], 109, "{v}");
    assert_eq!(at(0)["model"], "gpt-ran", "{v}");
    assert_eq!(at(1)["tokens"], 55, "{v}");
    assert_eq!(at(1)["model"], "gpt-killed", "{v}");
    assert!(at(0).get("usd").is_none(), "Codex reports no cost: {v}");
    assert_eq!(v["tasks"][1]["status"], "done", "{v}");
}

/// Copilot gets the prompt as an argument and writes usage to a file:
/// tokens summed over its models, the model it names or the busiest.
#[test]
fn copilot_usage_file_is_read() {
    let r = Repo::new("copilot", false, "");
    let p = r.plan(json!({"tasks": [
        {"goal": "one", "files": ["work.txt"], "check": "test -f work.txt"},
        {"goal": "two", "files": ["work.txt"], "check": "test -f work.txt"}
    ]}));
    let v = json(r.run(
        &["run", p["slice"].as_str().unwrap(), "--host", "copilot"],
        &[("FAKE_MODE_1", "current")],
    ));
    assert_eq!(v["pass"], true, "{v}");
    let at = |i: usize| v["tasks"][i]["attempts"][0].clone();
    assert_eq!(at(0)["tokens"], 69, "{v}");
    assert_eq!(at(0)["model"], "gpt-b", "{v}");
    assert_eq!(at(1)["model"], "gpt-cur", "{v}");
    let prompt = r.tmp("copilot.prompt");
    assert!(
        prompt.contains("Task tsk-"),
        "the prompt is an argument: {prompt}"
    );
    let left: Vec<_> = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("ktesio-usage-"))
        .filter(|e| {
            std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains("\"gpt-a\""))
                && e.metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|m| m.elapsed().unwrap_or_default() < Duration::from_secs(5))
        })
        .collect();
    assert!(left.is_empty(), "usage files are removed: {left:?}");
}

/// ZCode prints JSON of no fixed shape: the last usage found and its model.
#[test]
fn zcode_output_is_read_loosely() {
    let r = Repo::new("zcode", false, "");
    let p = r.plan(one("write the work file"));
    let v = json(r.run(
        &["run", p["slice"].as_str().unwrap(), "--host", "zcode"],
        &[],
    ));
    assert_eq!(v["runner"], "zcode", "{v}");
    let a = &v["tasks"][0]["attempts"][0];
    assert_eq!(a["tokens"], 33, "{v}");
    assert_eq!(a["model"], "glm-x", "{v}");
    assert_eq!(a["effort"], "medium", "{v}");
    assert_eq!(v["tasks"][0]["status"], "done", "{v}");
}

/// A host whose CLI is not installed fails the run, and a goal run says
/// its session did not start.
#[test]
fn missing_host_cli_is_named() {
    let r = Repo::new("nohost", false, "");
    let bare = format!(
        "{}:/usr/bin:/bin",
        Path::new(env!("CARGO_BIN_EXE_ktb"))
            .parent()
            .unwrap()
            .display()
    );
    let p = r.plan(one("write the work file"));
    let o = r.run(
        &["run", p["slice"].as_str().unwrap(), "--host", "claude"],
        &[("PATH", &bare)],
    );
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    // A host that can't start is unavailable: the reply still comes.
    let v = json(o);
    let why = v["stopped"].as_str().unwrap();
    assert!(
        why.starts_with("host unavailable: claude: ")
            && why.contains("(is it installed and on PATH?)"),
        "{v}"
    );
    assert_eq!(v["tasks"][0]["status"], "unavailable", "{v}");
    assert_eq!(
        v["usd_partial"], false,
        "no call ran, so no cost is missing: {v}"
    );

    let (g, a, _b) = r.goal();
    let o = r.run(
        &["run", "--intent", &g, "--max-usd", "1", "--host", "claude"],
        &[("PATH", &bare)],
    );
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    let v = json(o);
    let stopped = v["stopped"].as_str().unwrap();
    assert!(
        stopped.starts_with(&format!("{a} session did not start: claude: "))
            && stopped.contains("is it installed"),
        "{v}"
    );
    assert!(v["steps"].as_array().unwrap().is_empty(), "{v}");
}

/// A goal run refuses what it can't drive: a record that is not an intent,
/// a superseded goal, a bad goal tier, no git; a cycle stops it at once.
#[test]
fn goal_run_refuses_bad_goals() {
    let r = Repo::new("badgoal", true, "");
    let (g, a, _b) = r.goal();
    let o = r.run(&["run", "--intent", "int-nope00", "--max-usd", "1"], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        err(&o).contains("int-nope00 is not an intent; pass a goal or intent id"),
        "{}",
        err(&o)
    );

    let bare = Path::new(env!("CARGO_BIN_EXE_ktb"))
        .parent()
        .unwrap()
        .display()
        .to_string();
    let o = r.run(
        &["run", "--intent", &g, "--max-usd", "1"],
        &[("PATH", &bare)],
    );
    assert!(!o.status.success());
    assert!(
        err(&o).contains("git did not run, so progress is unknown"),
        "{}",
        err(&o)
    );

    let cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
    r.config(&cfg.replace("[run]\n", "[run]\ngoal_tier = \"huge\"\n"));
    let o = r.run(&["run", "--intent", &g, "--max-usd", "1"], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        err(&o).contains("[run] goal_tier = \"huge\": use one of fast, balanced, deep"),
        "{}",
        err(&o)
    );
    r.config(&cfg);

    // Two parts that wait on each other.
    let mk = |id: &str, title: &str, links: &str| {
        let t = format!(
            "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"{title}\"\ncreated = \"2026-11-29\"\nlinks = [{links}]\n+++\n\nWhy.\nac1: it works\n"
        );
        std::fs::write(r.root().join(format!(".ktesio/intents/{id}.md")), t).unwrap();
    };
    mk("int-cyc0aa", "Ping", "\"depends_on:int-cyc0bb\"");
    mk("int-cyc0bb", "Pong", "\"depends_on:int-cyc0aa\"");
    mk(
        "int-cyc0gg",
        "Ping pong",
        "\"depends_on:int-cyc0aa\", \"depends_on:int-cyc0bb\"",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "cycle"]);
    let v = r.ktb(&["run", "--intent", "int-cyc0gg", "--max-usd", "1"], &[]);
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(
        v["stopped"], "no intent is ready: depends_on links form a cycle",
        "{v}"
    );

    let o = r.stdin(
        &[
            "record",
            "intent",
            "--title",
            "CSV round trip v2",
            "--supersedes",
            &g,
        ],
        &format!("Why.\nac1: {a} works\n"),
    );
    assert!(o.status.success(), "{}", err(&o));
    let o = r.run(&["run", "--intent", &g, "--max-usd", "1"], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        err(&o).contains(&format!("{g} is superseded")),
        "{}",
        err(&o)
    );
}

/// A goal superseded while its session runs stops the run; a Claude
/// session's streamed usage is watched while it runs.
#[test]
fn goal_superseded_mid_run_stops() {
    let r = Repo::new("supmid", false, "");
    let (g, a, _b) = r.goal();
    let v = r.ktb(
        &["run", "--intent", &g, "--max-usd", "5", "--host", "claude"],
        &[("FAKE_SUPERSEDE", &g), ("FAKE_HOLD", "2.3")],
    );
    assert_eq!(v["runner"], "claude", "{v}");
    assert_eq!(v["stopped"], format!("{g} was superseded"), "{v}");
    assert_eq!(v["steps"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["steps"][0]["intent"], a.as_str(), "{v}");
    assert_eq!(v["steps"][0]["tokens"], 15, "{v}");
    assert_eq!(v["steps"][0]["reply"], "session done", "{v}");
    let prompt = r.tmp("claude.prompt");
    assert!(
        prompt.contains(&format!("Intent {a}: Export CSV"))
            && prompt.contains(&format!("Checks no test cites yet: {a}#ac1, {a}#ac2")),
        "{prompt}"
    );
}

/// The human screen of a goal run: the order a dry run would build in, a
/// line per session, and the spend against each kind of cap.
#[test]
fn goal_run_prints_a_human_screen() {
    let r = Repo::new("goalhuman", true, "");
    let (g, a, b) = r.goal();
    let dry = r.screen(
        &[
            "run",
            "--intent",
            &g,
            "--max-usd",
            "5",
            "--max-tokens",
            "9000",
            "--dry-run",
        ],
        &[],
    );
    assert!(
        dry.contains(&format!("next {a}  Export CSV"))
            && dry.contains(&format!("next {b}  Import CSV"))
            && dry.contains(&format!(
                "{g} not done · cmd · 0 tokens · $0.000 of cap $5.00 / 9000 tokens"
            )),
        "{dry}"
    );
    let dry = r.screen(
        &["run", "--intent", &g, "--max-tokens", "9000", "--dry-run"],
        &[],
    );
    assert!(dry.contains("of cap 9000 tokens"), "{dry}");

    let out = r.screen(&["run", "--intent", &g, "--max-usd", "5"], &[]);
    for p in [&a, &b] {
        assert!(
            out.lines()
                .any(|l| l.starts_with(&format!("{p} done 1000 tokens $0.500 "))),
            "{out}"
        );
    }
    assert!(
        out.contains(&format!(
            "{g} done · cmd · 2200 tokens · $1.500 of cap $5.00 · "
        )),
        "{out}"
    );
    assert!(!out.contains("stopped:"), "{out}");
}

/// int-he1e1r: at the cap a nested run starts no attempt unless the
/// person kept its own part running; an answer typed on the run's terminal
/// counts, and a finished run takes no answer.
#[test]
fn cap_stops_nested_attempts_and_takes_typed_answers() {
    let r = Repo::new("captyped", true, "");
    let (g, a, _b) = r.goal();
    let mut ch = r
        .tty(
            &["run", "--intent", &g, "--max-tokens", "100"],
            &[("FAKE_SESSION", "capped")],
        )
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    // Probe the question only once the session has planned: see `wait_file`.
    r.wait_file("planned");
    let run = r.wait_ask("asking");
    let mut typed = ch.stdin.take().unwrap();
    typed.write_all(b"keep\n").unwrap();
    typed.flush().unwrap();
    // Kept: no question is open any more.
    let t0 = Instant::now();
    while r.ask().is_some() {
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "keep was never read"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    std::fs::write(r.dir.join("tmp/go"), "").unwrap();
    let o = ch.wait_with_output().unwrap();
    drop(typed);
    let screen = String::from_utf8_lossy(&o.stdout)
        .replace('\r', "")
        .replace("^D\u{8}\u{8}", "");
    assert!(
        screen.contains(&format!(
            "ktb: token cap reached: 1000 of 100 while {a} runs"
        )) && screen.contains("(or type keep, pause or kill here)"),
        "{screen}"
    );
    assert!(screen.contains("stopped: token cap reached"), "{screen}");

    // The nested run ran for another part than the one kept, so it started
    // nothing: each task is capped.
    let v: Value = serde_json::from_str(&r.tmp("run.out")).unwrap();
    assert_eq!(v["pass"], false, "{v}");
    let tasks = v["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2, "{v}");
    assert!(tasks.iter().all(|t| t["status"] == "capped"), "{v}");
    let why = tasks[0]["attempts"][0]["failure"].as_str().unwrap();
    assert!(why.starts_with("token cap reached"), "{v}");
    assert!(tasks[1]["attempts"].as_array().unwrap().is_empty(), "{v}");
    assert!(!r.root().join("work.txt").exists(), "no attempt ran");

    let o = r.run(&["run", "--answer", "keep", &run], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        err(&o).contains(&format!("goal run {run} is not waiting for an answer")),
        "{}",
        err(&o)
    );
}

/// int-he1e1r#ac3, int-he1e1r#ac4: pause stops the session and the agents
/// it started; kill from the pause ends it, keeps its commits and stashes
/// its other work, and the screen says what to decide.
#[test]
fn pause_then_kill_keeps_commits_and_stashes_work() {
    let r = Repo::new("capkill2", true, "");
    let (g, a, _b) = r.goal();
    let ch = r
        .tty(
            &["run", "--intent", &g, "--max-tokens", "100"],
            &[("FAKE_SESSION", "kill"), ("FAKE_AGENT_HOLD", "30")],
        )
        .spawn()
        .unwrap();
    // The nested run's agent is running and listed.
    r.wait_file("agent.pid");
    r.wait_ask("asking");
    r.ktb(&["run", "--answer", "pause"], &[]);
    r.wait_ask("paused");
    let pid = r.tmp("agent.pid");
    let ps = Command::new("ps")
        .args(["-o", "stat=", "-p", pid.trim()])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&ps.stdout).trim().starts_with('T'),
        "the agent is stopped too: {ps:?}"
    );
    let o = r.run(&["run", "--answer", "keep"], &[]);
    assert!(
        err(&o).contains("answer continue, redo, kill"),
        "{}",
        err(&o)
    );
    r.ktb(&["run", "--answer", "kill"], &[]);
    let o = ch.wait_with_output().unwrap();
    let screen = String::from_utf8_lossy(&o.stdout)
        .replace('\r', "")
        .replace("^D\u{8}\u{8}", "");
    assert!(
        screen.contains(&format!(
            "stopped: {a} was killed at the cap (token cap reached: "
        )) && screen.contains("its 1 commit(s) stay (`git revert --no-edit ")
            && screen.contains("; its uncommitted work is stashed below"),
        "{screen}"
    );
    let sha = r.git(&["rev-parse", "refs/stash"]);
    assert!(
        screen.contains(&format!(
            "stashed: ktb: stopped {a} at the cap (`git stash apply {}` to restore)",
            sha.trim()
        )),
        "{screen}"
    );
    assert!(
        screen.contains(&format!("{g} not done · cmd · ")),
        "{screen}"
    );
    let log = r.git(&["log", "--format=%s"]);
    assert!(log.lines().any(|l| l == "session work"), "{log}");
}
