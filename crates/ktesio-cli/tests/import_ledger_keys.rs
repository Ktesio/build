//! End-to-end: deferred-work ledger entries keep their source location
//! when sections are inserted around them, are hashed whole, say their
//! `Deferred from:` label once, and records an older import keyed by
//! position are found again by their content.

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
    fn dry(&self) -> Value {
        self.json(&["import", "--from", "bmad", "--dry-run", "--json"])
    }
    fn import(&self) -> Value {
        self.json(&["import", "--from", "bmad", "--json"])
    }
    /// The live record (not superseded) whose title is `title`: its file text.
    fn live(&self, title: &str) -> String {
        let mut all = Vec::new();
        for d in ["intents", "decisions"] {
            let Ok(dir) = std::fs::read_dir(self.root().join(".ktesio").join(d)) else {
                continue;
            };
            for e in dir {
                all.push(std::fs::read_to_string(e.unwrap().path()).unwrap());
            }
        }
        let gone: Vec<String> = all
            .iter()
            .filter_map(|t| t.lines().find(|l| l.starts_with("supersedes = ")))
            .flat_map(|l| {
                l.split('"')
                    .skip(1)
                    .step_by(2)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut hits: Vec<&String> = all
            .iter()
            .filter(|t| t.contains(&format!("title = \"{title}\"")))
            .filter(|t| {
                let id = t.lines().nth(1).unwrap().split('"').nth(1).unwrap();
                !gone.iter().any(|g| g == id)
            })
            .collect();
        assert_eq!(hits.len(), 1, "one live record titled {title}");
        hits.pop().unwrap().clone()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const PATH: &str = "_bmad-output/implementation-artifacts/deferred-work.md";

/// The ledger: three entries that open alike (`source_spec:` on one
/// story), two more on another story with the same summary, a paragraph
/// entry, and a section whose heading does not say `Deferred from:`.
/// `inserted` goes above the first section; `built` ends the
/// second and third entries, which are past 600 bytes.
fn ledger(inserted: &str, built: &str) -> String {
    let mid: Vec<String> = (1..16)
        .map(|n| format!("Run {n} lost one job when the pod restarted."))
        .collect();
    let long: Vec<String> = (1..26)
        .map(|n| {
            format!("Step {n}: the worker reads the queue, takes a lease, writes the row and acks the job.")
        })
        .collect();
    format!(
        "# Deferred work

{inserted}## Deferred from: code review of 3-1 (2026-08-01)

- source_spec: `docs/stories/3-1-export.md`
  summary: The export retries forever on a 500 from the store.
  evidence: seen in staging.

- source_spec: `docs/stories/3-1-export.md`
  summary: The export queue drops jobs when the pod restarts.
  evidence: {}
{built}
- source_spec: `docs/stories/3-1-export.md`
  summary: The export worker holds its lease across the whole batch.
  evidence: {}
{built}
## Deferred from: code review of 3-2 (2026-08-02)

- source_spec: `docs/stories/3-2-import.md`
  summary: The import keeps no record of rows it skipped.
  evidence: seen once.

- source_spec: `docs/stories/3-2-import.md`
  summary: The import keeps no record of rows it skipped.
  evidence: the same words, from the second reviewer.

**N2 — the CSV reader trusts the header row.** Seen in review.

## Review of 3-3 (2026-08-03)

- The audit log rotates daily without a size cap.
- MOVED to 4.2: the retry budget resets on every deploy.
",
        mid.join(" "),
        long.join(" "),
    )
}

/// A section a branch inserts above others, with two entries that open
/// as the ones after them do.
const INSERTED: &str = "## Deferred from: code review of 3-1b (2026-08-05)

- source_spec: `docs/stories/3-1-export.md`
  summary: The export logs the bearer token on a retry.
  evidence: seen in review.

- source_spec: `docs/stories/3-1-export.md`
  summary: The export writes its temp file to the repo root.
  evidence: seen in review.

";

/// A status line added to the end of a long entry.
const BUILT: &str = "  **BUILT 2026-09-01 in PR #42:** the lease is now taken per job.";

/// `(state, title)` of each item, and the counts by state.
fn states(v: &Value) -> (Vec<(String, String)>, [usize; 3]) {
    let mut n = [0; 3];
    let items: Vec<(String, String)> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            let s = i["state"].as_str().unwrap().to_string();
            n[["new", "changed", "same"]
                .iter()
                .position(|x| *x == s)
                .unwrap()] += 1;
            (s, i["title"].as_str().unwrap().to_string())
        })
        .collect();
    (items, n)
}

/// int-n84m8s#ac1
#[test]
fn an_inserted_section_is_new_and_every_other_entry_the_same() {
    let r = Repo::new("import-ledger-insert");
    r.put(PATH, &ledger("", ""));
    r.import();
    r.put(PATH, &ledger(INSERTED, ""));
    let dry = r.dry();
    let (items, [new, changed, same]) = states(&dry);
    assert_eq!((new, changed), (2, 0), "{items:?}");
    assert_eq!(same, 9, "{items:?}");
    for (s, t) in &items {
        if s == "new" {
            assert!(t.contains("bearer token") || t.contains("temp file"), "{t}");
        }
    }
    // The section moves to the end: still the same entries.
    r.import();
    let moved = ledger("", "") + "\n" + INSERTED;
    r.put(PATH, &moved);
    let (items, n) = states(&r.dry());
    assert_eq!(n, [0, 0, 11], "{items:?}");
    assert!(r.dry()["stale"].as_array().is_none_or(|s| s.is_empty()));
}

/// int-n84m8s#ac2
#[test]
fn a_status_line_added_to_a_long_entry_is_a_change() {
    let r = Repo::new("import-ledger-whole");
    r.put(PATH, &ledger("", ""));
    r.import();
    r.put(PATH, &ledger("", &format!("{BUILT}\n")));
    let (items, [new, changed, _]) = states(&r.dry());
    assert_eq!((new, changed), (0, 2), "{items:?}");
    let changed: Vec<&String> = items
        .iter()
        .filter(|(s, _)| s == "changed")
        .map(|x| &x.1)
        .collect();
    assert!(
        changed.iter().any(|t| t.contains("drops jobs")),
        "{changed:?}"
    );
    assert!(
        changed.iter().any(|t| t.contains("holds its lease")),
        "{changed:?}"
    );
    r.import();
    // Under 1,800 bytes the entry is kept whole; past it, head and tail.
    let mid = r.live("Deferred: The export queue drops jobs when the pod restarts");
    assert!(
        mid.contains("Run 15 lost one job") && mid.contains("BUILT 2026-09-01"),
        "{mid}"
    );
    let long = r.live("Deferred: The export worker holds its lease across the whole batch");
    assert!(long.contains("Step 1: the worker"), "{long}");
    assert!(long.contains("the lease is now taken per job"), "{long}");
    assert!(long.contains("bytes left out here"), "{long}");
    assert!(
        long.contains(&format!("the whole entry is in {PATH}")),
        "{long}"
    );
    let (items, n) = states(&r.dry());
    assert_eq!(n[..2], [0, 0], "{items:?}");
}

/// int-n84m8s#ac3
#[test]
fn the_deferred_from_label_is_said_once() {
    let r = Repo::new("import-ledger-label");
    r.put(PATH, &ledger("", ""));
    r.import();
    let first = r.live("Deferred: The export retries forever on a 500 from the store");
    assert!(
        first.contains("\nDeferred from: code review of 3-1 (2026-08-01)\n"),
        "{first}"
    );
    assert!(!first.contains("Deferred from: Deferred from:"), "{first}");
    // A section that does not say it gets the label.
    let audit = r.live("Deferred: The audit log rotates daily without a size cap.");
    assert!(
        audit.contains("\nDeferred from: Review of 3-3 (2026-08-03)\n"),
        "{audit}"
    );
}

/// The dry-run item titled `title`: its state, id and old id.
fn item<'a>(v: &'a Value, title: &str) -> (&'a str, &'a str, &'a str) {
    let i = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"].as_str() == Some(title))
        .unwrap_or_else(|| panic!("no item {title}: {v}"));
    let s = |k: &str| i[k].as_str().unwrap_or("");
    (s("state"), s("id"), s("old"))
}

