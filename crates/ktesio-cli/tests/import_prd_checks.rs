//! End-to-end: a PRD's requirement bullets and amendment notes are checks.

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
    /// The `acN:` lines of the intent imported from `rel`, without `acN: `.
    fn checks(&self, out: &Value, rel: &str) -> Vec<String> {
        let it = out["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == "intent" && i["source"].as_str().unwrap().starts_with(rel))
            .unwrap_or_else(|| panic!("no intent from {rel}: {out}"));
        let body = std::fs::read_to_string(
            self.root()
                .join(format!(".ktesio/intents/{}.md", it["id"].as_str().unwrap())),
        )
        .unwrap();
        body.lines()
            .filter(|l| l.starts_with("ac"))
            .filter_map(|l| l.split_once(": ").map(|x| x.1.to_string()))
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const PRD: &str = "# PRD: Ledger

## Features

#### FR-1: Record an entry
The user can record an entry.
**Consequences (testable):**
- Recording adds one row
  and shows its id.
- A duplicate entry fails with a hint.
  - The hint names the first entry.

> *(Amended 2026-10-30.)* Entries may also
> arrive by import.

> A note that amends nothing.

**Out of scope:**
- Entries in other currencies.

#### FR-2: Close the ledger
The user can close the ledger.
**Acceptance Criteria:**
- Given an open ledger, closing it locks every row

#### FR-3.1: Export
Rows export as CSV.
- The header names each column.
```yaml
- name: not a check
```
> *Amended 2026-11-02.* Also as JSON.
> *(Amended 2026-11-03.)* And as XML.
> Amendments to this note need sign-off.

#### NFR-3: Success rate
- Ninety-nine in a hundred imports pass.

## 5. Cross-Cutting NFRs

- **NFR-1 Speed.** Listing returns in under a second.
- **NFR-2 Parity.** Every FR behaves the same on each OS.
";

/// int-xy3v2s: an FR heading's bullets and amendment notes are checks
/// that name it and their line; acceptance blocks and the heading's own
/// check stay as they were; a section headed NFRs gives its bullets.
#[test]
fn requirement_bullets_and_amendments_are_checks() {
    let r = Repo::new("import-prd-checks");
    r.put("_bmad-output/planning-artifacts/prd.md", PRD);
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let a = r.checks(&out, "_bmad-output/planning-artifacts/prd.md");
    assert_eq!(
        a,
        [
            // int-xy3v2s#ac3: the heading's own check stays.
            "FR-1: Record an entry — The user can record an entry.",
            // int-xy3v2s#ac1: each bullet, wrapped and nested lines joined.
            "FR-1: Recording adds one row and shows its id. (line 8)",
            "FR-1: A duplicate entry fails with a hint. The hint names the first entry. (line 10)",
            // int-xy3v2s#ac2: the dated note; a quote that amends nothing,
            // and bullets under a label of notes, are not checks.
            "FR-1: Amendment: (Amended 2026-10-30.) Entries may also arrive by import. (line 13)",
            "FR-2: Close the ledger — The user can close the ledger.",
            // int-xy3v2s#ac3: an acceptance block keeps its form.
            "Given an open ledger, closing it locks every row",
            // int-xy3v2s#ac1: a statement stops at its bullets; a dotted id
            // is kept whole; a fence holds no checks.
            "FR-3.1: Export — Rows export as CSV.",
            "FR-3.1: The header names each column. (line 28)",
            // int-xy3v2s#ac2: each dated note is its own check.
            "FR-3.1: Amendment: Amended 2026-11-02. Also as JSON. (line 32)",
            "FR-3.1: Amendment: (Amended 2026-11-03.) And as XML. Amendments to this note need sign-off. (line 33)",
            // int-xy3v2s#ac4: an NFR heading's bullets count once.
            "NFR-3: Success rate",
            "NFR-3: Ninety-nine in a hundred imports pass. (line 37)",
            // int-xy3v2s#ac4: the NFR section's bullets.
            "NFR-1 Speed. Listing returns in under a second.",
            "NFR-2 Parity. Every FR behaves the same on each OS.",
        ],
        "{out}"
    );
}
