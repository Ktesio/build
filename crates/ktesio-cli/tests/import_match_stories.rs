//! End-to-end: an epics-file story that an intent written by hand already
//! stands for is not imported again, and `--only` limits an import.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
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
    /// A hand-written intent: no `source`, an optional `ref`.
    fn hand(&self, id: &str, title: &str, tracker: &str, body: &str) {
        let r = if tracker.is_empty() {
            String::new()
        } else {
            format!("ref = \"{tracker}\"\n")
        };
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"{title}\"\ncreated = \"2026-11-01\"\ntags = [\"bmad\", \"story\"]\n{r}+++\n\n{body}\n"
            ),
        );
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

/// The id of the item whose source contains `at`.
fn id_at(out: &Value, at: &str) -> String {
    items(out)
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains(at))
        .unwrap_or_else(|| panic!("no item from {at}: {out}"))["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn has(out: &Value, at: &str) -> bool {
    items(out)
        .iter()
        .any(|i| i["source"].as_str().unwrap().contains(at))
}

const PA: &str = "_bmad-output/planning-artifacts";

const EPICS: &str = "# Rollout - Epic Breakdown

## Epic 10: Harness

A local harness gates each release.

### Story 10.1: Local harness

- the harness starts with one command

### Story 10.2: Composition gates

- a gate fails on a missing service

### Story 10.3: Telemetry

- each call is counted

### Story 10.4: Billing

- usage is billed monthly

### Story 10.5: Exports

- rows export as CSV
";

const MOVED: &str = "Acceptance checks:\nac1: a gate fails on a missing service\nac2 (moved, not an open check here: delivered by ROLL-12.1)";