/// int-n84m8s#ac4
#[test]
fn records_an_older_import_keyed_by_position_are_found_by_content() {
    let r = Repo::new("import-ledger-upgrade");
    for (rel, text) in OLD {
        r.put(&format!(".ktesio/{rel}"), text);
    }
    r.put(PATH, &ledger("", ""));
    let dry = r.dry();
    // Entries the old cut could not hide read as they did: same, same ids.
    for (title, id) in [
        (
            "Deferred: The export retries forever on a 500 from the store",
            "int-em8q7a",
        ),
        (
            "Deferred: N2 — the CSV reader trusts the header row",
            "int-eq2exk",
        ),
        (
            "Deferred: The audit log rotates daily without a size cap.",
            "int-bd5b6d",
        ),
        (
            "Deferred: MOVED to 4.2: the retry budget resets on every deploy.",
            "int-cx6qg8",
        ),
        (
            "Dropped: Deferred: MOVED to 4.2: the retry budget resets on every deploy.",
            "dec-sbxatk",
        ),
    ] {
        assert_eq!(item(&dry, title), ("same", id, ""), "{title}");
    }
    // Two entries alike: each keeps its own record.
    let twins: Vec<&str> = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["title"] == "Deferred: The import keeps no record of rows it skipped")
        .map(|i| i["id"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(twins.len(), 2);
    assert!(
        twins.contains(&"int-8cbn3y") && twins.contains(&"int-kg3e5s"),
        "{twins:?}"
    );
    // Entries past 600 bytes may hide a change: rewritten once, whole.
    for (title, old) in [
        (
            "Deferred: The export queue drops jobs when the pod restarts",
            "int-9gsy3q",
        ),
        (
            "Deferred: The export worker holds its lease across the whole batch",
            "int-ygnask",
        ),
    ] {
        assert_eq!(item(&dry, title), ("changed", "", old), "{title}");
    }
    let (_, n) = states(&dry);
    assert_eq!(n, [0, 2, 7], "{dry}");
    assert!(
        dry["stale"].as_array().is_none_or(|s| s.is_empty()),
        "{dry}"
    );
    // `check` reads the ledger as import does: those two, and no other.
    let drift = |v: &Value| -> String {
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "source-changed")
            .map(|f| f.to_string())
            .collect()
    };
    let found = drift(&r.json(&["check", "--json"]));
    assert!(
        found.contains("int-9gsy3q") && found.contains("int-ygnask"),
        "{found}"
    );
    assert!(
        !found.contains("int-em8q7a") && !found.contains("int-kg3e5s"),
        "{found}"
    );
    r.import();
    assert_eq!(drift(&r.json(&["check", "--json"])), "");
    let (items, n) = states(&r.dry());
    assert_eq!(n, [0, 0, 9], "{items:?}");
    // A section inserted, and a line added to an entry still keyed the old
    // way: two new, that one rewritten, the rest the same.
    let edited = ledger(INSERTED, "").replace(
        "evidence: seen in staging.",
        "evidence: seen in staging.\n  **OPEN 2026-09-02:** still seen after the 3-2 fix.",
    );
    r.put(PATH, &edited);
    let dry = r.dry();
    assert_eq!(
        item(
            &dry,
            "Deferred: The export retries forever on a 500 from the store"
        ),
        ("changed", "", "int-em8q7a")
    );
    let (items, n) = states(&dry);
    assert_eq!(n, [2, 1, 8], "{items:?}");
    assert!(
        dry["stale"].as_array().is_none_or(|s| s.is_empty()),
        "{dry}"
    );
    r.import();
    let (items, n) = states(&r.dry());
    assert_eq!(n, [0, 0, 11], "{items:?}");
}

