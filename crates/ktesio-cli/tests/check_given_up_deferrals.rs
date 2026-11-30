//! End-to-end: `check` reads an imported deferred entry's title for its
//! mark, and takes a mark that says the work went elsewhere.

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
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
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
    /// An intent as import writes a deferred entry, still open.
    fn intent(&self, id: &str, title: &str) {
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"{title}\"\ncreated = \"2026-11-30\"\ntags = [\"bmad\", \"deferred\", \"status-open\"]\n+++\n\nWhy.\n"
            ),
        );
    }
    fn json(&self, args: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-xg0qss#ac1, int-xg0qss#ac2: the titles a ledger's entries came in
/// with. Each of the first five says the work was given up or went
/// elsewhere; the rest only use such a word.
#[test]
fn check_warns_about_deferred_entries_marked_given_up() {
    let r = Repo::new("check-given-up-deferrals");
    let marked = [
        (
            "int-b00001",
            "Deferred: SUPERSEDED 2026-10-07 by spec-9-2-sessions",
            "SUPERSEDED",
        ),
        (
            "int-b00002",
            "Deferred: SUPERSEDED 2026-08-14 by the accepted HACR-E8 proposal",
            "SUPERSEDED",
        ),
        (
            "int-b00003",
            "Deferred: HANDED TO HACR-12.6, for its AC2",
            "HANDED TO HACR-12.6",
        ),
        (
            "int-b00004",
            "Deferred: Session tokens are not rotated → MOVED to HACR-6.9's AC4",
            "MOVED to HACR-6.9's",
        ),
        (
            "int-b00005",
            "Deferred: CHARTERED as HACR-14.8",
            "CHARTERED as HACR-14.8",
        ),
    ];
    for (id, title, _) in marked {
        r.intent(id, title);
    }
    for (id, title) in [
        ("int-b00006", "Deferred: NOT CHARTERED — the owner keeps it"),
        ("int-b00007", "Deferred: NOT DONE HERE: the audit export"),
        (
            "int-b00008",
            "Deferred: WRITTEN, NOT APPLIED — the retention change",
        ),
        (
            "int-b00009",
            "Deferred: OPEN (low) — A SUPERSEDED MEMORY SNAPSHOT is read at start",
        ),
    ] {
        r.intent(id, title);
    }
    // #88's own intent: the words end a phrase, they are no mark.
    r.intent(
        "int-b00010",
        "check flags a live intent titled SUPERSEDED or NOT PURSUED",
    );

    let v = r.json(&["check", "--json"]);
    let found: Vec<&Value> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "dropped")
        .collect();
    let mut ids: Vec<&str> = found.iter().map(|f| f["id"].as_str().unwrap()).collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            "int-b00001",
            "int-b00002",
            "int-b00003",
            "int-b00004",
            "int-b00005"
        ],
        "{v}"
    );
    for (id, title, mark) in marked {
        let m = found
            .iter()
            .find(|f| f["id"] == id)
            .and_then(|f| f["msg"].as_str())
            .unwrap();
        assert!(m.contains(title), "{m}");
        assert!(m.contains(&format!("marked {mark} in its title")), "{m}");
    }
}

/// int-xg0qss#ac3: an epics story whose heading says it moved arrives as
/// history, so import and `check` read the heading alike.
#[test]
fn a_story_headed_moved_arrives_as_history() {
    let r = Repo::new("import-story-moved");
    r.put(
        "_bmad-output/planning-artifacts/epics.md",
        "# Shop\n\n## Epic 3: Sessions\n\n### Story 3.1: Sign in\n\nA user signs in.\n\n### Story 3.2: MOVED to 4.1 — token rotation\n\nTokens rotate.\n",
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let items = out["items"].as_array().unwrap();
    let at = |at: &str| {
        items
            .iter()
            .find(|i| i["source"].as_str().unwrap().contains(at))
            .unwrap_or_else(|| panic!("no record from {at}: {out}"))
    };
    let story = at("epics.md@Story 3.2");
    let history = at("epics.md@dropped/Story 3.2");
    assert_eq!(history["kind"], "decision", "{out}");
    let text = std::fs::read_to_string(r.root().join(format!(
        ".ktesio/decisions/{}.md",
        history["id"].as_str().unwrap()
    )))
    .unwrap();
    assert!(text.contains(story["id"].as_str().unwrap()), "{text}");
    assert!(text.contains("\"history\""), "{text}");
    assert!(!out.to_string().contains("dropped/Story 3.1"), "{out}");
    let check = r.json(&["check", "--json"]);
    assert!(
        !check["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "dropped"),
        "{check}"
    );
}
