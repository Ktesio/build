//! End-to-end: a link that names a superseded record is followed to the
//! live record at the end of its `supersedes` chain, by walks, packs,
//! `status`, `check` and import's comparison.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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
        std::fs::create_dir_all(dir.join("repo/.ktesio/decisions")).unwrap();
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
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn json(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// `ktb record KIND args.. --json < body`, returning the new id.
    fn record(&self, kind: &str, args: &[&str], body: &str) -> String {
        let mut a = vec!["record", kind];
        a.extend(args);
        a.push("--json");
        self.json(&a, body)["id"].as_str().unwrap().to_string()
    }
    /// Rewrite a record file in place, as a person keeping it by hand.
    fn edit(&self, id: &str, f: impl Fn(&str) -> String) {
        let rel = format!(".ktesio/intents/{id}.md");
        let t = self.read(&rel);
        self.put(&rel, &f(&t));
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ids(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap_or_else(|| panic!("no {key} in {v}"))
        .iter()
        .map(|x| {
            x.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| x["id"].as_str().unwrap().to_string())
        })
        .collect()
}

/// A goal whose `depends_on` names a part that was then restated twice:
/// (goal, the first part id, the live head).
fn restated_goal(r: &Repo) -> (String, String, String) {
    let part = r.record(
        "intent",
        &["--title", "Real-plane proof", "--path", "src/proof.rs"],
        "Prove it on the live plane.\nac1: the proof runs\n",
    );
    let other = r.record(
        "intent",
        &["--title", "Opt-in memory"],
        "ac1: memory is off\n",
    );
    let goal = r.record(
        "intent",
        &[
            "--title",
            "Persistent runtime",
            "--link",
            &format!("depends_on:{other}"),
            "--link",
            &format!("depends_on:{part}"),
        ],
        "Both parts.\n",
    );
    let held = r.record("intent", &["--supersedes", &part, "--state", "on-hold"], "");
    let head = r.record(
        "intent",
        &["--supersedes", &held, "--state", "in-progress"],
        "",
    );
    (goal, part, head)
}

/// int-q1x88q#ac1: a walk along `depends_on` reaches the live head, not the
/// superseded id, and the goal says which link it followed.
#[test]
fn a_walk_follows_a_superseded_link_to_its_head() {
    let r = Repo::new("link-head-walk");
    let (goal, part, head) = restated_goal(&r);
    let v = r.json(
        &["recall", "--from", &goal, "--edge", "depends_on", "--json"],
        "",
    );
    let got = ids(&v, "records");
    assert!(got.contains(&head), "{v}");
    assert!(!got.contains(&part), "{v}");
    let g = v["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == goal.as_str())
        .unwrap();
    assert_eq!(
        g["followed"],
        serde_json::json!([format!("depends_on:{part} -> {head}")]),
        "{v}"
    );
    // From the head back: the goal rests on it.
    let v = r.json(
        &["recall", "--from", &head, "--edge", "depends_on", "--json"],
        "",
    );
    assert!(ids(&v, "records").contains(&goal), "{v}");
    // From the superseded id: what links it is still reached.
    let v = r.json(
        &["recall", "--from", &part, "--edge", "depends_on", "--json"],
        "",
    );
    assert!(ids(&v, "records").contains(&goal), "{v}");
    // The supersedes edge still shows the history.
    let v = r.json(
        &["recall", "--from", &head, "--edge", "supersedes", "--json"],
        "",
    );
    assert!(ids(&v, "records").contains(&part), "{v}");
}

/// int-q1x88q#ac2: a pack for the goal brings in the part's live head.
#[test]
fn a_pack_follows_a_superseded_link_to_its_head() {
    let r = Repo::new("link-head-pack");
    r.put("src/proof.rs", "pub fn proof() {}\n");
    let (goal, part, head) = restated_goal(&r);
    let v = r.json(&["pack", &goal, "--json"], "");
    let got = ids(&v, "ids");
    assert!(got.contains(&head), "{v}");
    assert!(!got.contains(&part), "{v}");
}

/// int-q1x88q#ac3: `status` counts the goal's part by its live head.
#[test]
fn status_waits_on_the_head() {
    let r = Repo::new("link-head-status");
    let (goal, part, head) = restated_goal(&r);
    let v = r.json(&["status", "--left", "--json"], "");
    let g = v["left"]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == goal.as_str())
        .unwrap_or_else(|| panic!("{v}"));
    let waits = ids(g, "waits");
    assert!(waits.contains(&head), "{v}");
    assert!(!waits.contains(&part), "{v}");
    // The head is in progress, not on hold: nothing waits on a hold.
    assert!(
        !v["next"]["why"].as_str().unwrap_or("").contains("on hold"),
        "{v}"
    );

    // Two rewrites of the head on one day: `status` and `recall` agree on
    // which one the goal waits on.
    let a = r.record(
        "intent",
        &["--title", "Real-plane proof, A", "--supersedes", &head],
        "ac1: a\n",
    );
    let b = r.record(
        "intent",
        &["--title", "Real-plane proof, B", "--supersedes", &head],
        "ac1: b\n",
    );
    let v = r.json(&["recall", &goal, "--json"], "");
    let followed = v["records"][0]["followed"].to_string();
    let newer = if followed.contains(&a) { &a } else { &b };
    assert!(followed.contains(newer.as_str()), "{v}");
    let v = r.json(&["status", "--left", "--json"], "");
    let g = v["left"]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == goal.as_str())
        .unwrap_or_else(|| panic!("{v}"));
    assert!(ids(g, "waits").contains(newer), "{v}");
    assert_eq!(newer, std::cmp::max(&a, &b), "same day: the larger id: {v}");
}

