//! End-to-end: a plain `ktb init` in a repo already set up keeps its
//! configured hosts; a host found on the machine since is named, not added
//! (#225). Cites int-6hpybg.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home/.claude")).unwrap();
        let r = Repo { dir };
        let o = Command::new("git")
            .args(["init", "-q"])
            .current_dir(r.root())
            .output()
            .unwrap();
        assert!(o.status.success());
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .output()
            .unwrap()
    }
    fn init(&self, args: &[&str]) -> Value {
        let mut a = vec!["init", "--yes", "--json"];
        a.extend(args);
        let o = self.run(&a);
        assert!(
            o.status.success(),
            "{a:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn toml(&self) -> String {
        std::fs::read_to_string(self.root().join("ktesio.toml")).unwrap_or_default()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn hosts(out: &Value, key: &str) -> Vec<String> {
    out[key]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|h| h["host"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// int-6hpybg#ac1, int-6hpybg#ac2: OpenCode's config folder appears after setup;
/// a plain init keeps claude only, writes nothing for OpenCode and names
/// it with the command that adds it.
#[test]
fn a_set_up_repo_keeps_its_hosts() {
    let r = Repo::new("init-keeps-hosts");
    r.init(&["--host", "claude"]);
    assert!(r.toml().contains("[tiers.claude]"), "{}", r.toml());
    std::fs::create_dir_all(r.dir.join("home/.config/opencode")).unwrap();

    let out = r.init(&[]);
    assert_eq!(hosts(&out, "hosts"), ["claude"], "{out}");
    assert!(
        hosts(&out, "not_added").contains(&"opencode".to_string()),
        "{out}"
    );
    assert!(!r.toml().contains("[tiers.opencode]"), "{}", r.toml());
    assert!(!r.root().join(".opencode").exists());

    // `--host` still adds it.
    let out = r.init(&["--host", "claude,opencode"]);
    assert_eq!(hosts(&out, "hosts"), ["claude", "opencode"], "{out}");
    assert!(r.toml().contains("[tiers.opencode]"), "{}", r.toml());
    assert!(r.root().join(".opencode").is_dir());
}

/// int-6hpybg#ac3: a repo with no hosts yet takes every host found.
#[test]
fn a_new_repo_takes_every_host_found() {
    let r = Repo::new("init-new-hosts");
    std::fs::create_dir_all(r.dir.join("home/.config/opencode")).unwrap();
    let out = r.init(&[]);
    let picked = hosts(&out, "hosts");
    assert!(
        picked.contains(&"claude".to_string()) && picked.contains(&"opencode".to_string()),
        "{out}"
    );
    assert_eq!(hosts(&out, "not_added"), Vec::<String>::new(), "{out}");
    assert!(r.toml().contains("[tiers.opencode]"), "{}", r.toml());
}
