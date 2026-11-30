//! End-to-end: a lettered story number (`8.1a`) is a number of its own, so
//! an epics file with stories 8.1, 8.1a, ... 8.10 imports each against its
//! own story file or intent.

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

const EPICS: &str = "# Tiers - Epic Breakdown

## Epic 8: Tiers

Tier classes, routing and the sweep.

### Story 8.1: Architecture spine

- tiers route each request

### Story 8.1a: Tier classes and registrar

- a class registers once

### Story 8.1b: Test substrate

- two containers start

### Story 8.1c: Coexistence rename

- the old tier keeps serving

### Story 8.1d: Memory load

- a failed load is not an empty one

### Story 8.10: Bulk sync writer

- writes per key coalesce

### Story 8.14: Wakefulness sweep

- the sweep wakes idle agents
";

const TRACKER: &str = "development_status:
  epic-8: in-progress
  8-1-architecture-spine: done
  8-1a-tier-classes-and-registrar: done
  8-1b-test-substrate: done
  8-1c-coexistence-rename: done
  8-1d-memory-load: done
  8-1d-memory-load-follow-up: backlog
  8-10-bulk-sync-writer: done
  8-14-wakefulness-sweep: backlog
";

/// int-9ej7y4: 8.1, 8.1a ... 8.1d, 8.10 and 8.14 are six numbers; each
/// lettered story goes to its own file or intent, and a superseded intent
/// is no candidate.
#[test]
fn a_lettered_story_number_is_its_own() {
    let r = Repo::new("import-lettered-stories");
    let epics = format!("{PA}/epics.md");
    r.put(&epics, EPICS);
    r.put(&format!("{IA}/sprint-status.yaml"), TRACKER);
    for (stem, head, check) in [
        (
            "8-1a-tier-classes-and-registrar",
            "8.1a: Tier classes and registrar",
            "a class registers once",
        ),
        (
            "8-1b-test-substrate",
            "8.1b: Test substrate",
            "two containers start",
        ),
    ] {
        r.put(
            &format!("{IA}/{stem}.md"),
            &format!("# Story {head}\n\n## Acceptance Criteria\n\n1. {check}\n"),
        );
    }
    // int-9ej7y4#ac3: an older copy of 8.1, superseded by the live one.
    r.hand("int-pre081", "HACR-8.1: Architecture spine", &epics, "");
    r.hand(
        "int-hand81",
        "HACR-8.1: Architecture spine",
        &epics,
        "int-pre081",
    );
    r.hand("int-hand1c", "HACR-8.1c: Coexistence rename", "", "");
    r.hand("int-hnd810", "HACR-8.10: Bulk sync writer", "", "");
    // Near misses: 8.1 is not 8.1d, though the words are 8.1d's; 8.1a is
    // not 8.1, though it shares a word with 8.1.
    r.hand("int-near1d", "HACR-8.1: Memory load", "", "");
    r.hand("int-near1a", "HACR-8.1a: Architecture extras", "", "");

    // int-9ej7y4#ac2: the dry run lists 8.1, 8.1c and 8.10, each once.
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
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
                format!("{epics}@Story 8.10: Bulk sync writer"),
                "int-hnd810".into()
            ),
            (
                format!("{epics}@Story 8.1: Architecture spine"),
                "int-hand81".into()
            ),
            (
                format!("{epics}@Story 8.1c: Coexistence rename"),
                "int-hand1c".into()
            ),
        ],
        "{dry}"
    );

    let out = r.json(&["import", "--from", "bmad", "--json"]);
    // int-9ej7y4#ac2: no copy of a story that has a file or an intent.
    for n in [
        "@Story 8.1:",
        "@Story 8.1a",
        "@Story 8.1b",
        "@Story 8.1c",
        "@Story 8.10",
    ] {
        assert!(!has(&out, n), "{n}: {out}");
    }
    // int-9ej7y4#ac1: each lettered file has its own number and tracker key.
    let a = id_at(&out, "8-1a-tier-classes-and-registrar.md");
    let b = id_at(&out, "8-1b-test-substrate.md");
    for id in [&a, &b] {
        let t = r.read(&format!(".ktesio/intents/{id}.md"));
        assert!(t.contains("status-done"), "{t}");
    }
    let d = id_at(&out, "@Story 8.1d");
    // int-9ej7y4#ac1: a lettered section finds its own tracker key, of two
    // that start with its number.
    let t = r.read(&format!(".ktesio/intents/{d}.md"));
    assert!(t.contains("status-done"), "{t}");
    let s14 = id_at(&out, "@Story 8.14");
    let epic = r.read(&format!(".ktesio/intents/{}.md", id_at(&out, "@Epic 8:")));
    for id in [
        "int-hand81",
        "int-hand1c",
        "int-hnd810",
        a.as_str(),
        b.as_str(),
        d.as_str(),
        s14.as_str(),
    ] {
        assert!(epic.contains(&format!("depends_on:{id}")), "{id}: {epic}");
    }
    // int-9ej7y4#ac3: the superseded copy and the near miss are not linked.
    for id in ["int-pre081", "int-near1d", "int-near1a"] {
        assert!(!epic.contains(id), "{id}: {epic}");
    }
    // A second import changes nothing.
    let again = r.json(&["import", "--from", "bmad", "--json"]);
    assert!(
        items(&again).iter().all(|i| i["state"] == "same"),
        "{again}"
    );
}
