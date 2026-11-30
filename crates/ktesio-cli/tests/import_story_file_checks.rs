//! End-to-end: a BMAD story file's checks come from its acceptance
//! criteria only, never from task lists, notes or review findings, and a
//! document split into parts numbers its checks once across them.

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
    /// Every `acN: text` line of the intents imported from `file`, the
    /// document's intent first, then its parts in the order written.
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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";

/// A line long enough that each note or task is clipped as a check would be.
const PAD: &str = "Measured at the commit named above, with every line number re-read before it was written down here, so the next reader can follow it without guessing where it came from or what it meant.";

/// Shaped like a story whose acceptance criteria are four `### ACn`
/// headings, with a code map, a `Tasks & Acceptance` section of findings,
/// twelve tasks and buildability notes, and a review log.
fn catalog_story() -> String {
    let mut s = String::from(
        "# Story KIT-8.2: Server-owned plan catalog and the fence on its write path

Status: done

## Story

**As** a person choosing a plan,
**I want** the plan catalog to be server-owned,
**so that** the browser never defines what is offered.

## Acceptance Criteria — ratified, transcribed verbatim from `epics:100-130`

> Transcribed as frozen. Do not edit.

### AC1

**Given** the catalog is a server-owned record
**When** plans are offered
**Then** a plan that cannot be chosen is shown disabled with a server-authored reason

### AC2

**Given** a plan is renamed
**When** its identity is read
**Then** the identity is a stable slug and renaming changes catalog data only

### AC3

**Given** the catalog is editable without a deploy
**When** catalog text is written
**Then** a forbidden-word check runs on the write path

### AC4

**Given** editing the catalog changes what the user is told
**When** a ceiling is listed
**Then** every ceiling names its enforcing owner

## Code Map

### AC4's enforcing owners — all three re-measured

- `sweep.ts:145` -- the idle window constant, the only owner of wakefulness.
- `worker.jsonc` -- the instance type, a container rollout.

## Tasks & Acceptance

**Investigation, 2026-09-07. Four findings change how this story reads.**

",
    );
    for (n, t) in [
        "There is no write path to put a fence on, so this story builds one.",
        "The catalog table needs a migration, and the next story claims it.",
        "The public-copy guardrail cannot see this story.",
        "A per-plan ceiling cannot honestly be listed today.",
    ]
    .iter()
    .enumerate()
    {
        s.push_str(&format!("{}. **{t}** {PAD}\n", n + 1));
    }
    s.push_str("\n**Eight of twelve tasks are unblocked today.**\n\n");
    for n in 1..=12 {
        s.push_str(&format!(
            "- [x] **T{n} — task {n} of the plan catalog (AC1).** {PAD}\n  - [x] its first step\n"
        ));
    }
    s.push_str(
        "\n**Acceptance — read before starting.** AC1–AC4 exactly as frozen above, plus these:\n\n",
    );
    for t in [
        "Buildable and provable today",
        "Buildable today, sequenced",
        "Split",
        "Mirrors whatever it covers",
    ] {
        s.push_str(&format!("- **{t}** — T1, T2. {PAD}\n"));
    }
    s.push_str(&format!(
        "\n## Review Triage Log\n\n- [x] [Review][Patch] the fence misses a word {PAD}\n\n## Change Log\n\n- 2026-09-07: drafted\n"
    ));
    s
}

/// Shaped like a story with six `### ACn — title` headings, a `Tasks &
/// Acceptance` section of findings, twelve tasks and notes that open with
/// an AC id, dev notes and review findings.
fn sweep_story() -> String {
    let mut s = String::from(
        "# Story KIT-8.14: Per-agent wakefulness in the sweep

## Story

**As** a person whose agent sleeps sooner than suits me,
**I want** to raise how long it stays ready,
**so that** I can change what annoys me.

## Acceptance Criteria

",
    );
    for (n, t) in [
        "The sweep selects per agent, not per batch",
        "The per-agent value is stored, bounded by the plan's ceiling",
        "The ceiling is per plan, and enforced where it is claimed",
        "Adjustment is safe under a Run",
        "The surface tells the truth about the range",
        "The stamps this story redeems are lifted",
    ]
    .iter()
    .enumerate()
    {
        s.push_str(&format!(
            "### AC{} — {t}\n\nThe rule for this criterion, in one sentence.\n\n**Enforcement lives in the sweep.** Nothing here adds an idle field.\n\n",
            n + 1
        ));
    }
    s.push_str(&format!(
        "## Tasks & Acceptance

**Investigation, 2026-09-04.**

**Two facts that change how this story reads, both measured:**
- **`idleWindowMs` is dead configuration.** Declared, defaulted, and never passed. {PAD}
- **The whole sleep arm is dormant in every environment.** {PAD}

"
    ));
    for n in 1..=12 {
        s.push_str(&format!(
            "- [x] **T{n} — task {n} of the sweep (AC1). [DONE 2026-09-21.]** {PAD}\n"
        ));
    }
    s.push_str(&format!(
        "
**Acceptance — read before starting.** AC1–AC6 as written above, with corrections:

- **AC1 is genuinely buildable now and is the valuable core** — the per-agent predicate. {PAD}
- **AC5 wants its own story.** It is a route plus a control plus copy. {PAD}
- **The scheduling answer:** this story is downstream of two others. {PAD}

## Dev Notes

### AC2's real scope, measured this run

- the window is read once per sweep {PAD}

## Review Triage Log

- [x] [Review][Patch] a missing test for the fallback window {PAD}
"
    ));
    s
}

