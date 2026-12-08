//! `ktb run` drives OpenCode headless (int-rxnxk1): a fake `opencode` on
//! PATH records its argv and inline config, and prints OpenCode's
//! `--format json` events. Nothing starts a real OpenCode.
#![cfg(unix)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

/// Stand-in for `opencode`. `FAKE_MODE=ok` (default) writes work.txt and
/// prints two steps; `fail` prints text and an error, then exits 1;
/// `error` prints an error event on stdout and exits 0; `error-exit`
/// prints the same event and exits 1.
const OPENCODE: &str = r#"#!/bin/sh
for a in "$@"; do printf '%s\n' "$a"; done > "$FAKE_TMP/argv"
printf '%s' "$OPENCODE_CONFIG_CONTENT" > "$FAKE_TMP/config"
case "${FAKE_MODE:-ok}" in
ok)
  echo "$KTESIO_TASK" >> work.txt
  echo '{"type":"step_start","timestamp":1,"sessionID":"ses_x","part":{"type":"step-start"}}'
  echo '{"type":"text","timestamp":2,"sessionID":"ses_x","part":{"type":"text","text":"wrote work.txt"}}'
  echo '{"type":"step_finish","timestamp":3,"sessionID":"ses_x","part":{"type":"step-finish","reason":"tool-calls","cost":0.25,"tokens":{"input":100,"output":3,"reasoning":21,"cache":{"read":1408,"write":0}}}}'
  echo '{"type":"step_finish","timestamp":4,"sessionID":"ses_x","part":{"type":"step-finish","reason":"stop","cost":0.5,"tokens":{"input":10,"output":2,"reasoning":0,"cache":{"read":0,"write":6}}}}'
  ;;
fail)
  echo '{"type":"text","timestamp":2,"sessionID":"ses_x","part":{"type":"text","text":"half way"}}'
  echo 'provider error' >&2
  exit 1
  ;;
error|error-exit)
  echo '{"type":"error","timestamp":1796688330479,"sessionID":"ses_x","error":{"type":"provider.no-route","message":"Model unavailable: nosuch/model"}}'
  [ "$FAKE_MODE" = error-exit ] && exit 1
  exit 0
  ;;
esac
"#;

