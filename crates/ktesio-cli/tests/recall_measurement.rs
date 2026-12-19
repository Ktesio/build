//! Offline retrieval measurements in a two-revision repo.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    fn command(&self, name: &str) -> Command {
        let mut cmd = Command::new(name);
        cmd.current_dir(self.0.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.0.join("home"))
            .env("KTESIO_HOME", self.0.join("home/.ktesio"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("TMPDIR", &self.0)
            .env("PYTHONDONTWRITEBYTECODE", "1");
        cmd
    }

    fn git(&self, args: &[&str]) -> String {
        let out = self
            .command("git")
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "user.name=test",
                "-c",
                "user.email=t@example.com",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().into()
    }

    fn commit(&self) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "fixture"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn record(&self, id: &str, old: &[&str]) {
        let text = format!(
            "+++\nid = \"{id}\"\nkind = \"decision\"\ntitle = \"Lantern oil\"\n\
             created = \"2026-12-01\"\nsupersedes = {}\n+++\n\nBurn oil.\n",
            json!(old)
        );
        fs::write(self.0.join(format!("repo/.ktesio/decisions/{id}.md")), text).unwrap();
    }

    fn new(name: &str, answers: &[&str]) -> Self {
        let r = Self(
            std::env::temp_dir().join(format!("ktesio-measure-{name}-{}", std::process::id())),
        );
        let repo = r.0.join("repo");
        for dir in ["home", "repo/.ktesio/decisions", "repo/scripts"] {
            fs::create_dir_all(r.0.join(dir)).unwrap();
        }
        r.git(&["init", "-q", "-b", "main"]);
        fs::write(repo.join("kettle.rs"), "pub fn boil_kettle() {}\n").unwrap();
        r.record("dec-000001", &[]);
        r.record("dec-000002", &["dec-000001"]);
        let pin = r.commit();
        let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
        for f in ["bench-recall.py", "bench_lines.py"] {
            // Not run: read by python3.
            fs::copy(scripts.join(f), repo.join("scripts").join(f)).unwrap();
        }
        fs::write(
            repo.join("scripts/bench-recall.json"),
            json!({
                "corpus": pin, "recall": [["lantern oil", answers]],
                "pack": [["boil kettle", "kettle.rs"]]
            })
            .to_string(),
        )
        .unwrap();
        r.commit();
        r
    }

    fn bench(&self, model: Option<&str>, replies: Option<(&str, &str)>, code: i32) -> String {
        let mut cmd = self.command("python3");
        cmd.arg("scripts/bench-recall.py");
        let ktb = env!("CARGO_BIN_EXE_ktb");
        if let Some((pin, head)) = replies {
            // Only simulate the sync status. Build and query real indexes offline.
            let shim = self.0.join("ktb");
            exe::write_exe(
                &shim,
                r#"#!/bin/sh
set -e
if [ "$1" != sync ]; then exec "$KTB" "$@"; fi
printf '[index]\nmodel = "off"\n' > ktesio.toml
"$KTB" "$@" >/dev/null
case "$PWD" in */corpus) echo "$PIN";; *) echo "$HEAD_REPLY";; esac
"#,
            );
            cmd.arg(shim)
                .env("KTB", ktb)
                .env("PIN", json!({"embeddings":pin}).to_string())
                .env("HEAD_REPLY", json!({"embeddings":head}).to_string());
        } else {
            cmd.arg(ktb);
        }
        if let Some(m) = model {
            cmd.args(["--model", m]);
        }
        let out = cmd.output().unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.status.code(), Some(code), "{text}");
        assert!(!text.contains("Traceback"), "{text}");
        text
    }
}

