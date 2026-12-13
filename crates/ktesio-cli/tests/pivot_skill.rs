//! The `ktb-pivot` skill is installed for Claude Code and Codex, triggers on a
//! change of direction and names the commands of the recipe (int-smtjxz#ac1,
//! int-smtjxz#ac2).

use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-pivot-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    fn init(&self, host: &str) {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o = Command::new(bin)
            .args(["init", "--host", host, "--json"])
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "init: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel))
            .unwrap_or_else(|e| panic!("{rel} was not installed: {e}"))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-smtjxz#ac1: init installs the skill for each host.
#[test]
fn init_installs_the_pivot_skill_for_claude_and_codex() {
    let r = Repo::new("install");
    r.init("claude,codex");
    let codex = r.read(".agents/skills/ktb-pivot/SKILL.md");
    let claude = r.read(".claude/skills/ktb-pivot/SKILL.md");
    assert_eq!(codex, claude, "both hosts get the same text");
    assert!(codex.starts_with("---\nname: ktb-pivot\n"), "{codex}");
}

/// int-smtjxz#ac2: the description triggers on a change of direction and the
/// body walks the recipe.
#[test]
fn the_skill_triggers_on_a_change_of_direction_and_names_the_recipe() {
    let r = Repo::new("recipe");
    r.init("claude,codex");
    let text = r.read(".claude/skills/ktb-pivot/SKILL.md");
    let desc = text
        .lines()
        .find_map(|l| l.strip_prefix("description: "))
        .expect("description");
    assert!(
        desc.starts_with('"') && desc.ends_with('"'),
        "quoted: {desc}"
    );
    let desc = desc.to_lowercase();
    for w in ["change of direction", "drop", "redo", "back"] {
        assert!(desc.contains(w), "description names {w:?}: {desc}");
    }
    for w in [
        "--supersedes",
        "built_on",
        "--close",
        "--revert",
        "ktb-build",
    ] {
        assert!(text.contains(w), "the body names {w:?}: {text}");
    }
}

/// int-smtjxz#ac3: `ktb help` names the skill.
#[test]
fn help_names_the_pivot_skill() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ktb"))
        .arg("help")
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("ktb-pivot"), "{text}");
}
