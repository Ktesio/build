//! End-to-end: an imported record's `Full text:` and `Source:` lines name
//! the commit that holds the text read, so they still lead somewhere once
//! the documents are deleted; documents no commit holds are listed, and a
//! pin never makes a record read as changed (int-33y1ge).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A repo with no git yet.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-pin-{name}-{}", std::process::id()));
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
    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=T"])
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
    /// Commit everything; the new HEAD.
    fn commit(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
        self.git(&["rev-parse", "HEAD"]).trim().to_string()
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn import(&self, more: &[&str]) -> Value {
        let mut a = vec!["import", "--from", "bmad", "--force", "--json"];
        a.extend(more);
        self.json(&a)
    }
    /// Every record file's text.
    fn records(&self) -> Vec<String> {
        let mut all = Vec::new();
        for d in ["intents", "decisions"] {
            let Ok(dir) = std::fs::read_dir(self.root().join(".ktesio").join(d)) else {
                continue;
            };
            for e in dir {
                all.push(std::fs::read_to_string(e.unwrap().path()).unwrap());
            }
        }
        all
    }
    /// The record files whose `source` starts with `at`.
    fn sourced(&self, at: &str) -> Vec<String> {
        let want = format!("source = \"{at}");
        self.records()
            .into_iter()
            .filter(|t| t.lines().any(|l| l.starts_with(&want)))
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const EPICS: &str = "_bmad-output/planning-artifacts/epics.md";
const STORY: &str = "_bmad-output/implementation-artifacts/1-2-sign-out.md";
const LEDGER: &str = "_bmad-output/implementation-artifacts/deferred-work.md";

fn epics(extra: &str) -> String {
    format!(
        "# Epics

## Epic 1: Sessions

The sign-in and sign-out flows.

### Story 1.1: Sign in

As a user, I want to sign in.

**Acceptance Criteria:**

- A user signs in with a password.{extra}

### Story 1.2: Sign out

As a user, I want to sign out.

**Acceptance Criteria:**

- A user signs out from the menu.
"
    )
}

const STORY_FILE: &str = "# Story 1.2: Sign out

Status: ready-for-dev

## Story

As a user, I want to sign out from any tab.

## Acceptance Criteria

1. The session cookie is cleared.
2. Signing out from one tab signs out every tab.
";

const LEDGER_TEXT: &str = "# Deferred work

## Deferred from: review of 1-2 (2026-08-01)

- The audit log rotates daily without a size cap.
";

/// The documents, as a repo has them before its first import.
fn docs(r: &Repo) {
    r.put(EPICS, &epics(""));
    r.put(STORY, STORY_FILE);
    r.put(LEDGER, LEDGER_TEXT);
}

/// The commit a pointer line naming `path` gives, if any.
fn pin_of(text: &str, path: &str) -> Option<String> {
    text.lines()
        .filter(|l| l.starts_with("Full text: ") || l.starts_with("Source: "))
        .find_map(|l| {
            let rest = l.split_once(": ")?.1;
            let rest = rest.strip_prefix(path)?;
            Some(
                rest.strip_prefix(" at ")
                    .map(|c| c.split(' ').next().unwrap_or("").to_string())
                    .unwrap_or_default(),
            )
        })
}

fn states(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["state"].as_str().unwrap().to_string())
        .collect()
}

/// int-33y1ge#ac1: committed documents pin every record written from them
/// to HEAD, and `git show <commit>:<path>` gives the text they were read
/// from, after the documents are deleted.
#[test]
fn committed_documents_pin_their_records() {
    let r = Repo::new("head");
    r.git(&["init", "-q"]);
    docs(&r);
    let head = r.commit("documents");
    let out = r.import(&[]);
    assert!(out.get("unpinned").is_none(), "{out}");
    let short = &head[..12];
    for (path, at) in [(EPICS, EPICS), (STORY, STORY), (LEDGER, LEDGER)] {
        let recs = r.sourced(at);
        assert!(!recs.is_empty(), "no record from {at}");
        for t in &recs {
            assert_eq!(pin_of(t, path).as_deref(), Some(short), "{t}");
        }
    }
    // The epics file's story section names its line after the pin.
    assert!(
        r.sourced(&format!("{EPICS}@Story 1.1"))
            .iter()
            .any(|t| t.contains(&format!("Full text: {EPICS} at {short} (line "))),
        "{:?}",
        r.sourced(EPICS)
    );
    // The pointer still leads to the text once the documents are gone.
    let story = std::fs::read_to_string(r.root().join(STORY)).unwrap();
    r.git(&["rm", "-rq", "_bmad-output"]);
    r.commit("retire the framework");
    assert_eq!(r.git(&["show", &format!("{short}:./{STORY}")]), story);
}

/// int-33y1ge#ac1, int-33y1ge#ac4: a `Source:` line the document's own
/// text holds is no pointer of the import's: it is neither pinned nor
/// read as one, and the record stays `same`.
#[test]
fn a_documents_own_source_line_is_left_alone() {
    let r = Repo::new("own");
    r.git(&["init", "-q"]);
    let arch = "_bmad-output/planning-artifacts/architecture.md";
    r.put("notes.txt", "where the numbers came from\n");
    r.put(
        arch,
        "# Architecture\n\n## Storage\n\nOne file per record.\nSource: notes.txt\nNo server, arrived at deadbeef1234.\n\n## Search\n\nStatic embeddings.\nIn the binary.\n",
    );
    let head = r.commit("documents");
    r.import(&[]);
    let recs = r.sourced(&format!("{arch}@Storage"));
    assert_eq!(recs.len(), 1, "{:?}", r.records());
    let t = &recs[0];
    assert!(t.contains("\nSource: notes.txt\n"), "{t}");
    assert!(t.contains("arrived at deadbeef1234."), "{t}");
    assert_eq!(pin_of(t, arch).as_deref(), Some(&head[..12]), "{t}");
    r.commit("records");
    let again = r.import(&["--dry-run"]);
    assert!(states(&again).iter().all(|s| s == "same"), "{again}");
}

/// int-33y1ge#ac3: a document no commit holds as read is named by path
/// alone and listed in `unpinned`, in a dry run as in the import; the
/// committed ones still pin.
#[test]
fn uncommitted_documents_are_listed_unpinned() {
    let r = Repo::new("dirty");
    r.git(&["init", "-q"]);
    r.put(EPICS, &epics(""));
    r.put(STORY, STORY_FILE);
    let head = r.commit("documents");
    // Edited since HEAD, and never committed.
    r.put(STORY, &STORY_FILE.replace("every tab", "every open tab"));
    r.put(LEDGER, LEDGER_TEXT);
    let dry = r.import(&["--dry-run"]);
    let want = vec![STORY.to_string(), LEDGER.to_string()];
    let got: Vec<String> = serde_json::from_value(dry["unpinned"].clone()).unwrap();
    assert_eq!(got, want, "{dry}");
    let out = r.import(&[]);
    let got: Vec<String> = serde_json::from_value(out["unpinned"].clone()).unwrap();
    assert_eq!(got, want, "{out}");
    for (path, pin) in [(STORY, ""), (LEDGER, ""), (EPICS, &head[..12])] {
        for t in r.sourced(path) {
            assert_eq!(pin_of(&t, path).as_deref(), Some(pin), "{t}");
        }
    }
    // Outside git there is no commit at all: the import still runs.
    let plain = Repo::new("nogit");
    docs(&plain);
    let out = plain.import(&[]);
    assert_eq!(out["unpinned"].as_array().unwrap().len(), 3, "{out}");
}

/// int-33y1ge#ac4: records written before pins (outside git here) stay
/// `same` once the documents are committed and HEAD moves; a document that
/// changes is rewritten pinned, and its pinned record stays `same` after.
#[test]
fn a_pin_changes_no_record() {
    let r = Repo::new("same");
    docs(&r);
    r.import(&[]);
    let before = r.records().len();
    r.git(&["init", "-q"]);
    r.commit("documents and records");
    r.put("notes.txt", "elsewhere\n");
    r.commit("move HEAD");
    let dry = r.import(&["--dry-run"]);
    assert!(states(&dry).iter().all(|s| s == "same"), "{dry}");
    assert!(dry.get("unpinned").is_none(), "{dry}");
    // A changed story section is rewritten, pinned to the commit holding it.
    r.put(EPICS, &epics("\n- The session survives a restart."));
    let head = r.commit("a check more");
    let out = r.import(&[]);
    let changed: Vec<&Value> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["state"] != "same")
        .collect();
    assert!(!changed.is_empty(), "{out}");
    assert!(
        r.sourced(&format!("{EPICS}@Story 1.1"))
            .iter()
            .any(|t| pin_of(t, EPICS).as_deref() == Some(&head[..12])),
        "{:?}",
        r.sourced(EPICS)
    );
    assert!(r.records().len() > before);
    r.commit("records");
    r.put("notes.txt", "moved again\n");
    r.commit("move HEAD again");
    let again = r.import(&["--dry-run"]);
    assert!(states(&again).iter().all(|s| s == "same"), "{again}");
    // `check` reads the pinned records as their documents too.
    let check = r.json(&["check", "--all", "--json"]);
    assert!(!check.to_string().contains("source-changed"), "{check}");
}

