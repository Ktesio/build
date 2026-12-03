//! End-to-end: an epics-file story that an intent written by hand stands
//! for (#192). When the story's own file takes that intent over, the
//! section's lines the file's record does not hold are listed, whatever
//! the old intent held; until then, an edit to the section makes its epic
//! `changed`.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-handsec-{name}-{}", std::process::id()));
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
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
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
    fn dry(&self) -> Value {
        self.json(&["import", "--from", "bmad", "--dry-run", "--json"])
    }
    fn import(&self) -> Value {
        self.json(&["import", "--from", "bmad", "--json"])
    }
    /// An intent a person wrote for story 2.1, copying its section: its
    /// title opens with the story's number, its `ref` names the epics file.
    fn hand(&self) {
        self.put(
            ".ktesio/intents/int-hand21.md",
            &format!(
                "+++\nid = \"int-hand21\"\nkind = \"intent\"\ntitle = \"2.1: Sign out\"\ncreated = \"2026-11-29\"\ntags = [\"bmad\", \"story\", \"import-gap\"]\nref = \"{EPICS}\"\n+++\n\nAs a user, I want to sign out.\n\nDepends on: Story 1.5 (the session store; ruled D-5).\n\nac1: A user signs out from the menu.\nac2: The session cookie is cleared.\nac3: The old tab shows the sign-in page.\n"
            ),
        );
    }
    /// Rewrite the `source` of the record with id `id` by `f`.
    fn resource(&self, id: &str, f: impl Fn(&str) -> String) {
        let path = format!(".ktesio/intents/{id}.md");
        let rec = self.read(&path);
        let line = rec.lines().find(|l| l.starts_with("source = ")).unwrap();
        self.put(&path, &rec.replace(line, &f(line)));
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const EPICS: &str = "_bmad-output/planning-artifacts/epics.md";
const STORY: &str = "_bmad-output/implementation-artifacts/2-1-sign-out.md";
const STORY22: &str = "_bmad-output/implementation-artifacts/2-2-remember-me.md";
const EPIC: &str = "_bmad-output/planning-artifacts/epics.md@Epic 2";

/// An epics file; `note` goes after story 2.1's dependency.
fn epics(note: &str) -> String {
    format!(
        "# Epics

## Epic 2: Sessions

The sign-in and sign-out flows.

### Story 2.1: Sign out

As a user, I want to sign out.

Depends on: Story 1.5 (the session store; ruled D-5).
{note}
**Acceptance Criteria:**

- A user signs out from the menu.
- The session cookie is cleared.
- The old tab shows the sign-in page.

### Story 2.2: Remember me

As a user, I want to stay signed in.

**Acceptance Criteria:**

- The remember-me box keeps the session for 30 days.
"
    )
}

/// Story 2.1's own file: two of the three checks, and one new.
const STORY_FILE: &str = "# Story 2.1: Sign out

Status: ready-for-dev

## Story

As a user, I want to sign out.

## Acceptance Criteria

1. The session cookie is cleared.
2. A user signs out from the menu.
3. Signing out from one tab signs out every tab.
";

const STORY22_FILE: &str = "# Story 2.2: Remember me

Status: ready-for-dev

## Acceptance Criteria

1. The remember-me box keeps the session for 30 days.
";

const AMENDED: &str = "**AMENDED 2026-11-22:** waits on Story 3.1 before its GO.\n";

/// The item whose source starts with `at`.
fn item<'a>(v: &'a Value, at: &str) -> &'a Value {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().starts_with(at))
        .unwrap_or_else(|| panic!("no item at {at}: {v}"))
}

fn all_same(v: &Value) -> bool {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["state"] == "same")
}

