//! End-to-end: deferred-work entries written as bold-led paragraphs.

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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const LEDGER: &str = "# Deferred work

**Last updated:** 2026-11-29

## Deferred from: review of story 2-1 (2026-05-01)
**K1 — a paragraph first in its section.** It opens the section body.

The review passed. These wait for later:

**MEDIUM — follow-ups:**

- **M1 — trim names before storing them.** Names are trimmed only on compare.
- ~~**M2 — cap the upload size.**~~ CLOSED in 2-2.
- Deferred from the review of story 2-1: the shared item.

**(a) Story 2-3 — give cancel its own failure channel.** Today a failed
cancel throws, and the caller treats a throw as retryable.

**L1 (LOW) — dates are loosely checked:** a bare year parses as a date.

**Reviewed by:** Sam

~~**N1 — a dead test flag.** Removed in 2-1.~~

**Deferred from the review of story 2-1: the shared item, as prose.** Same start.

**Q1 — an entry with a list right after it.** It stands on its own.

- **P1** — rename the helper.

**R1 — steps that stay with it.** Do these in order:
  - step a
  - step b

**Batch — small polish (from the 2-1 review):**
- **P2** — drop the unused import.

***

**Owed before the epic closes:**

**Not an entry, a label alone**

```text
**Inside a fence is not an entry.** Nor is this.
```
";

/// int-jrkqge: a bold-led paragraph in a ledger section is a deferred intent;
/// a bold label alone, a label and its value, or one that heads a list,
/// is not.
#[test]
fn bold_led_ledger_paragraphs_are_deferred_intents() {
    let r = Repo::new("import-deferred-paragraphs");
    let path = "_bmad-output/implementation-artifacts/deferred-work.md";
    // int-jrkqge#ac3: the list entries alone first, to compare their records.
    let lists: String = LEDGER
        .lines()
        .filter(|l| l.starts_with("- ") || l.starts_with('#') || l.is_empty())
        .map(|l| format!("{l}\n"))
        .collect();
    r.put(path, &lists);
    let before = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    r.put(path, LEDGER);
    let out = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let items = out["items"].as_array().unwrap();
    let titles: Vec<&str> = items.iter().map(|i| i["title"].as_str().unwrap()).collect();
    assert_eq!(
        titles,
        [
            // int-jrkqge#ac1: a paragraph that opens a section body.
            "Deferred: K1 — a paragraph first in its section",
            // int-jrkqge#ac3: list entries, as before.
            "Deferred: M1 — trim names before storing them",
            "Deferred: M2 — cap the upload size",
            "Deferred: Deferred from the review of story 2-1: the shared item.",
            // int-jrkqge#ac1: bold-led paragraphs, a label with text after it too.
            "Deferred: (a) Story 2-3 — give cancel its own failure channel",
            "Deferred: L1 (LOW) — dates are loosely checked: a bare year parses as a date.",
            // int-jrkqge#ac1: struck out, it is done.
            "Deferred: N1 — a dead test flag. Removed in 2-1.",
            "Deferred: Deferred from the review of story 2-1: the shared item, as prose",
            // int-jrkqge#ac1: a whole entry stays one when a list follows it.
            "Deferred: Q1 — an entry with a list right after it",
            "Deferred: P1 — rename the helper.",
            // int-jrkqge#ac1: its indented steps stay with it.
            "Deferred: R1 — steps that stay with it",
            // int-jrkqge#ac2: a paragraph that heads a list is not; its items are.
            "Deferred: P2 — drop the unused import.",
        ],
        "{out}"
    );
    // int-jrkqge#ac3: every list entry keeps the source it had without the
    // paragraphs, though a paragraph shares its first words.
    for b in before["items"].as_array().unwrap() {
        assert!(
            items.iter().any(|i| i["source"] == b["source"]),
            "{b}: {out}"
        );
    }
    let real = r.json(&["import", "--from", "bmad", "--json"]);
    let body = |n: usize| {
        std::fs::read_to_string(r.root().join(format!(
            ".ktesio/intents/{}.md",
            real["items"][n]["id"].as_str().unwrap()
        )))
        .unwrap()
    };
    // int-jrkqge#ac1: the same status rules as list entries.
    assert!(body(4).contains("\"status-open\""), "{}", body(4));
    assert!(
        body(4).contains("the caller treats a throw as retryable"),
        "{}",
        body(4)
    );
    assert!(body(6).contains("\"status-done\""), "{}", body(6));
    assert!(body(10).contains("- step a - step b"), "{}", body(10));
}
