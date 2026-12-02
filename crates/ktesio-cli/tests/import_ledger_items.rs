//! End-to-end: a deferred-work entry links the spec or story it came
//! from, an entry that groups several items becomes one record per item,
//! and a status line after a blank line stays with its entry or is named.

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

const IA: &str = "_bmad-output/implementation-artifacts";
const PATH: &str = "_bmad-output/implementation-artifacts/deferred-work.md";

fn story(title: &str) -> String {
    format!("# Story {title}\n\nStatus: done\n\n## Acceptance Criteria\n\n1. it works\n")
}

/// The id and the links of a live record's file text.
fn id_links(t: &str) -> (String, String) {
    let id = t
        .lines()
        .nth(1)
        .unwrap()
        .split('"')
        .nth(1)
        .unwrap()
        .to_string();
    let links = t
        .lines()
        .find(|l| l.starts_with("links = "))
        .unwrap_or("")
        .to_string();
    (id, links)
}

fn status_of(t: &str) -> &str {
    t.lines()
        .find(|l| l.starts_with("tags = "))
        .and_then(|l| l.split("status-").nth(1))
        .and_then(|s| s.split('"').next())
        .unwrap_or("")
}

fn all_same(v: &Value) -> bool {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["state"] == "same")
}

fn setup(r: &Repo) {
    r.put(&format!("{IA}/1-2-login.md"), &story("1.2: Login"));
    r.put(&format!("{IA}/1-3-logout.md"), &story("1.3: Logout"));
    r.put(
        &format!("{IA}/spec-cart-totals.md"),
        "# Cart totals\n\n## Acceptance Criteria\n\n- totals add up\n",
    );
}

/// int-m6dzpw#ac1: an entry links, with `touches`, the spec or story its
/// `source_spec:` names, else the one its section heading names by file
/// name or story number; two candidates, or a `source_spec:` that names no
/// imported document, link none.
#[test]
fn a_deferral_touches_the_spec_it_came_from() {
    let r = Repo::new("import-ledger-spec-links");
    setup(&r);
    r.put(
        PATH,
        "# Deferred Work

## Deferred from: code review of spec-cart-totals.md (2026-10-01)

- Rounding is left to the payment provider.

## Deferred from: HACR-1.2 build (2026-10-02)

- The session cookie lacks a max age.
- source_spec: `_bmad-output/implementation-artifacts/1-3-logout.md`
  summary: Logout leaves the refresh token alive.

## Deferred from: HACR-1.2 and HACR-1.3 review (2026-10-03)

- Both stories log the user id in plain text.

## Deferred from: the release review (2026-10-04)

- source_spec: `_bmad-output/implementation-artifacts/gone.md`
  summary: A spec that is not there names no intent.
",
    );
    r.import();
    let id = |t: &str| id_links(&r.live(t)).0;
    let (login, logout, cart) = (id("1.2: Login"), id("1.3: Logout"), id("Cart totals"));
    let links = |t: &str| id_links(&r.live(t)).1;
    assert_eq!(
        links("Deferred: Rounding is left to the payment provider."),
        format!("links = [\"touches:{cart}\"]")
    );
    assert_eq!(
        links("Deferred: The session cookie lacks a max age."),
        format!("links = [\"touches:{login}\"]")
    );
    // Its own `source_spec:` wins over the heading.
    assert_eq!(
        links("Deferred: Logout leaves the refresh token alive."),
        format!("links = [\"touches:{logout}\"]")
    );
    assert_eq!(
        links("Deferred: Both stories log the user id in plain text."),
        ""
    );
    assert_eq!(
        links("Deferred: A spec that is not there names no intent."),
        ""
    );
    // The link is walked from the story: its deferrals are reachable.
    let walk = r.json(&["recall", "--from", &login, "--json"]);
    assert!(
        walk.to_string()
            .contains("The session cookie lacks a max age"),
        "{walk}"
    );
    // int-m6dzpw#ac4: nothing changes on a second import.
    assert!(all_same(&r.dry()), "{}", r.dry());
}

