//! A follow-up of docs and records alone is reviewed for what it changes,
//! not for the risk of the code its task planned (#268).

#[path = "support/verify_repo.rs"]
mod verify_repo;

use serde_json::{Value, json};
use verify_repo::Repo;

impl Repo {
    fn new(name: &str) -> Repo {
        let r = Repo::init("docs-lenses", name, None);
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/auth.rs", "fn login() {}\n");
        r.put("src/util.rs", "fn util() {}\n");
        r.put("docs/guide.md", "Guide\n");
        r.start()
    }
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    /// A record, its body on stdin.
    fn record(&self, args: &[&str]) {
        let mut a = vec!["record"];
        a.extend(args);
        a.push("--json");
        self.ok(&a, "Why: so.");
    }
    /// `verify --commit`; its `review` as (when, lenses).
    fn review(&self, task: &str) -> (String, Vec<String>) {
        let v = self.ok(&["verify", task, "--commit", "--json"], "");
        assert_eq!(v["next"], "done", "{v}");
        let r = &v["review"];
        (
            r["when"].as_str().unwrap().to_string(),
            r["lenses"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l.as_str().unwrap().to_string())
                .collect(),
        )
    }
}

/// A done task over `src/auth.rs`, which a decision tags `security`; its
/// review is the task's, with the security lens.
fn done(r: &Repo) -> String {
    r.record(&[
        "decision",
        "--title",
        "Sessions expire",
        "--path",
        "src/auth.rs",
        "--tag",
        "security",
    ]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "the decision"]);
    let p = r.plan(json!({"tasks": [{"goal": "Expire sessions", "files": ["src/auth.rs"]}]}));
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/auth.rs", "fn login() { expire() }\n");
    let (when, lenses) = r.review(&t);
    assert_eq!(when, "task");
    assert!(lenses.iter().any(|l| l == "security"), "{lenses:?}");
    t
}

const DOCS: [&str; 3] = ["correctness", "adversarial", "consistency"];

/// int-1n2931#ac1: a follow-up that changes a guide and adds a lesson gets
/// what a docs task over them gets: no task-time review, no security lens.
#[test]
fn a_docs_and_records_follow_up_gets_docs_lenses() {
    let r = Repo::new("docs");
    let t = done(&r);
    r.put("docs/guide.md", "Guide: sessions expire.\n");
    r.record(&["lesson", "--title", "Say when sessions expire"]);
    // Staged: outside the task's files, they are its own only so.
    r.git(&["add", "-A"]);
    let (when, lenses) = r.review(&t);
    assert_eq!(
        (when.as_str(), lenses),
        ("slice", DOCS.map(String::from).to_vec())
    );

    // The same files as a docs task of their own get the same.
    let p = r.plan(json!({"tasks": [
        {"goal": "Document expiry", "files": ["docs/guide.md"], "kind": "docs"}
    ]}));
    r.put("docs/guide.md", "Guide: sessions expire after a day.\n");
    let (when, lenses) = r.review(p["tasks"][0]["id"].as_str().unwrap());
    assert_eq!(
        (when.as_str(), lenses),
        ("slice", DOCS.map(String::from).to_vec())
    );
}

/// int-1n2931#ac2: a follow-up that touches code as well, even code its
/// task did not plan, keeps the task's review.
#[test]
fn a_follow_up_with_code_keeps_the_tasks_review() {
    let r = Repo::new("code");
    let t = done(&r);
    r.put("docs/guide.md", "Guide: sessions expire.\n");
    r.put("src/util.rs", "fn util() { log() }\n");
    r.git(&["add", "-A"]);
    let (when, lenses) = r.review(&t);
    assert_eq!(when, "task");
    assert!(lenses.iter().any(|l| l == "security"), "{lenses:?}");
}

/// int-1n2931#ac2: prose under a path a decision tags `security` keeps that
/// tag in a follow-up of its own.
#[test]
fn tagged_prose_keeps_its_own_review() {
    let r = Repo::new("tagged");
    let t = done(&r);
    r.record(&[
        "decision",
        "--title",
        "Payment docs are checked",
        "--path",
        "docs/guide.md",
        "--tag",
        "security",
    ]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "tag the guide"]);
    r.put("docs/guide.md", "Guide: refunds take a week.\n");
    r.git(&["add", "-A"]);
    let (when, lenses) = r.review(&t);
    assert_eq!(when, "task");
    assert!(lenses.iter().any(|l| l == "security"), "{lenses:?}");
}

/// int-1n2931#ac2: a task's first verify that changes only prose still
/// takes the tags of the code it planned.
#[test]
fn a_first_verify_of_prose_keeps_the_planned_tags() {
    let r = Repo::new("first");
    r.record(&[
        "decision",
        "--title",
        "Sessions expire",
        "--path",
        "src/auth.rs",
        "--tag",
        "security",
    ]);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "the decision"]);
    let p = r.plan(json!({"tasks": [
        {"goal": "Expire sessions", "files": ["src/auth.rs", "docs/guide.md"]}
    ]}));
    r.put("docs/guide.md", "Guide: sessions expire.\n");
    let (when, lenses) = r.review(p["tasks"][0]["id"].as_str().unwrap());
    assert_eq!(when, "task");
    assert!(lenses.iter().any(|l| l == "security"), "{lenses:?}");
}