/// int-nt921w#ac1, int-nt921w#ac2: a story file's checks are its
/// acceptance criteria, numbered as written.
#[test]
fn a_story_file_takes_its_checks_from_its_acceptance_criteria() {
    let r = Repo::new("import-story-file-checks");
    let catalog = format!("{IA}/8-2-server-owned-plan-catalog.md");
    let sweep = format!("{IA}/8-14-per-agent-wakefulness.md");
    r.put(&catalog, &catalog_story());
    r.put(&sweep, &sweep_story());
    let out = r.json(&["import", "--from", "bmad", "--json"]);

    let got = r.checks(&out, "8-2-server-owned");
    let ids: Vec<&str> = got.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(ids, ["ac1", "ac2", "ac3", "ac4"], "{got:?}");
    assert!(
        got[0]
            .1
            .starts_with("Given the catalog is a server-owned record")
    );
    assert!(
        got[3]
            .1
            .ends_with("every ceiling names its enforcing owner")
    );
    // Four checks fit one record: no parts.
    let parts = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["source"].as_str().unwrap().contains("8-2-server-owned"))
        .count();
    assert_eq!(parts, 1, "{out}");

    let got = r.checks(&out, "8-14-per-agent");
    let ids: Vec<&str> = got.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(ids, ["ac1", "ac2", "ac3", "ac4", "ac5", "ac6"], "{got:?}");
    assert_eq!(
        got[0].1,
        "The sweep selects per agent, not per batch — The rule for this criterion, in one sentence."
    );
    for (_, t) in &got {
        for noise in [
            "dead configuration",
            "T1 —",
            "genuinely",
            "own story",
            "Review",
        ] {
            assert!(!t.contains(noise), "{noise}: {t}");
        }
    }
}

/// int-nt921w#ac2: `AC1 is ...` in an acceptance list is a check's text,
/// not its id, in any document; `AC2 shows ...` is still an id.
#[test]
fn ac_and_a_word_is_text_not_an_id() {
    let r = Repo::new("import-story-file-checks-prose");
    let spec = format!("{IA}/spec-3-1-export.md");
    r.put(
        &spec,
        "# Export\n\n## Intent\n\nRows export to CSV.\n\n## Tasks & Acceptance\n\n**Execution:**\n- [x] the exporter\n\n**Acceptance Criteria:**\n- AC1 is checked by the export test, end to end\n- AC3: a header row comes first\n- AC2 shows an error on a bad row\n",
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "spec-3-1-export");
    assert_eq!(
        got,
        [
            (
                "ac1".to_string(),
                "AC1 is checked by the export test, end to end".to_string()
            ),
            ("ac3".to_string(), "a header row comes first".to_string()),
            ("ac2".to_string(), "shows an error on a bad row".to_string()),
        ]
    );
}

/// A story with two acceptance lists too long for one record.
fn split_story(first: usize) -> String {
    let mut s = String::from(
        "# Story KIT-9.1: Accounts\n\n## Story\n\nAs a person I keep an account.\n\n## Acceptance Criteria\n\n",
    );
    for n in 1..=14 {
        s.push_str(&format!("- Given sign-in case {n}, it works. {PAD}\n"));
    }
    s.push_str("\n### Edge cases\n\n**Acceptance Criteria:**\n\n");
    for n in 1..=14 {
        s.push_str(&format!(
            "- Given edge case {}, it holds. {PAD}\n",
            n + first
        ));
    }
    s
}

