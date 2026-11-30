//! End-to-end: `check` warns about an active intent whose title marks it
//! given up, by the rules import reads a story heading with.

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
    /// A record file written by hand, as a person would.
    fn record(&self, id: &str, title: &str, extra: &str) {
        let (kind, dir) = if id.starts_with("int-") {
            ("intent", "intents")
        } else {
            ("decision", "decisions")
        };
        self.put(
            &format!(".ktesio/{dir}/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"{title}\"\ncreated = \"2026-11-30\"\n{extra}+++\n\nWhy.\n"
            ),
        );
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
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-ztnfhj#ac1, int-ztnfhj#ac2: a title that marks an intent given up
/// is a `dropped` warning naming the mark; a title that only uses such a
/// word is not, and a dropped status tag makes it one warning, not two.
#[test]
fn check_warns_about_intents_their_title_marks_given_up() {
    let r = Repo::new("check-given-up-titles");
    let open = "tags = [\"status-open\"]\n";
    // Marked in the title, still active.
    r.record("int-a00001", "Story 8.4: Points — SUPERSEDED", open);
    r.record("int-a00002", "9.4 Refunds (superseded by 9.5)", open);
    r.record("int-a00003", "NOT PURSUED: loyalty tiers", "");
    // Near misses: the word is part of the title.
    r.record("int-a00004", "Cancel an order", open);
    r.record("int-a00005", "Sync (Deprecated API)", "");
    r.record("int-a00006", "Story 8.6: ORDER CANCELLED email", open);
    // Its status tag already says so: one warning.
    r.record(
        "int-a00007",
        "Story 7.1: Old export — DROPPED",
        "tags = [\"status-dropped\"]\n",
    );
    // History, or superseded: nothing to do.
    r.record(
        "int-a00008",
        "Story 6.1: Old import — SUPERSEDED",
        "tags = [\"history\"]\n",
    );
    r.record("int-a00009", "Story 5.1: Points — DROPPED", "");
    r.record(
        "dec-a00001",
        "Story 5.1 was dropped",
        "supersedes = [\"int-a00009\"]\ntags = [\"history\"]\n",
    );

    let v = r.json(&["check", "--json"]);
    assert_eq!(v["ok"], true, "a warning does not fail the check: {v}");
    let found: Vec<&Value> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "dropped")
        .collect();
    let mut ids: Vec<&str> = found.iter().map(|f| f["id"].as_str().unwrap()).collect();
    ids.sort();
    assert_eq!(
        ids,
        ["int-a00001", "int-a00002", "int-a00003", "int-a00007"],
        "{v}"
    );
    let msg = |id: &str| {
        found
            .iter()
            .find(|f| f["id"] == id)
            .map(|f| f["msg"].as_str().unwrap().to_string())
            .unwrap()
    };
    for (id, title, mark) in [
        ("int-a00001", "Story 8.4: Points — SUPERSEDED", "SUPERSEDED"),
        (
            "int-a00002",
            "9.4 Refunds (superseded by 9.5)",
            "superseded by 9.5",
        ),
        ("int-a00003", "NOT PURSUED: loyalty tiers", "NOT PURSUED"),
    ] {
        let m = msg(id);
        assert!(m.contains(id) && m.contains(title), "{m}");
        assert!(m.contains(&format!("marked {mark} in its title")), "{m}");
        assert!(m.contains("supersede it") && m.contains("history"), "{m}");
    }
    for f in &found {
        assert_eq!(f["severity"], "warn", "{f}");
    }
    assert!(msg("int-a00007").contains("at its source"), "{v}");
}
