//! Offline integration tests for the six new hosts (int-30qh9z):
//! Cursor, Gemini CLI, Antigravity, Windsurf, Cline / Roo Code, and Aider.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const FAKE_GEMINI: &str = r#"#!/bin/sh
if [ "$1" = "--version" ]; then
  echo "gemini 0.9.1"
  exit 0
fi
for a in "$@"; do printf '%s\n' "$a"; done > "$FAKE_TMP/gemini-argv"
echo "done-by-gemini" > work.txt
echo '{"type":"init","model":"gemini-2.5-pro"}'
echo '{"type":"message","role":"assistant","content":"updated work.txt"}'
echo '{"type":"result","status":"success","stats":{"input_tokens":1200,"output_tokens":350,"cached":400}}'
"#;

const FAKE_AIDER: &str = r#"#!/bin/sh
if [ "$1" = "--version" ]; then
  echo "aider 0.85.0"
  exit 0
fi
for a in "$@"; do printf '%s\n' "$a"; done > "$FAKE_TMP/aider-argv"
echo "done-by-aider" > work.txt
echo "Applied edit to work.txt"
echo "Tokens: 1.5k sent, 250 received. Cost: $0.02 message, $0.02 session."
"#;

const TRAP_GUI: &str = r#"#!/bin/sh
echo "SPAWNED $0 $@" >> "$FAKE_TMP/gui-spawned"
exit 1
"#;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktesio-6hosts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "tmp", "bin", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        exe::write_exe(r.dir.join("bin/gemini"), FAKE_GEMINI);
        exe::write_exe(r.dir.join("bin/aider"), FAKE_AIDER);
        for gui in ["cursor", "antigravity", "windsurf", "cline"] {
            exe::write_exe(r.dir.join("bin").join(gui), TRAP_GUI);
        }
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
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
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("FAKE_TMP", self.dir.join("tmp"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Ok(v) = std::env::var("LLVM_PROFILE_FILE") {
            c.env("LLVM_PROFILE_FILE", v);
        }
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.spawn().unwrap();
        if !stdin.is_empty() {
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(stdin.as_bytes())
                .unwrap();
        }
        child.wait_with_output().unwrap()
    }

    fn json(&self, args: &[&str], env: &[(&str, &str)], stdin: &str) -> (i32, Value) {
        let o = self.ktb(args, env, stdin);
        let code = o.status.code().unwrap_or(-1);
        let text = String::from_utf8_lossy(&o.stdout);
        let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
            panic!(
                "ktb {args:?} (exit {code}) bad json: {e}\nout: {text}\nerr: {}",
                String::from_utf8_lossy(&o.stderr)
            )
        });
        (code, v)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-30qh9z#ac1: `ktb init --host <name>` installs rules, skills, and MCP