/// int-nt921w#ac3, int-nt921w#ac4: parts number their checks once, and a
/// re-import of parts numbered each from ac1 says only the numbers moved.
#[test]
fn parts_number_their_checks_once() {
    let r = Repo::new("import-story-file-checks-parts");
    let story = format!("{IA}/9-1-accounts.md");
    r.put(&story, &split_story(0));
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "9-1-accounts");
    let ids: Vec<String> = got.iter().map(|c| c.0.clone()).collect();
    let want: Vec<String> = (1..=28).map(|n| format!("ac{n}")).collect();
    assert_eq!(ids, want, "{got:?}");
    let parts: Vec<&Value> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["title"].as_str().unwrap().ends_with(": Edge cases"))
        .collect();
    assert_eq!(parts.len(), 1, "{out}");
    let edge = parts[0]["id"].as_str().unwrap().to_string();

    // As an import that numbered each part from ac1 wrote it.
    let path = r.root().join(format!(".ktesio/intents/{edge}.md"));
    let mut text = std::fs::read_to_string(&path).unwrap();
    for n in 15..=28 {
        text = text.replace(&format!("\nac{n}: "), &format!("\nac{}: ", n - 14));
    }
    let src = text.find("source = \"").unwrap();
    let hash_at = text[src + 10..].find('"').unwrap() + src + 10;
    text.replace_range(hash_at - 8..hash_at, "00000000");
    std::fs::write(&path, text).unwrap();

    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let it = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"].as_str().unwrap().ends_with(": Edge cases"))
        .unwrap();
    assert_eq!(it["state"], "changed", "{dry}");
    let c = &it["changes"];
    assert_eq!(c["numbers"], true, "{dry}");
    for k in ["body", "lines", "checks_added", "checks_removed"] {
        assert!(c.get(k).is_none(), "{k}: {dry}");
    }
    #[cfg(unix)]
    {
        let text = r.tty(&["import", "--from", "bmad", "--dry-run"]);
        assert!(text.contains("check numbers"), "{text}");
    }

    // A check that changes is a check that changes, not a number.
    r.put(&story, &split_story(1));
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let it = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"].as_str().unwrap().ends_with(": Edge cases"))
        .unwrap();
    assert!(it["changes"].get("numbers").is_none(), "{dry}");
    assert!(it["changes"].get("checks_added").is_some(), "{dry}");
}

/// int-nt921w#ac6: when a document's checks fit one record again, its
/// rewrite supersedes the parts it no longer has, unless another record
/// depends on one: that one is left `stale`.
#[test]
fn a_rewrite_retires_the_parts_its_document_lost() {
    let r = Repo::new("import-story-file-checks-retire");
    let story = format!("{IA}/9-1-accounts.md");
    r.put(&story, &split_story(0));
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let mut parts: Vec<String> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["source"].as_str().unwrap().contains("9-1-accounts.md@"))
        .filter(|i| i["title"].as_str().unwrap().contains("Accounts: "))
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect();
    parts.sort();
    assert_eq!(parts.len(), 2, "{out}");
    // A record written by hand that depends on one part keeps it.
    let kept = parts[0].clone();
    r.put(
        ".ktesio/intents/int-hand44.md",
        &format!("+++\nid = \"int-hand44\"\nkind = \"intent\"\ntitle = \"Sign-in audit\"\ncreated = \"2026-11-30\"\nlinks = [\"depends_on:{kept}\"]\n+++\n\nac1: kept\n"),
    );

    r.put(
        &story,
        "# Story KIT-9.1: Accounts\n\n## Story\n\nAs a person I keep an account.\n\n## Acceptance Criteria\n\n- Given sign-in case 1, it works.\n",
    );
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let head = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains("9-1-accounts.md#"))
        .unwrap();
    let mut retires: Vec<String> = head["changes"]["retires"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    retires.sort();
    assert_eq!(retires, [parts[1].clone()], "{dry}");
    assert_eq!(dry["stale"], serde_json::json!([kept]), "{dry}");
    #[cfg(unix)]
    {
        let text = r.tty(&["import", "--from", "bmad", "--dry-run"]);
        assert!(text.contains("retires "), "{text}");
    }

    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(out["stale"], serde_json::json!([kept]), "{out}");
    let id = out["items"][0]["id"].as_str().unwrap();
    let text = r.body(id);
    assert!(text.contains(&format!("\"{}\"", parts[1])), "{text}");
    assert!(!text.contains(&kept), "{text}");
    let again = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(again["counts"]["intent:same"], 1, "{again}");
}

/// int-nt921w#ac5: a story file with no acceptance criteria section keeps
/// the checks its other acceptance-like headings give.
#[test]
fn a_story_without_acceptance_criteria_keeps_its_checks() {
    let r = Repo::new("import-story-file-checks-none");
    r.put(
        &format!("{IA}/2-1-export.md"),
        "# Story 2.1: Export\n\n## Story\n\nAs a person I export rows.\n\n## Success Outcomes\n\n- an export downloads\n- the file opens\n",
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let got = r.checks(&out, "2-1-export");
    assert_eq!(
        got,
        [
            ("ac1".to_string(), "an export downloads".to_string()),
            ("ac2".to_string(), "the file opens".to_string()),
        ]
    );
}
