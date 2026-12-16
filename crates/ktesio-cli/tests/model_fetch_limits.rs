//! End-to-end: how long each command may spend fetching the embedding
//! model. A fake `curl` first on PATH logs its arguments and fails, as a
//! dead network does. Cites int-gr9eha.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

const QUICK: &str = "--retry 0 --connect-timeout 3 --max-time 30";
/// int-6215cs#ac1: a stall ends after 30 s, and no retry starts once one
/// try's time is up.
const FULL: &str = "--retry 2 --connect-timeout 10 --max-time 600 --retry-max-time 600 --speed-limit 1024 --speed-time 30";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-fetch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let r = Repo { dir };
        for d in ["repo/src", "home", "bin"] {
            std::fs::create_dir_all(r.dir.join(d)).unwrap();
        }
        let curl = r.dir.join("bin/curl");
        exe::write_exe(
            &curl,
            "#!/bin/sh\necho \"$*\" >> \"$FAKE_CURL_LOG\"\necho 'curl: (28) Connection timed out' >&2\nexit 28\n",
        );
        std::fs::write(r.root().join("src/a.rs"), "pub fn alpha_one() {}\n").unwrap();
        if name != "init" {
            std::fs::write(r.root().join("ktesio.toml"), "").unwrap();
        }
        r.git(&["init", "-q"]);
        r.git(&["add", "-A"]);
        r.git(&[
            "-c",
            "user.email=t@e",
            "-c",
            "user.name=T",
            "commit",
            "-qm",
            "start",
        ]);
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
        assert!(o.status.success(), "git {args:?}");
    }
    fn run(&self, args: &[&str]) -> Output {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs = vec![self.dir.join("bin")];
        dirs.extend(std::env::split_paths(&path));
        Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("kh"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("KTESIO_HF_ENDPOINT", "https://ktesio.invalid")
            .env("FAKE_CURL_LOG", self.dir.join("curl.log"))
            .env("PATH", std::env::join_paths(dirs).unwrap())
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The curl calls so far, one line of arguments each; clears the log.
    fn curls(&self) -> Vec<String> {
        let log = self.dir.join("curl.log");
        let got = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_file(&log);
        got.lines().map(str::to_string).collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-gr9eha#ac8: a sync another command runs (pack, recall) tries the
/// model once, with no retry, a 3 s connect limit and a short time limit,
/// and not again within the hour; `ktb sync` fetches with the full limits
/// every time it finds the model missing.
#[test]
fn implicit_syncs_fetch_briefly_and_ktb_sync_fully() {
    let r = Repo::new("implicit");
    r.json(&["pack", "alpha", "--json"]);
    let calls = r.curls();
    assert_eq!(calls.len(), 1, "one try, the first file fails: {calls:?}");
    assert!(calls[0].contains(QUICK), "{}", calls[0]);
    assert!(calls[0].contains("https://ktesio.invalid/"), "{}", calls[0]);

    r.json(&["recall", "--text", "alpha", "--json"]);
    assert_eq!(r.curls(), Vec::<String>::new(), "tried within the hour");

    let out = r.json(&["sync", "--json"]);
    let calls = r.curls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].contains(FULL), "{}", calls[0]);
    let e = out["embeddings"].as_str().unwrap();
    assert!(e.starts_with("off (fetch https://ktesio.invalid/"), "{e}");

    r.json(&["sync", "--json"]);
    assert_eq!(r.curls().len(), 1, "ktb sync tries every time");
}

/// int-gr9eha#ac8: `ktb init` fetches the model with the full limits after
/// writing its files; a failed fetch is a note, not a failure, and doctor
/// then says the model was not fetched without fetching it.
#[test]
fn init_fetches_the_model_and_a_failure_is_a_note() {
    let r = Repo::new("init");
    let out = r.json(&["init", "--host", "claude", "--json"]);
    assert!(r.root().join("ktesio.toml").is_file());
    let calls = r.curls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].contains(FULL), "{}", calls[0]);
    let e = out["embeddings"].as_str().unwrap();
    assert!(
        e.starts_with("off (model not fetched: fetch https://ktesio.invalid/")
            && e.ends_with("; run ktb sync)"),
        "{e}"
    );

    r.json(&["init", "--host", "claude", "--json"]);
    assert_eq!(r.curls().len(), 1, "init tries while the model is missing");

    assert!(
        r.json(&["init", "--host", "claude", "--dry-run", "--json"])["embeddings"].is_null(),
        "a dry run fetches nothing"
    );
    assert_eq!(r.curls(), Vec::<String>::new());

    r.json(&["sync", "--json"]);
    r.curls();
    let o = r.run(&["doctor", "--json"]);
    let doc: Value = serde_json::from_slice(&o.stdout).unwrap();
    let row = doc["ktesio"]
        .as_array()
        .and_then(|rows| rows.iter().find(|c| c["name"] == "embeddings"))
        .unwrap_or_else(|| panic!("no embeddings row: {doc}"));
    assert_eq!(row["how"], "model not fetched: run ktb sync", "{row}");
    assert_eq!(r.curls(), Vec::<String>::new(), "doctor stays offline");
}
