//! What verify's commit says when the goal does not describe the commit:
//! a subject cut inside code, and follow-ups of fixes or records on a done
//! task (#249).

#[path = "support/verify_repo.rs"]
mod verify_repo;

use serde_json::{Value, json};
use verify_repo::Repo;

impl Repo {
    fn new(name: &str) -> Repo {
        let r = Repo::init("follow-msg", name, None);
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.txt", "one\n");
        r.start()
    }
    fn plan(&self, v: Value) -> Value {
        self.ok(&["plan", "--json"], &v.to_string())
    }
    /// The last commit's subject.
    fn subject(&self) -> String {
        self.git(&["log", "-1", "--format=%s"]).trim().to_string()
    }
    /// The last commit's body, trailers included.
    fn body(&self) -> String {
        self.git(&["log", "-1", "--format=%b"])
    }
    /// A trailer of the last commit, as git parses it.
    fn trailer(&self, key: &str) -> String {
        self.git(&[
            "log",
            "-1",
            &format!("--format=%(trailers:key={key},valueonly)"),
        ])
        .trim()
        .to_string()
    }
}

/// The goal heronis.run planned: the cut fell inside its code span.
const CODE_GOAL: &str = "In ktesio.toml's [verify] section add `commands = [\"mise run type-check\", \"mise run lint\"]` so verify runs the lanes";

/// A task over `src/`, verified and committed: its id.
fn done(r: &Repo, goal: &str) -> String {
    let p = r.plan(json!({"tasks": [
        {"goal": goal, "files": ["src/"], "check": "true"}
    ]}));
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/a.txt", "two\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    t
}

/// int-jvm7xw#ac1
#[test]
fn a_cut_never_ends_inside_code() {
    let r = Repo::new("code");
    done(&r, CODE_GOAL);
    assert_eq!(r.subject(), "In ktesio.toml's [verify] section add");
    assert!(
        r.body().starts_with(&format!("{CODE_GOAL}\n\n")),
        "{}",
        r.body()
    );
}

/// int-jvm7xw#ac2, int-jvm7xw#ac3
#[test]
fn a_follow_up_body_gives_the_goal_as_the_tasks() {
    let r = Repo::new("fix");
    let t = done(&r, "Add the invitation flow");
    for i in 0..4 {
        r.put(&format!("src/f{i}.ts"), "fixed\n");
    }
    let v = r.ok(&["verify", &t, "--commit", "--json"], "");
    assert!(v["flags"].to_string().contains("follow-up"), "{v}");
    // Four files: none is named, not one of them and a count.
    assert_eq!(r.subject(), "Follow-up fix: Add the invitation flow");
    assert!(
        r.body().starts_with(&format!(
            "Follow-up to {t}, which was done before this commit. The task's goal:\n\nAdd the invitation flow\n\nKtesio-Task: {t}\n"
        )),
        "{}",
        r.body()
    );
    assert_eq!(r.trailer("Ktesio-Task"), t);

    // One file is named, and the body says the same.
    r.put("src/f1.ts", "fixed again\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Follow-up fix in f1.ts: Add the invitation flow"
    );
    assert!(
        r.body().starts_with(&format!("Follow-up to {t}, ")),
        "{}",
        r.body()
    );
}

/// The records `ktb record decision` writes for the task's files.
fn decide(r: &Repo, title: &str) -> String {
    let v = r.ok(
        &[
            "record",
            "decision",
            "--title",
            title,
            "--path",
            "src/a.txt",
            "--json",
        ],
        "Why: one place.",
    );
    v["id"].as_str().unwrap().to_string()
}

/// int-jvm7xw#ac4
#[test]
fn records_alone_are_named_by_their_titles() {
    let r = Repo::new("records");
    let t = done(&r, CODE_GOAL);
    let a = decide(&r, "Lanes run under mise so CI and local agree");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Record a decision: Lanes run under mise so CI and local agree"
    );
    let body = r.body();
    assert!(
        body.starts_with(&format!(
            "- {a}: Lanes run under mise so CI and local agree\n\nKtesio-Task: {t}\n"
        )),
        "{body}"
    );
    assert!(!body.contains("ktesio.toml"), "no goal: {body}");

    // Two, by title; a cut keeps whole titles in the body.
    let b = decide(&r, "Type-check runs before lint");
    let c = decide(&r, "Lint reads the generated types");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Record 2 decisions: Lint reads the generated types"
    );
    let body = r.body();
    assert!(
        body.starts_with(&format!(
            "- {c}: Lint reads the generated types\n- {b}: Type-check runs before lint\n\n"
        )),
        "{body}"
    );
    assert_eq!(r.trailer("Ktesio-Task"), t);
}

/// int-jvm7xw#ac4: with Conventional Commits the records are the scope.
#[test]
fn conventional_records_take_the_records_scope() {
    let r = Repo::new("conv");
    for s in [
        "feat: one",
        "fix: two",
        "docs: three",
        "chore: four",
        "feat: five",
    ] {
        r.git(&["commit", "-q", "--allow-empty", "-m", s]);
    }
    let t = done(&r, "Add the invitation flow");
    assert_eq!(r.subject(), "feat: add the invitation flow");
    decide(&r, "Lanes run under mise so CI and local agree");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "docs(records): lanes run under mise so CI and local agree"
    );
}
