//! User-level Codex profiles can serve several repos with different tiers.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const TIERS: [&str; 3] = ["fast", "balanced", "deep"];

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(ktesio_model::new_id("ktb-codex"));
        fs::create_dir(&dir).unwrap();
        for d in ["bin", "profiles", ".codex"] {
            fs::create_dir(dir.join(d)).unwrap();
        }
        exe::write_exe(
            dir.join("bin/codex"),
            r#"#!/bin/sh
echo "codex $*" >> "$HOME/calls"
cat >/dev/null
echo done > "$KTESIO_TIER.txt"
echo '{"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":5}}'
"#,
        );
        Self(dir)
    }

    fn command(&self, repo: &str, program: &str) -> Command {
        let mut c = Command::new(program);
        c.current_dir(self.0.join(repo))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", &self.0)
            .env("CODEX_THREAD_ID", "test")
            .env("PATH", format!("{}/bin:/usr/bin:/bin", self.0.display()))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        c
    }

    fn ktb(&self, repo: &str, args: &[&str], input: &str) -> Value {
        self.ktb_with_home(repo, args, input, self.0.join("profiles"))
    }

    fn ktb_with_home(&self, repo: &str, args: &[&str], input: &str, home: PathBuf) -> Value {
        let mut child = self
            .command(repo, env!("CARGO_BIN_EXE_ktb"))
            .env("CODEX_HOME", home)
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
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn init(&self, repo: &str) {
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "Test"],
            &["config", "user.email", "test@example.com"],
            &["config", "commit.gpgsign", "false"],
            &["add", "-A"],
            &["commit", "-qm", "start"],
        ] {
            let out = self.command(repo, "git").args(args).output().unwrap();
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    /// (model, effort, expected flags) for fast, balanced and deep.
    fn check(&self, repo: &str, tiers: [(&str, &str, &str); 3]) {
        let root = self.0.join(repo);
        fs::create_dir_all(root.join(".ktesio")).unwrap();
        fs::write(root.join(".ktesio/.gitignore"), "cache/\n").unwrap();
        let mut config = String::from("[index]\nmodel = 'off'\n[tiers.codex]\n");
        for (tier, (model, effort, _)) in TIERS.into_iter().zip(tiers) {
            config.push_str(&format!(
                "{tier} = {{ model = '{model}', effort = '{effort}' }}\n"
            ));
        }
        fs::write(root.join("ktesio.toml"), config).unwrap();
        self.init(repo);
        let plan = json!({
            "tasks": TIERS.map(|tier| json!({
                "goal": format!("Write {tier}"),
                "files": [format!("{tier}.txt")],
                "check": format!("test -f {tier}.txt")
            })),
            "triage": [{"task": 0, "tier": "fast"}, {"task": 1, "tier": "balanced"}, {"task": 2, "tier": "deep"}]
        });
        let planned = self.ktb(repo, &["plan"], &plan.to_string());
        let check_plan = |reply: &Value| {
            for (i, (model, effort, flag)) in tiers.into_iter().enumerate() {
                let task = &reply["tasks"][i];
                assert_eq!(task["tier"], TIERS[i], "{task}");
                assert_eq!(task["model"], model, "{task}");
                assert_eq!(task["effort"], effort, "{task}");
                if flag.starts_with("--profile ") {
                    assert_eq!(task["run"], "exec", "{task}");
                    assert_eq!(task["with"], format!("codex exec {flag}"), "{task}");
                } else {
                    assert_eq!(task["run"], "inline", "{task}");
                    assert_eq!(task["with"], "", "{task}");
                }
            }
        };
        check_plan(&planned);

        let calls = self.0.join("calls");
        let dry = self.ktb(repo, &["run", "--host", "codex", "--dry-run"], "");
        assert!(!calls.exists(), "dry-run started Codex");
        let mut commands = Vec::new();
        for (i, (model, effort, flag)) in tiers.into_iter().enumerate() {
            let a = &dry["tasks"][i]["attempts"][0];
            assert_eq!(a["tier"], TIERS[i], "{dry}");
            assert_eq!(a["model"], model, "{dry}");
            assert_eq!(a["effort"], effort, "{dry}");
            let command = format!("codex exec --json --sandbox workspace-write {flag} -");
            assert_eq!(a["failure"], command, "{repo}");
            commands.push(command);
        }
        self.ktb(repo, &["run", "--host", "codex"], "");
        assert_eq!(
            fs::read_to_string(&calls).unwrap(),
            commands.join("\n") + "\n"
        );
        fs::remove_file(calls).unwrap();
        // A re-plan also returns the already verified tasks.
        let replan = json!({"slice": planned["slice"]});
        let done = self.ktb(repo, &["plan"], &replan.to_string());
        check_plan(&done);
        for task in done["tasks"].as_array().unwrap() {
            assert_eq!(task["status"], "done", "{task}");
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// int-4kh72e#ac1, int-4kh72e#ac2: Codex starts at the repo root even when ktb doesn't.
#[test]
fn relative_codex_home_follows_the_invocation_directory() {
    let h = Home::new();
    let root = h.0.join("repo");
    for dir in [".ktesio", "profiles", "sub/profiles"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(root.join(".gitignore"), ".ktesio/cache/\nsessions/\n").unwrap();
    fs::write(
        root.join("ktesio.toml"),
        r#"[index]
model = "off"
[tiers.codex]
fast = { model = "default", effort = "low" }
balanced = { model = "default", effort = "medium" }
deep = { model = "default", effort = "high" }
"#,
    )
    .unwrap();
    for (dir, effort) in [("profiles", "high"), ("sub/profiles", "medium")] {
        fs::write(
            root.join(dir).join("ktb-balanced.config.toml"),
            format!("model_reasoning_effort = '{effort}'\n"),
        )
        .unwrap();
    }
    h.init("repo");
    exe::write_exe(
        h.0.join("bin/codex"),
        r#"#!/bin/sh
set -e
cat >/dev/null
echo "codex $*" > "$HOME/calls"
echo "$CODEX_HOME" > "$HOME/home"
cat "$CODEX_HOME/ktb-balanced.config.toml" > balanced.txt
mkdir -p "$CODEX_HOME/sessions"
echo '{"type":"turn_context","payload":{"model":"from-rollout"}}' > "$CODEX_HOME/sessions/rollout-01a27d38-0000-7000-8000-000000000001.jsonl"
echo '{"type":"thread.started","thread_id":"01a27d38-0000-7000-8000-000000000001"}'
echo '{"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":5}}'
"#,
    );
    let ktb =
        |args: &[&str], input: &str| h.ktb_with_home("repo/sub", args, input, "profiles".into());
    let input = json!({
        "tasks": [{"goal": "Write the file", "files": ["balanced.txt"], "check": "test -f balanced.txt"}],
        "triage": [{"task": 0, "tier": "balanced"}]
    });
    ktb(&["plan"], &input.to_string());
    let dry = ktb(&["run", "--dry-run", "--host", "codex"], "");
    let expected = "codex exec --json --sandbox workspace-write --profile ktb-balanced -";
    assert_eq!(dry["tasks"][0]["attempts"][0]["failure"], expected);
    assert!(!h.0.join("calls").exists());
    let run = ktb(&["run", "--host", "codex"], "");
    assert_eq!(
        fs::read_to_string(h.0.join("calls")).unwrap().trim(),
        expected
    );
    assert_eq!(
        fs::read_to_string(root.join("balanced.txt")).unwrap(),
        "model_reasoning_effort = 'medium'\n"
    );
    assert_eq!(
        PathBuf::from(fs::read_to_string(h.0.join("home")).unwrap().trim()),
        root.join("sub/profiles").canonicalize().unwrap()
    );
    assert_eq!(run["tasks"][0]["attempts"][0]["model"], "from-rollout");
}

/// int-4kh72e#ac1: fallback defaults alone don't opt a repo into a profile.
#[test]
fn profiles_require_configured_codex_tiers() {
    let h = Home::new();
    let root = h.0.join("bare");
    fs::create_dir_all(root.join(".ktesio")).unwrap();
    fs::write(root.join("ktesio.toml"), "[index]\nmodel = 'off'\n").unwrap();
    fs::write(
        h.0.join("profiles/ktb-balanced.config.toml"),
        "model_reasoning_effort = 'medium'",
    )
    .unwrap();
    let input = json!({
        "tasks": [{"goal": "Write the file", "files": ["example.txt"]}],
        "triage": [{"task": 0, "tier": "balanced"}]
    });
    let plan = h.ktb("bare", &["plan"], &input.to_string());
    let task = &plan["tasks"][0];
    assert_eq!(task["tier"], "balanced", "{task}");
    assert_eq!(task["run"], "inline", "{task}");
    assert_eq!(task["with"], "", "{task}");
    let dry = h.ktb("bare", &["run", "--dry-run", "--host", "codex"], "");
    assert_eq!(
        dry["tasks"][0]["attempts"][0]["failure"],
        "codex exec --json --sandbox workspace-write -c model_reasoning_effort=medium -"
    );
    assert!(!h.0.join("calls").exists());
}

/// int-4kh72e#ac1: an amended verdict overrides the configured effort.
#[test]
fn plan_checks_the_effective_effort_on_amendment() {
    let h = Home::new();
    let repo = "amend";
    let root = h.0.join(repo);
    fs::create_dir_all(root.join(".ktesio")).unwrap();
    fs::write(
        root.join("ktesio.toml"),
        r#"
[index]
model = "off"
[tiers.codex]
fast = { model = "default", effort = "low" }
balanced = { model = "custom", effort = "medium" }
deep = { model = "default", effort = "high" }
"#,
    )
    .unwrap();
    fs::write(root.join(".ktesio/.gitignore"), "cache/\n").unwrap();
    h.init(repo);
    let profile = h.0.join("profiles/ktb-balanced.config.toml");
    fs::write(
        &profile,
        "model = 'custom'\nmodel_reasoning_effort = 'medium'",
    )
    .unwrap();
    let plan = |input: Value| h.ktb(repo, &["plan"], &input.to_string());
    let first = plan(json!({
        "tasks": [{"goal": "Write the file", "files": ["balanced.txt"], "check": "test -f balanced.txt"}],
        "triage": [{"task": 0, "tier": "balanced"}]
    }));
    assert_eq!(
        first["tasks"][0]["with"],
        "codex exec --profile ktb-balanced"
    );
    let amended = plan(json!({
        "slice": first["slice"], "amend": true,
        "triage": [{"task": 0, "tier": "balanced", "effort": "high"}]
    }));
    let task = &amended["tasks"][0];
    assert_eq!(task["effort"], "high", "{task}");
    assert_eq!(task["run"], "inline", "{task}");
    assert_eq!(task["with"], "", "{task}");
    let preview = || h.ktb(repo, &["run", "--dry-run", "--host", "codex"], "");
    let dry = preview();
    let attempt = &dry["tasks"][0]["attempts"][0];
    assert_eq!(attempt["effort"], "high", "{dry}");
    assert!(
        attempt["failure"]
            .as_str()
            .unwrap()
            .contains("model_reasoning_effort=high")
    );
    fs::write(
        &profile,
        "model = 'custom'\nmodel_reasoning_effort = 'high'",
    )
    .unwrap();
    let kept = plan(json!({"slice": first["slice"]}));
    assert_eq!(
        kept["tasks"][0]["with"],
        "codex exec --profile ktb-balanced"
    );
    let expected = "codex exec --json --sandbox workspace-write --profile ktb-balanced -";
    assert_eq!(preview()["tasks"][0]["attempts"][0]["failure"], expected);
    assert!(!h.0.join("calls").exists());
    let run = h.ktb(repo, &["run", "--host", "codex"], "");
    assert_eq!(run["tasks"][0]["attempts"][0]["effort"], "high");
    assert_eq!(
        fs::read_to_string(h.0.join("calls")).unwrap().trim(),
        expected
    );
    let completed = plan(json!({"slice": first["slice"]}));
    assert_eq!(completed["tasks"][0]["effort"], "high");
    assert_eq!(completed["tasks"][0]["status"], "done");
}

/// int-4kh72e#ac1, int-4kh72e#ac2: learning can drop an effort without changing tiers.
#[test]
fn learned_replan_drops_the_same_tier_effort_override() {
    let h = Home::new();
    let repo = "learned";
    let root = h.0.join(repo);
    fs::create_dir_all(root.join(".ktesio/learned")).unwrap();
    fs::write(root.join(".ktesio/.gitignore"), "cache/\n").unwrap();
    fs::write(
        root.join("ktesio.toml"),
        r#"[index]
model = "off"
[tiers.codex]
fast = { model = "default", effort = "low" }
balanced = { model = "default", effort = "medium" }
deep = { model = "default", effort = "high" }
"#,
    )
    .unwrap();
    h.init(repo);
    fs::write(
        h.0.join("profiles/ktb-balanced.config.toml"),
        "model_reasoning_effort = 'high'",
    )
    .unwrap();
    let plan = |input: Value| h.ktb(repo, &["plan"], &input.to_string());
    let first = plan(json!({
        "tasks": [{
            "goal": "Migrate the file", "kind": "migration",
            "files": ["balanced.txt"], "check": "test -f balanced.txt"
        }],
        "triage": [{"task": 0, "tier": "balanced", "effort": "high"}]
    }));
    assert_eq!(
        first["tasks"][0]["with"],
        "codex exec --profile ktb-balanced"
    );
    fs::write(
        root.join(".ktesio/learned/mbr-mate01.toml"),
        r#"member = "mbr-mate01"
[[row]]
kind = "migration"
tier = "balanced"
n = 3
first = 3
tokens = 0
usd = 0.0
"#,
    )
    .unwrap();
    let replanned = plan(json!({"slice": first["slice"]}));
    let task = &replanned["tasks"][0];
    assert_eq!(task["id"], first["tasks"][0]["id"]);
    assert_eq!(task["tier"], "balanced", "{task}");
    assert_eq!(task["effort"], "medium", "{task}");
    assert_eq!(task["run"], "inline", "{task}");

    let dry = h.ktb(repo, &["run", "--dry-run", "--host", "codex"], "");
    assert!(!h.0.join("calls").exists());
    let run = h.ktb(repo, &["run", "--host", "codex"], "");
    let expected = "codex exec --json --sandbox workspace-write -c model_reasoning_effort=medium -";
    assert_eq!(
        fs::read_to_string(h.0.join("calls")).unwrap().trim(),
        expected
    );
    assert_eq!(dry["tasks"][0]["attempts"][0]["failure"], expected);
    assert_eq!(run["tasks"][0]["attempts"][0]["effort"], task["effort"]);
}

/// int-4kh72e#ac1, int-4kh72e#ac2: only balanced is installed in CODEX_HOME.
#[test]
fn balanced_does_not_stand_in_for_other_tiers() {
    let h = Home::new();
    fs::write(
        h.0.join("profiles/ktb-balanced.config.toml"),
        "model_reasoning_effort = 'medium'",
    )
    .unwrap();
    fs::write(
        h.0.join(".codex/ktb-fast.config.toml"),
        "model_reasoning_effort = 'low'",
    )
    .unwrap();
    h.check(
        "default",
        [
            ("default", "low", "-c model_reasoning_effort=low"),
            ("default", "medium", "--profile ktb-balanced"),
            ("default", "high", "-c model_reasoning_effort=high"),
        ],
    );
}

/// int-4kh72e#ac1, int-4kh72e#ac2: selective manual profiles shared by two repos.
#[test]
fn each_repo_uses_only_its_matching_profiles() {
    let h = Home::new();
    let fast = h.0.join("profiles/ktb-fast.config.toml");
    let manual = "# keep me\nmodel = 'one'\nmodel_reasoning_effort = 'low'\nextra = true\n";
    fs::write(&fast, manual).unwrap();
    fs::write(
        h.0.join("profiles/ktb-deep.config.toml"),
        "model = 'two'\nmodel_reasoning_effort = 'high'",
    )
    .unwrap();
    h.check(
        "first",
        [
            ("one", "low", "--profile ktb-fast"),
            (
                "one-balanced",
                "medium",
                "-m one-balanced -c model_reasoning_effort=medium",
            ),
            ("one", "high", "-m one -c model_reasoning_effort=high"),
        ],
    );
    h.check(
        "second",
        [
            ("one", "medium", "-m one -c model_reasoning_effort=medium"),
            ("two", "high", "-m two -c model_reasoning_effort=high"),
            ("two", "high", "--profile ktb-deep"),
        ],
    );
    assert_eq!(fs::read_to_string(fast).unwrap(), manual);
    assert!(!h.0.join("profiles/ktb-balanced.config.toml").exists());
}

/// int-4kh72e#ac1: no model pin for default, no missing or stale effort.
#[test]
fn incompatible_profiles_leave_the_model_to_codex() {
    let h = Home::new();
    for (tier, text) in TIERS.into_iter().zip([
        "model = 'other'\nmodel_reasoning_effort = 'low'",
        "model_reasoning_effort = 'high'",
        "# no effort",
    ]) {
        fs::write(h.0.join(format!("profiles/ktb-{tier}.config.toml")), text).unwrap();
    }
    h.check(
        "default",
        [
            ("default", "low", "-c model_reasoning_effort=low"),
            ("default", "medium", "-c model_reasoning_effort=medium"),
            ("default", "high", "-c model_reasoning_effort=high"),
        ],
    );
}
