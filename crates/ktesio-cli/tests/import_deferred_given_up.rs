//! End-to-end: a deferred-work entry whose title marks it given up, or
//! says the work went elsewhere, arrives as history.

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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const PATH: &str = "_bmad-output/implementation-artifacts/deferred-work.md";

const LEDGER: &str = "# Deferred work

## Deferred from: review of 6-9 (2026-08-01)

- source_spec: spec-6-9 summary: SUPERSEDED 2026-10-07 by spec-9-2-sessions
- HANDED TO HACR-12.6, for its AC2: rate limits on sign-in.
- Session tokens are not rotated → MOVED to HACR-6.9's AC4.
- CHARTERED as HACR-14.8: the export job.
- ~~SUPERSEDED 2026-08-14 by the accepted HACR-E8 proposal.~~ CLOSED.
- NOT CHARTERED: the owner keeps it here.
- OPEN (low) — A SUPERSEDED MEMORY SNAPSHOT is read at start.
- ~~Bodies are not size-bounded.~~ CLOSED by ADR 0004.

**MOVED to 7.2 — the audit export.** It is built there now.
";

fn supersedes(record: &str) -> Vec<String> {
    record
        .lines()
        .find(|l| l.starts_with("supersedes"))
        .map(|l| {
            l.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// int-8aav6b#ac1, int-8aav6b#ac2, int-8aav6b#ac3
#[test]
fn deferred_entries_marked_given_up_arrive_as_history() {
    let r = Repo::new("import-deferred-given-up");
    r.put(PATH, LEDGER);
    // int-8aav6b#ac3: what an earlier version wrote for one entry: open.
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let handed = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"].as_str().unwrap().starts_with("Deferred: HANDED"))
        .unwrap_or_else(|| panic!("{dry}"));
    let at = handed["source"]
        .as_str()
        .unwrap()
        .split('#')
        .next()
        .unwrap();
    r.put(
        ".ktesio/intents/int-d00001.md",
        &format!(
            "+++\nid = \"int-d00001\"\nkind = \"intent\"\ntitle = \"{}\"\ncreated = \"2026-11-29\"\nsource = \"{at}#00000000\"\ntags = [\"bmad\", \"deferred\", \"status-open\"]\n+++\n\nHANDED TO HACR-12.6.\n\nStatus: open\n",
            handed["title"].as_str().unwrap()
        ),
    );

    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let items = out["items"].as_array().unwrap();
    let intent = |start: &str| {
        let it = items
            .iter()
            .find(|i| i["kind"] == "intent" && i["title"].as_str().unwrap().starts_with(start))
            .unwrap_or_else(|| panic!("no intent {start}: {out}"));
        let id = it["id"].as_str().unwrap().to_string();
        let text = r.read(&format!(".ktesio/intents/{id}.md"));
        (id, text)
    };
    let histories: Vec<String> = items
        .iter()
        .filter(|i| i["kind"] == "decision")
        .map(|i| {
            r.read(&format!(
                ".ktesio/decisions/{}.md",
                i["id"].as_str().unwrap()
            ))
        })
        .collect();

    // int-8aav6b#ac1: given up or moved elsewhere, struck through or not.
    for start in [
        "Deferred: SUPERSEDED 2026-10-07",
        "Deferred: HANDED TO HACR-12.6",
        "Deferred: Session tokens are not rotated",
        "Deferred: CHARTERED as HACR-14.8",
        "Deferred: SUPERSEDED 2026-08-14",
        "Deferred: MOVED to 7.2",
    ] {
        let (id, text) = intent(start);
        assert!(text.contains("\"status-dropped\""), "{start}: {text}");
        let h = histories
            .iter()
            .find(|h| supersedes(h).contains(&id))
            .unwrap_or_else(|| panic!("{start}: no history over {id}: {out}"));
        assert!(h.contains("\"history\""), "{h}");
    }
    assert_eq!(histories.len(), 6, "{out}");

    // int-8aav6b#ac2: a word in the entry is no mark.
    for (start, tag) in [
        ("Deferred: NOT CHARTERED", "status-open"),
        ("Deferred: OPEN (low)", "status-open"),
        ("Deferred: Bodies are not size-bounded", "status-done"),
    ] {
        let (_, text) = intent(start);
        assert!(text.contains(&format!("\"{tag}\"")), "{start}: {text}");
    }

    // int-8aav6b#ac3: the open record an earlier version wrote is
    // superseded, so neither `status` nor `check` shows it.
    let (id, text) = intent("Deferred: HANDED TO HACR-12.6");
    assert!(
        supersedes(&text).contains(&"int-d00001".to_string()),
        "{text}"
    );
    let st = r.json(&["status", "--left", "--json"]).to_string();
    let (open, _) = intent("Deferred: NOT CHARTERED");
    assert!(st.contains(&open), "what is left lists open entries: {st}");
    for gone in ["int-d00001", id.as_str()] {
        assert!(!st.contains(gone), "{gone}: {st}");
    }
    let check = r.json(&["check", "--json"]);
    assert!(
        !check["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "dropped"),
        "{check}"
    );

    // int-8aav6b#ac3: a second import of the same ledger finds nothing new.
    let again = r.json(&["import", "--from", "bmad", "--json"]);
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );
}
