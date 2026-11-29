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

## Deferred from: review of story 2-1 (2026-05-01)

The review passed. These wait for later:

**MEDIUM — follow-ups:**

- **M1 — trim names before storing them.** Names are trimmed only on compare.
- ~~**M2 — cap the upload size.**~~ CLOSED in 2-2.

**(a) Story 2-3 — give cancel its own failure channel.** Today a failed
cancel throws, and the caller treats a throw as retryable.

**L1 (LOW) — dates are loosely checked:** a bare year parses as a date.

**N1 — a dead test flag (APPLIED, RESOLVED in 2-1).** Removed; listed for the record.

**Batch — small polish (from the 2-1 review).** None changes a contract.

- **P1** — rename the helper.
- **P2** — drop the unused import.

**Owed before the epic closes:**

**Not an entry, a label alone**

```text
**Inside a fence is not an entry.** Nor is this.
```
";

/// int-jrkqge: a bold-led paragraph in a ledger section is a deferred intent;
/// a bold label alone, or one that heads a list, is not.
#[test]
fn bold_led_ledger_paragraphs_are_deferred_intents() {
    let r = Repo::new("import-deferred-paragraphs");
    r.put(
        "_bmad-output/implementation-artifacts/deferred-work.md",
        LEDGER,
    );
    let out = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let titles: Vec<&str> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            // int-jrkqge#ac3: list entries, as before.
            "Deferred: M1 — trim names before storing them",
            "Deferred: M2 — cap the upload size",
            // int-jrkqge#ac1: bold-led paragraphs, a label with text after it too.
            "Deferred: (a) Story 2-3 — give cancel its own failure channel",
            "Deferred: L1 (LOW) — dates are loosely checked: a bare year parses as a date.",
            "Deferred: N1 — a dead test flag (APPLIED, RESOLVED in 2-1)",
            // int-jrkqge#ac2: a paragraph that heads a list is not; its items are.
            "Deferred: P1 — rename the helper.",
            "Deferred: P2 — drop the unused import.",
        ],
        "{out}"
    );
    // int-jrkqge#ac1: the same status rules as list entries.
    let tags = |n: usize| out["items"][n]["source"].as_str().unwrap().to_string();
    assert!(tags(2).contains("@(a) Story 2-3"), "{out}");
    let real = r.json(&["import", "--from", "bmad", "--json"]);
    let body = |n: usize| {
        std::fs::read_to_string(r.root().join(format!(
            ".ktesio/intents/{}.md",
            real["items"][n]["id"].as_str().unwrap()
        )))
        .unwrap()
    };
    assert!(body(2).contains("\"status-open\""), "{}", body(2));
    assert!(
        body(2).contains("the caller treats a throw as retryable"),
        "{}",
        body(2)
    );
    assert!(body(4).contains("\"status-done\""), "{}", body(4));
}
