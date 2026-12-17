//! End-to-end: a status move ktb wrote survives a re-import of a document
//! that still says what it said, and a new word in the document wins
//! (int-qn0s8w#ac10).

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
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let o = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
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
    fn import(&self) -> Value {
        self.json(&["import", "--from", "bmad", "--no-statuses", "--json"])
    }
    fn dry(&self) -> Value {
        self.json(&[
            "import",
            "--from",
            "bmad",
            "--no-statuses",
            "--dry-run",
            "--json",
        ])
    }
    fn record(&self, id: &str) -> String {
        std::fs::read_to_string(self.root().join(format!(".ktesio/intents/{id}.md"))).unwrap()
    }
    /// The live record imported from `path`: no other record supersedes it.
    fn live(&self, path: &str) -> String {
        let dir = self.root().join(".ktesio/intents");
        let all: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect();
        let id = |t: &str| {
            t.lines()
                .find_map(|l| l.strip_prefix("id = \""))
                .unwrap()
                .trim_end_matches('"')
                .to_string()
        };
        let live: Vec<&String> = all
            .iter()
            .filter(|t| t.contains(&format!("source = \"{path}#")))
            .filter(|t| {
                let me = format!("\"{}\"", id(t));
                !all.iter().any(|o| {
                    o.lines()
                        .any(|l| l.starts_with("supersedes = ") && l.contains(&me))
                })
            })
            .collect();
        assert_eq!(live.len(), 1, "{path}: {live:?}");
        live[0].clone()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";
const MOVED: &str = "Moved: open -> in-progress on built (abc1234)";

fn story(status: &str, checks: &[&str]) -> String {
    let checks: String = checks
        .iter()
        .enumerate()
        .map(|(n, c)| format!("{}. {c}\n", n + 1))
        .collect();
    format!("# Story 1.1: Login\n\nStatus: {status}\n\n## Acceptance Criteria\n\n{checks}")
}

fn tags(record: &str) -> &str {
    record.lines().find(|l| l.starts_with("tags = ")).unwrap()
}

fn all_same(out: &Value) -> bool {
    out["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["state"] == "same")
}

/// A story imported as open, then moved by ktb to in-progress: the record
/// a move writes, put in directly.
fn moved(name: &str) -> (Repo, String) {
    let r = Repo::new(name);
    let doc = format!("{IA}/1-1-login.md");
    r.put(&doc, &story("ready-for-dev", &["A user signs in."]));
    let out = r.import();
    let id = out["items"][0]["id"].as_str().unwrap().to_string();
    let old = r.record(&id);
    assert!(tags(&old).contains("status-open"), "{old}");
    let t = tags(&old).to_string();
    let new = old
        .replace(&format!("id = \"{id}\""), "id = \"int-mvq9kz\"")
        .replace(
            &t,
            &format!(
                "supersedes = [\"{id}\"]\n{}",
                t.replace("status-open", "status-in-progress")
                    .replace(']', ", \"moved-by-ktb\"]")
            ),
        )
        .replace("Status: ready-for-dev", "Status: in-progress");
    r.put(
        ".ktesio/intents/int-mvq9kz.md",
        &format!("{}\n{MOVED}\n", new.trim_end()),
    );
    (r, doc)
}

/// int-qn0s8w#ac10: while the document says what it said, the move stays
/// (tag, mark and `Moved:` line), also through a rewrite for other text.
#[test]
fn a_move_survives_a_reimport_of_an_unchanged_status() {
    let (r, doc) = moved("import-keep-moved");
    let dry = r.dry();
    assert!(all_same(&dry), "{dry}");

    // The document gains a check but keeps its status word.
    r.put(
        &doc,
        &story(
            "ready-for-dev",
            &["A user signs in.", "A wrong password is refused."],
        ),
    );
    let dry = r.dry();
    assert_eq!(dry["items"][0]["state"], "changed", "{dry}");
    r.import();
    let rec = r.live(&doc);
    assert!(tags(&rec).contains("status-in-progress"), "{rec}");
    assert!(!tags(&rec).contains("status-open"), "{rec}");
    assert!(tags(&rec).contains("\"moved-by-ktb\""), "{rec}");
    assert!(!tags(&rec).contains("state-by-hand"), "{rec}");
    assert!(rec.contains("Status: in-progress"), "{rec}");
    assert!(rec.contains("A wrong password is refused."), "{rec}");
    assert!(rec.trim_end().ends_with(MOVED), "{rec}");
    let again = r.dry();
    assert!(all_same(&again), "{again}");
}

/// int-15zrzw#ac7: the move stays through every later rewrite too: the
/// second edit of the document, and its file in another folder.
#[test]
fn a_move_survives_a_second_rewrite_and_a_moved_file() {
    let (r, doc) = moved("import-keep-moved-twice");
    let checks = [
        "A user signs in.",
        "A wrong password is refused.",
        "So is none.",
    ];
    let to = format!("{IA}/stories/1-1-login.md");
    for (at, n) in [(&doc, 2), (&doc, 3), (&to, 3), (&to, 1)] {
        if at == &to {
            let _ = std::fs::remove_file(r.root().join(&doc));
        }
        r.put(at, &story("ready-for-dev", &checks[..n]));
        r.import();
        let rec = r.live(at);
        assert!(tags(&rec).contains("status-in-progress"), "{at} {n}: {rec}");
        assert!(tags(&rec).contains("\"moved-by-ktb\""), "{at} {n}: {rec}");
        assert!(rec.trim_end().ends_with(MOVED), "{at} {n}: {rec}");
        assert!(all_same(&r.dry()));
    }
    // And there too the document's next word wins.
    r.put(&to, &story("done", &checks));
    r.import();
    let rec = r.live(&to);
    assert!(tags(&rec).contains("status-done"), "{rec}");
    assert!(!rec.contains("Moved:"), "{rec}");
}

/// int-qn0s8w#ac10: a kept move is named as ktb's, not as a hand state.
#[test]
fn a_kept_move_is_reported_as_ktb() {
    let (r, doc) = moved("import-keep-moved-say");
    let out = r.dry();
    let drift = out["state_drift"].as_array().cloned().unwrap_or_default();
    let ours: Vec<_> = drift
        .iter()
        .filter(|d| d["source"].as_str().unwrap().starts_with(&doc))
        .collect();
    assert!(!ours.is_empty(), "{out}");
    assert!(ours.iter().all(|d| d["kept"] == "ktb"), "{out}");
}

/// int-qn0s8w#ac10: a new word in the document wins, and the marks go.
#[test]
fn a_new_word_in_the_document_wins_over_a_move() {
    let (r, doc) = moved("import-keep-moved-new");
    r.put(&doc, &story("done", &["A user signs in."]));
    let dry = r.dry();
    assert_eq!(dry["items"][0]["state"], "changed", "{dry}");
    r.import();
    let rec = r.live(&doc);
    assert!(tags(&rec).contains("status-done"), "{rec}");
    assert!(!tags(&rec).contains("status-in-progress"), "{rec}");
    assert!(!tags(&rec).contains("moved-by-ktb"), "{rec}");
    assert!(!tags(&rec).contains("state-by-hand"), "{rec}");
    assert!(!rec.contains("Moved:"), "{rec}");
    assert!(all_same(&r.dry()));
}
