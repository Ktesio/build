//! End-to-end: text an import would leave in no record is named or kept.
//! An epics-file section whose story has its own file: its lines the
//! takeover drops are listed, and a later edit there makes the story and
//! its epic `changed` (int-rm0p4w). A long ledger entry keeps the dated
//! status lines written in its middle.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-unheld-{name}-{}", std::process::id()));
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
    /// The record file of the item at `at` in an import's reply.
    fn record(&self, out: &Value, at: &str) -> String {
        let id = item(out, at)["id"].as_str().unwrap().to_string();
        self.read(&format!(".ktesio/intents/{id}.md"))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const EPICS: &str = "_bmad-output/planning-artifacts/epics.md";
const STORY: &str = "_bmad-output/implementation-artifacts/2-1-sign-out.md";
const LEDGER: &str = "_bmad-output/implementation-artifacts/deferred-work.md";

/// An epics file whose story 2.1 depends on `dep`, with `note` after it.
fn epics(dep: &str, note: &str) -> String {
    format!(
        "# Epics

## Epic 2: Sessions

The sign-in and sign-out flows.

### Story 2.1: Sign out

As a user, I want to sign out.

Depends on: Story {dep} (the session store).
{note}
**Acceptance Criteria:**

- A user signs out from the menu.
- The session cookie is cleared.

### Story 2.2: Remember me

As a user, I want to stay signed in.

**Acceptance Criteria:**

- The remember-me box keeps the session for 30 days.
"
    )
}

const STORY_FILE: &str = "# Story 2.1: Sign out

Status: ready-for-dev

## Story

As a user, I want to sign out from any tab.

## Acceptance Criteria

1. The session cookie is cleared.
2. A user signs out from the menu.
3. Signing out from one tab signs out every tab.
";

const AMENDED: &str = "**AMENDED 2026-11-22:** waits on Story 3.1 before its GO.\n";

/// The dry-run item whose source starts with `at`.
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

/// int-rm0p4w#ac1, int-k8bcxp#ac1: a story's file that takes over its
/// section's record lists the section's lines its own record does not
/// hold: the moved dependency and the GO edge, not the checks it keeps.
#[test]
fn a_takeover_lists_the_section_lines_it_drops() {
    let r = Repo::new("takeover");
    r.put(EPICS, &epics("1.4", ""));
    r.import();
    // The branch amends the section and adds the story's own file.
    r.put(EPICS, &epics("1.5", AMENDED));
    r.put(STORY, STORY_FILE);
    let dry = r.dry();
    let story = item(&dry, STORY);
    assert_eq!(story["state"], "changed", "{dry}");
    let dropped: Vec<String> =
        serde_json::from_value(story["changes"]["text_dropped"].clone()).unwrap();
    assert!(
        dropped.iter().any(|l| l.contains("Story 1.5")),
        "{dropped:?}"
    );
    assert!(
        dropped.iter().any(|l| l.contains("waits on Story 3.1")),
        "{dropped:?}"
    );
    // Lines the story's record holds are not dropped, nor is a label. The
    // story line it words otherwise is (int-k8bcxp#ac1).
    assert!(
        !dropped
            .iter()
            .any(|l| l.contains("cookie") || l.contains("Acceptance Criteria")),
        "{dropped:?}"
    );
    assert!(
        dropped.iter().any(|l| l.contains("sign out.")),
        "{dropped:?}"
    );
    assert_eq!(item(&dry, &format!("{EPICS}@Epic 2"))["state"], "changed");
    r.import();
    assert!(all_same(&r.dry()), "{}", r.dry());
}

/// int-rm0p4w#ac2: once a story is read from its own file, an edit to its
/// epics-file section makes the story and its epic `changed`, names the
/// section, and `check` warns until the import.
#[test]
fn an_edit_to_a_taken_over_section_is_a_change() {
    let r = Repo::new("edit");
    r.put(EPICS, &epics("1.4", ""));
    r.put(STORY, STORY_FILE);
    r.import();
    assert!(all_same(&r.dry()));
    r.put(EPICS, &epics("1.4", AMENDED));
    let dry = r.dry();
    let story = item(&dry, STORY);
    assert_eq!(story["state"], "changed", "{dry}");
    assert!(
        story["changes"]["section"]
            .as_str()
            .unwrap_or("")
            .starts_with(&format!("{EPICS}@Story 2.1")),
        "{dry}"
    );
    assert_eq!(item(&dry, &format!("{EPICS}@Epic 2"))["state"], "changed");
    let check = r.json(&["check", "--all", "--json"]);
    assert!(check.to_string().contains("source-changed"), "{check}");
    let out = r.import();
    let rec = r.record(&out, STORY);
    assert!(rec.contains("ac3: Signing out from one tab"), "{rec}");
    assert!(all_same(&r.dry()), "{}", r.dry());
    let check = r.json(&["check", "--all", "--json"]);
    assert!(!check.to_string().contains("source-changed"), "{check}");
}

/// int-rm0p4w#ac3: a story record written before section digests (its
/// `source` ends at the hash) stays `same`: nothing is rewritten.
#[test]
fn a_record_without_a_section_digest_stays() {
    let r = Repo::new("legacy");
    r.put(EPICS, &epics("1.4", ""));
    r.put(STORY, STORY_FILE);
    let out = r.import();
    // As a ktb without section digests wrote them: the story's and the
    // epic's `source` end at the hash.
    for at in [STORY, &format!("{EPICS}@Epic 2")] {
        let id = item(&out, at)["id"].as_str().unwrap().to_string();
        let path = format!(".ktesio/intents/{id}.md");
        let rec = r.read(&path);
        let line = rec
            .lines()
            .find(|l| l.starts_with("source = "))
            .unwrap()
            .to_string();
        let (head, digest) = line.trim_end_matches('"').rsplit_once('.').unwrap();
        assert_eq!(digest.len(), 8, "{line}");
        r.put(&path, &rec.replace(&line, &format!("{head}\"")));
    }
    let dry = r.dry();
    assert!(all_same(&dry), "{dry}");
    let check = r.json(&["check", "--all", "--json"]);
    assert!(!check.to_string().contains("source-changed"), "{check}");
}

/// int-rm0p4w#ac2: a story two epics files write keeps both sections in
/// its digest: an edit to the second makes it `changed` too.
#[test]
fn a_story_in_two_epics_files_reads_both_sections() {
    let r = Repo::new("two");
    let other = "_bmad-output/planning-artifacts/epics-auth.md";
    r.put(EPICS, &epics("1.4", ""));
    r.put(other, &epics("1.4", "").replace("Sessions", "Auth"));
    r.put(STORY, STORY_FILE);
    r.import();
    assert!(all_same(&r.dry()), "{}", r.dry());
    r.put(other, &epics("1.4", AMENDED).replace("Sessions", "Auth"));
    let dry = r.dry();
    assert_eq!(item(&dry, STORY)["state"], "changed", "{dry}");
    r.import();
    assert!(all_same(&r.dry()), "{}", r.dry());
}

/// A ledger entry well past 1,800 bytes, with dated status lines in its
/// middle and one at its end.
fn ledger() -> String {
    let filler = |what: &str| {
        (1..=6)
            .map(|n| format!("  The {what} note {n} says the rotation job reads every shard and writes a summary row per tenant."))
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        "# Deferred work

## Deferred from: review of 3-2 (2026-08-02)

- The audit log rotates daily without a size cap, so a busy tenant fills the disk.
{}
{}
{}
  UPDATED 2026-09-03 (story 3.4 build): the cap is 10 MB per tenant, not yet per shard.
{}
  **SETTLED 2026-09-10 (review):** the rotation runs hourly and the cap holds per shard.
{}
  Corrected 2026-09-11: the summary row is written once per run, not per shard.
{}
  CLOSED 2026-09-12 by story 3.5.
",
        filler("first"),
        filler("second"),
        filler("more"),
        filler("third"),
        filler("fourth"),
        filler("fifth"),
    )
}

/// int-rm0p4w#ac4: a long entry's record keeps every dated status line,
/// those in its middle too, and its re-import is `same`.
#[test]
fn a_long_entry_keeps_its_dated_status_lines() {
    let r = Repo::new("ledger");
    let text = ledger();
    assert!(text.len() > 3_000, "{}", text.len());
    r.put(LEDGER, &text);
    let out = r.import();
    let rec = r.record(&out, LEDGER);
    for line in [
        "UPDATED 2026-09-03 (story 3.4 build): the cap is 10 MB per tenant, not yet per shard.",
        "SETTLED 2026-09-10 (review): the rotation runs hourly and the cap holds per shard.",
        "Corrected 2026-09-11: the summary row is written once per run, not per shard.",
        "CLOSED 2026-09-12 by story 3.5.",
    ] {
        assert!(rec.contains(line), "{line} not in {rec}");
    }
    // The head runs out before the first status line: that much is cut.
    assert!(!rec.contains("The more note 6"), "{rec}");
    assert!(rec.contains("bytes left out here"), "{rec}");
    assert!(rec.len() < 8 * 1024, "{}", rec.len());
    assert!(all_same(&r.dry()), "{}", r.dry());
}
