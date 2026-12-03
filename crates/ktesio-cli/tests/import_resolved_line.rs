//! End-to-end: a deferred-work entry closed by a trailing `resolved:` line.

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
    /// The status tag of the record written for the entry titled `t`.
    fn status(&self, out: &Value, t: &str) -> String {
        let it = out["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"].as_str().unwrap().contains(t))
            .unwrap_or_else(|| panic!("no {t}: {out}"));
        let body = std::fs::read_to_string(
            self.root()
                .join(format!(".ktesio/intents/{}.md", it["id"].as_str().unwrap())),
        )
        .unwrap();
        let at = body.find("\"status-").unwrap_or_else(|| panic!("{body}"));
        body[at + 1..].split('"').next().unwrap().to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const LEDGER: &str = "# Deferred work

<!-- `resolved: <what landed> <date>` is the last key of an entry. -->

## From the review of story 4-2

- source_spec: `spec-4-2-retries.md`
  summary: Alpha retries are unbounded.
  evidence: the loop in retry.rs has no cap.
  resolved: story 4-3 capped them at five (PR #12) 2026-09-22

- source_spec: `spec-4-2-retries.md`
  summary: Bravo backoff has no jitter.
  evidence: every client retries on the same tick.
  Resolved: the hardening batch added jitter — pinned by
  `retries_spread_out` (2026-10-01).

- **Charlie — the cache warms on every start.** It reads the whole table.
  **Resolved 2026-11-14 by the 24-3 build:** the cache is kept across starts.

- **Delta — two halves of a fix.** Reads and writes both lack a guard.
  resolved: story 5-1 guards reads 2026-11-02; writes stay open for 5-2.

- **Echo — nothing landed yet.** The fix is planned.
  resolved: once story 6-1 lands

- **Foxtrot — only a date.** The fix is planned.
  resolved: 2026-11-02

- **Golf — part of it landed.** The fix is half done.
  resolved-in-part by story 6-2 (2026-11-12): the listing half.

- **Hotel — said in passing.** The bug resolved: itself once on 2026-11-02, then came back.

- source_spec: `spec-4-2-retries.md`
  summary: India the first item is fixed.
  resolved: story 4-4 (PR #14) 2026-10-10
  summary: Juliet the second item is not.
  evidence: still reproduces.

- **Kilo — a plan, not a fix.** It waits.
  resolved: not yet, revisit 2026-01-05

- **Lima — a date to come.** It waits.
  resolved: story 9-9 will land it 2999-01-01

- **Mike — a date in a path.** It waits.
  resolved: see docs/2026-09-22-spec.md

- **November — after a blank line.** The fix came later.

  resolved: story 7-1 landed it
  on 2026-10-03.

- **Oscar — the date is evidence's.** It waits.

  resolved: story 7-2 should
  evidence: reproduced 2026-01-05

- source_spec: `spec-4-2-retries.md`
  summary: Papa the first item.
  summary: Quebec the last item.

  resolved: story 4-5 (PR #15) 2026-10-11

**Romeo — a paragraph entry.** It reads the whole table.

**Resolved 2026-11-14 by the 24-3 build:** the cache is kept.
";

/// int-3j34px#ac1, int-3j34px#ac2, int-3j34px#ac3: a `resolved:` line with
/// what landed and a date closes its entry; near misses keep it open.
#[test]
fn a_resolved_line_closes_its_ledger_entry() {
    let r = Repo::new("import-resolved-line");
    r.put(
        "_bmad-output/implementation-artifacts/deferred-work.md",
        LEDGER,
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    // int-3j34px#ac1: the label in any case, its date on the line that
    // carries it on, or `Resolved` and a date in bold.
    assert_eq!(r.status(&out, "Alpha retries"), "status-done");
    assert_eq!(r.status(&out, "Bravo backoff"), "status-done");
    assert_eq!(r.status(&out, "Charlie"), "status-done");
    // int-3j34px#ac2: part stays open, no date, only a date, a longer
    // label, and the words inside a sentence.
    assert_eq!(r.status(&out, "Delta"), "status-open");
    assert_eq!(r.status(&out, "Echo"), "status-open");
    assert_eq!(r.status(&out, "Foxtrot"), "status-open");
    assert_eq!(r.status(&out, "Golf"), "status-open");
    assert_eq!(r.status(&out, "Hotel"), "status-open");
    // int-3j34px#ac2: a plan, a date to come, a date in a path, and a
    // date on the next `key:` line.
    assert_eq!(r.status(&out, "Kilo"), "status-open");
    assert_eq!(r.status(&out, "Lima"), "status-open");
    assert_eq!(r.status(&out, "Mike"), "status-open");
    assert_eq!(r.status(&out, "Oscar"), "status-open");
    // int-3j34px#ac1: an indented paragraph after a blank line, and a
    // paragraph at the margin under a paragraph entry, which is no entry
    // of its own.
    assert_eq!(r.status(&out, "November"), "status-done");
    assert_eq!(r.status(&out, "Romeo"), "status-done");
    assert!(
        !out.to_string().contains("Deferred: Resolved 2026-11-14"),
        "{out}"
    );
    // int-3j34px#ac3: a grouped entry's line closes only its own item; one
    // after a blank line, the last item, as a status line does.
    assert_eq!(r.status(&out, "India"), "status-done");
    assert_eq!(r.status(&out, "Juliet"), "status-open");
    assert_eq!(r.status(&out, "Papa"), "status-open");
    assert_eq!(r.status(&out, "Quebec"), "status-done");
    // A second import reads the same.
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

/// int-3j34px#ac1: an entry imported open and given a `resolved:` line
/// later is rewritten once as done; `check` then reports nothing for it.
#[test]
fn a_later_resolved_line_rewrites_the_open_record_once() {
    let r = Repo::new("import-resolved-later");
    let path = "_bmad-output/implementation-artifacts/deferred-work.md";
    let open = "# Deferred work\n\n## From review\n\n- source_spec: `spec-4-2-retries.md`\n  summary: Alpha retries are unbounded.\n  evidence: the loop has no cap.\n";
    r.put(path, open);
    let first = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(r.status(&first, "Alpha"), "status-open");
    let old = first["items"][0]["id"].as_str().unwrap().to_string();
    r.put(
        path,
        &format!("{open}  resolved: story 4-3 capped them (PR #12) 2026-09-22\n"),
    );
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(dry["items"][0]["state"], "changed", "{dry}");
    assert_eq!(dry["items"][0]["old"], old.as_str(), "{dry}");
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(r.status(&out, "Alpha"), "status-done");
    let again = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );
    let bin = env!("CARGO_BIN_EXE_ktb");
    let o = Command::new(bin)
        .args(["check", "--all", "--json"])
        .current_dir(r.root())
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", r.dir.join("home"))
        .env("PATH", Path::new(bin).parent().unwrap())
        .env("KTESIO_APPS_DIR", r.dir.join("apps"))
        .output()
        .unwrap();
    let check = String::from_utf8_lossy(&o.stdout);
    assert!(!check.contains("deferred-work.md"), "{check}");
}