fn strings(v: &Value) -> Vec<String> {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

/// int-k8bcxp#ac1: the story's file takes over the intent written by hand
/// that copied its section, and lists the section's lines its own record
/// does not hold: the dependency and its ruling, though the old intent
/// held them. A check the old intent had is listed as removed, not as
/// dropped text; lines the new record holds and labels are not listed.
#[test]
fn a_takeover_lists_lines_only_the_hand_written_intent_held() {
    let r = Repo::new("takeover");
    r.put(EPICS, &epics(AMENDED));
    r.hand();
    let first = r.import();
    assert!(
        first["matched"].to_string().contains("int-hand21"),
        "{first}"
    );
    r.put(STORY, STORY_FILE);
    let dry = r.dry();
    let story = item(&dry, STORY);
    assert_eq!(story["state"], "changed", "{dry}");
    assert_eq!(story["old"], "int-hand21", "{dry}");
    let dropped = strings(&story["changes"]["text_dropped"]);
    assert!(
        dropped
            .iter()
            .any(|l| l.contains("Story 1.5") && l.contains("D-5")),
        "{dropped:?}"
    );
    assert!(
        dropped.iter().any(|l| l.contains("waits on Story 3.1")),
        "{dropped:?}"
    );
    assert!(
        strings(&story["changes"]["checks_removed"])
            .iter()
            .any(|c| c.contains("old tab")),
        "{dry}"
    );
    assert!(
        !dropped.iter().any(|l| l.contains("old tab")
            || l.contains("cookie")
            || l.contains("sign out.")
            || l.contains("Acceptance Criteria")),
        "{dropped:?}"
    );
    // The import lists the same, and a re-import is all `same`.
    let out = r.import();
    assert_eq!(
        strings(&item(&out, STORY)["changes"]["text_dropped"]),
        dropped
    );
    assert!(all_same(&r.dry()), "{}", r.dry());
}

/// int-k8bcxp#ac2: a story an intent written by hand stands for has its
/// section's digest in its epic's `source`, after an `h`: an edit there
/// makes the epic `changed`, naming its section, and `check` warns until
/// the import. The intent written by hand is not rewritten.
#[test]
fn an_edit_to_a_hand_matched_section_changes_its_epic() {
    let r = Repo::new("edit");
    r.put(EPICS, &epics(""));
    r.hand();
    let out = r.import();
    let epic = item(&out, EPIC)["source"].as_str().unwrap().to_string();
    assert!(epic.rsplit_once('#').unwrap().1.contains(".h"), "{epic}");
    assert!(all_same(&r.dry()), "{}", r.dry());
    let hand = r.read(".ktesio/intents/int-hand21.md");
    r.put(EPICS, &epics(AMENDED));
    let dry = r.dry();
    let e = item(&dry, EPIC);
    assert_eq!(e["state"], "changed", "{dry}");
    assert!(
        e["changes"]["section"]
            .as_str()
            .unwrap_or("")
            .starts_with(EPIC),
        "{dry}"
    );
    let check = r.json(&["check", "--all", "--json"]);
    assert!(check.to_string().contains("source-changed"), "{check}");
    r.import();
    assert!(all_same(&r.dry()), "{}", r.dry());
    let check = r.json(&["check", "--all", "--json"]);
    assert!(!check.to_string().contains("source-changed"), "{check}");
    assert_eq!(r.read(".ktesio/intents/int-hand21.md"), hand);
}

/// int-k8bcxp#ac3: an epic record written before hand-matched digests
/// (no `h` part: no digest at all, or only its story files') stays `same`
/// and is not rewritten, in `import` and `check`.
#[test]
fn an_epic_written_before_the_hand_digest_stays() {
    for with_file in [false, true] {
        let r = Repo::new(if with_file { "legacy-mixed" } else { "legacy" });
        r.put(EPICS, &epics(""));
        if with_file {
            r.put(STORY22, STORY22_FILE);
        }
        r.hand();
        let out = r.import();
        let id = item(&out, EPIC)["id"].as_str().unwrap().to_string();
        // As a ktb before hand-matched digests wrote it.
        r.resource(&id, |line| {
            let (head, d) = line.trim_end_matches('"').rsplit_once('.').unwrap();
            let files = d.split_once('h').unwrap().0;
            assert_eq!(files.len(), if with_file { 8 } else { 0 }, "{line}");
            if files.is_empty() {
                format!("{head}\"")
            } else {
                format!("{head}.{files}\"")
            }
        });
        let dry = r.dry();
        assert!(all_same(&dry), "{dry}");
        let check = r.json(&["check", "--all", "--json"]);
        assert!(!check.to_string().contains("source-changed"), "{check}");
    }
}
