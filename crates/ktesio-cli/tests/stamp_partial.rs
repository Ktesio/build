//! An init that leaves some of ktesio.toml's hosts out still stamps the
//! repo when those hosts have nothing to change (int-pe56xj).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const STAMP: &str = ".ktesio/installed";
const CODEX: &str = ".codex/config.toml";
const OLD: &str = "0.0.1 00000000\n";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo set up for four of the five hosts, committed.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-stamp-partial-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q", "-b", "main"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.ok(&["init", "--host", "claude,codex,copilot,zcode", "--json"]);
        r.git(&["add", "-A"]);
        r.git(&["commit", "-q", "-m", "set up ktb"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
    }
    fn put(&self, rel: &str, text: &str) {
        std::fs::write(self.root().join(rel), text).unwrap();
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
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
    fn ktb(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        // Only ktb's folder and the system's, so no host on this machine is detected.
        let path = format!(
            "{}:/usr/bin:/bin",
            Path::new(bin).parent().unwrap().display()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let o = self.ktb(args);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The stamp step of an init reply, `Null` when there is none.
fn stamp_step(out: &Value) -> Value {
    out["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["path"] == STAMP)
        .cloned()
        .unwrap_or(Value::Null)
}

/// int-pe56xj#ac1, int-pe56xj#ac3: heronis.run's setup. Four hosts in
/// ktesio.toml, Codex's file deleted in a commit, and an init that names
/// the other three: it refreshes the shared skills and stamps the repo.
#[test]
fn init_without_a_current_host_stamps_the_repo() {
    let r = Repo::new("heronis");
    let want = r.read(STAMP);
    r.git(&["rm", "-q", CODEX]);
    r.git(&["commit", "-q", "-m", "drop the codex entry"]);
    // The files and stamp an older ktb left.
    r.put(".agents/skills/ktb-help/SKILL.md", "old\n");
    r.put(STAMP, OLD);

    let three = ["init", "--host", "claude,copilot,zcode", "--yes", "--json"];
    let mut dry = three.to_vec();
    dry.push("--dry-run");
    let out = r.ok(&dry);
    assert_eq!(stamp_step(&out)["state"], "updated", "{out}");
    assert_eq!(r.read(STAMP), OLD, "a dry run writes nothing");

    let out = r.ok(&three);
    assert_eq!(stamp_step(&out)["state"], "updated", "{out}");
    assert_eq!(r.read(STAMP), want);
    assert!(!r.root().join(CODEX).exists(), "the deletion stands");
    let st = r.ok(&["status", "--json"]);
    assert_eq!(st.get("skills"), None, "{st}");
    let out = r.ok(&three);
    assert_eq!(stamp_step(&out), Value::Null, "{out}");

    // A newer version with the same files stays.
    let hash = want.trim().split_once(' ').unwrap().1;
    let newer = format!("99.0.0 {hash}\n");
    r.put(STAMP, &newer);
    r.ok(&three);
    assert_eq!(r.read(STAMP), newer);
    // A newer one with other files still stops init.
    r.put(STAMP, "99.0.0 00000000\n");
    let o = r.ktb(&three);
    assert_eq!(o.status.code(), Some(3));
    assert_eq!(r.read(STAMP), "99.0.0 00000000\n");
}

/// int-pe56xj#ac2: a host left out with files to change keeps the old
/// stamp, and the reply names it and the command; that command then
/// stamps the repo.
#[test]
fn a_host_left_out_and_behind_keeps_the_stamp() {
    let r = Repo::new("behind");
    let want = r.read(STAMP);
    let agent = ".zcode/agents/ktb-fast.md";
    r.put(agent, "old\n");
    r.put(STAMP, OLD);

    let out = r.ok(&["init", "--host", "claude,codex,copilot", "--json"]);
    let st = stamp_step(&out);
    assert_eq!(st["state"], "skipped", "{out}");
    assert_eq!(
        st["note"], "zcode is behind: `ktb init --host zcode` brings it up",
        "{st}"
    );
    assert_eq!(r.read(STAMP), OLD);
    assert_eq!(r.read(agent), "old\n");

    // Two hosts behind are both named.
    r.put(".github/agents/ktb-fast.agent.md", "old\n");
    let out = r.ok(&["init", "--host", "claude,codex", "--json"]);
    assert_eq!(
        stamp_step(&out)["note"],
        "copilot and zcode are behind: `ktb init --host copilot,zcode` brings them up",
        "{out}"
    );
    assert_eq!(r.read(STAMP), OLD);

    let out = r.ok(&["init", "--host", "copilot,zcode", "--json"]);
    assert_eq!(stamp_step(&out)["state"], "updated", "{out}");
    assert_eq!(r.read(STAMP), want);

    // A host file init would not parse counts as behind.
    r.put(CODEX, "not [toml\n");
    r.put(STAMP, OLD);
    let out = r.ok(&["init", "--host", "claude,copilot,zcode", "--json"]);
    assert_eq!(
        stamp_step(&out)["note"],
        "codex is behind: `ktb init --host codex` brings it up",
        "{out}"
    );
    assert_eq!(r.read(STAMP), OLD);
}

/// int-pe56xj#ac2: an old shared skill only an init over every host
/// removes keeps the stamp, in a dry run as in a real one, even when the
/// run adds its host to ktesio.toml.
#[test]
fn old_shared_names_keep_the_stamp() {
    let r = Repo::new("oldnames");
    // Only ZCode left in ktesio.toml: the run below adds Claude Code back.
    let mut t = r.read("ktesio.toml");
    for h in ["claude", "codex", "copilot"] {
        let start = t.find(&format!("[tiers.{h}]")).unwrap();
        let deep = start + t[start..].find("deep = ").unwrap();
        let end = deep + t[deep..].find('\n').unwrap() + 1;
        t = format!("{}{}", &t[..start], &t[end..]);
    }
    r.put("ktesio.toml", &t);
    let dir = r.root().join(".agents/skills/kb-help");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        "---\nname: kb-help\ndescription: x\n---\n",
    )
    .unwrap();
    r.put(STAMP, OLD);
    let note = "waits for a run that covers every host in ktesio.toml: `ktb init`";
    for args in [
        &["init", "--host", "claude", "--dry-run", "--json"][..],
        &["init", "--host", "claude", "--json"],
    ] {
        let out = r.ok(args);
        assert_eq!(stamp_step(&out)["note"], note, "{args:?}: {out}");
        assert_eq!(r.read(STAMP), OLD);
    }
    assert!(dir.join("SKILL.md").exists());
}
