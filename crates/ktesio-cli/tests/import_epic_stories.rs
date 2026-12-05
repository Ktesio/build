//! End-to-end: the stories written in an epics file are intents their
//! epic depends on.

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
    /// The record file of the item whose source contains `at`.
    fn record(&self, out: &Value, kind: &str, at: &str) -> (String, String) {
        let it = out["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == kind && i["source"].as_str().unwrap().contains(at))
            .unwrap_or_else(|| panic!("no {kind} from {at}: {out}"));
        let id = it["id"].as_str().unwrap().to_string();
        let dir = if kind == "intent" {
            "intents"
        } else {
            "decisions"
        };
        let text =
            std::fs::read_to_string(self.root().join(format!(".ktesio/{dir}/{id}.md"))).unwrap();
        (id, text)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn checks(body: &str) -> Vec<&str> {
    body.lines()
        .filter(|l| l.starts_with("ac"))
        .filter_map(|l| l.split_once(": ").map(|x| x.1))
        .collect()
}

const PA: &str = "_bmad-output/planning-artifacts";
const IA: &str = "_bmad-output/implementation-artifacts";

const EPICS: &str = "# Shop - Epic Breakdown

## Epic List

### Epic 1: Accounts

## Epic 1: Accounts

People sign in and out.

### Story 1.1: Sign in

As a user, I want to sign in, so that I see my page.

**Acceptance Criteria:**

**Given** a user with a password
**When** they sign in
**Then** they see their page
**Given** a wrong password
**When** they sign in
**Then** they see an error

#### Notes

```text
Given nothing, in a fence
```

### Story 1.2: Sign out

Written out in its own story file.

### Story 1.3: Reset a password

**Acceptance Criteria:**

- a reset link is sent
  - it expires in an hour
- the old password stops working

**Technical Notes:**

- send it from a queue

## Epic 2: Export

### Story 2.1: CSV

Rows export as CSV.

The header row names each column.

#### Notes

Use UTF-8.

### Story 2.2: PDF

Rows export as PDF.

### Story 2.3: JSON

Written out in its own story file.
";

const TRACKER: &str = "development_status:
  epic-1: in-progress
  1-1-sign-in: done
  1-1-sign-in-follow-up: backlog
  1-2-sign-out: review
  1-3-reset-a-password: backlog
  epic-2: backlog
  2-1-csv: in-progress
  2-2-pdf: cancelled
  2-3-json: done
  epic-3: backlog
  3-1-many-rules: backlog
";

const STORY: &str = "## Acceptance Criteria\n\n- it works\n";

fn supersedes(record: &str) -> Vec<String> {
    record
        .lines()
        .find(|l| l.starts_with("supersedes"))
        .map(|l| {
            l.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// int-w5cx5a: each `### Story N.M` in an epics file is an intent its epic
/// depends on, with checks from the story's form and its tracker status;
/// a story with its own file is that file's intent.
#[test]
fn stories_in_an_epics_file_are_intents_their_epic_depends_on() {
    let r = Repo::new("import-epic-stories");
    // A story long enough to need parts.
    let mut epics = format!("{EPICS}\n## Epic 3: Bulk\n\n### Story 3.1: Many rules\n\n");
    for i in 0..40 {
        epics.push_str(&format!(
            "- rule {i}: {}\n",
            "every row keeps its order ".repeat(8)
        ));
    }
    r.put(&format!("{PA}/epics.md"), &epics);
    r.put(&format!("{IA}/sprint-status.yaml"), TRACKER);
    r.put(
        &format!("{IA}/1-2-sign-out.md"),
        &format!("# Story 1.2: Sign out\n\n{STORY}"),
    );
    // A story file named the v6 way, by its number only.
    r.put(
        &format!("{IA}/story-2.3.md"),
        &format!("# Story 2.3: JSON\n\n{STORY}"),
    );
    let out = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);

    // int-w5cx5a#ac2: one check per Given block, with its line; a fence
    // and a sub-section of notes give none.
    let (s11, t11) = r.record(&out, "intent", "epics.md@Story 1.1");
    assert_eq!(
        checks(&t11),
        [
            "Given a user with a password When they sign in Then they see their page (line 17)",
            "Given a wrong password When they sign in Then they see an error (line 20)",
        ],
        "{t11}"
    );
    assert!(t11.contains("title = \"1.1: Sign in\""), "{t11}");
    assert!(t11.contains("As a user, I want to sign in"), "{t11}");
    // int-w5cx5a#ac4: the tracker's status, by the title's slug when two
    // keys share the number.
    assert!(t11.contains("\"status-done\""), "{t11}");
    // int-w5cx5a#ac2: else one per bullet of the acceptance block,
    // sub-bullets joined; the notes after it give none.
    let (s13, t13) = r.record(&out, "intent", "epics.md@Story 1.3");
    assert_eq!(
        checks(&t13),
        [
            "a reset link is sent it expires in an hour (line 38)",
            "the old password stops working (line 40)",
        ],
        "{t13}"
    );
    assert!(t13.contains("\"status-open\""), "{t13}");
    // int-w5cx5a#ac2: else one per paragraph of its own text.
    let (s21, t21) = r.record(&out, "intent", "epics.md@Story 2.1");
    assert_eq!(
        checks(&t21),
        [
            "Rows export as CSV. (line 50)",
            "The header row names each column. (line 52)"
        ],
        "{t21}"
    );
    assert!(t21.contains("\"status-in-progress\""), "{t21}");
    // int-w5cx5a#ac2: a long story is split into parts, every check kept.
    let (s31, t31) = r.record(&out, "intent", "epics.md@Story 3.1");
    assert!(t31.contains("with 40 acceptance checks"), "{t31}");
    let parts: usize = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| {
            i["source"]
                .as_str()
                .unwrap()
                .contains("/Story 3.1: Many rules")
        })
        .count();
    assert!(parts >= 2, "{out}");

    // int-w5cx5a#ac3: a story with its own file is not imported twice, and
    // the file takes the key its number and title have.
    for n in ["@Story 1.2", "@Story 2.3"] {
        assert!(
            !out["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["source"].as_str().unwrap().contains(n)),
            "{n}: {out}"
        );
    }
    let (s12, _) = r.record(&out, "intent", "1-2-sign-out.md");
    let (s23, t23) = r.record(&out, "intent", "story-2.3.md");
    assert!(t23.contains("\"status-done\""), "{t23}");
    assert_eq!(
        out["tracker"]["files_without_key"],
        serde_json::json!([]),
        "{out}"
    );

    // int-w5cx5a#ac1: the epic depends on each of its stories.
    let (_, e1) = r.record(&out, "intent", "epics.md@Epic 1:");
    for id in [&s11, &s12, &s13] {
        assert!(e1.contains(&format!("depends_on:{id}")), "{id}: {e1}");
    }
    let (_, e2) = r.record(&out, "intent", "epics.md@Epic 2:");
    for id in [&s21, &s23] {
        assert!(e2.contains(&format!("depends_on:{id}")), "{id}: {e2}");
    }
    let (_, e3) = r.record(&out, "intent", "epics.md@Epic 3:");
    assert!(e3.contains(&format!("depends_on:{s31}")), "{e3}");
    // int-w5cx5a#ac5: a dropped story arrives as history, and its epic
    // does not wait on it.
    let (s22, _) = r.record(&out, "intent", "epics.md@Story 2.2");
    let (h22, h) = r.record(&out, "decision", "epics.md@dropped/Story 2.2");
    assert!(supersedes(&h).contains(&s22), "{h}");
    assert!(!e2.contains(&s22), "{e2}");
    // int-w5cx5a#ac4: every story key found its story.
    assert_eq!(
        out["tracker"]["keys_without_file"],
        serde_json::json!(["1-1-sign-in-follow-up"]),
        "{out}"
    );

    // int-w5cx5a#ac6: a second import of the same files finds nothing new.
    let again = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );

    // int-w5cx5a#ac3: a story file written later takes over its section's
    // record; int-w5cx5a#ac5: a dropped story made live again ends its
    // history record.
    r.put(
        &format!("{IA}/1-3-reset-a-password.md"),
        &format!("# Story 1.3: Reset a password\n\n{STORY}"),
    );
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        &TRACKER.replace("2-2-pdf: cancelled", "2-2-pdf: backlog"),
    );
    let later = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    let (f13, t) = r.record(&later, "intent", "1-3-reset-a-password.md");
    assert_eq!(supersedes(&t), std::slice::from_ref(&s13), "{t}");
    let (_, e1) = r.record(&later, "intent", "epics.md@Epic 1:");
    assert!(e1.contains(&format!("depends_on:{f13}")), "{e1}");
    let (_, t22) = r.record(&later, "intent", "epics.md@Story 2.2");
    let sup = supersedes(&t22);
    assert!(sup.contains(&s22) && sup.contains(&h22), "{t22}");
    assert!(later["stale"].is_null(), "{later}");
}

const EPICS2: &str = "# Shop

## Epic 1: Accounts

### Story 1.1: Sign in

Written out in its own story file.

### Story 1.6: Audit

**Acceptance Criteria:**

**Happy path:**

**Given** a user

**When** they sign in

**Then** they see their page

**Technical Notes:**

- keep sessions short

### Story 1.2: Sign out

Rows of notes.

### Story 1.3: Reset

Rows of notes.

### Story 1.4: Export

Rows of notes.
";

/// int-w5cx5a: how a story's file and its section hand over to each other.
#[test]
fn story_files_and_sections_hand_over() {
    let r = Repo::new("import-epic-handover");
    let mut epics = EPICS2.to_string();
    // Story 1.3 needs parts.
    epics.push_str("\n### Story 1.5: Many rules\n\n");
    for i in 0..40 {
        epics.push_str(&format!(
            "- rule {i}: {}\n",
            "every row keeps its order ".repeat(8)
        ));
    }
    r.put(&format!("{PA}/epics.md"), &epics);
    let tracker = "development_status:\n  1-1-sign-in: in-progress\n  1-2-sign-out: backlog\n  1-3-reset: cancelled\n  1-4-export: done\n  1-5-many-rules: backlog\n";
    r.put(&format!("{IA}/sprint-status.yaml"), tracker);
    // int-w5cx5a#ac3: a story file and a review of it: the epic waits on
    // the story only.
    r.put(
        &format!("{IA}/1-1-sign-in.md"),
        &format!("# Story 1.1: Sign in\n\n{STORY}"),
    );
    r.put(
        &format!("{IA}/1-1-sign-in-review.md"),
        &format!("# Story 1.1 review\n\n{STORY}"),
    );
    // int-w5cx5a#ac5: a story its own file drops is not waited on, and
    // gets no section intent.
    r.put(
        &format!("{IA}/1-2-sign-out.md"),
        &format!("---\nstatus: dropped\n---\n# Story 1.2: Sign out\n\n{STORY}"),
    );
    // A v6 file name with no status of its own.
    r.put(
        &format!("{IA}/story-1.4.md"),
        &format!("# Story 1.4: Export\n\n{STORY}"),
    );
    let out = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    let (s11, _) = r.record(&out, "intent", "1-1-sign-in.md");
    let (rev, _) = r.record(&out, "intent", "1-1-sign-in-review.md");
    let (s12, _) = r.record(&out, "intent", "1-2-sign-out.md");
    let (_, e1) = r.record(&out, "intent", "epics.md@Epic 1:");
    assert!(e1.contains(&format!("depends_on:{s11}")), "{e1}");
    assert!(!e1.contains(&rev) && !e1.contains(&s12), "{e1}");
    for n in ["@Story 1.1", "@Story 1.2"] {
        assert!(
            !out["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["source"].as_str().unwrap().contains(n)),
            "{n}: {out}"
        );
    }
    let (_, s14) = r.record(&out, "intent", "story-1.4.md");
    assert!(s14.contains("\"status-done\""), "{s14}");
    let (s13, _) = r.record(&out, "intent", "epics.md@Story 1.3");
    let (h13, _) = r.record(&out, "decision", "epics.md@dropped/Story 1.3");
    let (s15, t15) = r.record(&out, "intent", "epics.md@Story 1.5");
    let parts: Vec<String> = t15
        .split("depends_on:")
        .skip(1)
        .filter_map(|x| x.split('"').next())
        .map(str::to_string)
        .collect();
    assert!(parts.len() >= 2, "{t15}");

    // int-w5cx5a#ac2: a scenario label and blank lines stay in one Given;
    // the notes after the block are no check.
    let (_, t16) = r.record(&out, "intent", "epics.md@Story 1.6");
    assert_eq!(
        checks(&t16),
        ["Given a user When they sign in Then they see their page (line 15)"],
        "{t16}"
    );
    let a = r.json(&[
        "import",
        "--from",
        "bmad",
        "--no-statuses",
        "--dry-run",
        "--json",
    ]);
    assert!(
        a["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{a}"
    );

    // Later: files for 1.3 (dropped before) and 1.5 (split), and a new
    // status for 1.4.
    for n in ["1-3-reset", "1-5-many-rules"] {
        r.put(&format!("{IA}/{n}.md"), &format!("# Story {n}\n\n{STORY}"));
    }
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        &tracker
            .replace("1-3-reset: cancelled", "1-3-reset: backlog")
            .replace("1-4-export: done", "1-4-export: in-progress"),
    );
    let later = r.json(&["import", "--from", "bmad", "--no-statuses", "--json"]);
    // int-w5cx5a#ac5: the file revives the dropped section and ends its
    // history record.
    let (_, f13) = r.record(&later, "intent", "1-3-reset.md");
    let sup = supersedes(&f13);
    assert!(sup.contains(&s13) && sup.contains(&h13), "{f13}");
    // int-w5cx5a#ac3: the file takes over the split section and its parts.
    let (_, f15) = r.record(&later, "intent", "1-5-many-rules.md");
    let sup = supersedes(&f15);
    assert!(sup.contains(&s15), "{f15}");
    for p in &parts {
        assert!(sup.contains(p), "{p}: {f15}");
    }
    // int-w5cx5a#ac4: a status the file borrowed follows the tracker.
    let (_, s14) = r.record(&later, "intent", "story-1.4.md");
    assert!(s14.contains("\"status-in-progress\""), "{s14}");
    assert!(later["stale"].is_null(), "{later}");
}
