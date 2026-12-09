//! End-to-end: a re-import leaves alone the documents whose imported
//! records a record written by hand superseded (Ktesio/build#235).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio/intents")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio/decisions")).unwrap();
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
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    fn json(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn import(&self, dry: bool) -> Value {
        let mut args = vec!["import", "--from", "speckit", "--json"];
        if dry {
            args.push("--dry-run");
        }
        self.json(&args, "")
    }
    /// A record written by hand, as `ktb record` writes it.
    fn record(&self, kind: &str, title: &str, extra: &[&str]) -> String {
        let mut args = vec!["record", kind, "--title", title, "--json"];
        args.extend_from_slice(extra);
        self.json(&args, "Kept as the past by hand.\n")["id"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn records(&self) -> usize {
        ["intents", "decisions"]
            .iter()
            .map(|d| {
                std::fs::read_dir(self.root().join(".ktesio").join(d))
                    .unwrap()
                    .count()
            })
            .sum()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn items(out: &Value) -> &Vec<Value> {
    out["items"].as_array().unwrap()
}

fn not_same(out: &Value) -> Vec<String> {
    items(out)
        .iter()
        .filter(|i| i["state"] != "same")
        .map(|i| format!("{} {} {}", i["state"], i["kind"], i["title"]))
        .collect()
}

const CONSTITUTION: &str = "# Project Constitution\n\n## Small Steps\n\nEvery change MUST land in small steps.\n\nRationale: a small step is easy to review.\n\n## Plain Words\n\nDocs MUST use plain words.\n\nRationale: readers come from many teams.\n";

/// A spec long enough that the importer now cuts its checks into one part
/// per story.
fn long_spec(status: &str) -> String {
    let mut s = format!(
        "# Feature Specification: Old sync\n\n**Status**: {status}\n\n## User Scenarios & Testing\n\n"
    );
    for n in 1..=4 {
        s.push_str(&format!(
            "### User Story {n} - Sync step {n} (Priority: P1)\n\nStory {n} keeps the mirror in step.\n\n**Acceptance Scenarios**:\n\n"
        ));
        for k in 1..=10 {
            s.push_str(&format!(
                "{k}. **Given** a mirror with {k} pending changes in story {n}, **When** the sync runs on its schedule, **Then** every one of the {k} changes reaches the mirror in order.\n"
            ));
        }
        s.push('\n');
    }
    s.push_str("## Requirements\n\n### Functional Requirements\n\n");
    for k in 1..=5 {
        s.push_str(&format!(
            "- **FR-00{k}**: The system MUST keep requirement {k} of the mirror.\n"
        ));
    }
    s
}

/// The spec's one intent as an older ktb wrote it, before long documents
/// were cut into parts.
fn old_intent(status: &str) -> String {
    format!(
        "+++\nid = \"int-7q2abc\"\nkind = \"intent\"\ntitle = \"Old sync\"\ncreated = \"2026-11-29\"\ntags = [\"speckit\", \"status-{status}\"]\nsource = \"specs/001-old-sync/spec.md#512f90eb\"\n+++\n\nStory 1 keeps the mirror in step.\n\nAcceptance checks:\nac1: Given a mirror with 1 pending changes in story 1, When the sync runs on its schedule, Then every one of the 1 changes reaches the mirror in order.\n(44 more in specs/001-old-sync/spec.md)\n\nFull text: specs/001-old-sync/spec.md\n"
    )
}

/// int-jpqzwx#ac1: principles a hand-written `history` record superseded,
/// their sections unchanged, come back `same`, and the import writes none.
#[test]
fn principles_superseded_by_hand_stay_same() {
    let r = Repo::new("hand-sup-principles");
    r.put(".specify/memory/constitution.md", CONSTITUTION);
    let first = r.import(false);
    let ids: Vec<String> = items(&first)
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids.len(), 2, "{first}");
    r.record(
        "decision",
        "The constitution is the past",
        &[
            "--tag",
            "history",
            "--supersedes",
            &ids[0],
            "--supersedes",
            &ids[1],
        ],
    );
    let dry = r.import(true);
    assert!(not_same(&dry).is_empty(), "{:?}", not_same(&dry));
    for i in items(&dry) {
        assert!(ids.iter().any(|id| i["id"] == id.as_str()), "{i}");
    }
    let before = r.records();
    let real = r.import(false);
    assert!(not_same(&real).is_empty(), "{:?}", not_same(&real));
    assert_eq!(r.records(), before, "the import wrote records");
}

/// int-jpqzwx#ac2: a spec whose one imported intent a hand-written record
/// superseded gets no new parts and no `Dropped:` decision now that the
/// importer cuts it into parts, whether the spec is marked dropped (and
/// the hand record tagged `history`) or not.
#[test]
fn spec_superseded_by_hand_is_not_split_again() {
    for (status, tag, hand) in [
        ("Superseded", "dropped", &["--tag", "history"][..]),
        ("Draft", "open", &[][..]),
    ] {
        let r = Repo::new(&format!("hand-sup-spec-{tag}"));
        r.put("specs/001-old-sync/spec.md", &long_spec(status));
        r.put(".ktesio/intents/int-7q2abc.md", &old_intent(tag));
        let mut extra = hand.to_vec();
        extra.extend_from_slice(&["--supersedes", "int-7q2abc"]);
        r.record("decision", "Old sync is the past", &extra);
        let dry = r.import(true);
        assert!(not_same(&dry).is_empty(), "{status}: {:?}", not_same(&dry));
        let head = items(&dry)
            .iter()
            .find(|i| i["title"] == "Old sync")
            .unwrap_or_else(|| panic!("{status}: no head: {dry}"));
        assert_eq!(head["id"], "int-7q2abc", "{status}: {head}");
        let before = r.records();
        r.import(false);
        assert_eq!(r.records(), before, "{status}: the import wrote records");
        // Settled by hand, it stays settled when the spec reads live again:
        // only the importer's own `Dropped:` record is undone by that.
        r.put("specs/001-old-sync/spec.md", &long_spec("In Progress"));
        let again = r.import(true);
        assert!(
            not_same(&again).is_empty(),
            "{status}: {:?}",
            not_same(&again)
        );
    }
}

/// int-jpqzwx#ac3: the same live intent, cut into parts by a re-import,
/// comes back `changed` and names the intent it replaces; a second run
/// after that import is all `same`.
#[test]
fn live_spec_split_names_the_intent_it_replaces() {
    let r = Repo::new("hand-sup-live");
    r.put("specs/001-old-sync/spec.md", &long_spec("Superseded"));
    r.put(".ktesio/intents/int-7q2abc.md", &old_intent("dropped"));
    let dry = r.import(true);
    let head = items(&dry)
        .iter()
        .find(|i| i["title"] == "Old sync")
        .unwrap_or_else(|| panic!("no head: {dry}"));
    assert_eq!(head["state"], "changed", "{head}");
    assert_eq!(head["old"], "int-7q2abc", "{head}");
    assert!(
        items(&dry)
            .iter()
            .any(|i| i["state"] == "new" && i["title"] == "Dropped: Old sync"),
        "{dry}"
    );
    r.import(false);
    let again = r.import(true);
    assert!(not_same(&again).is_empty(), "{:?}", not_same(&again));
}

/// int-jpqzwx#ac1: a part that a hand-written `history` record retired,
/// under a document still live, stays `same` too.
#[test]
fn part_retired_by_hand_stays_same() {
    let r = Repo::new("hand-sup-part");
    r.put("specs/001-old-sync/spec.md", &long_spec("Draft"));
    let first = r.import(false);
    let part = items(&first)
        .iter()
        .find(|i| i["title"] == "Old sync: Requirements")
        .unwrap_or_else(|| panic!("no part: {first}"));
    let part = part["id"].as_str().unwrap().to_string();
    r.record(
        "decision",
        "The requirements part is the past",
        &["--tag", "history", "--supersedes", &part],
    );
    let dry = r.import(true);
    assert!(not_same(&dry).is_empty(), "{:?}", not_same(&dry));
    let before = r.records();
    r.import(false);
    assert_eq!(r.records(), before, "the import wrote records");
}

/// int-jpqzwx#ac4: an intent a person restated by hand is no settled
/// place: when the spec is then marked superseded, the `Dropped:` decision
/// is still written over it.
#[test]
fn hand_restated_intent_still_gets_dropped() {
    let r = Repo::new("hand-sup-restated");
    r.put(
        "specs/002-push/spec.md",
        "# Feature Specification: Push sync\n\n**Status**: Draft\n\n## Summary\n\nPush on change.\n",
    );
    let first = r.import(false);
    let old = items(&first)
        .iter()
        .find(|i| i["title"] == "Push sync")
        .unwrap_or_else(|| panic!("no intent: {first}"));
    let old = old["id"].as_str().unwrap().to_string();
    r.record("intent", "Push sync", &["--supersedes", &old, "--fresh"]);
    r.put(
        "specs/002-push/spec.md",
        "# Feature Specification: Push sync\n\n**Status**: Superseded\n\n## Summary\n\nPush on change.\n",
    );
    let dry = r.import(true);
    assert!(
        items(&dry)
            .iter()
            .any(|i| i["state"] == "new" && i["title"] == "Dropped: Push sync"),
        "{dry}"
    );
}

/// int-jpqzwx#ac4: an epic a hand-written `history` record retired still
/// gets the new stories its epics file gains.
#[test]
fn settled_epic_still_gets_new_stories() {
    let r = Repo::new("hand-sup-epic");
    let epics = "_bmad-output/planning-artifacts/epics.md";
    let text = "# Shop - Epic Breakdown\n\n## Epic 1: Accounts\n\nPeople sign in and out.\n\n### Story 1.1: Sign in\n\nAs a user, I want to sign in.\n\n**Acceptance Criteria:**\n\n- they see their page\n";
    r.put(epics, text);
    let first = r.json(&["import", "--from", "bmad", "--json"], "");
    let epic = items(&first)
        .iter()
        .find(|i| i["title"] == "1: Accounts")
        .unwrap_or_else(|| panic!("no epic: {first}"));
    let epic = epic["id"].as_str().unwrap().to_string();
    r.record(
        "decision",
        "The accounts epic is the past",
        &["--tag", "history", "--supersedes", &epic],
    );
    r.put(
        epics,
        &format!("{text}\n### Story 1.2: Sign out\n\nAs a user, I want to sign out.\n\n**Acceptance Criteria:**\n\n- the session ends\n"),
    );
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"], "");
    assert!(
        items(&dry)
            .iter()
            .any(|i| i["state"] == "new" && i["title"] == "1.2: Sign out"),
        "{dry}"
    );
}

/// A small spec with a clarification, so it has a decision too.
fn short_spec(status: &str) -> String {
    format!(
        "# Feature Specification: Push sync\n\n**Status**: {status}\n\n## Summary\n\nPush on change.\n\n## Clarifications\n\n- Q: Which store? → A: Postgres\n"
    )
}

/// int-jpqzwx#ac4: a hand intent that is done keeps no `Dropped:` record
/// over it; a document only partly settled by hand still gets one over
/// what is live.
#[test]
fn dropped_record_follows_what_is_still_live() {
    // Restated by hand, then done.
    let r = Repo::new("hand-sup-done");
    r.put("specs/002-push/spec.md", &short_spec("Draft"));
    let first = r.import(false);
    let old = items(&first)
        .iter()
        .find(|i| i["title"] == "Push sync")
        .unwrap_or_else(|| panic!("no intent: {first}"));
    let old = old["id"].as_str().unwrap().to_string();
    let clar = items(&first)
        .iter()
        .find(|i| i["kind"] == "decision")
        .unwrap_or_else(|| panic!("no clarification: {first}"));
    let clar = clar["id"].as_str().unwrap().to_string();
    let hand = r.record("intent", "Push sync", &["--supersedes", &old, "--fresh"]);
    r.json(
        &[
            "record",
            "intent",
            "--supersedes",
            &hand,
            "--state",
            "done",
            "--json",
        ],
        "",
    );
    r.record(
        "decision",
        "The store question is settled",
        &["--supersedes", &clar, "--fresh"],
    );
    r.put("specs/002-push/spec.md", &short_spec("Superseded"));
    let dry = r.import(true);
    assert!(not_same(&dry).is_empty(), "{:?}", not_same(&dry));

    // Only the intent settled by hand: the clarification is live.
    let r = Repo::new("hand-sup-partly");
    r.put("specs/002-push/spec.md", &short_spec("Draft"));
    let first = r.import(false);
    let old = items(&first)
        .iter()
        .find(|i| i["title"] == "Push sync")
        .unwrap_or_else(|| panic!("no intent: {first}"));
    let old = old["id"].as_str().unwrap().to_string();
    r.record(
        "decision",
        "Push sync is the past",
        &["--tag", "history", "--supersedes", &old],
    );
    r.put("specs/002-push/spec.md", &short_spec("Superseded"));
    let dry = r.import(true);
    assert!(
        items(&dry)
            .iter()
            .any(|i| i["state"] == "new" && i["title"] == "Dropped: Push sync"),
        "{dry}"
    );
}
