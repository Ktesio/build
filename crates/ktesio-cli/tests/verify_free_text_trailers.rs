//! Free-text verify writes only the trailers it can fill, and names the
//! intent a commit of records alone is about (#270).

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
        let dir = std::env::temp_dir().join(format!(
            "ktesio-free-trailers-{name}-{}",
            std::process::id()
        ));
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
    /// A record's id, its body on stdin.
    fn record(&self, args: &[&str], body: &str) -> String {
        let mut a = vec!["record"];
        a.extend(args);
        a.push("--json");
        self.ok(&a, body)["id"].as_str().unwrap().to_string()
    }
    /// Commit everything by hand.
    fn commit_all(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// The last commit's trailers, as git parses them.
    fn trailers(&self) -> Vec<String> {
        self.git(&["log", "-1", "--format=%(trailers:only,unfold)"])
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }
    /// The last commit's whole message.
    fn message(&self) -> String {
        self.git(&["log", "-1", "--format=%B"])
    }
    /// Free-text verify with `--commit`; its reply.
    fn free(&self, text: &str) -> Value {
        let v = self.ok(&["verify", text, "--commit", "--json"], "");
        assert_eq!(v["next"], "done", "{v}");
        v
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-p040h9#ac1: a free-text commit has no empty task or slice line and
/// claims no review, though its reply still names the lenses; a planned
/// task's commit keeps all three.
#[test]
fn free_text_writes_no_empty_or_review_trailers() {
    let r = Repo::new("code");
    r.put("src/a.txt", "two\n");
    let v = r.free("Edit a");
    assert!(
        v["review"]["lenses"]
            .as_array()
            .is_some_and(|l| !l.is_empty()),
        "{v}"
    );
    let msg = r.message();
    for key in ["Ktesio-Task:", "Ktesio-Slice:", "Ktesio-Review:"] {
        assert!(!msg.contains(key), "{msg}");
    }
    assert_eq!(msg.trim_end(), "Edit a");

    let p = r.plan(json!({"tasks": [{"goal": "Edit a again", "files": ["src/a.txt"]}]}));
    let t = p["tasks"][0]["id"].as_str().unwrap();
    r.put("src/a.txt", "three\n");
    r.ok(&["verify", t, "--commit", "--json"], "");
    let keys: Vec<String> = r
        .trailers()
        .iter()
        .map(|l| l.split(':').next().unwrap().to_string())
        .collect();
    assert_eq!(keys, ["Ktesio-Task", "Ktesio-Slice", "Ktesio-Review"]);
}

/// int-p040h9#ac1: a caller's message on free text whose goal spans
/// paragraphs stays as written: no part of the goal is taken for trailers.
#[test]
fn a_callers_message_takes_no_goal_text() {
    let r = Repo::new("message");
    r.put("src/a.txt", "two\n");
    let goal = "Edit a\n\nA second paragraph of the goal that must stay out.";
    let v = r.ok(
        &[
            "verify",
            goal,
            "--commit",
            "--message",
            "Custom subject",
            "--json",
        ],
        "",
    );
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.message().trim_end(), "Custom subject");
}

/// int-p040h9#ac2: records about one committed intent with checks name it,
/// at its live id: a restatement of it, and a decision that links it.
#[test]
fn records_about_one_intent_name_it() {
    let r = Repo::new("one");
    let i = r.record(
        &["intent", "--title", "Invitations expire"],
        "ac1: a link stops working after 7 days.",
    );
    r.commit_all("intent");

    let moved = r.record(
        &["intent", "--supersedes", &i, "--state", "in-progress"],
        "",
    );
    r.free("Invitations are in progress");
    assert_eq!(r.trailers(), [format!("Ktesio-Intent: {moved}")]);

    // A decision linking the old id names the live one.
    r.record(
        &[
            "decision",
            "--title",
            "Seven days start at the send",
            "--link",
            &format!("implements:{i}"),
        ],
        "Why: the email says so.",
    );
    r.free("Record when the days start");
    assert_eq!(r.trailers(), [format!("Ktesio-Intent: {moved}")]);
}

/// int-p040h9#ac3: no intent is named for records about two intents, an
/// intent recorded in the same commit, one with no checks, or a record that
/// links none.
#[test]
fn other_records_name_no_intent() {
    let r = Repo::new("none");
    let a = r.record(&["intent", "--title", "Alpha"], "ac1: alpha holds.");
    let b = r.record(&["intent", "--title", "Beta"], "ac1: beta holds.");
    let bare = r.record(&["intent", "--title", "Gamma"], "No checks.");
    r.commit_all("intents");

    let link = |title: &str, to: &str| {
        r.record(
            &[
                "decision",
                "--title",
                title,
                "--link",
                &format!("implements:{to}"),
            ],
            "Why: so.",
        )
    };
    link("Alpha one way", &a);
    link("Beta another way", &b);
    r.free("Two decisions");
    assert!(r.trailers().is_empty(), "{}", r.message());

    r.record(&["intent", "--title", "Delta"], "ac1: delta holds.");
    r.free("A new intent");
    assert!(r.trailers().is_empty(), "{}", r.message());

    link("Gamma is plain", &bare);
    r.free("A decision on an intent with no checks");
    assert!(r.trailers().is_empty(), "{}", r.message());

    r.record(&["lesson", "--title", "Short is better"], "Why: it reads.");
    r.free("A lesson");
    assert!(r.trailers().is_empty(), "{}", r.message());
}

/// int-p040h9#ac2: naming the intent is a commit that carries it, so a
/// `committed` move on its status fires in that commit, as `sync` would
/// fire it after any such commit; nothing is left in the tree.
#[test]
fn a_named_intent_takes_its_committed_move() {
    let r = Repo::new("moves");
    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[[status]]\nname = \"ready-for-dev\"\non = { committed = \"in-progress\" }\n[[status]]\nname = \"in-progress\"\nactive = true\n[[status]]\nname = \"done\"\ndone = true\n",
    );
    let i = r.record(
        &[
            "intent",
            "--title",
            "Invitations expire",
            "--tag",
            "status-ready-for-dev",
        ],
        "ac1: a link stops working after 7 days.",
    );
    r.commit_all("intent");
    r.record(
        &[
            "decision",
            "--title",
            "Seven days start at the send",
            "--link",
            &format!("implements:{i}"),
        ],
        "Why: the email says so.",
    );
    let v = r.free("Record when the days start");
    let m = &v["moved"][0];
    assert_eq!(
        (m["from"].as_str(), m["to"].as_str(), m["event"].as_str()),
        (
            Some("ready-for-dev"),
            Some("in-progress"),
            Some("committed")
        ),
        "{v}"
    );
    assert_eq!(r.trailers(), [format!("Ktesio-Intent: {i}")]);
    let added = r.git(&["show", "--name-only", "--format=", "HEAD"]);
    assert!(added.contains(m["path"].as_str().unwrap()), "{added}");
    assert_eq!(r.git(&["status", "--porcelain"]), "");
}
