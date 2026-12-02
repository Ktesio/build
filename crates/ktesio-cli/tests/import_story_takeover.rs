//! End-to-end: a story file takes over the intent written by hand that
//! stood for its epics-file story, keeping its links, subject and check
//! numbers; a document whose lines only moved keeps its records, and the
//! reply names it.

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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const EPICS: &str = "_bmad-output/planning-artifacts/epics.md";
const STORY: &str = "_bmad-output/implementation-artifacts/2-1-sign-out.md";
const PRD: &str = "_bmad-output/planning-artifacts/prd.md";

/// An epics file with two stories; `note` goes into story 2.1's text,
/// above its criteria.
fn epics(note: &str, days: &str) -> String {
    format!(
        "# Epics

## Epic 2: Sessions

The sign-in and sign-out flows.

### Story 2.1: Sign out

As a user, I want to sign out.
{note}
**Acceptance Criteria:**

- A user signs out from the menu.
- The session cookie is cleared.
- The old tab shows the sign-in page.

### Story 2.2: Remember me

As a user, I want to stay signed in.

**Acceptance Criteria:**

- The remember-me box keeps the session for {days} days.
- Signing out ends a remembered session too.
"
    )
}

/// Story 2.1's own file: two of the hand-written intent's checks, in
/// another order, and one new.
const STORY_FILE: &str = "# Story 2.1: Sign out

Status: ready-for-dev

## Story

As a user, I want to sign out from any tab.

## Acceptance Criteria

1. The session cookie is cleared.
2. A user signs out from the menu.
3. Signing out from one tab signs out every tab.
";

/// A record a person wrote: `links` and `subject` when given.
fn hand(r: &Repo, id: &str, title: &str, links: &str, body: &str) {
    let kind = if id.starts_with("dec-") {
        "decision"
    } else {
        "intent"
    };
    r.put(
        &format!(".ktesio/{kind}s/{id}.md"),
        &format!(
            "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"{title}\"\ncreated = \"2026-11-29\"\n{links}tags = [\"bmad\", \"story\"]\nsubject = \"sessions\"\nref = \"{EPICS}\"\n+++\n\n{body}\n"
        ),
    );
}

/// The dry-run item whose source starts with `at`.
fn item<'a>(v: &'a Value, at: &str) -> &'a Value {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().starts_with(at))
        .unwrap_or_else(|| panic!("no item at {at}: {v}"))
}

fn counts(v: &Value) -> (u64, u64) {
    let n = |k: &str| {
        v["counts"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(c, _)| c.ends_with(k))
            .map(|(_, n)| n.as_u64().unwrap())
            .sum()
    };
    (n(":new"), n(":changed"))
}

/// int-8j5aw6#ac1, int-8j5aw6#ac2
#[test]
fn a_story_file_takes_over_the_intent_written_for_its_story() {
    let r = Repo::new("import-story-takeover");
    r.put(EPICS, &epics("", "30"));
    hand(
        &r,
        "dec-sess01",
        "Sessions live in a cookie",
        "",
        "One cookie.",
    );
    hand(
        &r,
        "int-hand21",
        "2.1: Sign out",
        "links = [\"depends_on:dec-sess01\"]\n",
        "ac1: A user signs out from the menu.\nac2: The session cookie is cleared.\nac3: The old tab shows the sign-in page.",
    );
    // Near miss: another number is never taken over.
    hand(
        &r,
        "int-hand23",
        "2.3: Lock the account",
        "",
        "ac1: Five wrong passwords lock it.",
    );
    let first = r.import();
    let matched = first["matched"].to_string();
    assert!(matched.contains("int-hand21"), "{first}");

    r.put(STORY, STORY_FILE);
    let dry = r.dry();
    let story = item(&dry, STORY);
    assert_eq!(story["state"], "changed", "{dry}");
    assert_eq!(story["old"], "int-hand21", "{dry}");
    assert_eq!(item(&dry, &format!("{EPICS}@Epic 2"))["state"], "changed");
    assert!(!dry.to_string().contains("\"old\":\"int-hand23\""), "{dry}");
    assert_eq!(counts(&dry), (0, 2), "{dry}");

    let out = r.import();
    let id = item(&out, STORY)["id"].as_str().unwrap().to_string();
    let rec = r.read(&format!(".ktesio/intents/{id}.md"));
    assert!(rec.contains("supersedes = [\"int-hand21\"]"), "{rec}");
    assert!(rec.contains("depends_on:dec-sess01"), "{rec}");
    assert!(rec.contains("subject = \"sessions\""), "{rec}");
    // Its checks keep the numbers the hand-written intent gave them; the
    // new one takes a number that intent never held.
    assert!(rec.contains("ac2: The session cookie is cleared."), "{rec}");
    assert!(
        rec.contains("ac1: A user signs out from the menu."),
        "{rec}"
    );
    assert!(
        rec.contains("ac4: Signing out from one tab signs out every tab."),
        "{rec}"
    );
    let epic_id = item(&out, &format!("{EPICS}@Epic 2"))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let epic = r.read(&format!(".ktesio/intents/{epic_id}.md"));
    assert!(epic.contains(&format!("depends_on:{id}")), "{epic}");
    assert!(!epic.contains("int-hand21"), "{epic}");

    let again = r.dry();
    assert_eq!(counts(&again), (0, 0), "{again}");
    // The other intent written by hand is left as it was.
    assert!(
        r.read(".ktesio/intents/int-hand23.md")
            .contains("Five wrong passwords")
    );
}