/// int-n84m8s#ac4
#[test]
fn a_given_up_entry_an_older_import_wrote_is_found_when_it_changes() {
    let r = Repo::new("import-ledger-given-up");
    for (rel, text) in OLD {
        r.put(&format!(".ktesio/{rel}"), text);
    }
    let moved = "- MOVED to 4.2: the retry budget resets on every deploy.\n";
    r.put(
        PATH,
        &ledger("", "").replace(moved, &format!("{moved}  note: tracked in 4.2 now.\n")),
    );
    let dry = r.dry();
    // The intent stays given up under its id; its decision is rewritten.
    // (The title's sentence now ends where the entry goes on.)
    let title = "Deferred: MOVED to 4.2: the retry budget resets on every deploy";
    assert_eq!(item(&dry, title), ("same", "int-cx6qg8", ""));
    assert_eq!(
        item(&dry, &format!("Dropped: {title}")),
        ("changed", "", "dec-sbxatk")
    );
    assert!(
        dry["stale"].as_array().is_none_or(|s| s.is_empty()),
        "{dry}"
    );
    r.import();
    let dry = r.dry();
    let (items, n) = states(&dry);
    assert_eq!(n, [0, 0, 9], "{items:?}");
    assert!(
        dry["stale"].as_array().is_none_or(|s| s.is_empty()),
        "{dry}"
    );
    // One intent for the entry, and one live decision over it.
    let intents = std::fs::read_dir(r.root().join(".ktesio/intents"))
        .unwrap()
        .filter(|e| {
            std::fs::read_to_string(e.as_ref().unwrap().path())
                .unwrap()
                .contains("MOVED to 4.2")
        })
        .count();
    assert_eq!(intents, 1);
    r.live(&format!("Dropped: {title}"));
}