const TIERS: &str = "[tiers.opencode]\nfast = { model = \"acme/m-fast\", effort = \"low\" }\nbalanced = { model = \"acme/m-balanced\", effort = \"medium\" }\ndeep = { model = \"acme/m-deep\", effort = \"high\" }\n";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A committed repo on OpenCode only, the model off, a fake `opencode`
    /// in `bin/`.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-ocrun-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "tmp", "bin", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        let fake = r.dir.join("bin/opencode");
        std::fs::write(&fake, OPENCODE).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        std::fs::write(
            r.dir.join("repo/ktesio.toml"),
            format!("[index]\nmodel = \"off\"\n\n{TIERS}"),
        )
        .unwrap();
        std::fs::write(r.dir.join("repo/README.md"), "# app\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.dir.join("repo"))
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}");
    }
    fn ktb(&self, args: &[&str], env: &[(&str, &str)], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}:/usr/bin:/bin",
            self.dir.join("bin").display(),
            Path::new(bin).parent().unwrap().display()
        );
        let mut c = Command::new(bin);
        c.args(args)
            .arg("--json")
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("FAKE_TMP", self.dir.join("tmp"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut ch = c.spawn().unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        ch.wait_with_output().unwrap()
    }
    fn plan(&self) -> String {
        let p = r#"{"tasks":[{"goal":"write the work file","files":["work.txt"],"check":"test -f work.txt"}]}"#;
        let v = json(self.ktb(&["plan"], &[], p));
        v["slice"].as_str().expect("slice").to_string()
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

/// int-rxnxk1#ac1, int-rxnxk1#ac4: a dry run shows the `opencode run`
/// command, the tier's model with its effort; `KTESIO_OPENCODE_BIN` names
/// the binary.
#[test]
fn dry_run_shows_the_opencode_command() {
    let r = Repo::new("dry");
    let slice = r.plan();
    let v = json(r.ktb(&["run", &slice, "--dry-run", "--host", "opencode"], &[], ""));
    assert_eq!(v["runner"], "opencode", "{v}");
    let a = &v["tasks"][0]["attempts"][0];
    let tier = a["tier"].as_str().unwrap();
    let argv = a["failure"].as_str().unwrap();
    let effort = a["effort"].as_str().unwrap();
    assert!(
        argv.starts_with(&format!(
            "opencode run --standalone --archived --format json --auto --model acme/m-{tier}#{effort} "
        )),
        "{argv}"
    );
    assert!(!r.dir.join("tmp/argv").exists(), "a dry run starts nothing");

    let own = r.dir.join("bin/opencode").display().to_string();
    let v = json(r.ktb(
        &["run", &slice, "--dry-run"],
        &[("KTESIO_OPENCODE_BIN", &own)],
        "",
    ));
    let argv = v["tasks"][0]["attempts"][0]["failure"].as_str().unwrap();
    assert!(argv.starts_with(&format!("{own} run ")), "{argv}");
}

/// int-rxnxk1#ac1, int-rxnxk1#ac2: a real run starts `opencode run` with
/// the prompt as its message and the deny list inline, and reports the
/// tokens and cost of its step_finish events.
#[test]
fn run_drives_opencode_and_reads_its_usage() {
    let r = Repo::new("ok");
    let slice = r.plan();
    let v = json(r.ktb(&["run", &slice], &[], ""));
    assert_eq!(v["runner"], "opencode", "{v}");
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(v["tasks"][0]["status"], "done", "{v}");

    let argv = r.tmp("argv");
    let lines: Vec<&str> = argv.lines().collect();
    assert_eq!(lines[0], "run", "{argv}");
    for f in ["--standalone", "--archived", "--auto"] {
        assert!(lines.contains(&f), "{f}: {argv}");
    }
    assert!(argv.contains("--format\njson\n"), "{argv}");
    assert!(argv.contains("--model\nacme/m-"), "{argv}");
    assert!(
        argv.contains("Task tsk-"),
        "the prompt is the message: {argv}"
    );

    let cfg: Value = serde_json::from_str(&r.tmp("config")).unwrap();
    let bash = cfg["permission"]["bash"].as_object().unwrap();
    assert_eq!(bash.len(), ktesio_hosts::DENY.len(), "{cfg}");
    assert!(bash.values().all(|x| x == "deny"), "{cfg}");
    assert_eq!(bash["cargo install *"], "deny", "{cfg}");

    let a = &v["tasks"][0]["attempts"][0];
    // 110 input + 26 output + 1408 cache read + 6 cache write.
    assert_eq!(a["tokens"], 1550, "{v}");
    assert_eq!(a["usd"], 0.75, "{v}");
    assert_eq!(v["tokens"], 1550, "{v}");
    assert_eq!(v["usd"], 0.75, "{v}");
    assert_eq!(v["usd_partial"], false, "{v}");
}

/// int-rxnxk1#ac3: a run that exits 1 with no step_finish is a failed,
/// unmetered attempt.
#[test]
fn failed_opencode_run_is_a_failed_attempt() {
    let r = Repo::new("fail");
    let slice = r.plan();
    let o = r.ktb(&["run", &slice], &[("FAKE_MODE", "fail")], "");
    assert_eq!(o.status.code(), Some(1));
    let v = json(o);
    assert_eq!(v["pass"], false, "{v}");
    assert_ne!(v["tasks"][0]["status"], "done", "{v}");
    let attempts = v["tasks"][0]["attempts"].as_array().unwrap();
    assert!(!attempts.is_empty(), "{v}");
    for a in attempts {
        assert_eq!(a["ok"], false, "{v}");
        assert_eq!(a["tokens"], 0, "{v}");
        assert!(a.get("usd").is_none(), "unmetered: {v}");
        assert!(!a["failure"].as_str().unwrap().is_empty(), "{v}");
    }
    assert_eq!(v["usd_partial"], true, "{v}");
}

/// int-rxnxk1#ac3: an `error` event on stdout fails the attempt even when
/// the process exits 0 or 1, and its message is the attempt's reason.
#[test]
fn opencode_error_event_fails_the_attempt() {
    for mode in ["error", "error-exit"] {
        let r = Repo::new(mode);
        let slice = r.plan();
        let o = r.ktb(&["run", &slice], &[("FAKE_MODE", mode)], "");
        assert_eq!(o.status.code(), Some(1), "{mode}");
        let v = json(o);
        assert_eq!(v["pass"], false, "{mode}: {v}");
        assert_ne!(v["tasks"][0]["status"], "done", "{mode}: {v}");
        let attempts = v["tasks"][0]["attempts"].as_array().unwrap();
        assert!(!attempts.is_empty(), "{mode}: {v}");
        for a in attempts {
            assert_eq!(a["ok"], false, "{mode}: {v}");
            let f = a["failure"].as_str().unwrap();
            assert!(f.contains("Model unavailable: nosuch/model"), "{mode}: {v}");
        }
    }
}
