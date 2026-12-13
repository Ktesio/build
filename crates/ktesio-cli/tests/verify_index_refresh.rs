//! verify, check and digest list the tree's changes with `git status`, which
//! writes back the index entries it refreshes: a fresh clone's racily clean
//! entries are hashed once, not on every call (int-7j94kj).
#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-index-refresh-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude"], "", &[]);
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git(&self, args: &[&str]) -> String {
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
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    /// Run `ktb ARGS --json` with `env` added, require success and return
    /// its reply.
    fn ok(&self, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", path)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    fn set_mtime(&self, rel: &str, t: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(self.root().join(rel))
            .unwrap()
            .set_modified(t)
            .unwrap();
    }
    /// Leave every tracked entry racily clean, as a fresh clone can: its
    /// file stats are in the index, but no older than the index itself, so
    /// git must hash each file again until the index is written. Returns
    /// the index's time.
    fn racy(&self) -> SystemTime {
        let t = SystemTime::now() - Duration::from_secs(3600);
        for f in self.git(&["ls-files", "-z"]).split('\0') {
            // Links (an installed skill folder) keep their own times.
            let file = std::fs::symlink_metadata(self.root().join(f)).is_ok_and(|m| m.is_file());
            if !f.is_empty() && file {
                self.set_mtime(f, t);
            }
        }
        self.git(&["update-index", "-q", "--refresh"]);
        self.set_mtime(".git/index", t);
        t
    }
    fn index_time(&self) -> SystemTime {
        std::fs::metadata(self.root().join(".git/index"))
            .unwrap()
            .modified()
            .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-7j94kj#ac5: verify and check refresh a racily clean index once, by
/// listing changes with `git status`; `GIT_OPTIONAL_LOCKS=0` keeps the
/// index as it is.
#[test]
fn verify_and_check_write_back_a_racily_clean_index() {
    let r = Repo::new("racy");
    let intent = r.ok(
        &["record", "intent", "--title", "Add b"],
        "Why b.\n\n- ac1: b exists\n",
        &[],
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "records"]);
    let plan = json!({"intent": intent, "tasks": [
        {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"}
    ]});
    let p = r.ok(&["plan"], &plan.to_string(), &[]);
    let task = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/b.txt", "b\n");

    // Told not to take optional locks, git leaves the index alone.
    let t = r.racy();
    let v = r.ok(&["verify", &task], "", &[("GIT_OPTIONAL_LOCKS", "0")]);
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(r.index_time(), t, "GIT_OPTIONAL_LOCKS=0 kept the index");

    let v = r.ok(&["verify", &task], "", &[]);
    assert_eq!(v["pass"], true, "{v}");
    assert!(r.index_time() > t, "verify wrote back the refreshed index");

    let t = r.racy();
    r.ok(&["check"], "", &[]);
    assert!(r.index_time() > t, "check wrote back the refreshed index");
}
