//! Self-update end to end, against a file:// index and release folder.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let d = std::env::temp_dir().join(format!("ktesio-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home")).unwrap();
        std::fs::create_dir_all(d.join("index/kt/es")).unwrap();
        Sandbox(d)
    }
    fn index(&self, versions: &[&str]) {
        let body: String = versions
            .iter()
            .map(|v| format!("{{\"name\":\"ktesio-build\",\"vers\":\"{v}\",\"yanked\":false}}\n"))
            .collect();
        std::fs::write(self.0.join("index/kt/es/ktesio-build"), body).unwrap();
    }
    fn run(&self, exe: &Path, args: &[&str]) -> Output {
        Command::new(exe)
            .args(args)
            .current_dir(&self.0)
            .env_clear()
            .env("HOME", self.0.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_HOME", self.0.join("kh"))
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}", self.0.join("index").display()),
            )
            .env(
                "KTESIO_RELEASES_ENDPOINT",
                format!("file://{}", self.0.join("rel").display()),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap()
    }
    fn json(&self, exe: &Path, args: &[&str]) -> Value {
        let o = self.run(exe, args);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ktb() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ktb"))
}

/// Agents run ktb piped: they must not touch the cache or the network.
#[test]
fn piped_runs_never_check() {
    let s = Sandbox::new("piped");
    s.index(&["9.9.9"]);
    let o = s.run(&ktb(), &["--version"]);
    assert!(o.status.success());
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!s.0.join("kh/update").exists());
}

#[test]
fn dry_run_reports_latest_and_caches_it() {
    let s = Sandbox::new("dry");
    s.index(&["0.0.1", "9.9.9", "10.0.0-rc.1"]);
    let v = s.json(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["latest"], "9.9.9", "{v}");
    assert_eq!(v["update"], true, "{v}");
    let cache = std::fs::read_to_string(s.0.join("kh/update")).unwrap();
    assert!(cache.contains("latest 9.9.9"), "{cache}");

    s.index(&[env!("CARGO_PKG_VERSION")]);
    let v = s.json(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(v["update"], false, "{v}");
}

#[test]
fn unreachable_index_is_an_environment_error() {
    let s = Sandbox::new("down");
    let o = s.run(&ktb(), &["update", "--dry-run", "--json"]);
    assert_eq!(o.status.code(), Some(3), "{o:?}");
}
