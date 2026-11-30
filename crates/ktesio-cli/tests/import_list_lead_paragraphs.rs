//! End-to-end: a bold-led ledger paragraph that names the items of the
//! list after it by a range (`**NITS — N1..N6 …**`) only introduces that
//! list: the items are the entries, the paragraph is not one.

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

## Deferred from: code review of 6-1 (2026-07-01)

**NITS — N1..N3 (from the 6.1 adversarial review).** Low-severity polish items.
Deferred as a batch; none changes a contract. (Line refs point at the
original review.)

- **N1** — Replay hardcodes the status class.
- **N2** — The committed column is dead.
- **N3** — Malformed JSON returns a retryable error.

**Q7 — the retry budget resets on every deploy.** Noticed in passing.

**Z9 — the audit log rotates daily without a size cap.** Seen in staging.

- Rate limits are per process, not per tenant.

**R2–R5 — the export queue retries are uneven.** Seen in staging.

- The cache warms on every request.

**K4 — the webhook signer accepts expired keys.** Seen once.

- **K5** — The signer logs its key id.

**MINOR — R7–R8 from the pass.** Two small things.

- R7 — the banner flickers.
- R8 — the footer wraps.

**LOW — `L1..L2`.** Cosmetic.

- [ ] **L1** — spacing in the table.
- [ ] **L2** — a stray comma.

**TYPOS — T-1..T-2 (second pass).** Polish.

- **T-1** — a typo in the help.
- **T-2** — a doubled word.
";

/// int-nf3017#ac1, int-nf3017#ac2
#[test]
fn a_range_lead_before_its_list_is_not_an_entry() {
    let r = Repo::new("import-list-lead-paragraphs");
    r.put(
        "_bmad-output/implementation-artifacts/deferred-work.md",
        LEDGER,
    );
    let out = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let titles: Vec<String> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap().to_string())
        .collect();
    let has = |t: &str| titles.iter().any(|x| x.contains(t));
    // int-nf3017#ac1: the lead is not an entry; its items are.
    assert!(!has("NITS"), "{titles:?}");
    for t in ["N1", "N2", "N3"] {
        assert!(
            has(&format!("Deferred: **{t}**")) || has(&format!("Deferred: {t} ")),
            "{t}: {titles:?}"
        );
    }
    // int-nf3017#ac1: other ways to write the range and the items.
    for t in ["MINOR", "LOW —", "TYPOS"] {
        assert!(!has(t), "{t}: {titles:?}");
    }
    for t in [
        "the banner",
        "the footer",
        "spacing in",
        "a stray comma",
        "a typo in",
        "a doubled word",
    ] {
        assert!(has(t), "{t}: {titles:?}");
    }
    // int-nf3017#ac2: near misses stay entries: a paragraph with a list
    // after it later, a range the list does not open with, and a list
    // right after it with no range.
    for t in ["Q7 —", "Z9 —", "R2–R5 —", "K4 —"] {
        assert!(has(t), "{t}: {titles:?}");
    }
    for t in ["Rate limits", "The cache warms", "K5"] {
        assert!(has(t), "{t}: {titles:?}");
    }
    assert_eq!(titles.len(), 16, "{titles:?}");
}