/// int-8j5aw6#ac2
#[test]
fn a_story_file_keeps_the_numbers_of_the_section_record_it_takes_over() {
    let r = Repo::new("import-story-takeover-section");
    r.put(EPICS, &epics("", "30"));
    r.import();
    r.put(STORY, STORY_FILE);
    let dry = r.dry();
    assert_eq!(item(&dry, STORY)["state"], "changed", "{dry}");
    let out = r.import();
    let id = item(&out, STORY)["id"].as_str().unwrap().to_string();
    let rec = r.read(&format!(".ktesio/intents/{id}.md"));
    assert!(rec.contains("ac2: The session cookie is cleared."), "{rec}");
    assert!(
        rec.contains("ac1: A user signs out from the menu."),
        "{rec}"
    );
    assert!(
        rec.contains("ac4: Signing out from one tab signs out every tab."),
        "{rec}"
    );
    assert_eq!(counts(&r.dry()), (0, 0));
}

/// int-8j5aw6#ac2
#[test]
fn a_story_file_already_recorded_keeps_its_own_numbers() {
    let r = Repo::new("import-story-takeover-live");
    r.put(EPICS, &epics("", "30"));
    r.put(STORY, STORY_FILE);
    r.import();
    // An intent written by hand for the story after its file was imported:
    // it numbers the checks otherwise.
    hand(
        &r,
        "int-hand21",
        "2.1: Sign out",
        "",
        "ac5: A user signs out from the menu.\nac6: The session cookie is cleared.",
    );
    assert_eq!(counts(&r.dry()), (0, 0));
    r.put(
        STORY,
        &format!("{STORY_FILE}4. A signed-out tab shows the sign-in page.\n"),
    );
    let dry = r.dry();
    let story = item(&dry, STORY);
    assert_eq!(story["state"], "changed", "{dry}");
    assert_ne!(story["old"], "int-hand21", "{dry}");
    let out = r.import();
    let id = item(&out, STORY)["id"].as_str().unwrap().to_string();
    let rec = r.read(&format!(".ktesio/intents/{id}.md"));
    // The file's own record gave the numbers, not the intent written by hand.
    assert!(rec.contains("ac1: The session cookie is cleared."), "{rec}");
    assert!(
        rec.contains("ac2: A user signs out from the menu."),
        "{rec}"
    );
    assert!(
        rec.contains("ac4: A signed-out tab shows the sign-in page."),
        "{rec}"
    );
    assert!(!rec.contains("int-hand21"), "{rec}");
}