/// int-m6dzpw#ac2: an entry with two or more `summary:` lines, or a list entry
/// whose own line is a label ending with `:` over nested bullets, is one
/// record per item, each with its own status; the first keeps the entry's
/// key. One summary, or nested bullets under a sentence, stay one record.
#[test]
fn a_grouped_entry_is_one_record_per_item() {
    let r = Repo::new("import-ledger-grouped");
    setup(&r);
    r.put(
        PATH,
        "# Deferred Work

## Deferred from: code review of spec-cart-totals.md (2026-10-01)

- source_spec: `_bmad-output/implementation-artifacts/spec-cart-totals.md`
  summary: Totals ignore the currency's minor unit.
  evidence: line 40 rounds to cents.
  summary: Discounts apply after tax.
  evidence: line 52.
  RESOLVED 2026-11-16: discounts now apply before tax (#12).
- **Review follow-ups:**
  - The cart badge counts removed items.
  - The empty cart shows a spinner. CLOSED 2026-11-17 in #13.
- The coupon field trims spaces:
  - leading ones;
  - trailing ones.
- source_spec: `_bmad-output/implementation-artifacts/spec-cart-totals.md`
  summary: Totals are not cached.
",
    );
    let first = r.import();
    let titles: Vec<&str> = first["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["source"].as_str().unwrap().starts_with(PATH))
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "Deferred: Totals ignore the currency's minor unit",
            "Deferred: Discounts apply after tax",
            "Deferred: Review follow-ups: The cart badge counts removed items.",
            "Deferred: Review follow-ups: The empty cart shows a spinner",
            "Deferred: The coupon field trims spaces: leading ones",
            "Deferred: Totals are not cached.",
        ],
        "{first}"
    );
    let st = |t: &str| status_of(&r.live(t)).to_string();
    assert_eq!(
        st("Deferred: Totals ignore the currency's minor unit"),
        "open"
    );
    assert_eq!(st("Deferred: Discounts apply after tax"), "done");
    assert_eq!(
        st("Deferred: Review follow-ups: The cart badge counts removed items."),
        "open"
    );
    assert_eq!(
        st("Deferred: Review follow-ups: The empty cart shows a spinner"),
        "done"
    );
    // The first item keeps the key the whole entry had.
    let src = |t: &str| -> String {
        first["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == t)
            .map(|i| {
                i["source"]
                    .as_str()
                    .unwrap()
                    .rsplit_once('#')
                    .unwrap()
                    .0
                    .to_string()
            })
            .unwrap()
    };
    assert!(
        src("Deferred: Totals ignore the currency's minor unit")
            .contains("Totals ignore the currency"),
        "{first}"
    );
    assert!(all_same(&r.dry()), "{}", r.dry());
}

/// int-m6dzpw#ac3: a status line after a blank line stays with the entry it
/// follows: indented, at the margin, or a bold paragraph; one before a
/// section's first entry is listed in `orphans`; a note at the margin that
/// is not a status line joins nothing.
#[test]
fn a_status_line_after_a_blank_line_stays_with_its_entry() {
    let r = Repo::new("import-ledger-blank-status");
    setup(&r);
    r.put(
        PATH,
        "# Deferred Work

## Deferred from: release review (2026-10-01)

RESOLVED 2026-11-01: nothing was open before the first entry.

- The export button has no label.

  RESOLVED 2026-11-16 by #21: it has one.
- The import page reloads twice.

RESOLVED 2026-11-17: one reload since #22.

- The search box loses focus.

Owner notes: the search box needs a design pass first.

**The footer overlaps the cookie banner.** Seen on small screens.

**CLOSED 2026-11-18:** the banner moved up in #23.

- The help link opens in the same tab.
",
    );
    let out = r.import();
    let st = |t: &str| status_of(&r.live(t)).to_string();
    assert_eq!(st("Deferred: The export button has no label."), "done");
    assert_eq!(st("Deferred: The import page reloads twice."), "done");
    assert_eq!(st("Deferred: The search box loses focus."), "open");
    assert_eq!(
        st("Deferred: The footer overlaps the cookie banner"),
        "done"
    );
    assert_eq!(st("Deferred: The help link opens in the same tab."), "open");
    // The status lines are in their entry's record, not records of their own.
    let export = r.live("Deferred: The export button has no label.");
    assert!(export.contains("RESOLVED 2026-11-16 by #21"), "{export}");
    // The entry right after it, with no blank line, is not swallowed.
    assert!(!export.contains("reloads twice"), "{export}");
    let titles: Vec<&str> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    assert!(
        !titles.iter().any(|t| t.contains("CLOSED 2026-11-18")),
        "{titles:?}"
    );
    assert_eq!(
        out["orphans"],
        serde_json::json!([format!(
            "{PATH}:5: RESOLVED 2026-11-01: nothing was open before the first entry."
        )]),
        "{out}"
    );
    assert!(all_same(&r.dry()), "{}", r.dry());
}

/// int-m6dzpw#ac2: only the bullets at the shallowest depth are items, so a
/// sub-point stays with its item and one item over sub-bullets is one
/// record; a label alone written by an older import is the first item's.
#[test]
fn nested_items_split_at_their_own_depth() {
    let r = Repo::new("import-ledger-nested-depth");
    setup(&r);
    r.put(
        PATH,
        "# Deferred Work

## Deferred from: release review (2026-10-01)

- **Review follow-ups:**
  - The cart badge counts removed items.
    - It counts them twice on reload.
  - The empty cart shows a spinner.
- **One item:**
  - The coupon field trims spaces.
    - leading ones;
    - trailing ones.
- **Two stories:**
  - source_spec: `_bmad-output/implementation-artifacts/1-2-login.md`
    summary: Login has no rate limit.
  - source_spec: `_bmad-output/implementation-artifacts/1-3-logout.md`
    summary: Logout skips the audit log.
",
    );
    // A record ktb 0.0.18 wrote for the whole entry, keyed by its opening.
    r.put(
        ".ktesio/intents/int-a1b2c3.md",
        "+++\nid = \"int-a1b2c3\"\nkind = \"intent\"\ntitle = \"Deferred: Review follow-ups\"\ncreated = \"2026-11-01\"\ntags = [\"bmad\", \"deferred\", \"status-open\"]\nsource = \"_bmad-output/implementation-artifacts/deferred-work.md@Review follow-ups: The cart badge cou...#deadbeef\"\n+++\n\nReview follow-ups: The cart badge counts removed items. The empty cart shows a spinner.\n\nDeferred from: release review (2026-10-01)\nStatus: open\nSource: _bmad-output/implementation-artifacts/deferred-work.md\n",
    );
    let out = r.dry();
    let items: Vec<(&str, &str)> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["source"].as_str().unwrap().starts_with(PATH))
        .map(|i| {
            (
                i["title"].as_str().unwrap(),
                i["old"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        items,
        [
            (
                "Deferred: Review follow-ups: The cart badge counts removed items",
                "int-a1b2c3"
            ),
            (
                "Deferred: Review follow-ups: The empty cart shows a spinner.",
                ""
            ),
            ("Deferred: One item: The coupon field trims spaces", ""),
            ("Deferred: Login has no rate limit.", ""),
            ("Deferred: Logout skips the audit log.", ""),
        ],
        "{out}"
    );
    r.import();
    // Each bullet links the story its own `source_spec:` names.
    let logout = id_links(&r.live("1.3: Logout")).0;
    assert_eq!(
        id_links(&r.live("Deferred: Logout skips the audit log.")).1,
        format!("links = [\"touches:{logout}\"]")
    );
    assert!(all_same(&r.dry()), "{}", r.dry());
}

/// int-m6dzpw#ac1, int-m6dzpw#ac3: a status word alone in bold before its
/// date is a status line, and a `source_spec:` path followed by a stop
/// still names its document.
#[test]
fn a_bold_status_word_and_a_path_before_a_stop() {
    let r = Repo::new("import-ledger-bold-word");
    setup(&r);
    r.put(
        PATH,
        "# Deferred Work

## Deferred from: release review (2026-10-01)

- source_spec: `_bmad-output/implementation-artifacts/1-2-login.md`.
  summary: The login form keeps the password on back.

**RESOLVED** 2026-11-16: cleared on unload in #31.
",
    );
    let out = r.import();
    let t = r.live("Deferred: The login form keeps the password on back.");
    assert_eq!(status_of(&t), "done", "{t}");
    let login = id_links(&r.live("1.2: Login")).0;
    assert_eq!(id_links(&t).1, format!("links = [\"touches:{login}\"]"));
    assert!(out.get("orphans").is_none(), "{out}");
}

/// Records ktb 0.0.17 wrote: a story and a deferral keyed the old way.
const OLD_STORY: &str = r#"+++
id = "int-g8w2n5"
kind = "intent"
title = "1.2: Login"
created = "2026-12-02"
tags = ["bmad", "story", "status-done"]
source = "_bmad-output/implementation-artifacts/1-2-login.md#7cb7c89d"
+++

1. it works

Acceptance checks:
ac1: it works

Status: done
Full text: _bmad-output/implementation-artifacts/1-2-login.md
"#;
const OLD_DEFERRAL: &str = r#"+++
id = "int-ee45b5"
kind = "intent"
title = "Deferred: The login form keeps the password on back."
created = "2026-12-02"
tags = ["bmad", "deferred", "status-open"]
source = "_bmad-output/implementation-artifacts/deferred-work.md@source_spec: _bmad-output/implementat...#c6cfda14"
+++

source_spec: _bmad-output/implementation-artifacts/1-2-login.md summary: The login form keeps the password on back.

Deferred from: Deferred from: release review (2026-10-01)
Status: open
Source: _bmad-output/implementation-artifacts/deferred-work.md
"#;

/// int-m6dzpw#ac1, int-m6dzpw#ac4: a deferral an older import keyed by
/// position is rewritten where it is, once, to link its story; no other
/// record moves, and the next import finds it `same`.
#[test]
fn an_older_deferral_links_its_story_in_place() {
    let r = Repo::new("import-ledger-old-link");
    r.put(&format!("{IA}/1-2-login.md"), &story("1.2: Login"));
    r.put(
        PATH,
        "# Deferred Work\n\n## Deferred from: release review (2026-10-01)\n\n- source_spec: `_bmad-output/implementation-artifacts/1-2-login.md`\n  summary: The login form keeps the password on back.\n",
    );
    r.put(".ktesio/intents/int-g8w2n5.md", OLD_STORY);
    r.put(".ktesio/intents/int-ee45b5.md", OLD_DEFERRAL);
    let dry = r.dry();
    let got: Vec<(&str, &str, &str)> = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["state"].as_str().unwrap(),
                i["id"].as_str().unwrap_or(""),
                i["old"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        got,
        [("same", "int-g8w2n5", ""), ("changed", "", "int-ee45b5")],
        "{dry}"
    );
    assert!(
        dry["items"][1]["source"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{PATH}@source_spec: _bmad-output/implementat...#")),
        "{dry}"
    );
    r.import();
    let t = r.live("Deferred: The login form keeps the password on back.");
    assert_eq!(id_links(&t).1, "links = [\"touches:int-g8w2n5\"]");
    assert!(all_same(&r.dry()), "{}", r.dry());
}
