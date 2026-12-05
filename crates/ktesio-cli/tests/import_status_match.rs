//! End-to-end: import maps a source status word to the repo's `[[status]]`
//! names and aliases (#203). An unmatched word gets no status tag and is
//! listed under `statuses.unmatched`; with no `[[status]]` import reads
//! the built-in words as before.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str, toml: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-imst-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", &format!("[index]\nmodel = \"off\"\n{toml}"));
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
    fn json(&self, args: &[&str], stdin: &str) -> Value {
        use std::io::Write;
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
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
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
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn import(&self, extra: &[&str]) -> Value {
        let mut a = vec!["import", "--from", "bmad", "--no-statuses"];
        a.extend(extra);
        self.json(&a, "")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";

const HERONIS: &str = "[[status]]\nname = \"backlog\"\n[[status]]\nname = \"ready-for-dev\"\n[[status]]\nname = \"in-progress\"\nactive = true\n[[status]]\nname = \"review\"\nnext = false\naliases = [\"in-review\"]\n[[status]]\nname = \"merged\"\ndone = true\n[[status]]\nname = \"deployed\"\ndone = true\n[[status]]\nname = \"done\"\ndone = true\n";

fn story(status: &str, title: &str) -> String {
    format!("# Story {title}\n\nStatus: {status}\n\n## Acceptance Criteria\n\n1. It works.\n")
}

impl Repo {
    /// The status tags of the live record imported from `file`.
    fn statuses_of(&self, file: &str) -> Vec<String> {
        for e in std::fs::read_dir(self.root().join(".ktesio/intents"))
            .unwrap()
            .flatten()
        {
            let t = std::fs::read_to_string(e.path()).unwrap();
            if t.contains(&format!("source = \"{IA}/{file}#")) {
                let tags = t.lines().find(|l| l.starts_with("tags = ")).unwrap_or("");
                return tags
                    .split('"')
                    .filter_map(|x| x.strip_prefix("status-"))
                    .map(|x| format!("status-{x}"))
                    .collect();
            }
        }
        panic!("no record from {file}");
    }
}

/// int-qn0s8w#ac11: in a repo with `[[status]]`, a tracker word names a
/// status by name or alias (`in-review` is `review`; `Ready for Dev - see
/// #12` opens with `ready-for-dev`), a word no status names gets no status
/// tag and is listed with its count and files, on a dry run and a real run.
#[test]
fn tracker_word_maps_through_alias_and_unmatched_is_listed() {
    let r = Repo::new("alias", HERONIS);
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: in-review\n  1-2-logout: Ready for Dev - see #12\n  1-3-audit: QA sign-off\n  1-4-trace: QA sign-off\n",
    );
    for (f, t) in [
        ("1-1-login.md", "1.1: Login"),
        ("1-2-logout.md", "1.2: Logout"),
        ("1-3-audit.md", "1.3: Audit"),
        ("1-4-trace.md", "1.4: Trace"),
    ] {
        r.put(
            &format!("{IA}/{f}"),
            &format!("# Story {t}\n\n## Acceptance Criteria\n\n1. It works.\n"),
        );
    }
    let want = json!([{
        "word": "qa-sign-off",
        "count": 2,
        "files": [format!("{IA}/1-3-audit.md"), format!("{IA}/1-4-trace.md")],
    }]);
    let dry = r.import(&["--dry-run"]);
    assert_eq!(dry["statuses"]["unmatched"], want, "{dry}");

    let out = r.import(&[]);
    assert_eq!(out["statuses"]["unmatched"], want, "{out}");
    assert_eq!(r.statuses_of("1-1-login.md"), ["status-review"]);
    assert_eq!(r.statuses_of("1-2-logout.md"), ["status-ready-for-dev"]);
    assert!(r.statuses_of("1-3-audit.md").is_empty());
    assert!(r.statuses_of("1-4-trace.md").is_empty());
}

/// int-qn0s8w#ac11: a file's own word is matched too (`Merged` names
/// merged), and the tracker/file conflict compares the repo's statuses, so
/// `in-review` against `review` is no conflict while `merged` against
/// `done` is.
#[test]
fn file_words_map_and_alias_is_no_conflict() {
    let r = Repo::new("file", HERONIS);
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: review\n  1-2-logout: done\n",
    );
    r.put(
        &format!("{IA}/1-1-login.md"),
        &story("in-review", "1.1: Login"),
    );
    r.put(
        &format!("{IA}/1-2-logout.md"),
        &story("Merged", "1.2: Logout"),
    );
    let out = r.import(&[]);
    assert_eq!(r.statuses_of("1-1-login.md"), ["status-review"], "{out}");
    assert_eq!(r.statuses_of("1-2-logout.md"), ["status-merged"], "{out}");
    let conflicts = out["tracker"]["conflicts"].as_array().unwrap();
    let files: Vec<&str> = conflicts
        .iter()
        .map(|c| c["file"].as_str().unwrap())
        .collect();
    assert_eq!(files, [format!("{IA}/1-2-logout.md")], "{out}");
    // Nothing unmatched, so the report is left out (int-qn0s8w#ac11).
    assert!(out["statuses"]["unmatched"].is_null(), "{out}");
}

/// int-qn0s8w#ac1: with no `[[status]]` import reads the built-in words as
/// before: `in-review` is `in-progress`, an unknown word gets no tag, and
/// the reply has no `statuses` at all.
#[test]
fn no_status_tables_reads_the_built_in_words() {
    let r = Repo::new("plain", "");
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: in-review\n  1-2-logout: ready-for-dev\n  1-3-audit: QA sign-off\n",
    );
    for (f, t) in [
        ("1-1-login.md", "1.1: Login"),
        ("1-2-logout.md", "1.2: Logout"),
        ("1-3-audit.md", "1.3: Audit"),
    ] {
        r.put(
            &format!("{IA}/{f}"),
            &format!("# Story {t}\n\n## Acceptance Criteria\n\n1. It works.\n"),
        );
    }
    let out = r.import(&[]);
    assert_eq!(r.statuses_of("1-1-login.md"), ["status-in-progress"]);
    assert_eq!(r.statuses_of("1-2-logout.md"), ["status-open"]);
    assert!(r.statuses_of("1-3-audit.md").is_empty());
    assert!(out.get("statuses").is_none(), "{out}");
}
