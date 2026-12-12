//! End-to-end: a story file's own status still wins over its tracker row,
//! and import names every file whose two words disagree.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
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
    fn path(&self) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        )
    }
    /// `ktb` at a terminal, through `script`: what the person sees.
    #[cfg(unix)]
    fn tty(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin)
                .chain(args.iter().copied())
                .map(|a| format!("'{a}'"))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        let mut child = c
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", self.path())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("TERM", "dumb")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // `script` ends when its input does: keep it open until ktb exits.
        let stdin = child.stdin.take();
        let o = child.wait_with_output().unwrap();
        drop(stdin);
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
    }
    fn json(&self, args: &[&str]) -> Value {
        let o = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", self.path())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The tags of the live record imported from `path`.
    fn tags_of(&self, path: &str) -> String {
        let dir = self.root().join(".ktesio/intents");
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let t = std::fs::read_to_string(e.path()).unwrap();
            if t.contains(&format!("source = \"{path}#")) {
                return t
                    .lines()
                    .find(|l| l.starts_with("tags = "))
                    .unwrap_or("")
                    .to_string();
            }
        }
        panic!("no record from {path}");
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";

fn story(status: Option<&str>, title: &str) -> String {
    let s = status.map_or(String::new(), |s| format!("Status: {s}\n\n"));
    format!("# Story {title}\n\n{s}## Acceptance Criteria\n\n1. it works\n")
}

/// int-4t427x#ac1, int-4t427x#ac2: a story file whose own status and
/// tracker row name different states is named, with both words; the
/// record keeps the file's word.
#[test]
fn a_file_and_tracker_row_that_disagree_are_named() {
    let r = Repo::new("import-status-conflicts");
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: done\n  1-2-logout: in-progress\n  1-3-reset: review\n  1-4-cart: done\n  1-5-export: done\n",
    );
    // The tracker moved on; the file still says it is ready.
    r.put(
        &format!("{IA}/1-1-login.md"),
        &story(Some("ready-for-dev"), "1.1: Login"),
    );
    r.put(
        &format!("{IA}/1-2-logout.md"),
        &story(Some("blocked"), "1.2: Logout"),
    );
    // `in-review` and `review` name one state; so do `Done` and `done`.
    r.put(
        &format!("{IA}/1-3-reset.md"),
        &story(Some("in-review"), "1.3: Reset"),
    );
    r.put(
        &format!("{IA}/1-4-cart.md"),
        &story(Some("Done"), "1.4: Cart"),
    );
    // Only the tracker speaks.
    r.put(&format!("{IA}/1-5-export.md"), &story(None, "1.5: Export"));
    let out = r.json(&[
        "import",
        "--from",
        "bmad",
        "--no-statuses",
        "--dry-run",
        "--json",
    ]);
    let c = out["tracker"]["conflicts"]
        .as_array()
        .unwrap_or_else(|| panic!("{out}"));
    let named: Vec<(&str, &str, &str)> = c
        .iter()
        .map(|x| {
            (
                x["file"].as_str().unwrap(),
                x["file_status"].as_str().unwrap(),
                x["tracker"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        named,
        [
            (
                "_bmad-output/implementation-artifacts/1-1-login.md",
                "ready-for-dev",
                "done"
            ),
            (
                "_bmad-output/implementation-artifacts/1-2-logout.md",
                "blocked",
                "in-progress"
            ),
        ],
        "{out}"
    );
    #[cfg(unix)]
    {
        let text = r.tty(&["import", "--from", "bmad", "--no-statuses", "--dry-run"]);
        assert!(
            text.contains("status conflicts (the file's own status is imported; fix the stale one): _bmad-output/implementation-artifacts/1-1-login.md says ready-for-dev, tracker says done; "),
            "{text}"
        );
    }
    // int-4t427x#ac2: the file's own word is the one imported.
    r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    assert!(
        r.tags_of(&format!("{IA}/1-1-login.md"))
            .contains("status-open")
    );
    assert!(
        r.tags_of(&format!("{IA}/1-2-logout.md"))
            .contains("status-on-hold")
    );
    assert!(
        r.tags_of(&format!("{IA}/1-5-export.md"))
            .contains("status-done")
    );
    // A second import still names them and writes nothing.
    let again = r.json(&[
        "import",
        "--from",
        "bmad",
        "--no-statuses",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(
        again["tracker"]["conflicts"].as_array().map(Vec::len),
        Some(2)
    );
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );
}

/// int-4t427x#ac2: with no conflict the reply has no `conflicts` field.
#[test]
fn agreeing_words_name_nothing() {
    let r = Repo::new("import-status-agree");
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: done\n",
    );
    r.put(
        &format!("{IA}/1-1-login.md"),
        &story(Some("done"), "1.1: Login"),
    );
    let out = r.json(&[
        "import",
        "--from",
        "bmad",
        "--no-statuses",
        "--dry-run",
        "--json",
    ]);
    assert!(out["tracker"].get("conflicts").is_none(), "{out}");
}