/// int-n84m8s#ac5
#[test]
fn an_entry_resolved_in_part_stays_open() {
    let r = Repo::new("import-ledger-in-part");
    r.put(
        PATH,
        "# Deferred work\n\n## Deferred from: review of 13-1 (2026-11-04)\n\n- The purge reaches every copy of a file.\n  **RESOLVED 2026-11-12 for 13.3** (one pass); the entry stays open for 13.5.\n- The token check runs on every plane.\n  **RESOLVED 2026-11-22 by 13.5.** What stays open moves to its own entries.\n",
    );
    r.import();
    let part = r.live("Deferred: The purge reaches every copy of a file");
    assert!(
        part.contains("\"status-open\"") && part.contains("Status: open"),
        "{part}"
    );
    let whole = r.live("Deferred: The token check runs on every plane");
    assert!(
        whole.contains("\"status-done\"") && whole.contains("Status: done"),
        "{whole}"
    );
}

/// int-n84m8s#ac1, int-n84m8s#ac2
#[test]
fn a_short_entry_marked_on_its_own_line_is_a_change() {
    let r = Repo::new("import-ledger-short");
    let before = "# Deferred work\n\n## Deferred from: review of 4-1 (2026-08-04)\n\n- Fix the audit log rotation size.\n- Rotate the key soon\n";
    r.put(PATH, before);
    r.import();
    // A status after the full stop, on the same line; a line under an
    // entry with no full stop.
    r.put(
        PATH,
        &before
            .replace("size.\n", "size. Done in PR 4.\n")
            .replace("soon\n", "soon\n  later: done in PR 5.\n"),
    );
    let dry = r.dry();
    let (items, n) = states(&dry);
    assert_eq!(n, [0, 2, 0], "{items:?}");
    assert!(
        dry["stale"].as_array().is_none_or(|s| s.is_empty()),
        "{dry}"
    );
    r.import();
    let (items, n) = states(&r.dry());
    assert_eq!(n, [0, 0, 2], "{items:?}");
}

