//! End-to-end: a `source-changed` finding tells an edit to the document
//! from a ktb that reads an unchanged document differently, by git.

use std::path::PathBuf;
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
        r.git(&["init", "-q"]);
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
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    fn json(&self, args: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The one `source-changed` finding of a `check`.
    fn finding(&self) -> Value {
        let out = self.json(&["check", "--json"]);
        let found: Vec<&Value> = out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "source-changed")
            .collect();
        assert_eq!(found.len(), 1, "{out}");
        found[0].clone()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const STORY: &str = "_bmad-output/implementation-artifacts/1-2-sign-in.md";

const READS: &str = "reads it differently";
const EDITED: &str = "that document changed since it was imported";

/// int-sgempv#ac1, int-sgempv#ac2, int-sgempv#ac3, int-sgempv#ac4: the record an
/// older ktb wrote from a document that has not changed since is named as a
/// new reading; an edit to the document is named as an edit; with the
/// record not committed git cannot tell, and the wording is as before.
/// Import the story, then rewrite its record as an older ktb wrote it
/// from the same document: one check fewer, and a hash of that text.
fn older_import(r: &Repo) -> String {
    r.put(
        STORY,
        "# Story 1.2: Sign in\n\nStatus: in-progress\n\n## Acceptance Criteria\n\n1. A person signs in with email\n2. A wrong password is refused\n",
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let item = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().starts_with(STORY))
        .unwrap_or_else(|| panic!("{out}"))
        .clone();
    let id = item["id"].as_str().unwrap();
    let file = format!(".ktesio/intents/{id}.md");
    let text = r.read(&file);
    let src = item["source"].as_str().unwrap();
    let (at, _) = src.rsplit_once('#').unwrap();
    let old: String = text
        .replace(src, &format!("{at}#0badc0de"))
        .lines()
        .filter(|l| !l.starts_with("ac2:"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_ne!(old, text);
    r.put(&file, &old);
    id.to_string()
}

#[test]
fn source_changed_says_whether_the_document_changed() {
    let r = Repo::new("source-reread");
    let id = older_import(&r);

    // int-sgempv#ac3: not committed, git cannot tell: as before.
    let f = r.finding();
    let msg = f["msg"].as_str().unwrap();
    assert!(!msg.contains(READS) && !msg.contains(EDITED), "{msg}");
    assert!(msg.contains("`ktb import --from bmad`"), "{msg}");

    // int-sgempv#ac1: committed with the document, which has not changed since.
    r.commit("import");
    let f = r.finding();
    let msg = f["msg"].as_str().unwrap();
    assert!(
        msg.contains(&format!("ktb {} {READS}", env!("CARGO_PKG_VERSION")))
            && msg.contains("unchanged since it was imported"),
        "{msg}"
    );
    assert!(!msg.contains(EDITED), "{msg}");
    // int-sgempv#ac4: the same kind and severity, on the same record.
    assert_eq!(f["severity"], "warn");
    assert_eq!(f["id"], id);

    // int-sgempv#ac2: the document is edited, then committed: an edit.
    let t = r.read(STORY);
    r.put(STORY, &t.replace("with email", "with an email address"));
    for step in ["edited", "committed"] {
        if step == "committed" {
            r.commit("edit");
        }
        let msg = r.finding()["msg"].as_str().unwrap().to_string();
        assert!(
            msg.contains(EDITED) && !msg.contains(READS),
            "{step}: {msg}"
        );
    }

    // The import supersedes it and the finding goes.
    r.json(&["import", "--from", "bmad", "--json"]);
    let after = r.json(&["check", "--json"]);
    assert!(
        !after["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "source-changed"),
        "{after}"
    );
}

/// int-sgempv#ac3: in a shallow clone every file looks added by its one
/// commit, so git cannot tell: the wording is as before, not "unchanged".
#[test]
fn a_shallow_clone_gives_no_answer() {
    let r = Repo::new("source-reread-shallow");
    older_import(&r);
    r.commit("import");
    let t = r.read(STORY);
    r.put(STORY, &t.replace("with email", "with an email address"));
    r.commit("edit");
    let c = Repo {
        dir: r.dir.join("clone"),
    };
    std::fs::create_dir_all(c.dir.join("home")).unwrap();
    let url = format!("file://{}", r.root().display());
    let o = Command::new("git")
        .args(["clone", "-q", "--depth", "1", &url, "repo"])
        .current_dir(&c.dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    let msg = c.finding()["msg"].as_str().unwrap().to_string();
    assert!(!msg.contains(READS) && !msg.contains(EDITED), "{msg}");
}
