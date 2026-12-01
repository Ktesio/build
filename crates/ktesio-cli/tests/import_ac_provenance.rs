//! End-to-end: a BMAD story's acceptance heading takes its requirement, not
//! a dated provenance note before it, and a criterion the story withdraws
//! gives no check.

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
    fn json(&self, args: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o: Output = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// Every `acN: text` line of the live intents imported from `file`.
    fn checks(&self, out: &Value, file: &str) -> Vec<(String, String)> {
        let mut v = Vec::new();
        for it in out["items"].as_array().unwrap() {
            if it["kind"] != "intent" || !it["source"].as_str().unwrap().contains(file) {
                continue;
            }
            let p = self
                .root()
                .join(format!(".ktesio/intents/{}.md", it["id"].as_str().unwrap()));
            for l in std::fs::read_to_string(p).unwrap().lines() {
                if let Some((n, t)) = l.split_once(": ")
                    && n.strip_prefix("ac")
                        .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
                {
                    v.push((n.to_string(), t.to_string()));
                }
            }
        }
        v
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";

/// A story with an amended criterion: `AC1b` carries a dated provenance
/// line before its requirement, `AC1c` is marked superseded, and `AC3`'s
/// title only mentions superseded records.
fn story(amended: bool) -> String {
    let ac1b = if amended {
        "**ADDED 2026-08-17** by the accepted `change-proposal-2026-08-17.md`.\n\n"
    } else {
        ""
    };
    let ac1c = if amended {
        "(superseded framing, kept for the record) The logs surface at all"
    } else {
        "The logs surface at all"
    };
    format!(
        "# Story KIT-8.12: Restore on wake

## Story

As a person returning to an agent, I want what it had to be there.

## Acceptance Criteria

### AC1 — The files come back on wake

The synced files are restored before the engine serves.

### AC1b — The snapshot is found without a resident pointer

{ac1b}A fixed key names the live snapshot.

### AC1c — {ac1c}

A tail of the worker shows the restore line.

### AC2 — A requirement amended in place

**Amended 2026-09-01:** narrowed to the archive.

The databases keep their own path.

### AC3 — Links to superseded records follow to the head

A link names the live record.
"
    )
}

/// int-hce2zd#ac1, int-hce2zd#ac2: a dated provenance paragraph is skipped
/// for the requirement after it; a withdrawn criterion gives no check, and
/// a title that only mentions superseded records still does.
#[test]
fn provenance_is_skipped_and_withdrawn_criteria_are_no_checks() {
    let r = Repo::new("import-ac-provenance");
    let file = format!("{IA}/8-12-restore-on-wake.md");
    r.put(&file, &story(true));
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "8-12-restore-on-wake");
    let texts: Vec<&str> = got.iter().map(|c| c.1.as_str()).collect();
    assert_eq!(
        texts,
        [
            "The files come back on wake — The synced files are restored before the engine serves.",
            "AC1b — The snapshot is found without a resident pointer — A fixed key names the live snapshot.",
            "A requirement amended in place — The databases keep their own path.",
            "Links to superseded records follow to the head — A link names the live record.",
        ],
        "{got:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|t| t.contains("ADDED") || t.contains("Amended")),
        "{got:?}"
    );
}

/// int-hce2zd#ac3: a story imported before it was amended, then imported
/// again: the lettered check keeps its number with the requirement as its
/// text, and the withdrawn criterion's check is listed as dropped.
#[test]
fn reimport_keeps_numbers_and_drops_withdrawn() {
    let r = Repo::new("import-ac-provenance-reimport");
    let file = format!("{IA}/8-12-restore-on-wake.md");
    r.put(&file, &story(false));
    let first = r.json(&["import", "--from", "bmad", "--json"]);
    let before = r.checks(&first, "8-12-restore-on-wake");
    let num = |cs: &[(String, String)], needle: &str| {
        cs.iter()
            .find(|c| c.1.contains(needle))
            .map(|c| c.0.clone())
            .unwrap_or_else(|| panic!("{needle}: {cs:?}"))
    };
    let ac1b = num(&before, "AC1b");
    let ac1c = num(&before, "AC1c");

    r.put(&file, &story(true));
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let changed: Vec<&Value> = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["state"] == "changed")
        .collect();
    assert_eq!(changed.len(), 1, "{dry}");
    let removed: Vec<&str> = changed[0]["changes"]["checks_removed"]
        .as_array()
        .unwrap_or_else(|| panic!("{dry}"))
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        removed.iter().any(|c| c.starts_with("AC1c")),
        "{ac1c} not dropped: {removed:?}"
    );

    let after = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&after, "8-12-restore-on-wake");
    assert_eq!(num(&got, "AC1b"), ac1b, "{got:?}");
    assert!(!got.iter().any(|c| c.1.contains("AC1c")), "{got:?}");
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