/// int-q1x88q#ac6: a decision that builds on a superseded decision is still
/// reported against its successor, since what it rests on changed.
#[test]
fn a_decision_on_a_superseded_one_still_contradicts_its_head() {
    let r = Repo::new("link-head-check");
    let first = r.record(
        "decision",
        &["--title", "Cache in SQLite", "--subject", "cache"],
        "One file.\n",
    );
    r.record(
        "decision",
        &[
            "--title",
            "Cache vectors as bytes",
            "--subject",
            "cache",
            "--link",
            &format!("depends_on:{first}"),
        ],
        "Quantized.\n",
    );
    let has = |v: &Value| v["findings"].to_string().contains("contradiction");
    let v = r.json(&["check", "--all", "--json"], "");
    assert!(!has(&v), "{v}");
    r.record(
        "decision",
        &[
            "--title",
            "Cache in SQLite with WAL",
            "--subject",
            "cache",
            "--supersedes",
            &first,
        ],
        "One file, WAL mode.\n",
    );
    let o = r.run(&["check", "--all", "--json"], "");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(has(&v), "{v}");
    assert!(!o.status.success(), "a contradiction is an error: {v}");
}

const EPICS: &str = "# Shop - Epic Breakdown

## Epic 1: Accounts

People sign in and out.

### Story 1.1: Sign in

- a user signs in with a password

### Story 1.2: Sign out

- a user signs out from any page
";

fn item<'a>(out: &'a Value, at: &str) -> &'a Value {
    out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains(at))
        .unwrap_or_else(|| panic!("no item from {at}: {out}"))
}

/// The record's `source` with another hash after `#`.
fn rehash(text: &str) -> String {
    text.lines()
        .map(|l| match l.strip_prefix("source = \"") {
            Some(s) => {
                let (at, _) = s.rsplit_once('#').unwrap();
                format!("source = \"{at}#0badc0de\"")
            }
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// An imported epic whose story 1.2 was restated in progress:
/// (epic, story 1.2 as imported, its restated head).
fn imported(r: &Repo) -> (String, String, String) {
    r.put("_bmad-output/planning-artifacts/epics.md", EPICS);
    let first = r.json(&["import", "--from", "bmad", "--json"], "");
    let id = |at: &str| item(&first, at)["id"].as_str().unwrap().to_string();
    let (epic, s12) = (id("@Epic 1:"), id("@Story 1.2"));
    let head = r.record(
        "intent",
        &["--supersedes", &s12, "--state", "in-progress"],
        "",
    );
    (epic, s12, head)
}

/// int-q1x88q#ac4: the epic's link to the story as imported reads as one to
/// the restated story: no false change, and no link change in a rewrite.
#[test]
fn import_reads_a_link_to_an_old_version_as_its_head() {
    let r = Repo::new("link-head-import");
    let (epic, s12, head) = imported(&r);

    // Untouched: everything is the same, the epic and the restated story.
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"], "");
    assert_eq!(item(&dry, "@Epic 1:")["state"], "same", "{dry}");
    assert_eq!(item(&dry, "@Story 1.2")["id"], head.as_str(), "{dry}");

    // Only the epic's hash differs: still the same record.
    r.edit(&epic, rehash);
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"], "");
    let e = item(&dry, "@Epic 1:");
    assert_eq!(e["state"], "same", "{dry}");
    assert_eq!(e["id"], epic.as_str(), "{dry}");
    let kept = r.read(&format!(".ktesio/intents/{epic}.md"));
    let out = r.json(&["import", "--from", "bmad", "--json"], "");
    assert_eq!(item(&out, "@Epic 1:")["state"], "same", "{out}");
    assert_eq!(r.read(&format!(".ktesio/intents/{epic}.md")), kept);

    // The epic's text changes: a rewrite, with no link added or removed.
    r.put(
        "_bmad-output/planning-artifacts/epics.md",
        &EPICS.replace("People sign in and out.", "People sign in and out safely."),
    );
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"], "");
    let e = item(&dry, "@Epic 1:");
    assert_eq!(e["state"], "changed", "{dry}");
    let c = &e["changes"];
    assert_eq!(c["body"], true, "{dry}");
    for k in ["links_added", "links_removed"] {
        assert!(
            c.get(k).is_none_or(|v| v == &serde_json::json!([])),
            "{k}: {dry}"
        );
    }
    assert!(!c.to_string().contains(&s12), "{dry}");
}

/// int-q1x88q#ac5: a stored link to a record that is no version of the part
/// is still a difference, even when that record was superseded too.
#[test]
fn a_link_to_another_record_still_differs() {
    let r = Repo::new("link-head-import-other");
    let (epic, s12, _) = imported(&r);
    let stray = r.record("intent", &["--title", "Unrelated"], "ac1: x\n");
    let stray_head = r.record("intent", &["--supersedes", &stray, "--state", "done"], "");
    r.edit(&epic, |t| {
        rehash(t).replace(&format!("depends_on:{s12}"), &format!("depends_on:{stray}"))
    });
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"], "");
    let e = item(&dry, "@Epic 1:");
    assert_eq!(e["state"], "changed", "{dry}");
    // The removed link is named as the epic wrote it.
    assert_eq!(
        e["changes"]["links_removed"],
        serde_json::json!([stray]),
        "{dry}"
    );
    assert!(!dry.to_string().contains(&stray_head), "{dry}");
}
