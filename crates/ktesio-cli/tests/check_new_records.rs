//! End-to-end: a record whose `paths` cover a records folder is not made
//! `stale`, nor unconfirmed, by each new record written there (#196).

use std::path::PathBuf;
use std::process::{Command, Output};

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
        r.git(&["init", "-q"], None);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(".gitignore", ".ktesio/cache/\n");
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
    fn git(&self, args: &[&str], date: Option<&str>) {
        let mut c = Command::new("git");
        c.args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root());
        if let Some(d) = date {
            c.env("GIT_COMMITTER_DATE", d).env("GIT_AUTHOR_DATE", d);
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    /// Commit everything, on `date` (an ISO time) or now.
    fn commit(&self, msg: &str, date: Option<&str>) {
        self.git(&["add", "-A"], None);
        self.git(&["commit", "-qm", msg], date);
    }
    fn decision(&self, id: &str, created: &str, paths: &str) -> String {
        let rel = format!(".ktesio/decisions/{id}.md");
        self.put(
            &rel,
            &format!(
                "+++\nid = \"{id}\"\nkind = \"decision\"\ntitle = \"About {paths}\"\ncreated = \"{created}\"\npaths = [\"{paths}\"]\n+++\n\nIt holds.\n"
            ),
        );
        rel
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "{args:?}: {} {}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The `stale` findings of `check` with `args`, as (id, message).
    fn stale(&self, args: &[&str]) -> Vec<(String, String)> {
        let mut a = vec!["check", "--json"];
        a.extend(args);
        let mut v: Vec<(String, String)> = self.json(&a)["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "stale")
            .map(|f| {
                (
                    f["id"].as_str().unwrap().to_string(),
                    f["msg"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        v.sort();
        v
    }
    /// A records folder with one record, then a decision over that folder
    /// and one over `src/`, each committed on its own day.
    fn start(name: &str) -> (Repo, String) {
        let r = Repo::new(name);
        r.put("src/app.rs", "fn main() {}\n");
        let old = r.decision(OLD, "2026-01-01", "docs/");
        r.commit("start", Some("2026-01-01T12:00:00"));
        r.decision(WATCH, "2026-01-05", ".ktesio/decisions");
        r.decision(CODE, "2026-01-05", "src/");
        r.commit("watch", Some("2026-01-05T12:00:00"));
        assert!(r.stale(&["--all"]).is_empty());
        (r, old)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const OLD: &str = "dec-0rd3r1";
const WATCH: &str = "dec-watch1";
const CODE: &str = "dec-c0de11";

fn ids(v: &[(String, String)]) -> Vec<&str> {
    v.iter().map(|(id, _)| id.as_str()).collect()
}

/// int-dzytge#ac1, int-dzytge#ac2
#[test]
fn new_records_are_no_change_to_a_record_over_their_folder() {
    let (r, old) = Repo::start("new-records");

    // int-dzytge#ac1: a new record, not committed, then committed.
    r.decision("dec-new001", "2026-02-01", "docs/");
    assert!(r.stale(&[]).is_empty(), "{:?}", r.stale(&[]));
    assert!(r.stale(&["--all"]).is_empty());
    r.commit("a record", None);
    assert!(r.stale(&["--all"]).is_empty(), "{:?}", r.stale(&["--all"]));
    r.decision("dec-new002", "2026-02-02", "docs/");
    r.commit("another", None);
    assert!(r.stale(&["--all"]).is_empty());

    // int-dzytge#ac2: a new file in a code folder still counts.
    r.put("src/new.rs", "pub fn f() {}\n");
    assert_eq!(ids(&r.stale(&[])), [CODE]);

    // int-dzytge#ac2: an edit to a record that was there does too.
    let text = std::fs::read_to_string(r.root().join(&old)).unwrap();
    r.put(&old, &format!("{text}Edited by hand.\n"));
    let touched = r.stale(&[]);
    assert_eq!(ids(&touched), [CODE, WATCH]);
    assert!(touched[1].1.contains(&old), "{touched:?}");
    r.commit("edit", None);
    let all = r.stale(&["--all"]);
    assert_eq!(ids(&all), [CODE, WATCH]);
    assert!(
        all[1].1.contains(&old) && !all[1].1.contains("dec-new00"),
        "{all:?}"
    );
}

/// int-dzytge#ac3, int-dzytge#ac2
#[test]
fn a_confirmation_over_a_records_folder_outlasts_new_records() {
    let (r, old) = Repo::start("new-records-confirm");

    // int-dzytge#ac3: only new records under it: nothing to confirm.
    r.decision("dec-new001", "2026-02-01", "docs/");
    r.commit("a record", None);
    let o = r.run(&["check", "--confirm", WATCH]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("nothing under"));

    // Confirmed after an edit: the stamp holds the edited record only.
    let text = std::fs::read_to_string(r.root().join(&old)).unwrap();
    r.put(&old, &format!("{text}Edited by hand.\n"));
    r.commit("edit", None);
    assert_eq!(ids(&r.stale(&["--all"])), [WATCH]);
    let out = r.json(&["check", "--confirm", WATCH, "--json"]);
    assert_eq!(out["files"], serde_json::json!([old]), "{out}");
    r.commit("confirm", None);
    assert!(r.stale(&["--all"]).is_empty());

    // int-dzytge#ac3: the next records leave it confirmed.
    r.decision("dec-new002", "2026-02-02", "docs/");
    assert!(r.stale(&[]).is_empty());
    r.commit("another", None);
    assert!(r.stale(&["--all"]).is_empty(), "{:?}", r.stale(&["--all"]));

    // int-dzytge#ac2: deleting a record that was there counts.
    std::fs::remove_file(r.root().join(&old)).unwrap();
    assert_eq!(ids(&r.stale(&[])), [WATCH]);
}

/// int-dzytge#ac1, int-dzytge#ac2
#[test]
fn records_added_with_it_or_merged_later_are_new_and_deletions_count() {
    let r = Repo::new("new-records-merge");
    r.put("src/app.rs", "fn main() {}\n");
    let old = r.decision(OLD, "2026-01-01", "docs/");
    r.commit("start", Some("2026-01-01T12:00:00"));
    r.git(&["branch", "side"], None);

    // int-dzytge#ac1: written on the 5th, committed on the 7th with a
    // sibling: neither its own file nor the sibling is a change to it.
    r.decision(WATCH, "2026-01-05", ".ktesio/decisions");
    r.decision("dec-s1b2ng", "2026-01-05", "docs/");
    r.commit("watch", Some("2026-01-07T12:00:00"));
    assert!(r.stale(&["--all"]).is_empty(), "{:?}", r.stale(&["--all"]));

    // int-dzytge#ac1: a record from a branch cut before it, merged after.
    r.git(&["checkout", "-q", "side"], None);
    r.decision("dec-s1de22", "2026-01-08", "docs/");
    r.commit("side", Some("2026-01-08T12:00:00"));
    r.git(&["checkout", "-q", "-"], None);
    r.git(
        &["merge", "-q", "--no-ff", "-m", "merge side", "side"],
        Some("2026-01-09T12:00:00"),
    );
    assert!(r.stale(&["--all"]).is_empty(), "{:?}", r.stale(&["--all"]));

    // int-dzytge#ac2: a committed deletion of a record it had.
    r.git(&["rm", "-q", &old], None);
    r.commit("drop the old one", None);
    let all = r.stale(&["--all"]);
    assert_eq!(ids(&all), [WATCH]);
    assert!(
        all[0].1.contains(&old) && !all[0].1.contains("dec-s1"),
        "{all:?}"
    );
}