/// int-mpd4ga: a hand-written intent stands for its epics-file story.
#[test]
fn a_story_written_by_hand_is_not_imported_again() {
    let r = Repo::new("import-match-stories");
    let epics = format!("{PA}/epics.md");
    r.put(&epics, EPICS);
    // A key-prefixed title and a ref to the epics file.
    r.hand(
        "int-hand01",
        "ROLL-10.1: Local harness",
        &epics,
        "ac1: starts",
    );
    // The number alone, with a check kept as a note on purpose.
    r.hand("int-hand02", "10.2: Composition gates", "", MOVED);
    // A ref that names the story; the title has no number.
    r.hand(
        "int-hand03",
        "Count each call",
        &format!("{epics}#Story 10.3"),
        "ac1: counted",
    );
    // Near misses: another number, no word of the story's title, a key
    // that is a word, a ref to another file.
    r.hand("int-near04", "ROLL-10.41: Billing extras", "", "ac1: x");
    r.hand("int-near06", "10.4: Security requirements", "", "ac1: x");
    r.hand("int-near07", "Phase-10.4: Billing cleanup", "", "ac1: x");
    r.hand(
        "int-near05",
        "ROLL-10.5: Exports",
        "docs/other-epics.md",
        "ac1: x",
    );
    let before: Vec<String> = ["int-hand01", "int-hand02", "int-hand03"]
        .iter()
        .map(|id| r.read(&format!(".ktesio/intents/{id}.md")))
        .collect();

    // int-mpd4ga#ac2: the dry run lists each match with its story.
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let matched: Vec<(String, String)> = dry["matched"]
        .as_array()
        .unwrap_or_else(|| panic!("no matched: {dry}"))
        .iter()
        .map(|m| {
            (
                m["story"].as_str().unwrap().to_string(),
                m["id"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        matched,
        [
            (
                format!("{epics}@Story 10.1: Local harness"),
                "int-hand01".into()
            ),
            (
                format!("{epics}@Story 10.2: Composition gates"),
                "int-hand02".into()
            ),
            (
                format!("{epics}@Story 10.3: Telemetry"),
                "int-hand03".into()
            ),
        ],
        "{dry}"
    );

    // int-mpd4ga#ac1: matched stories are not imported; the epic depends
    // on the hand-written intents.
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    for n in ["@Story 10.1", "@Story 10.2", "@Story 10.3"] {
        assert!(!has(&out, n), "{n}: {out}");
    }
    // int-mpd4ga#ac4: the near misses are imported as before.
    let s4 = id_at(&out, "@Story 10.4");
    let s5 = id_at(&out, "@Story 10.5");
    let epic = r.read(&format!(".ktesio/intents/{}.md", id_at(&out, "@Epic 10:")));
    for id in ["int-hand01", "int-hand02", "int-hand03", &s4, &s5] {
        assert!(epic.contains(&format!("depends_on:{id}")), "{id}: {epic}");
    }
    assert!(!epic.contains("int-near"), "{epic}");

    // int-mpd4ga#ac3: the matched intents are left as they are, the moved
    // note included, and nothing supersedes them.
    for (id, text) in ["int-hand01", "int-hand02", "int-hand03"]
        .iter()
        .zip(&before)
    {
        assert_eq!(&r.read(&format!(".ktesio/intents/{id}.md")), text);
    }
    let again = r.json(&["import", "--from", "bmad", "--json"]);
    assert!(
        items(&again).iter().all(|i| i["state"] == "same"),
        "{again}"
    );
    for dir in ["intents", "decisions"] {
        for f in std::fs::read_dir(r.root().join(".ktesio").join(dir)).unwrap() {
            let t = std::fs::read_to_string(f.unwrap().path()).unwrap();
            let sup = t
                .lines()
                .find(|l| l.starts_with("supersedes"))
                .unwrap_or("");
            assert!(!sup.contains("int-hand"), "{t}");
        }
    }
    // Drift reads the epics file the same way: no source-changed finding.
    let check = r.run(&["check", "--json"]);
    let check = String::from_utf8_lossy(&check.stdout);
    assert!(!check.contains("source-changed"), "{check}");
}

/// int-mpd4ga#ac1: copies an earlier import made and a `history` decision
/// retired give way to the hand-written intent: the epic's next version
/// depends on it, not on the copy.
#[test]
fn a_retired_copy_gives_way_to_the_hand_written_story() {
    let r = Repo::new("import-match-retired");
    let epics = format!("{PA}/epics.md");
    r.put(&epics, EPICS);
    let first = r.json(&["import", "--from", "bmad", "--json"]);
    let copy = id_at(&first, "@Story 10.2");
    r.hand("int-hand02", "ROLL-10.2: Composition gates", &epics, MOVED);
    r.put(
        ".ktesio/decisions/dec-retyr1.md",
        &format!(
            "+++\nid = \"dec-retyr1\"\nkind = \"decision\"\ntitle = \"Retire the imported copies\"\ncreated = \"2026-11-01\"\nsupersedes = [\"{copy}\"]\ntags = [\"history\"]\n+++\n\nThe hand-written stories stay.\n"
        ),
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert!(!has(&out, "@Story 10.2"), "{out}");
    let e = items(&out)
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains("@Epic 10:"))
        .unwrap();
    assert_eq!(e["state"], "changed", "{out}");
    let epic = r.read(&format!(".ktesio/intents/{}.md", e["id"].as_str().unwrap()));
    assert!(epic.contains("depends_on:int-hand02"), "{epic}");
    assert!(!epic.contains(&copy), "{epic}");
}

/// int-mpd4ga#ac4: a number two epics files write is matched only by a
/// hand-written intent whose ref names its file.
#[test]
fn a_number_two_epics_files_write_needs_a_ref() {
    let r = Repo::new("import-match-ambiguous");
    let a = format!("{PA}/epics-a.md");
    let b = format!("{PA}/epics-b.md");
    r.put(&a, "## Epic 1: A\n\n### Story 1.1: Sign in\n\n- signs in\n\n### Story 1.2: Sign out\n\n- signs out\n");
    r.put(
        &b,
        "## Epic 1: B\n\n### Story 1.1: Pay\n\n- pays\n\n### Story 1.2: Refund\n\n- refunds\n",
    );
    r.hand("int-hand11", "1.1: Sign in", "", "ac1: x");
    r.hand("int-hand12", "PAY-1.2: Refund", &b, "ac1: x");
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert!(has(&out, "epics-a.md@Story 1.1"), "{out}");
    assert!(has(&out, "epics-b.md@Story 1.1"), "{out}");
    assert!(has(&out, "epics-a.md@Story 1.2"), "{out}");
    assert!(!has(&out, "epics-b.md@Story 1.2"), "{out}");
    assert_eq!(
        out["matched"],
        serde_json::json!([{"story": format!("{b}@Story 1.2: Refund"), "id": "int-hand12"}]),
        "{out}"
    );
}

/// int-mpd4ga#ac5: `--only` imports the documents under its paths.
#[test]
fn only_limits_an_import_to_its_paths() {
    let r = Repo::new("import-only");
    r.put(&format!("{PA}/epics.md"), EPICS);
    // A story file the epic depends on, outside `--only`.
    r.put(
        "_bmad-output/implementation-artifacts/10-4-billing.md",
        "# Story 10.4: Billing\n\n## Acceptance Criteria\n\n- usage is billed monthly\n",
    );
    r.put(
        &format!("{PA}/prd.md"),
        "# PRD\n\n## Requirements\n\n- FR1: it rolls out\n",
    );
    let out = r.json(&[
        "import",
        "--from",
        "bmad",
        "--only",
        &format!("{PA}/epics.md"),
        "--json",
    ]);
    assert!(has(&out, "epics.md@Epic 10:"), "{out}");
    assert!(!has(&out, "prd.md"), "{out}");
    assert!(!has(&out, "10-4-billing.md"), "{out}");
    // The same import again changes nothing.
    let again = r.json(&[
        "import",
        "--from",
        "bmad",
        "--only",
        &format!("{PA}/epics.md"),
        "--json",
    ]);
    assert!(
        items(&again).iter().all(|i| i["state"] == "same"),
        "{again}"
    );
    // Repeatable; a folder takes what is under it.
    let both = r.json(&[
        "import",
        "--from",
        "bmad",
        "--only",
        &format!("{PA}/epics.md"),
        "--only",
        &format!("{PA}/"),
        "--dry-run",
        "--json",
    ]);
    assert!(
        items(&both)
            .iter()
            .any(|i| i["source"].as_str().unwrap().contains("prd.md") && i["state"] == "new"),
        "{both}"
    );
    // A path with nothing to import is a usage error, and so is cleanup.
    let o = r.run(&["import", "--from", "bmad", "--only", "nowhere", "--json"]);
    assert_eq!(o.status.code(), Some(2), "{o:?}");
    let o = r.run(&["import", "--from", "bmad", "--only", PA, "--cleanup"]);
    assert_eq!(o.status.code(), Some(2), "{o:?}");
    // A full import writes the epic again with the link it lacked.
    let full = r.json(&["import", "--from", "bmad", "--json"]);
    let e = items(&full)
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains("@Epic 10:"))
        .unwrap();
    assert_eq!(e["state"], "changed", "{full}");
    let epic = r.read(&format!(".ktesio/intents/{}.md", e["id"].as_str().unwrap()));
    let story = id_at(&full, "10-4-billing.md");
    assert!(epic.contains(&format!("depends_on:{story}")), "{epic}");
}