/// entries for all six new hosts, preserves existing user settings, and gates
/// user-level MCP files (antigravity, windsurf) behind `--yes`.
#[test]
fn init_installs_preserves_and_gates_user_files_for_all_six_hosts() {
    let r = Repo::new("init");
    let repo = r.dir.join("repo");
    // Pre-existing user settings that init MUST preserve.
    std::fs::write(repo.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
    std::fs::create_dir_all(repo.join(".gemini")).unwrap();
    std::fs::write(
        repo.join(".gemini/settings.json"),
        "{\n  \"theme\": \"dark\",\n  \"mcpServers\": {\n    \"other\": { \"command\": \"x\" }\n  }\n}\n",
    )
    .unwrap();
    std::fs::write(
        repo.join(".aider.conf.yml"),
        "model: sonnet\nread:\n  - CONVENTIONS.md\n",
    )
    .unwrap();
    std::fs::create_dir_all(repo.join(".cursor/rules")).unwrap();
    std::fs::write(
        repo.join(".cursor/rules/ktesio.mdc"),
        "---\nalwaysApply: true\n---\n\nUser custom rule.\n",
    )
    .unwrap();

    // First init WITHOUT --yes: repo-local files are created/updated, while
    // user-level Antigravity and Windsurf MCP configs are skipped.
    let (code, v) = r.json(
        &[
            "init",
            "--host",
            "cursor,gemini,antigravity,windsurf,cline,aider",
            "--json",
        ],
        &[],
        "",
    );
    assert_eq!(code, 0, "{v}");
    let steps = v["steps"].as_array().unwrap();
    let step_state = |p: &str| {
        steps
            .iter()
            .find(|s| s["path"].as_str() == Some(p))
            .and_then(|s| s["state"].as_str())
    };
    assert_eq!(
        step_state("~/.gemini/antigravity/mcp_config.json"),
        Some("skipped")
    );
    assert_eq!(
        step_state("~/.codeium/windsurf/mcp_config.json"),
        Some("skipped")
    );
    assert!(
        !r.dir
            .join("home/.gemini/antigravity/mcp_config.json")
            .exists()
    );
    assert!(
        !r.dir
            .join("home/.codeium/windsurf/mcp_config.json")
            .exists()
    );

    // Repo-local files exist and preserved existing user settings.
    let gemini_cfg: Value =
        serde_json::from_str(&std::fs::read_to_string(repo.join(".gemini/settings.json")).unwrap())
            .unwrap();
    assert_eq!(gemini_cfg["theme"], "dark");
    assert_eq!(gemini_cfg["mcpServers"]["other"]["command"], "x");
    assert_eq!(gemini_cfg["mcpServers"]["ktesio"]["command"], "ktb");

    let aider_yml = std::fs::read_to_string(repo.join(".aider.conf.yml")).unwrap();
    assert!(aider_yml.contains("model: sonnet"), "{aider_yml}");
    assert!(aider_yml.contains("CONVENTIONS.md"), "{aider_yml}");
    assert!(aider_yml.contains("AGENTS.md"), "{aider_yml}");

    let cursor_mdc = std::fs::read_to_string(repo.join(".cursor/rules/ktesio.mdc")).unwrap();
    assert!(cursor_mdc.contains("User custom rule."), "{cursor_mdc}");
    assert!(cursor_mdc.contains("ktesio-build:begin"), "{cursor_mdc}");
    assert!(repo.join(".cursor/mcp.json").is_file());
    assert!(repo.join("GEMINI.md").is_file());
    assert!(repo.join(".agent/rules/ktesio.md").is_file());
    assert!(repo.join(".windsurf/rules/ktesio.md").is_file());
    assert!(repo.join(".clinerules/ktesio.md").is_file());
    assert!(repo.join(".roo/mcp.json").is_file());

    // Second init WITH --yes writes the user-level MCP configs cleanly.
    let (code, v2) = r.json(
        &[
            "init",
            "--host",
            "cursor,gemini,antigravity,windsurf,cline,aider",
            "--yes",
            "--json",
        ],
        &[],
        "",
    );
    assert_eq!(code, 0, "{v2}");
    assert!(
        r.dir
            .join("home/.gemini/antigravity/mcp_config.json")
            .is_file()
    );
    assert!(
        r.dir
            .join("home/.codeium/windsurf/mcp_config.json")
            .is_file()
    );

    // Third init WITH --yes is completely idempotent (nothing created/updated).
    let (code, v3) = r.json(
        &[
            "init",
            "--host",
            "cursor,gemini,antigravity,windsurf,cline,aider",
            "--yes",
            "--json",
        ],
        &[],
        "",
    );
    assert_eq!(code, 0, "{v3}");
    for s in v3["steps"].as_array().unwrap() {
        assert_eq!(
            s["state"].as_str(),
            Some("unchanged"),
            "unexpected change: {s}"
        );
    }
}

/// int-30qh9z#ac2: `ktb doctor --json` reports accurate capability rows,
/// readiness, and fallbacks for all six new hosts without spawning GUI binaries.
#[test]
fn doctor_reports_readiness_for_all_six_hosts_without_spawning_ide_binaries() {
    let r = Repo::new("doctor");
    let repo = r.dir.join("repo");
    std::fs::write(repo.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
    let (code, _) = r.json(
        &[
            "init",
            "--host",
            "cursor,gemini,antigravity,windsurf,cline,aider",
            "--yes",
            "--json",
        ],
        &[],
        "",
    );
    assert_eq!(code, 0);

    let (code, doc) = r.json(&["doctor", "--json"], &[], "");
    assert_eq!(code, 0, "{doc}");
    // None of the GUI trap binaries on PATH may have been executed!
    assert!(
        !r.dir.join("tmp/gui-spawned").exists(),
        "doctor must not spawn GUI host binaries: {:?}",
        std::fs::read_to_string(r.dir.join("tmp/gui-spawned"))
    );

    let hosts = doc["hosts"].as_array().unwrap();
    for key in [
        "cursor",
        "gemini",
        "antigravity",
        "windsurf",
        "cline",
        "aider",
    ] {
        let h = hosts
            .iter()
            .find(|x| x["host"].as_str() == Some(key))
            .unwrap_or_else(|| panic!("missing host {key} in {doc}"));
        assert_eq!(
            h["ready"].as_bool(),
            Some(true),
            "host {key} not ready: {h}"
        );
        let caps = h["caps"].as_array().unwrap();
        let has_cli_row = caps.iter().any(|c| c["name"].as_str() == Some("cli"));
        if matches!(key, "gemini" | "aider") {
            assert!(has_cli_row, "{key} should have cli row");
            assert!(
                h["version"].as_str().is_some(),
                "{key} should report version"
            );
        } else {
            assert!(!has_cli_row, "IDE host {key} should not probe cli");
        }
    }
    // Aider reports mcp client = no with CLI twins fallback, while remaining ready = true.
    let aider = hosts
        .iter()
        .find(|x| x["host"].as_str() == Some("aider"))
        .unwrap();
    let mcp = aider["caps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"].as_str() == Some("mcp client"))
        .unwrap();
    assert_eq!(mcp["state"].as_str(), Some("no"));
    assert!(mcp["fallback"].as_str().unwrap().contains("CLI twins"));
}

/// int-30qh9z#ac3: `ktb run` drives `gemini` and `aider` headless and falls
/// back to `[run] cmd` for hosts without a headless CLI (e.g. `cursor`).
#[test]
fn run_supports_gemini_aider_and_custom_cmd_fallback() {
    for host in ["gemini", "aider"] {
        let r = Repo::new(&format!("run-{host}"));
        let repo = r.dir.join("repo");
        std::fs::write(
            repo.join("ktesio.toml"),
            format!(
                "[index]\nmodel = \"off\"\n\n[tiers.{host}]\nfast = {{ model = \"m-fast\", effort = \"low\" }}\nbalanced = {{ model = \"m-bal\", effort = \"medium\" }}\ndeep = {{ model = \"m-deep\", effort = \"high\" }}\n"
            ),
        )
        .unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "cfg"]);

        let plan_in = r#"{"intent":"","tasks":[{"goal":"write work.txt","files":["work.txt"],"check":"test -f work.txt","kind":"code"}]}"#;
        let (pc, pv) = r.json(&["plan", "--json"], &[], plan_in);
        assert_eq!(pc, 0, "{pv}");
        let slice = pv["slice"].as_str().unwrap().to_string();

        let (rc, rv) = r.json(&["run", &slice, "--host", host, "--json"], &[], "");
        assert_eq!(rc, 0, "run {host} failed: {rv}");
        assert_eq!(rv["pass"].as_bool(), Some(true), "{rv}");
        assert_eq!(rv["runner"].as_str(), Some(host), "{rv}");
        assert!(
            rv["tokens"].as_u64().unwrap_or(0) > 0,
            "{host} should report parsed token usage: {rv}"
        );
    }

    // Cursor has no built-in headless CLI: fails with usage error unless [run] cmd is configured.
    let r = Repo::new("run-cursor");
    let repo = r.dir.join("repo");
    std::fs::write(
        repo.join("ktesio.toml"),
        "[index]\nmodel = \"off\"\n\n[tiers.cursor]\nfast = { model = \"default\", effort = \"low\" }\nbalanced = { model = \"default\", effort = \"medium\" }\ndeep = { model = \"default\", effort = \"high\" }\n",
    )
    .unwrap();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "cfg"]);
    let plan_in = r#"{"intent":"","tasks":[{"goal":"write work.txt","files":["work.txt"],"check":"test -f work.txt","kind":"code"}]}"#;
    let (pc, pv) = r.json(&["plan", "--json"], &[], plan_in);
    assert_eq!(pc, 0, "{pv}");
    let slice = pv["slice"].as_str().unwrap().to_string();

    let out = r.ktb(&["run", &slice, "--host", "cursor", "--json"], &[], "");
    assert_eq!(out.status.code(), Some(2));

    // With [run] cmd configured, `ktb run` runs the slice cleanly via the custom command.
    std::fs::write(
        repo.join("ktesio.toml"),
        "[index]\nmodel = \"off\"\n\n[run]\ncmd = \"echo custom > work.txt && echo 'ktesio-usage: 500 0.01'\"\n\n[tiers.cursor]\nfast = { model = \"default\", effort = \"low\" }\nbalanced = { model = \"default\", effort = \"medium\" }\ndeep = { model = \"default\", effort = \"high\" }\n",
    )
    .unwrap();
    r.git(&["add", "ktesio.toml"]);
    r.git(&["commit", "-qm", "add custom cmd"]);
    let (rc, rv) = r.json(&["run", &slice, "--json"], &[], "");
    assert_eq!(rc, 0, "{rv}");
    assert_eq!(rv["pass"].as_bool(), Some(true), "{rv}");
    assert_eq!(rv["runner"].as_str(), Some("cmd"), "{rv}");
}
