//! End-to-end: a BMAD story file's lettered acceptance ids (`AC2b`) and
//! bold-labelled ids outside its acceptance section are checks, and a
//! rewrite keeps the check numbers of the record it supersedes.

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
    fn env<'a>(&self, c: &'a mut Command) -> &'a mut Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        c.current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
    }
    fn json(&self, args: &[&str]) -> Value {
        let o: Output = self
            .env(Command::new(env!("CARGO_BIN_EXE_ktb")).args(args))
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// `ktb` at a terminal, through `script`: what the person sees.
    #[cfg(unix)]
    fn tty(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin)
                .chain(args.iter().copied())
                .map(|a| format!("'{a}'"))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        let mut child = self
            .env(&mut c)
            .env("TERM", "dumb")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // `script` ends when its input does: keep it open until ktb exits.
        let stdin = child.stdin.take();
        let o = child.wait_with_output().unwrap();
        drop(stdin);
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
    }
    fn body(&self, id: &str) -> String {
        std::fs::read_to_string(self.root().join(format!(".ktesio/intents/{id}.md"))).unwrap()
    }
    /// Every `acN: text` line of the intents imported from `file`.
    fn checks(&self, out: &Value, file: &str) -> Vec<(String, String)> {
        let mut v = Vec::new();
        for it in out["items"].as_array().unwrap() {
            if it["kind"] != "intent" || !it["source"].as_str().unwrap().contains(file) {
                continue;
            }
            let body = self.body(it["id"].as_str().unwrap());
            for l in body.lines() {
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
    /// The one item whose source starts with `loc` and a `#`.
    fn item<'a>(&self, out: &'a Value, loc: &str) -> &'a Value {
        out["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| {
                i["source"]
                    .as_str()
                    .unwrap()
                    .starts_with(&format!("{loc}#"))
            })
            .unwrap_or_else(|| panic!("{loc}: {out}"))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";

/// Shaped like a story whose acceptance criteria are `### ACn — title`
/// headings, two of them lettered, after a heading that names one as prose.
fn restore_story() -> String {
    "# Story KIT-8.12: Restore on wake

## Story

As a person returning to an agent, I want what it had to be there.

## Acceptance Criteria

### AC1 — The files come back on wake

The synced files are restored before the engine serves.

### AC1b — The snapshot is found without a resident pointer

A fixed key names the live snapshot.

### AC2 — The databases keep their own path

They still arrive in the archive.

### AC2b's scope, measured

Notes on what AC2 covers, not a criterion.

### AC3 — A partial restore is never a completed one

The wake is not stamped when either source fails.

### AC3a — A lost snapshot is loud

An established loss raises an alert.

## Tasks & Acceptance

- [x] **T1 — the restore route (AC1, AC1b).** Done.
"
    .to_string()
}

/// int-5n5848#ac1, int-5n5848#ac3: lettered headings under the acceptance
/// heading are checks that keep their id; `AC2b's ...` stays a heading.
#[test]
fn lettered_ac_headings_are_checks() {
    let r = Repo::new("import-lettered-headings");
    let story = format!("{IA}/8-12-restore-on-wake.md");
    r.put(&story, &restore_story());
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "8-12-restore-on-wake");
    assert_eq!(
        got,
        [
            (
                "ac1".to_string(),
                "The files come back on wake — The synced files are restored before the engine serves."
                    .to_string()
            ),
            (
                "ac4".to_string(),
                "AC1b — The snapshot is found without a resident pointer — A fixed key names the live snapshot."
                    .to_string()
            ),
            (
                "ac2".to_string(),
                "The databases keep their own path — They still arrive in the archive.".to_string()
            ),
            (
                "ac3".to_string(),
                "A partial restore is never a completed one — The wake is not stamped when either source fails."
                    .to_string()
            ),
            (
                "ac5".to_string(),
                "AC3a — A lost snapshot is loud — An established loss raises an alert.".to_string()
            ),
        ]
    );
}

/// Shaped like a story whose acceptance list names its criteria by id,
/// with a later increment that adds criteria as bold-labelled paragraphs,
/// next to notes, tasks and findings that name ids as prose.
fn increment_story() -> String {
    "# Story KIT-6.21: Content dereference

## Story

As a workspace, I want the agent to read the real message.

## Tasks & Acceptance

- [x] **(PR 1)** the resolver (AC1, AC2).

**Acceptance Criteria:**

- **AC1** — Given the flag is off, when a Run is submitted, then the body is unchanged.
- **AC2** — Given a staged object, when the DO invokes, then the text is sent.
- **AC2b** (PR 2b) — Given a retry, when it dispatches, then it carries the ref.

### PR 4 increment — a permanent refusal ends the Run `[ratified 2026-08-23]`

**AC1 is genuinely buildable now** and stays as written.

**AC3a** — Given a staging refusal that is permanent, when the orchestrator takes it, then the Run is failed.

And given a replay of that create, then no second Run is made.

**AC3b.** Given the write raced a cancel, then nothing more is written.

- **AC2** — verified again in this increment, see the test.
- **AC2b's** retry path is unchanged.

## Review Triage Log

- [x] [Review][Patch] **AC3c is** missing a test for the replay.
- [x] **AC4** — Given a sweep tick, then it ends within its deadline.
"
    .to_string()
}