/// int-33y1ge#ac2: `--source-ref` pins to the first named commit that
/// holds the text read, before HEAD, as for documents restored from an
/// archive; a rev that is no commit is a usage error.
#[test]
fn source_ref_names_the_commit_first() {
    let r = Repo::new("ref");
    r.git(&["init", "-q"]);
    docs(&r);
    let archive = r.commit("documents");
    r.git(&["tag", "archive"]);
    // The documents leave the branch, then come back from the archive.
    r.git(&["rm", "-rq", "_bmad-output"]);
    r.put("notes.txt", "retired\n");
    let head = r.commit("retire");
    docs(&r);
    // HEAD holds none of them: without the ref, nothing pins.
    let dry = r.import(&["--dry-run"]);
    assert_eq!(dry["unpinned"].as_array().unwrap().len(), 3, "{dry}");
    let out = r.import(&["--source-ref", "archive"]);
    assert!(out.get("unpinned").is_none(), "{out}");
    for path in [EPICS, STORY, LEDGER] {
        for t in r.sourced(path) {
            assert_eq!(
                pin_of(&t, path).as_deref(),
                Some(&archive[..12]),
                "{t} (HEAD {head})"
            );
        }
    }
    let o = r.run(&[
        "import",
        "--from",
        "bmad",
        "--dry-run",
        "--source-ref",
        "nope",
    ]);
    let dash = r.run(&["import", "--from", "bmad", "--dry-run", "--source-ref=-p"]);
    assert_eq!(dash.status.code(), Some(2));
    assert_eq!(
        o.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("--source-ref nope"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