/// Records ktb 0.0.17 wrote for [`LEDGER`]: list entries keyed by their
/// first 37 characters and `~n`, bodies cut at 600 bytes.
const OLD: &[(&str, &str)] = &[
    (
        "intents/int-8cbn3y.md",
        r##"+++
id = "int-8cbn3y"
kind = "intent"
title = "Deferred: The import keeps no record of rows it skipped"
created = "2026-12-02"
tags = ["bmad", "deferred", "status-open"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@source_spec: docs/stories/3-2-import....#abbd2502"
+++

source_spec: docs/stories/3-2-import.md summary: The import keeps no record of rows it skipped. evidence: seen once.

Deferred from: Deferred from: code review of 3-2 (2026-08-02)
Status: open
Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
    (
        "intents/int-9gsy3q.md",
        r##"+++
id = "int-9gsy3q"
kind = "intent"
title = "Deferred: The export queue drops jobs when the pod restarts"
created = "2026-12-02"
tags = ["bmad", "deferred", "status-open"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@source_spec: docs/stories/3-1-export....~2#5f1df000"
+++

source_spec: docs/stories/3-1-export.md summary: The export queue drops jobs when the pod restarts. evidence: Run 1 lost one job when the pod restarted. Run 2 lost one job when the pod restarted. Run 3 lost one job when the pod restarted. Run 4 lost one job when the pod restarted. Run 5 lost one job when the pod restarted. Run 6 lost one job when the pod restarted. Run 7 lost one job when the pod restarted. Run 8 lost one job when the pod restarted. Run 9 lost one job when the pod restarted. Run 10 lost one job when the pod restarted. Run 11 lost one job when the pod restarted. Run 12 lost ...

Deferred from: Deferred from: code review of 3-1 (2026-08-01)
Status: open
Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
    (
        "intents/int-bd5b6d.md",
        r##"+++
id = "int-bd5b6d"
kind = "intent"
title = "Deferred: The audit log rotates daily without a size cap."
created = "2026-12-02"
tags = ["bmad", "deferred", "status-open"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@The audit log rotates daily without a...#b683247c"
+++

The audit log rotates daily without a size cap.

Deferred from: Review of 3-3 (2026-08-03)
Status: open
Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
    (
        "intents/int-cx6qg8.md",
        r##"+++
id = "int-cx6qg8"
kind = "intent"
title = "Deferred: MOVED to 4.2: the retry budget resets on every deploy."
created = "2026-12-02"
tags = ["bmad", "deferred", "status-dropped"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@MOVED to 4.2: the retry budget resets...#d18a47f4"
+++

MOVED to 4.2: the retry budget resets on every deploy.

Deferred from: Review of 3-3 (2026-08-03)
Status: dropped
Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
    (
        "intents/int-em8q7a.md",
        r##"+++
id = "int-em8q7a"
kind = "intent"
title = "Deferred: The export retries forever on a 500 from the store"
created = "2026-12-02"
tags = ["bmad", "deferred", "status-open"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@source_spec: docs/stories/3-1-export....#79fe1ba8"
+++

source_spec: docs/stories/3-1-export.md summary: The export retries forever on a 500 from the store. evidence: seen in staging.

Deferred from: Deferred from: code review of 3-1 (2026-08-01)
Status: open
Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
    (
        "intents/int-eq2exk.md",
        r##"+++
id = "int-eq2exk"
kind = "intent"
title = "Deferred: N2 — the CSV reader trusts the header row"
created = "2026-12-02"
tags = ["bmad", "deferred", "status-open"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@p/N2 — the CSV reader trusts the head...#f654899e"
+++

N2 — the CSV reader trusts the header row. Seen in review.

Deferred from: Deferred from: code review of 3-2 (2026-08-02)
Status: open
Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
    (
        "intents/int-kg3e5s.md",
        r##"+++
id = "int-kg3e5s"
kind = "intent"
title = "Deferred: The import keeps no record of rows it skipped"
created = "2026-12-02"
tags = ["bmad", "deferred", "status-open"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@source_spec: docs/stories/3-2-import....~2#cdfd0fdb"
+++

source_spec: docs/stories/3-2-import.md summary: The import keeps no record of rows it skipped. evidence: the same words, from the second reviewer.

Deferred from: Deferred from: code review of 3-2 (2026-08-02)
Status: open
Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
    (
        "intents/int-ygnask.md",
        r##"+++
id = "int-ygnask"
kind = "intent"
title = "Deferred: The export worker holds its lease across the whole batch"
created = "2026-12-02"
tags = ["bmad", "deferred", "status-open"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@source_spec: docs/stories/3-1-export....~3#9034c8d5"
+++

source_spec: docs/stories/3-1-export.md summary: The export worker holds its lease across the whole batch. evidence: Step 1: the worker reads the queue, takes a lease, writes the row and acks the job. Step 2: the worker reads the queue, takes a lease, writes the row and acks the job. Step 3: the worker reads the queue, takes a lease, writes the row and acks the job. Step 4: the worker reads the queue, takes a lease, writes the row and acks the job. Step 5: the worker reads the queue, takes a lease, writes the row and acks the job. Step 6: the worker reads the queue, takes a lease, writes th...

Deferred from: Deferred from: code review of 3-1 (2026-08-01)
Status: open
Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
    (
        "decisions/dec-sbxatk.md",
        r##"+++
id = "dec-sbxatk"
kind = "decision"
title = "Dropped: Deferred: MOVED to 4.2: the retry budget resets on every deploy."
created = "2026-12-02"
supersedes = ["int-cx6qg8"]
tags = ["bmad", "history"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@dropped/MOVED to 4.2: the retry budget resets...#c35bc4b2"
+++

Deferred: MOVED to 4.2: the retry budget resets on every deploy. is marked MOVED to 4.2 in _bmad-output/implementation-artifacts/deferred-work.md. Its 1 imported records (the intent, its decisions, contracts and questions) are history: this record supersedes them.

Source: _bmad-output/implementation-artifacts/deferred-work.md
"##,
    ),
];
