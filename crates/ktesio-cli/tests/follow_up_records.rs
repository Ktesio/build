//! A follow-up commit that holds records with its other files says so in
//! its subject and lists them in its body (#260).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit and Ktesio Build initialised.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-follow-recs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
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
    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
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
    /// Run, require success, parse stdout as JSON.
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const GOAL: &str = "Retire BMAD";

/// A done task over two docs and a source file, in a repo without
/// Conventional Commits.
fn done(r: &Repo) -> String {
    r.put("docs/adr-0009.md", "ADR 0009\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "add the ADR"]);
    let p = r.plan(json!({"tasks": [
        {"goal": GOAL, "files": ["docs/adr-0009.md", "docs/guide.md", "src/a.txt"], "check": "true", "kind": "docs"}
    ]}));
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/a.txt", "two\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    t
}

/// A decision on the ADR, which verify stages with the task's files.
fn decide(r: &Repo, title: &str) -> String {
    decide_on(r, title, "docs/adr-0009.md")
}

/// A decision on `path`.
fn decide_on(r: &Repo, title: &str, path: &str) -> String {
    let v = r.ok(
        &[
            "record", "decision", "--title", title, "--path", path, "--json",
        ],
        "Pinned for the upgrade.",
    );
    v["id"].as_str().unwrap().to_string()
}

/// The files the last commit changed.
fn files(r: &Repo) -> String {
    r.git(&["show", "--name-only", "--format=", "HEAD"])
}

/// int-whs2qs#ac1, int-whs2qs#ac2: a doc and a decision; the subject
/// counts the decision after the doc, and the body lists it.
#[test]
fn a_record_with_a_doc_is_named() {
    let r = Repo::new("one");
    let t = done(&r);
    r.put("docs/adr-0009.md", "ADR 0009, pinned\n");
    let id = decide(&r, "Pin ktb 0.0.29");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert!(
        files(&r).contains(&format!(".ktesio/decisions/{id}.md")),
        "{}",
        files(&r)
    );
    assert_eq!(
        r.subject(),
        "Follow-up fix in adr-0009.md and a decision: Retire BMAD"
    );
    let body = r.body();
    assert!(
        body.contains(&format!(
            "{GOAL}\n\nRecords in this commit:\n- {id}: Pin ktb 0.0.29\n"
        )),
        "{body}"
    );
}

/// int-whs2qs#ac1: two files and two decisions; then three files and one.
#[test]
fn records_follow_the_files() {
    let r = Repo::new("two");
    let t = done(&r);
    r.put("docs/adr-0009.md", "ADR 0009, pinned\n");
    r.put("src/a.txt", "three\n");
    decide(&r, "Pin ktb 0.0.29");
    decide(&r, "Keep the archive");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Follow-up fix in adr-0009.md, a.txt and 2 decisions: Retire BMAD"
    );

    r.put("docs/adr-0009.md", "ADR 0009, final\n");
    r.put("docs/guide.md", "Guide\n");
    r.put("src/a.txt", "four\n");
    decide(&r, "Drop the old guide");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(r.subject(), "Follow-up fix and a decision: Retire BMAD");
}

/// int-whs2qs#ac3: without records, a follow-up reads as it did.
#[test]
fn no_records_no_change() {
    let r = Repo::new("none");
    let t = done(&r);
    r.put("docs/adr-0009.md", "ADR 0009, reviewed\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(r.subject(), "Follow-up fix in adr-0009.md: Retire BMAD");
    assert!(!r.body().contains("Records in"), "{}", r.body());
}

/// int-whs2qs#ac1: a second fix is numbered; in a Conventional Commits log
/// the lead takes the type; a name with " and " in it stays whole.
#[test]
fn numbered_typed_and_odd_names() {
    let r = Repo::new("typed");
    for s in [
        "feat: one",
        "fix: two",
        "docs: three",
        "chore: four",
        "feat: five",
    ] {
        r.put("src/a.txt", &format!("{s}\n"));
        r.git(&["commit", "-qam", s]);
    }
    let t = done(&r);
    r.put("docs/adr-0009.md", "ADR 0009, pinned\n");
    decide(&r, "Pin ktb 0.0.29");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "docs: follow-up fix in adr-0009.md and a decision: retire BMAD"
    );
    r.put("docs/adr-0009.md", "ADR 0009, pinned again\n");
    decide(&r, "Pin ktb 0.0.30");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "docs: follow-up fix 2 in adr-0009.md and a decision: retire BMAD"
    );

    let r = Repo::new("odd");
    r.put("docs/rock and roll.md", "one\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "add the page"]);
    let p = r.plan(json!({"tasks": [
        {"goal": GOAL, "files": ["docs/rock and roll.md", "docs/adr-0009.md"], "check": "true", "kind": "docs"}
    ]}));
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("docs/rock and roll.md", "two\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    r.put("docs/rock and roll.md", "three\n");
    decide_on(&r, "Keep the page", "docs/rock and roll.md");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(
        r.subject(),
        "Follow-up fix in rock and roll.md and a decision: Retire BMAD"
    );
}

/// int-whs2qs#ac1: when names and a count would leave the goal too little
/// room, the names go and the subject keeps to 72 bytes.
#[test]
fn a_long_lead_drops_the_names() {
    let r = Repo::new("long");
    r.put("docs/page-one.md", "one\n");
    r.put("docs/page-two.md", "one\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "add the pages"]);
    let goal = "Retire BMAD for Ktesio Build across every page and guide";
    let p = r.plan(json!({"tasks": [
        {"goal": goal, "files": ["docs/page-one.md", "docs/page-two.md"], "check": "true", "kind": "docs"}
    ]}));
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("docs/page-one.md", "two\n");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    r.put("docs/page-one.md", "three\n");
    r.put("docs/page-two.md", "three\n");
    decide_on(&r, "Keep both pages", "docs/page-one.md");
    decide_on(&r, "Drop the old guide", "docs/page-two.md");
    r.ok(&["verify", &t, "--commit", "--json"], "");
    let s = r.subject();
    assert!(
        s.starts_with("Follow-up fix and 2 decisions: Retire BMAD"),
        "{s}"
    );
    assert!(s.len() <= 72, "{} bytes: {s}", s.len());
}
