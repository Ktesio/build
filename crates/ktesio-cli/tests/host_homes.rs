//! A host's config folder follows its variable (`CLAUDE_CONFIG_DIR`,
//! `CODEX_HOME`, `COPILOT_HOME`, `ZCODE_HOME`), never only `$HOME`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-homes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in [
            "repo/.git",
            "home",
            "apps",
            "claude",
            "codex",
            "copilot",
            "zcode",
        ] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        Repo { dir }
    }
    fn at(&self, d: &str) -> PathBuf {
        self.dir.join(d)
    }
    /// `ktb` with only `$HOME` and the given host variables set.
    fn json(&self, args: &[&str], stdin: &str, vars: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin);
        c.args(args)
            .arg("--json")
            .current_dir(self.at("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.at("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.at("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (v, d) in [
            ("CLAUDE_CONFIG_DIR", "claude"),
            ("CODEX_HOME", "codex"),
            ("COPILOT_HOME", "copilot"),
            ("ZCODE_HOME", "zcode"),
        ] {
            if vars.contains(&v) {
                c.env(v, self.at(d));
            }
        }
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-hryfpk#ac1: Copilot CLI and ZCode are found from their variables alone.
#[test]
fn init_finds_hosts_from_their_home_variables() {
    let r = Repo::new("find");
    let out = r.json(&["init", "--dry-run"], "", &["COPILOT_HOME", "ZCODE_HOME"]);
    let hosts: Vec<&str> = out["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|h| h["host"].as_str())
        .collect();
    assert!(hosts.contains(&"copilot"), "{out}");
    assert!(hosts.contains(&"zcode"), "{out}");
}

/// int-hryfpk#ac2: `ktb run` uses the tier profiles init wrote to `$CODEX_HOME`.
#[test]
fn run_uses_profiles_in_codex_home() {
    let r = Repo::new("codex");
    let v = ["CODEX_HOME"];
    r.json(&["init", "--host", "codex", "--yes"], "", &v);
    assert!(r.at("codex/ktb-balanced.config.toml").is_file());
    assert!(!r.at("home/.codex").exists());
    r.json(
        &["plan"],
        r#"{"tasks":[{"goal":"Add a fee","files":["src/a.rs"]}]}"#,
        &v,
    );
    let dry = r.json(&["run", "--dry-run", "--host", "codex"], "", &v);
    let argv = dry["tasks"][0]["attempts"][0]["failure"]
        .as_str()
        .unwrap_or("");
    assert!(argv.contains("--profile ktb-"), "{dry}");
}

/// int-hryfpk#ac3: doctor reads Claude Code plugins from `$CLAUDE_CONFIG_DIR`.
#[test]
fn doctor_reads_plugins_from_claude_config_dir() {
    let r = Repo::new("claude");
    let v = ["CLAUDE_CONFIG_DIR"];
    r.json(&["init", "--host", "claude"], "", &v);
    std::fs::write(
        r.at("claude/settings.json"),
        r#"{"enabledPlugins":{"bmad-method@market":true}}"#,
    )
    .unwrap();
    let out = r.json(&["doctor"], "", &v);
    assert!(out.to_string().contains("bmad-method@market"), "{out}");
}
