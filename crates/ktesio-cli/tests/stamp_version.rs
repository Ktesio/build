//! The install stamp names the ktb that last wrote or checked the files:
//! an init over every host moves an older version forward, never back.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const STAMP: &str = ".ktesio/installed";
const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-stamp-version-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn read(&self) -> String {
        std::fs::read_to_string(self.root().join(STAMP)).unwrap()
    }
    fn put(&self, text: &str) {
        std::fs::write(self.root().join(STAMP), text).unwrap();
    }
    fn ktb(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        // No host CLI on PATH and an empty apps folder: nothing of this
        // machine is detected.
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
            // `ktb update` reads a local index that has only this version.
            .env("KTESIO_HOME", self.dir.join("kh"))
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}", self.dir.join("index").display()),
            )
            .env(
                "KTESIO_RELEASES_ENDPOINT",
                format!("file://{}", self.dir.join("rel").display()),
            )
            .stdin(std::process::Stdio::null())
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
    /// The state of the stamp step in an init reply.
    fn stamp_state(&self, args: &[&str]) -> String {
        let out = self.ok(args);
        out["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["path"] == STAMP)
            .map(|s| s["state"].as_str().unwrap().to_string())
            .unwrap_or_default()
    }
    /// The hash in the stamp a fresh init writes.
    fn hash(&self) -> String {
        self.ok(&["init", "--host", "claude,codex", "--json"]);
        let s = self.read();
        let (v, h) = s.trim().split_once(' ').unwrap();
        assert_eq!(v, VERSION);
        h.to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-qnbw3d#ac1: an older version with the same hash moves to this ktb's.
#[test]
fn init_writes_its_version_over_an_older_one() {
    let r = Repo::new("older");
    let h = r.hash();
    for old in ["0.0.1", "not-a-version"] {
        r.put(&format!("{old} {h}\n"));
        let all = ["init", "--host", "claude,codex", "--json"];
        assert_eq!(r.stamp_state(&all), "updated", "{old}");
        assert_eq!(r.read(), format!("{VERSION} {h}\n"));
        // Once it says this ktb, a rerun leaves it.
        assert_eq!(r.stamp_state(&all), "unchanged");
    }
    // Doctor and the stamp now say the same version.
    let d: Value = serde_json::from_slice(&r.ktb(&["doctor", "--json"]).stdout).unwrap();
    let row = d["ktesio"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "installed files")
        .cloned()
        .unwrap();
    assert_eq!(row["how"], format!("what ktb {VERSION} installs"), "{row}");
}

/// int-qnbw3d#ac2: a newer version with the same hash stays, and init runs.
#[test]
fn a_newer_version_with_the_same_files_stays() {
    let r = Repo::new("newer");
    let h = r.hash();
    let newer = format!("99.0.0 {h}\n");
    r.put(&newer);
    let all = ["init", "--host", "claude,codex", "--json"];
    assert_eq!(r.stamp_state(&all), "unchanged");
    assert_eq!(r.read(), newer);
}

/// int-qnbw3d#ac3, int-pe56xj#ac2: an init for some of the hosts leaves an
/// older stamp while a host it left out is behind.
#[test]
fn an_init_for_some_hosts_leaves_the_version() {
    let r = Repo::new("some");
    let h = r.hash();
    let old = format!("0.0.1 {h}\n");
    r.put(&old);
    std::fs::write(r.root().join(".claude/agents/ktb-fast.md"), "old\n").unwrap();
    r.ok(&["init", "--host", "codex", "--json"]);
    assert_eq!(r.read(), old);
    let all = ["init", "--host", "claude,codex", "--json"];
    assert_eq!(r.stamp_state(&all), "updated");
}

/// int-qnbw3d#ac1, int-vg9cj4#ac3: `ktb update --init` with nothing newer
/// to install still refreshes a repo whose stamp names an older ktb.
#[test]
fn update_moves_an_older_version_forward() {
    let r = Repo::new("update");
    let h = r.hash();
    let index = r.dir.join("index/kt/es");
    std::fs::create_dir_all(&index).unwrap();
    std::fs::write(
        index.join("ktesio-build"),
        format!("{{\"name\":\"ktesio-build\",\"vers\":\"{VERSION}\",\"yanked\":false}}\n"),
    )
    .unwrap();
    r.put(&format!("0.0.1 {h}\n"));
    let v = r.ok(&["update", "--init", "--json"]);
    assert_eq!(v["repo"]["stale"], true, "{v}");
    assert_eq!(v["repo"]["files"], serde_json::json!([STAMP]), "{v}");
    assert_eq!(r.read(), format!("{VERSION} {h}\n"));
    let v = r.ok(&["update", "--init", "--json"]);
    assert_eq!(v["repo"]["stale"], false, "{v}");
}