/// int-5n5848#ac2, int-5n5848#ac3: a bold label that is an id alone makes
/// a check anywhere in a story whose criteria carry ids; an id it holds
/// already, a bold sentence and an id with `'s` or a verb do not.
#[test]
fn bold_labelled_acs_outside_the_section_are_checks() {
    let r = Repo::new("import-bold-acs");
    let story = format!("{IA}/6-21-content-dereference.md");
    r.put(&story, &increment_story());
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "6-21-content-dereference");
    let ids: Vec<&str> = got.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(ids, ["ac1", "ac2", "ac3", "ac5", "ac6", "ac4"], "{got:?}");
    assert_eq!(
        got[2].1,
        "AC2b (PR 2b) — Given a retry, when it dispatches, then it carries the ref."
    );
    assert_eq!(
        got[3].1,
        "AC3a — Given a staging refusal that is permanent, when the orchestrator takes it, then the Run is failed. And given a replay of that create, then no second Run is made."
    );
    assert_eq!(
        got[4].1,
        "AC3b. Given the write raced a cancel, then nothing more is written."
    );
    // A new id anywhere in the file, as a list item too.
    assert_eq!(
        got[5].1,
        "Given a sweep tick, then it ends within its deadline."
    );
    for (_, t) in &got {
        for noise in [
            "genuinely",
            "verified again",
            "retry path",
            "missing a test",
        ] {
            assert!(!t.contains(noise), "{noise}: {t}");
        }
    }

    // A story whose criteria carry no ids takes no bold-labelled ones.
    let plain = format!("{IA}/6-22-plain.md");
    r.put(
        &plain,
        "# Story KIT-6.22: Plain\n\n## Story\n\nAs a person I see the hop.\n\n## Acceptance Criteria\n\n- Given a hop, it is logged.\n\n## Review Triage Log\n\n**AC5** — finding: the log has no level.\n",
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "6-22-plain");
    assert_eq!(
        got,
        [("ac1".to_string(), "Given a hop, it is logged.".to_string())]
    );
}

/// The intent record a hand restatement of `old` writes: the same source,
/// `checks` as its acceptance lines.
fn restated(old: &str, source: &str, checks: &[(u32, &str)]) -> String {
    let mut s = format!(
        "+++\nid = \"int-hand12\"\nkind = \"intent\"\ntitle = \"KIT-8.12: Restore on wake\"\ncreated = \"2026-12-01\"\nsupersedes = [\"{old}\"]\ntags = [\"bmad\", \"story\"]\nsource = \"{source}\"\n+++\n\nAs a person returning to an agent, I want what it had to be there.\n\nAcceptance checks:\n"
    );
    for (n, t) in checks {
        s.push_str(&format!("ac{n}: {t}\n"));
    }
    s.push_str("\nFull text: _bmad-output/implementation-artifacts/8-12-restore-on-wake.md\n");
    s
}

