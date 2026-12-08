//! `ktb doctor` on OpenCode: its capability rows and the version check
//! (int-14vtd1#ac1, #ac2). A fake `opencode` stands in for the real one.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const OFF: &str = "[index]\nmodel = \"off\"\n";
const NEEDS: &str = "needs OpenCode 2 or newer";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A repo with `ktb init --host opencode` done and a fake `opencode`
    /// on PATH that prints `version`.
    fn new(name: &str, version: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-opencode-doctor-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("repo/ktesio.toml"), OFF).unwrap();
        let fake = dir.join("bin/opencode");
        std::fs::write(&fake, format!("#!/bin/sh\necho '{version}'\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let r = Repo { dir };
        let o = r.run(&["init", "--host", "opencode", "--json"]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        r
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = std::env::join_paths([
            self.dir.join("bin").as_path(),
            Path::new(bin).parent().unwrap(),
        ])
        .unwrap();
        Command::new(bin)
            .args(args)
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// `ktb doctor --json`'s opencode host entry.
    fn doctor(&self) -> Value {
        let o = self.run(&["doctor", "--json"]);
        let v: Value = serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stderr)));
        v["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["host"] == "opencode")
            .unwrap_or_else(|| panic!("no opencode: {v}"))
            .clone()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn row<'a>(h: &'a Value, name: &str) -> &'a Value {
    h["caps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {name}: {h}"))
}

fn how(c: &Value) -> &str {
    c["how"].as_str().unwrap_or_default()
}

/// int-14vtd1#ac2: a major version below 2 makes the cli row partial with
/// "needs OpenCode 2 or newer".
#[test]
fn an_old_opencode_is_partial() {
    let r = Repo::new("old", "opencode v1.9.0");
    let h = r.doctor();
    assert_eq!(h["version"], "opencode v1.9.0", "{h}");
    let cli = row(&h, "cli");
    assert_eq!(cli["state"], "partial", "{cli}");
    assert!(how(cli).contains(NEEDS), "{cli}");
    assert!(how(cli).contains("v1.9.0"), "{cli}");
}

/// int-14vtd1#ac2: OpenCode 2 or newer gets no such message.
#[test]
fn opencode_2_is_not_flagged() {
    let r = Repo::new("new", "opencode v2.4.5");
    let h = r.doctor();
    let cli = row(&h, "cli");
    assert_eq!(cli["state"], "yes", "{cli}");
    assert_eq!(how(cli), "opencode v2.4.5");
    assert!(!h.to_string().contains(NEEDS), "{h}");
}

/// An unparseable version is not partial on that ground alone.
#[test]
fn an_unparseable_version_is_not_flagged() {
    let r = Repo::new("odd", "opencode dev build");
    let h = r.doctor();
    assert_eq!(row(&h, "cli")["state"], "yes", "{h}");
    assert!(!h.to_string().contains(NEEDS), "{h}");
}

/// int-14vtd1#ac1: OpenCode's capability rows as they now are.
#[test]
fn doctor_lists_the_opencode_caps() {
    let r = Repo::new("caps", "opencode v2.4.5");
    let h = r.doctor();
    let state = |name: &str| row(&h, name)["state"].as_str().unwrap().to_string();

    for name in ["per-task model", "per-task effort"] {
        assert_eq!(state(name), "partial", "{name}: {h}");
        assert!(how(row(&h, name)).contains("provider/model#effort"), "{h}");
    }
    let model = how(row(&h, "per-task model"));
    assert!(
        model.contains("tier agents") && model.contains("opencode run"),
        "{model}"
    );
    assert!(
        model.contains("default means OpenCode's own model"),
        "{model}"
    );

    // asm-6cskx2: plan runs OpenCode tasks inline.
    assert_eq!(state("subagents"), "partial", "{h}");
    assert_eq!(state("skills"), "yes", "{h}");
    assert_eq!(how(row(&h, "skills")), ".agents/skills/");
    assert_eq!(state("mcp client"), "yes", "{h}");
    assert_eq!(how(row(&h, "mcp client")), ".opencode/opencode.json(c)");
    assert_eq!(state("headless runs"), "yes", "{h}");
    assert_eq!(how(row(&h, "headless runs")), "opencode run");
    assert_eq!(state("token usage"), "yes", "{h}");
    assert!(how(row(&h, "token usage")).contains("step_finish"), "{h}");
}
