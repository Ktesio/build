//! End-to-end: a three-part story number (`8.6.1`) is a number of its own,
//! so stories 8.6, 8.6.1 and 8.61 each import against their own file or
//! intent.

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
    /// An intent with no `source`: an optional `ref` and one it supersedes.
    fn hand(&self, id: &str, title: &str, tracker: &str, supersedes: &str) {
        let mut extra = String::new();
        if !tracker.is_empty() {
            extra.push_str(&format!("ref = \"{tracker}\"\n"));
        }
        if !supersedes.is_empty() {
            extra.push_str(&format!("supersedes = [\"{supersedes}\"]\n"));
        }
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"{title}\"\ncreated = \"2026-11-01\"\ntags = [\"bmad\", \"story\"]\n{extra}+++\n\nac1: kept as it is\n"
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
const IA: &str = "_bmad-output/implementation-artifacts";

const EPICS: &str = "# Agents - Epic Breakdown

## Epic 1: Setup

People set up an account.

### Story 1.2: 3-step wizard

- the wizard has three steps

## Epic 8: Dashboard

Agents and their rooms.

### Story 8.6: Neutral dashboard

- agents are listed

### Story 8.6.1: Reads normalize timestamps

- timestamps read back in UTC

### Story 8.6.2: Run create columns

- only real columns are sent

### Story 8.61: Usage monitors

- an alert fires at the threshold

### Story 8.17: Mount the route

- the route renders

### Story 8.17.1: The room shows runs

- recent runs are listed
";

const TRACKER: &str = "development_status:
  epic-1: in-progress
  1-2-3-step-wizard: done
  epic-8: in-progress
  8-6-neutral-dashboard: done
  8-6-1-reads-normalize-timestamps: done
  8-6-2-run-create-columns: done
  8-61-usage-monitors: backlog
  8-17-mount-the-route: done
  8-17-1-the-room-shows-runs: review
";

/// int-e371ka: 8.6, 8.6.1, 8.6.2 and 8.61 are four numbers, 8.17 and
/// 8.17.1 two; each goes to its own file or intent.
#[test]
fn a_three_part_story_number_is_its_own() {
    let r = Repo::new("import-three-part-stories");
    let epics = format!("{PA}/epics.md");
    r.put(&epics, EPICS);
    r.put(&format!("{IA}/sprint-status.yaml"), TRACKER);
    for (name, head) in [
        (
            "8-6-1-reads-normalize-timestamps",
            "Story 8.6.1: Reads normalize timestamps",
        ),
        ("8-17-mount-the-route", "Story 8.17: Mount the route"),
        ("spec-8-17-1-the-room-shows-runs", "The room shows runs"),
        ("1-2-3-step-wizard", "Story 1.2: 3-step wizard"),
    ] {
        r.put(
            &format!("{IA}/{name}.md"),
            &format!("# {head}\n\n## Acceptance Criteria\n\n1. it works\n"),
        );
    }
    r.hand("int-hand86", "HACR-8.6: Neutral dashboard", &epics, "");
    r.hand("int-hnd862", "HACR-8.6.2: Run create columns", "", "");
    // Near misses: 8.6.2's words with 8.6's number, 8.6's words with 8.6.1's.
    r.hand("int-near62", "HACR-8.6: Run create extras", "", "");
    r.hand("int-near61", "HACR-8.6.1: Neutral dashboard extras", "", "");

    // int-e371ka#ac1: 8.6 and 8.6.2 go to their intents.
    let dry = r.json(&[
        "import",
        "--from",
        "bmad",
        "--no-statuses",
        "--dry-run",
        "--json",
    ]);
    let mut matched: Vec<(String, String)> = dry["matched"]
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
    matched.sort();
    assert_eq!(
        matched,
        [
            (
                format!("{epics}@Story 8.6.2: Run create columns"),
                "int-hnd862".into()
            ),
            (
                format!("{epics}@Story 8.6: Neutral dashboard"),
                "int-hand86".into()
            ),
        ],
        "{dry}"
    );

    let out = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    // int-e371ka#ac1, int-e371ka#ac2: no copy of a story with a file or an
    // intent; 8.61 has neither.
    for n in [
        "@Story 1.2",
        "@Story 8.6:",
        "@Story 8.6.1",
        "@Story 8.6.2",
        "@Story 8.17",
    ] {
        assert!(!has(&out, n), "{n}: {out}");
    }
    let s861 = id_at(&out, "@Story 8.61");
    let f861 = id_at(&out, "8-6-1-reads-normalize-timestamps.md");
    let f817 = id_at(&out, "8-17-mount-the-route.md");
    let s8171 = id_at(&out, "spec-8-17-1-the-room-shows-runs.md");
    let f12 = id_at(&out, "1-2-3-step-wizard.md");
    // Each file keeps its own tracker status: 8.17.1 is in review, the
    // others done; 8.61 is backlog.
    let status = |id: &str| r.read(&format!(".ktesio/intents/{id}.md"));
    for id in [&f817, &f861, &f12] {
        assert!(status(id).contains("status-done"), "{}", status(id));
    }
    assert!(
        status(&s8171).contains("status-in-progress"),
        "{}",
        status(&s8171)
    );
    assert!(status(&s861).contains("status-open"), "{}", status(&s861));
    let epic8 = r.read(&format!(".ktesio/intents/{}.md", id_at(&out, "@Epic 8:")));
    for id in [
        "int-hand86",
        "int-hnd862",
        s861.as_str(),
        f861.as_str(),
        f817.as_str(),
        s8171.as_str(),
    ] {
        assert!(epic8.contains(&format!("depends_on:{id}")), "{id}: {epic8}");
    }
    assert!(!epic8.contains("int-near"), "{epic8}");
    // int-e371ka#ac2: the wizard file is story 1.2's, by its tracker key.
    let epic1 = r.read(&format!(".ktesio/intents/{}.md", id_at(&out, "@Epic 1:")));
    assert!(epic1.contains(&format!("depends_on:{f12}")), "{epic1}");
    let again = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    assert!(
        items(&again).iter().all(|i| i["state"] == "same"),
        "{again}"
    );
}

/// int-e371ka#ac2: with no tracker, a file named after its section (number
/// and title slug) is that section's story, though the slug opens with a
/// digit.
#[test]
fn a_slug_that_opens_with_a_digit_needs_no_tracker() {
    let r = Repo::new("import-three-part-no-tracker");
    r.put(&format!("{PA}/epics.md"), EPICS);
    for (name, head) in [
        ("1-2-3-step-wizard", "Story 1.2: 3-step wizard"),
        (
            "8-6-1-reads-normalize-timestamps",
            "Story 8.6.1: Reads normalize timestamps",
        ),
    ] {
        r.put(
            &format!("{IA}/{name}.md"),
            &format!("# {head}\n\n## Acceptance Criteria\n\n1. it works\n"),
        );
    }
    let out = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    for n in ["@Story 1.2", "@Story 8.6.1"] {
        assert!(!has(&out, n), "{n}: {out}");
    }
    let f12 = id_at(&out, "1-2-3-step-wizard.md");
    let f861 = id_at(&out, "8-6-1-reads-normalize-timestamps.md");
    let epic1 = r.read(&format!(".ktesio/intents/{}.md", id_at(&out, "@Epic 1:")));
    assert!(epic1.contains(&format!("depends_on:{f12}")), "{epic1}");
    let epic8 = r.read(&format!(".ktesio/intents/{}.md", id_at(&out, "@Epic 8:")));
    assert!(epic8.contains(&format!("depends_on:{f861}")), "{epic8}");
    assert!(!epic8.contains(&format!("depends_on:{f12}")), "{epic8}");
}