/// int-5n5848#ac4, int-5n5848#ac5: a re-import over a record restated by
/// hand keeps its check numbers, by text or by lettered id; a new check
/// takes a number that record never held, and the dropped one is listed.
#[test]
fn a_rewrite_keeps_the_check_numbers_of_a_restated_record() {
    let r = Repo::new("import-lettered-restated");
    let story = format!("{IA}/8-12-restore-on-wake.md");
    let story_text = restore_story().replace(
        "## Acceptance Criteria\n\n",
        "## Acceptance Criteria\n\nGiven any wake, the agent answers.\n\n",
    );
    // As an import that read no lettered id wrote it: four checks.
    r.put(
        &story,
        &story_text
            .replace("### AC1b", "### Not AC1b")
            .replace("### AC3a", "### Not AC3a"),
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let it = &out["items"][0];
    let (old, source) = (it["id"].as_str().unwrap(), it["source"].as_str().unwrap());
    assert_eq!(r.checks(&out, "8-12-restore").len(), 4, "{out}");

    // Restated by hand: the plain criterion as ac7 in the importer's words,
    // AC3a as ac9 in them too (case and marks aside), AC1b as ac12 in
    // other words, and an ac4 since dropped.
    r.put(
        ".ktesio/intents/int-hand12.md",
        &restated(
            old,
            source,
            &[
                (1, "The files come back on wake — The synced files are restored before the engine serves."),
                (2, "The databases keep their own path — They still arrive in the archive."),
                (3, "A partial restore is never a completed one — The wake is not stamped when either source fails."),
                (4, "A criterion the story no longer has"),
                (7, "Given any wake, the agent answers."),
                (9, "AC3a — a LOST snapshot is **loud** — An established loss raises an alert. (line 40)"),
                (12, "AC1b — The snapshot is found without a resident pointer — written by hand"),
            ],
        ),
    );
    // Its document unchanged, the restated record stands.
    let same = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(r.item(&same, &story)["state"], "same", "{same}");
    assert_eq!(r.item(&same, &story)["id"], "int-hand12", "{same}");

    let mut text = story_text;
    text.push_str(
        "\n## Later\n\n**AC3b** — Given a second wake, then the snapshot is read once.\n",
    );
    r.put(&story, &text);

    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let it = r.item(&dry, &story);
    assert_eq!(it["state"], "changed", "{dry}");
    assert_eq!(it["old"], "int-hand12", "{dry}");
    let removed: Vec<&str> = it["changes"]["checks_removed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert!(
        removed.contains(&"A criterion the story no longer has"),
        "{dry}"
    );
    assert!(
        removed
            .iter()
            .any(|t| t.starts_with("AC1b") && t.ends_with("written by hand")),
        "{dry}"
    );
    #[cfg(unix)]
    {
        let text = r.tty(&["import", "--from", "bmad", "--dry-run"]);
        assert!(
            text.contains("drops check: A criterion the story no longer has"),
            "{text}"
        );
    }

    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let mut got = r.checks(&out, "8-12-restore");
    got.sort_by_key(|c| c.0[2..].parse::<u32>().unwrap());
    let ids: Vec<&str> = got.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(
        ids,
        ["ac1", "ac2", "ac3", "ac5", "ac7", "ac9", "ac12"],
        "{got:?}"
    );
    assert!(
        got[3].1.starts_with("AC3b — Given a second wake"),
        "{got:?}"
    );
    assert_eq!(got[4].1, "Given any wake, the agent answers.", "{got:?}");
    assert!(got[5].1.starts_with("AC3a — A lost snapshot"), "{got:?}");
    assert!(
        got[6].1.starts_with("AC1b — The snapshot is found") && !got[6].1.contains("by hand"),
        "{got:?}"
    );
    let again = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(r.item(&again, &story)["state"], "same", "{again}");
}

/// A story with two acceptance lists too long for one record.
fn split_story(cases: usize) -> String {
    let pad = "Measured at the commit named above, with every line number re-read before it was written down here, so the next reader can follow it without guessing where it came from or what it meant.";
    let mut s = String::from(
        "# Story KIT-9.1: Accounts\n\n## Story\n\nAs a person I keep an account.\n\n## Acceptance Criteria\n\n",
    );
    for n in 1..=cases {
        s.push_str(&format!("- Given sign-in case {n}, it works. {pad}\n"));
    }
    if cases > 1 {
        s.push_str("\n### Edge cases\n\n**Acceptance Criteria:**\n\n");
        for n in 1..=cases {
            s.push_str(&format!("- Given edge case {n}, it holds. {pad}\n"));
        }
    }
    s
}

/// int-5n5848#ac6: a document split again after its parts were retired
/// gets new parts, not the retired records back.
#[test]
fn a_retired_part_is_written_anew() {
    let r = Repo::new("import-lettered-retired");
    let story = format!("{IA}/9-1-accounts.md");
    r.put(&story, &split_story(14));
    let first = r.json(&["import", "--from", "bmad", "--json"]);
    let parts: Vec<String> = first["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["title"].as_str().unwrap().contains("Accounts: "))
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(parts.len(), 2, "{first}");
    r.put(&story, &split_story(1));
    r.json(&["import", "--from", "bmad", "--json"]);

    r.put(&story, &split_story(14));
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    for it in dry["items"].as_array().unwrap() {
        if it["title"].as_str().unwrap().contains("Accounts: ") {
            assert_eq!(it["state"], "new", "{dry}");
            assert!(
                it.get("id").is_none_or(|id| !parts.iter().any(|p| p == id)),
                "{dry}"
            );
        }
    }
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "9-1-accounts");
    let mut ids: Vec<String> = got.iter().map(|c| c.0.clone()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 28, "{got:?}");
    let again = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(again["counts"]["intent:same"], 3, "{again}");
}
