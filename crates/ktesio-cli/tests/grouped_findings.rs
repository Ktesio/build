//! Exercise the terminal report and the machine reply against the same Git history.
#![cfg(unix)]

use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ktb");

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktb-groups-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("home")).unwrap();
        fs::create_dir_all(dir.join("repo/.ktesio/decisions")).unwrap();
        let r = Self(dir);
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r
    }

    fn command(&self, exe: &str) -> Command {
        let mut c = Command::new(exe);
        c.current_dir(self.0.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.0.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("TERM", "dumb");
        c
    }

    fn put(&self, path: &str, body: &str) {
        fs::write(self.0.join("repo").join(path), body).unwrap();
    }

    fn decision(&self, id: &str, paths: &[&str]) {
        let paths = json!(paths);
        self.put(
            &format!(".ktesio/decisions/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"decision\"\ntitle = \"Rule {id}\"\ncreated = \"2020-01-01\"\npaths = {paths}\n+++\n\nKeep this rule.\n"
            ),
        );
    }

    fn git(&self, args: &[&str]) {
        let out = self
            .command("git")
            .args([
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "snapshot"]);
    }

    fn json(&self, args: &[&str], code: i32) -> Value {
        let out = self
            .command(BIN)
            .arg("check")
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    // Keep the terminal open until ktb finishes, including on macOS.
    fn screen(&self, all: bool, code: i32) -> String {
        let mut c = self.command("/usr/bin/script");
        let scope = if all { " --all" } else { "" };
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", BIN, "check"]);
            if all {
                c.arg("--all");
            }
        } else {
            c.args([
                "-qec",
                &format!("'{}' check{scope}", BIN.replace('\'', r"'\''")),
                "/dev/null",
            ]);
        }
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut text = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(code), "{text}");
        text.replace('\r', "")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// int-rjfqad#ac1: all ids survive compaction and only a reviewed id is confirmed.
#[test]
fn repeated_warnings_shrink_without_changing_individual_answers() {
    let r = Repo::new("repeated");
    r.put("shared.rs", "// api_key = hidden-example\n");
    for i in 0..16 {
        r.decision(&format!("dec-{i:06}"), &["shared.rs"]);
    }
    r.commit();
    let reply = r.json(&["--all"], 0);
    let findings = reply["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 16);
    let text = r.screen(true, 0);
    assert!(text.lines().count() * 2 <= findings.len() + 1, "{text}");
    assert_eq!(text.matches("shared.rs").count(), 1);
    assert_eq!(text.matches("ktb check --confirm").count(), 1);
    assert!(text.contains("ktb check --all --json"), "{text}");
    assert!(text.contains("16 finding(s)"), "{text}");
    assert!(!text.contains("hidden-example"));
    for i in 0..16 {
        let id = format!("dec-{i:06}");
        assert_eq!(text.matches(&id).count(), 1, "{text}");
        assert!(findings.contains(&json!({
            "kind": "stale", "severity": "warn", "id": id,
            "msg": format!("{id} (Rule {id}) covers changed code: shared.rs; is it still true? If so: `ktb check --confirm {id}`")
        })));
    }
    let stamps = r.0.join("repo/.ktesio/confirmed");
    assert!(!stamps.exists());
    let answer = r.json(&["--confirm", "dec-000003", "--note", "reviewed"], 0);
    assert_eq!(answer["files"], json!(["shared.rs"]));
    assert!(stamps.join("dec-000003.toml").is_file());
    let remaining = r.json(&["--all"], 0);
    assert_eq!(remaining["findings"].as_array().unwrap().len(), 15);
    assert!(!r.screen(true, 0).contains("dec-000003"));
    r.put("shared.rs", "fn changed() {}\n");
    assert_eq!(r.json(&["--all"], 0)["findings"], reply["findings"]);
}

/// int-rjfqad#ac2: additional files belong only to their own record. Errors,
/// other warnings and the isolated stale message retain all their details.
#[test]
fn mixed_findings_keep_separate_remedies_and_failure() {
    let r = Repo::new("mixed");
    let shared = "a\u{202e}.rs";
    for path in [shared, "b.rs", "c.rs", "z-private.key"] {
        r.put(path, "example");
    }
    r.decision("dec-aaaaaa", &[shared, "b.rs", "c.rs", "z-private.key"]);
    r.decision("dec-bbbbbb", &["b.rs", "missing.rs"]);
    r.decision("dec-cccccc", &[shared]);
    r.put(".ktesio/decisions/dec-broken.md", "bad record");
    r.commit();
    let reply = r.json(&["--all"], 1);
    let findings = reply["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 5, "{reply}");
    let text = r.screen(true, 1);
    assert!(
        text.contains("FAILED") && text.contains("5 finding(s)"),
        "{text}"
    );
    let group = text
        .lines()
        .find(|line| line.contains("dec-aaaaaa"))
        .unwrap();
    assert!(
        group.starts_with("warn  stale ") && group.contains("a.rs"),
        "{text}"
    );
    assert!(
        group.contains("dec-aaaaaa (+3)") && group.contains("dec-cccccc"),
        "{text}"
    );
    assert!(!group.contains("dec-bbbbbb"));
    assert!(!text.contains('\u{202e}'));
    assert!(
        !text.contains("z-private.key"),
        "fourth path was hidden: {text}"
    );
    for f in findings {
        if f["kind"] != "stale" || f["id"] == "dec-bbbbbb" {
            let line = format!(
                "{:<5} {:<13} {}",
                f["severity"].as_str().unwrap(),
                f["kind"].as_str().unwrap(),
                f["msg"].as_str().unwrap()
            );
            assert!(text.lines().any(|l| l == line), "{line}\n{text}");
        }
    }
}

/// int-rjfqad#ac2: an isolated warning keeps its exact command. The default
/// scope only groups after another covered file changes.
#[test]
fn touched_scope_keeps_an_isolated_warning_intact() {
    let r = Repo::new("touched");
    r.put("a.rs", "a");
    r.put("b.rs", "b");
    r.decision("dec-aaaaaa", &["a.rs", "b.rs"]);
    r.decision("dec-bbbbbb", &["a.rs"]);
    r.commit();
    r.put("b.rs", "new");
    let single = r.screen(false, 0);
    assert!(single.contains("dec-aaaaaa (Rule dec-aaaaaa) covers changed code: b.rs; is it still true? If so: `ktb check --confirm dec-aaaaaa`"), "{single}");
    assert!(!single.contains("--json"));
    r.put("a.rs", "new");
    let pair = r.screen(false, 0);
    assert!(
        pair.contains("ktb check --json") && !pair.contains("--all"),
        "{pair}"
    );
    assert_eq!(pair.matches("ktb check --confirm").count(), 1);
}