/// int-ak37ty#ac1
#[test]
fn no_active_answer_in_the_pin_is_a_dataset_error_even_without_floors() {
    let r = Repo::new("gone", &["dec-000001", "dec-000009"]);
    let out = r.bench(Some("off"), None, 1);
    for part in [
        "not in the corpus",
        "lantern oil",
        "dec-000001 (superseded)",
        "dec-000009 (missing)",
    ] {
        assert!(out.contains(part), "{out}");
    }
    assert!(!out.contains("hit@"), "{out}");
}

/// int-ak37ty#ac1, int-ak37ty#ac2
#[test]
fn active_alternatives_can_differ_and_live_drift_does_not_change_the_pin() {
    let r = Repo::new(
        "chain",
        &["dec-000001", "dec-000002", "dec-000003", "dec-000009"],
    );
    r.record("dec-000003", &["dec-000002"]);
    r.commit();
    let out = r.bench(Some("off"), None, 0);
    assert!(out.contains("live recall: hit@1 1/1"), "{out}");
    assert!(!out.contains("dataset drift"), "{out}");
    assert!(out.contains("floors skipped (--model off)"), "{out}");

    r.record("dec-000004", &["dec-000003"]);
    fs::remove_file(r.0.join("repo/kettle.rs")).unwrap();
    r.commit();
    let out = r.bench(Some("off"), None, 0);
    for part in [
        "recall: hit@1 1/1",
        "pack: hit@1 1/1",
        "dataset drift",
        "HEAD",
        "dec-000003 (superseded)",
        "dec-000009 (missing)",
        "kettle.rs (missing)",
    ] {
        assert!(out.contains(part), "{out}");
    }
    for part in ["live recall:", "live pack:", "pushed out", "  miss "] {
        assert!(!out.contains(part), "{out}");
    }
}

/// int-ak37ty#ac2
#[test]
fn default_and_custom_models_must_be_active_in_each_clone() {
    let r = Repo::new("models", &["dec-000002"]);
    let default = format!("on ({})", ktesio_model::DEFAULT_MODEL);
    let custom = "on (example/tiny)";
    let failed = "off (model not fetched: offline)";
    for (model, on) in [(None, default.as_str()), (Some("example/tiny"), custom)] {
        let out = r.bench(model, Some((on, on)), 0);
        assert!(out.contains(on), "{out}");
        for wrong in [failed, "on (example/other)"] {
            for (tree, replies) in [("pinned", (wrong, on)), ("HEAD", (on, wrong))] {
                let out = r.bench(model, Some(replies), 1);
                for part in [tree, on, wrong] {
                    assert!(out.contains(part), "{out}");
                }
                assert!(!out.contains("hit@"), "{out}");
            }
        }
    }
}

/// int-ak37ty#ac2
#[test]
fn matching_each_other_is_not_enough_when_head_selects_a_model() {
    let r = Repo::new("configured", &["dec-000002"]);
    let config = r.0.join("repo/ktesio.toml");
    fs::write(&config, "[index]\nmodel = 'example/tiny'\n").unwrap();
    r.commit();
    let on = "on (example/tiny)";
    r.bench(None, Some((on, on)), 0);
    let wrong = "on (example/other)";
    let out = r.bench(None, Some((wrong, wrong)), 1);
    assert!(out.contains(on) && out.contains(wrong), "{out}");

    fs::write(config, "[index]\nmodel = 'off'\n").unwrap();
    r.commit();
    let out = r.bench(None, None, 1);
    assert!(out.contains("--model off"), "{out}");
    r.bench(Some("off"), None, 0);
}

/// int-ak37ty#ac2
#[test]
fn a_missing_local_model_is_not_deliberate_off() {
    let r = Repo::new("local", &["dec-000002"]);
    let out = r.bench(Some("./missing"), None, 1);
    assert!(out.contains("model ./missing not found"), "{out}");
    let out = r.bench(
        Some("off"),
        Some(("off (off in ktesio.toml)", "off (load failed)")),
        1,
    );
    assert!(
        out.contains("HEAD") && out.contains("off (load failed)"),
        "{out}"
    );
}
