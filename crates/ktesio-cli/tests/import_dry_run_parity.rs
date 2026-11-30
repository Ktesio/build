//! End-to-end: `ktb import` writes what its dry run reported, story and
//! ledger entries left to intents written by hand included, and an older
//! ktb than the one that last set the repo up does not write.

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
    /// An intent a person recorded: no `source`, `ref` when given.
    fn hand(&self, id: &str, title: &str, r#ref: &str, tags: &str, body: &str) {
        let r#ref = if r#ref.is_empty() {
            String::new()
        } else {
            format!("ref = \"{}\"\n", r#ref)
        };
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = '{title}'\ncreated = \"2026-11-29\"\ntags = [{tags}]\n{}+++\n\n{body}\n",
                r#ref
            ),
        );
    }
    fn intents(&self) -> usize {
        std::fs::read_dir(self.root().join(".ktesio/intents"))
            .unwrap()
            .count()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const EPICS: &str = "_bmad-output/planning-artifacts/epics.md";
const LEDGER: &str = "_bmad-output/implementation-artifacts/deferred-work.md";

const EPICS_BEFORE: &str = "# Agents - Epic Breakdown

## Epic 3: Accounts

People keep an account.

### Story 3.1: Sign in

- a person signs in with a link
";

const EPICS_AFTER: &str = "# Agents - Epic Breakdown

## Epic 3: Accounts

People keep an account.

### Story 3.1: Sign in

- a person signs in with a link

### Story 3.2: Sign out everywhere

- every session ends

## Epic 8: Memory

Agents remember.

### Story 8.1a: Memory load errors

- a failed load is told apart from an empty one

### Story 8.6.1: Reads normalize timestamps

- timestamps read back in UTC

### Story 8.7: Memory export

- a person downloads their memory

## Epic 10: Trust

The platform is not robbed.

### Story 10.2: Fraud and trust controls

- stolen cards are refused
";

const LEDGER_BEFORE: &str = "# Deferred work

## Deferred from: code review of 6-2 (2026-07-06)

- Rate limits are per process, not per tenant.
";

const LEDGER_AFTER: &str = "# Deferred work

## Deferred from: code review of 6-2 (2026-07-06)

- Rate limits are per process, not per tenant.

**N2 — the `Deno.serve` handler glue in `index.ts` is grep-verified only.** There
is no Deno runtime in the harness.

**Q7 — the retry budget resets on every deploy.** Noticed in passing.
";

/// What a reply says it does, item by item: kind, state, title, source.
fn plan(out: &Value) -> Vec<(String, String, String, String)> {
    let mut v: Vec<_> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            let s = |k: &str| i[k].as_str().unwrap_or("").to_string();
            (s("kind"), s("state"), s("title"), s("source"))
        })
        .collect();
    v.sort();
    v
}