/// int-8j5aw6#ac5
#[test]
fn a_restatement_that_kept_the_source_says_when_its_status_differs() {
    let r = Repo::new("import-state-drift");
    r.put(EPICS, &epics("", "30"));
    r.put(STORY, STORY_FILE);
    let out = r.import();
    let id = item(&out, STORY)["id"].as_str().unwrap().to_string();
    // A person restates the story as done and keeps the importer's source,
    // so the hash still matches; the file says it is not started.
    let old = r.read(&format!(".ktesio/intents/{id}.md"));
    let tags = old
        .lines()
        .find(|l| l.starts_with("tags = "))
        .unwrap()
        .to_string();
    assert!(tags.contains("status-"), "{old}");
    let done = tags
        .split('"')
        .map(|t| {
            if t.starts_with("status-") {
                "status-done"
            } else {
                t
            }
        })
        .collect::<Vec<_>>()
        .join("\"");
    let restated = old
        .replace(&format!("id = \"{id}\""), "id = \"int-rest21\"")
        .replace(&tags, &format!("supersedes = [\"{id}\"]\n{done}"));
    r.put(".ktesio/intents/int-rest21.md", &restated);
    let dry = r.dry();
    assert_eq!(item(&dry, STORY)["state"], "same", "{dry}");
    assert_eq!(item(&dry, STORY)["id"], "int-rest21", "{dry}");
    let drift = &dry["state_drift"][0];
    assert_eq!(drift["id"], "int-rest21", "{dry}");
    assert_eq!(drift["record"], "status-done", "{dry}");
    assert!(
        drift["document"].as_str().unwrap().starts_with("status-"),
        "{dry}"
    );
    assert_ne!(drift["document"], "status-done", "{dry}");
    // A record whose status matches its document is not named.
    std::fs::remove_file(r.root().join(".ktesio/intents/int-rest21.md")).unwrap();
    assert!(r.dry()["state_drift"].is_null());
}

const PRD_TEXT: &str = "# PRD: Exports

## Functional Requirements

### FR-1: Export a report

A user exports a report as CSV.

- The file names the report and the date.
- An empty report exports a header row.
";

/// int-8j5aw6#ac3, int-8j5aw6#ac4
#[test]
fn records_whose_lines_only_moved_stay_the_same() {
    let r = Repo::new("import-lines-moved");
    r.put(EPICS, &epics("", "30"));
    r.put(PRD, PRD_TEXT);
    r.import();
    let before = r.dry();
    assert_eq!(counts(&before), (0, 0), "{before}");
    assert!(before["lines_moved"].is_null(), "{before}");

    // A dated note above story 2.1's criteria moves every line after it;
    // a comment above the PRD's requirement moves its bullets'.
    r.put(
        EPICS,
        &epics(
            "\n**Note 2026-09-01:** the menu moved to the header.\n",
            "30",
        ),
    );
    r.put(
        PRD,
        &PRD_TEXT.replace(
            "# PRD: Exports\n",
            "# PRD: Exports\n\n<!-- reviewed 2026-09-01 -->\n",
        ),
    );
    let dry = r.dry();
    assert_eq!(counts(&dry), (0, 0), "{dry}");
    let moved: Vec<&str> = dry["lines_moved"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    assert!(moved.contains(&EPICS) && moved.contains(&PRD), "{dry}");
    // `check` reads them the same way.
    let check = r.json(&["check", "--json"]);
    assert!(
        !check["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "source-changed"),
        "{check}"
    );

    // A real change still rewrites, with the lines it has now.
    r.put(
        EPICS,
        &epics(
            "\n**Note 2026-09-01:** the menu moved to the header.\n",
            "14",
        ),
    );
    let dry = r.dry();
    assert_eq!(counts(&dry), (0, 1), "{dry}");
    assert_eq!(
        item(&dry, &format!("{EPICS}@Story 2.2"))["state"],
        "changed"
    );
    let out = r.import();
    let id = item(&out, &format!("{EPICS}@Story 2.2"))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let rec = r.read(&format!(".ktesio/intents/{id}.md"));
    let at = epics(
        "\n**Note 2026-09-01:** the menu moved to the header.\n",
        "14",
    )
    .lines()
    .position(|l| l.contains("14 days"))
    .unwrap()
        + 1;
    assert!(rec.contains(&format!("for 14 days. (line {at})")), "{rec}");
    assert_eq!(counts(&r.dry()), (0, 0));
}
