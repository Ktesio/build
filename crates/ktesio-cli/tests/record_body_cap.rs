//! A record over the 8 KB body cap is refused with the way to split it for
//! its kind, and a decision restated past the cap fits once a part that
//! stands alone moves to a decision it depends on (int-kvgpxf).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-bodycap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::write(dir.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        Repo { dir }
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.dir.join("repo"))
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
        // A command that reads no stdin may close it first.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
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
    /// `ktb record KIND args.. --json < body`: the new id.
    fn record(&self, kind: &str, args: &[&str], body: &str) -> String {
        let mut a = vec!["record", kind];
        a.extend(args);
        a.push("--json");
        self.json(&a, body)["id"].as_str().unwrap().to_string()
    }
    /// `ktb record` that must be refused as a usage error: its message.
    fn refused(&self, kind: &str, args: &[&str], body: &str) -> String {
        let mut a = vec!["record", kind];
        a.extend(args);
        let o = self.run(&a, body);
        assert_eq!(
            o.status.code(),
            Some(2),
            "{}",
            String::from_utf8_lossy(&o.stdout)
        );
        String::from_utf8_lossy(&o.stderr).into_owned()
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

/// A body of about `n` bytes in sentences.
fn body(n: usize) -> String {
    "The importer keeps each check where the document put it. ".repeat(n / 58 + 1)
}

/// int-kvgpxf#ac1: a decision that supersedes and is over the cap is
/// told the history stays in the chain and how to split a decision.
#[test]
fn an_oversized_restatement_says_how_to_split_a_decision() {
    let r = Repo::new("dec");
    let old = r.record(
        "decision",
        &[
            "--title",
            "Re-import after each release",
            "--subject",
            "reimport",
        ],
        "First rule.\n",
    );
    let big = body(9000);
    let m = r.refused(
        "decision",
        &[
            "--title",
            "Re-import after each release",
            "--subject",
            "reimport",
            "--supersedes",
            &old,
        ],
        &big,
    );
    assert!(m.contains("body over 8192 bytes ("), "{m}");
    assert!(m.contains(" bytes). "), "{m}");
    assert!(
        m.contains(
            "A restatement needs only what is true now: the records it supersedes keep the history."
        ),
        "{m}"
    );
    assert!(
        m.contains("Move a part that stands alone into its own decision with the same paths, and link this one to it with depends_on."),
        "{m}"
    );
    // A new record has no history to drop.
    let m = r.refused("lesson", &["--title", "A long lesson"], &big);
    assert!(!m.contains("restatement"), "{m}");
    assert!(m.contains("into its own lesson"), "{m}");
}

/// int-kvgpxf#ac2: an intent over the cap is told to move sections
/// into intents it depends on.
#[test]
fn an_oversized_intent_says_to_use_parts() {
    let r = Repo::new("int");
    let m = r.refused("intent", &["--title", "A long goal"], &body(9000));
    assert!(
        m.contains("Move sections and their checks into intents this one links with depends_on, as a goal holds its parts."),
        "{m}"
    );
}

/// int-kvgpxf#ac3: the split the message names holds together: the
/// restatement supersedes the old decision and depends on the part moved
/// out, `check` sees no contradiction, a pack of the restatement or of the
/// file both cover brings the part, and the supersedes walk reaches the
/// history.
#[test]
fn a_split_restatement_stays_one_statement() {
    let r = Repo::new("split");
    std::fs::create_dir_all(r.dir.join("repo/src")).unwrap();
    std::fs::write(r.dir.join("repo/src/import.rs"), "pub fn import() {}\n").unwrap();
    let old = r.record(
        "decision",
        &[
            "--title",
            "Re-import after each release",
            "--subject",
            "reimport",
            "--path",
            "src/import.rs",
        ],
        &body(4000),
    );
    let part = r.record(
        "decision",
        &[
            "--title",
            "Re-import: which documents count",
            "--subject",
            "reimport-docs",
            "--path",
            "src/import.rs",
        ],
        &body(4000),
    );
    let head = r.record(
        "decision",
        &[
            "--title",
            "Re-import after each release, with the docs rule apart",
            "--subject",
            "reimport",
            "--supersedes",
            &old,
            "--link",
            &format!("depends_on:{part}"),
        ],
        &body(4000),
    );
    let v = r.json(&["check", "--all", "--json"], "");
    assert!(!v["findings"].to_string().contains("contradiction"), "{v}");
    let v = r.json(&["pack", &head, "--json"], "");
    assert!(ids(&v, "ids").contains(&part), "{v}");
    // A pack for the file both cover (the head takes the old one's paths).
    let v = r.json(&["pack", "--file", "src/import.rs", "--json"], "");
    let got = ids(&v, "ids");
    assert!(got.contains(&head) && got.contains(&part), "{v}");
    let v = r.json(
        &["recall", "--from", &head, "--edge", "supersedes", "--json"],
        "",
    );
    assert!(ids(&v, "records").contains(&old), "{v}");
}