fn matched(out: &Value) -> Vec<(String, String)> {
    let mut v: Vec<_> = out["matched"]
        .as_array()
        .unwrap_or_else(|| panic!("no matched: {out}"))
        .iter()
        .map(|m| {
            (
                m["story"].as_str().unwrap().to_string(),
                m["id"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    v.sort();
    v
}

fn id_at(out: &Value, at: &str) -> String {
    out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains(at))
        .unwrap_or_else(|| panic!("no item from {at}: {out}"))["id"]
        .as_str()
        .unwrap()
        .to_string()
}

const STORY: &str = "\"bmad\", \"story\"";

/// int-att685#ac1, int-att685#ac2: the real import's counts, items and
/// `matched` equal its dry run's, for stories numbered 3.2, 8.1a, 8.6.1 and
/// `HACR-10.2:` and a bold ledger paragraph left to intents written by
/// hand, with new, changed and same items in one run.
#[test]
fn the_real_import_writes_what_its_dry_run_said() {
    let r = Repo::new("import-dry-run-parity");
    r.put(EPICS, EPICS_BEFORE);
    r.put(LEDGER, LEDGER_BEFORE);
    let first = r.json(&["import", "--from", "bmad", "--json"]);
    let epic3 = id_at(&first, "@Epic 3:");

    r.put(EPICS, EPICS_AFTER);
    r.put(LEDGER, LEDGER_AFTER);
    r.hand(
        "int-hand32",
        "3.2: Sign out everywhere",
        "",
        STORY,
        "ac1: kept",
    );
    r.hand(
        "int-hnd81a",
        "Story 8.1a: Memory load errors",
        "",
        STORY,
        "ac1: kept",
    );
    r.hand(
        "int-hd861x",
        "HACR-8.6.1: Reads normalize timestamps",
        "",
        STORY,
        "ac1: kept",
    );
    r.hand(
        "int-hd102x",
        "HACR-10.2: Fraud and trust controls",
        "",
        STORY,
        "ac1: kept",
    );
    r.hand(
        "int-hdn2xx",
        "Deferred: N2 the Deno.serve handler glue is grep-verified only",
        LEDGER,
        "\"bmad\", \"deferred\", \"import-gap\", \"status-open\"",
        "**N2 — the `Deno.serve` handler glue in `index.ts` is grep-verified only.**\n\nRecorded by hand: import missed this paragraph.",
    );
    let before = r.intents();

    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(r.intents(), before, "a dry run writes nothing");
    let want = vec![
        (
            format!("{EPICS}@Story 10.2: Fraud and trust controls"),
            "int-hd102x".to_string(),
        ),
        (
            format!("{EPICS}@Story 3.2: Sign out everywhere"),
            "int-hand32".to_string(),
        ),
        (
            format!("{EPICS}@Story 8.1a: Memory load errors"),
            "int-hnd81a".to_string(),
        ),
        (
            format!("{EPICS}@Story 8.6.1: Reads normalize timestamps"),
            "int-hd861x".to_string(),
        ),
    ];
    let dm = matched(&dry);
    for w in &want {
        assert!(dm.contains(w), "{w:?}: {dry}");
    }
    assert!(
        dm.iter()
            .any(|(s, id)| s.starts_with(&format!("{LEDGER}@p/")) && id == "int-hdn2xx"),
        "{dry}"
    );
    for state in ["new", "changed", "same"] {
        assert!(
            dry["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["state"] == state),
            "no {state} item: {dry}"
        );
    }

    let out = r.json(&["import", "--from", "bmad", "--json"]);
    // int-att685#ac1: the same plan, the same counts, the same matches.
    assert_eq!(plan(&out), plan(&dry), "real: {out}\ndry: {dry}");
    assert_eq!(out["counts"], dry["counts"]);
    assert_eq!(out["by_type"], dry["by_type"]);
    assert_eq!(matched(&out), dm);
    // int-att685#ac2: what was written is what the plan said: one record
    // per item not `same`, none for a story or entry left to its intent.
    let written = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["state"] != "same")
        .count();
    let decisions = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["state"] != "same" && i["kind"] == "decision")
        .count();
    assert_eq!(r.intents(), before + written - decisions, "{out}");
    let all: String = std::fs::read_dir(r.root().join(".ktesio/intents"))
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    for (story, _) in &want {
        assert!(!all.contains(&format!("source = \"{story}")), "{story}");
    }
    assert!(!all.contains(&format!("source = \"{LEDGER}@p/N2")), "{all}");
    // The changed epic is written over the old one, and every epic depends
    // on the intents its stories were left to.
    let e3 = id_at(&out, "@Epic 3:");
    assert_ne!(e3, epic3, "{out}");
    let rec = |id: &str| r.read(&format!(".ktesio/intents/{id}.md"));
    assert!(
        rec(&e3).contains(&format!("supersedes = [\"{epic3}\"]")),
        "{}",
        rec(&e3)
    );
    assert!(rec(&e3).contains("depends_on:int-hand32"), "{}", rec(&e3));
    let e8 = rec(&id_at(&out, "@Epic 8:"));
    for id in ["int-hnd81a", "int-hd861x", &id_at(&out, "@Story 8.7")] {
        assert!(e8.contains(&format!("depends_on:{id}")), "{id}: {e8}");
    }
    assert!(rec(&id_at(&out, "@Epic 10:")).contains("depends_on:int-hd102x"));

    // And a dry run after it has nothing left to do.
    let again = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );
}

/// int-att685#ac3: a ktb older than the one `.ktesio/installed` names
/// writes nothing without `--force`; its dry run says why.
#[test]
fn an_older_ktb_than_the_repo_stamp_does_not_write() {
    let r = Repo::new("import-dry-run-newer");
    r.put(EPICS, EPICS_BEFORE);
    r.put(".ktesio/installed", "99.0.0 00000000\n");
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(dry["newer"], "99.0.0", "{dry}");

    let o = r.run(&["import", "--from", "bmad", "--json"]);
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("ktb 99.0.0") && err.contains("--force"),
        "{err}"
    );
    assert_eq!(r.intents(), 0);

    let out = r.json(&["import", "--from", "bmad", "--force", "--json"]);
    assert!(r.intents() > 0, "{out}");

    // A stamp from this ktb, an older one, a version alone, or junk
    // changes nothing; the version alone that is newer still stops.
    let this = format!("{} 00000000\n", env!("CARGO_PKG_VERSION"));
    for (n, (stamp, stops)) in [
        (this.as_str(), false),
        ("0.0.1 00000000\n", false),
        ("0.0.1\n", false),
        ("not a version\n", false),
        ("", false),
        ("99.0.0\n", true),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Repo::new(&format!("import-dry-run-stamp-{n}"));
        r.put(EPICS, EPICS_BEFORE);
        r.put(".ktesio/installed", stamp);
        let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
        assert_eq!(dry.get("newer").is_some(), stops, "{stamp:?}: {dry}");
        let o = r.run(&["import", "--from", "bmad", "--json"]);
        assert_eq!(o.status.success(), !stops, "{stamp:?}");
        assert_eq!(r.intents() > 0, !stops, "{stamp:?}");
    }
}
