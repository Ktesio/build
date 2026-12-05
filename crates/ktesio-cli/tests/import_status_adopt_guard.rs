//! End-to-end: a status adoption never writes a `ktesio.toml` that will not
//! load, and says what it did (int-qn0s8w#ac11).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

const IA: &str = "_bmad-output/implementation-artifacts";
const BASE: &str = "[index]\nmodel = \"off\"\n";

fn tracker(legend: &[&str], rows: &str) -> String {
    let items: String = legend.iter().map(|n| format!("#   - {n}: x\n")).collect();
    format!(
        "# STATUS DEFINITIONS:\n# Story Status:\n{items}#\n# Retrospective Status:\n#   - optional: y\n\ndevelopment_status:\n{rows}"
    )
}

const ROWS: &str = "  epic-1: in-progress\n  1-1-login: done\n  epic-1-retrospective: optional\n";

impl Repo {
    fn new(name: &str, tracker: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-iguard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", BASE);
        r.put(&format!("{IA}/sprint-status.yaml"), tracker);
        r.put(
            &format!("{IA}/1-1-login.md"),
            "# Story 1.1: Login\n\n## Acceptance Criteria\n\n1. It works.\n",
        );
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
    fn toml(&self) -> String {
        std::fs::read_to_string(self.root().join("ktesio.toml")).unwrap()
    }
    fn ktb(&self, args: &[&str]) -> std::process::Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap()
    }
    fn import(&self, extra: &[&str]) -> Value {
        let mut a = vec!["import", "--from", "bmad", "--json"];
        a.extend_from_slice(extra);
        let o = self.ktb(&a);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// `ktb status` still loads the repo's `ktesio.toml`.
    fn loads(&self) {
        let o = self.ktb(&["status", "--json"]);
        assert!(
            o.status.success(),
            "status failed: {}\n{}",
            String::from_utf8_lossy(&o.stderr),
            self.toml()
        );
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn names(out: &Value) -> Vec<String> {
    out["statuses"]["adopted"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| s["name"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn notes(out: &Value) -> String {
    out["statuses"]["notes"].to_string()
}

/// int-qn0s8w#ac11: names the status model refuses are left out, listed in
/// the reply, and the table that is written still loads.
#[test]
fn refused_names_are_left_out_and_the_file_loads() {
    let r = Repo::new(
        "names",
        &tracker(
            &["backlog", "done-", "cancelled", "-x", "a--b", "done"],
            ROWS,
        ),
    );
    let out = r.import(&[]);
    assert_eq!(names(&out), ["backlog", "done"], "{out}");
    let left: Vec<&str> = out["statuses"]["left_out"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(left, ["done-", "cancelled", "-x", "a--b"], "{out}");
    assert!(!r.toml().contains("cancelled"), "{}", r.toml());
    r.loads();
}

/// int-qn0s8w#ac11: a legend of only refused names falls back to the five
/// and the file loads.
#[test]
fn a_legend_of_refused_names_keeps_the_five() {
    let r = Repo::new("allbad", &tracker(&["cancelled", "-x"], ROWS));
    let out = r.import(&[]);
    assert_eq!(
        names(&out),
        ["backlog", "ready-for-dev", "in-progress", "review", "done"],
        "{out}"
    );
    r.loads();
}

/// int-qn0s8w#ac11: more than 16 entries fall back to BMAD's five, said.
#[test]
fn twenty_entries_fall_back_to_the_five() {
    let many: Vec<String> = (0..19).map(|i| format!("s{i}")).collect();
    let mut legend: Vec<&str> = many.iter().map(String::as_str).collect();
    legend.push("done");
    let r = Repo::new("many", &tracker(&legend, ROWS));
    let out = r.import(&[]);
    assert_eq!(names(&out).len(), 5, "{out}");
    assert!(notes(&out).contains("more than 16"), "{out}");
    r.loads();
}

/// int-qn0s8w#ac11: a legend with no done status is adopted and says so.
#[test]
fn no_done_status_is_said() {
    let r = Repo::new("nodone", &tracker(&["todo", "doing", "shipped"], ROWS));
    let out = r.import(&[]);
    assert_eq!(names(&out), ["todo", "doing", "shipped"], "{out}");
    assert!(notes(&out).contains("done = true"), "{out}");
    r.loads();
}

/// int-qn0s8w#ac11: adoption adds `needs_ktb` and one line, in the dry run
/// too, where it says it would write.
#[test]
fn adoption_says_the_file_needs_this_ktb() {
    let v = env!("CARGO_PKG_VERSION");
    let r = Repo::new("needs", &tracker(&["backlog", "done"], ROWS));
    let dry = r.import(&["--dry-run"]);
    assert_eq!(dry["statuses"]["needs_ktb"], v, "{dry}");
    assert_eq!(r.toml(), BASE);
    let out = r.import(&[]);
    assert_eq!(out["statuses"]["needs_ktb"], v, "{out}");
    assert!(out["statuses"]["written"].as_bool().unwrap(), "{out}");
}

/// int-qn0s8w#ac11: nothing adopted, no `needs_ktb`; skipped adoption is
/// said for `--only` and for a repo with records already imported.
#[test]
fn a_skipped_adoption_is_said() {
    let r = Repo::new("only", &tracker(&["backlog", "done"], ROWS));
    let out = r.import(&["--only", IA]);
    assert!(out["statuses"].get("needs_ktb").is_none(), "{out}");
    assert!(notes(&out).contains("--only"), "{out}");
    assert_eq!(r.toml(), BASE);

    let r = Repo::new("again", &tracker(&["backlog", "done"], ROWS));
    r.import(&["--no-statuses"]);
    let out = r.import(&[]);
    assert!(notes(&out).contains("already imported"), "{out}");
    assert_eq!(r.toml(), BASE);
}

/// int-qn0s8w#ac11: a tracker with only epic and retrospective rows adopts
/// nothing.
#[test]
fn only_epic_rows_adopt_nothing() {
    let r = Repo::new(
        "epics",
        &tracker(
            &["backlog", "done"],
            "  epic-1: in-progress\n  epic-1-retrospective: optional\n",
        ),
    );
    let out = r.import(&["--dry-run"]);
    assert!(out["statuses"].is_null() || names(&out).is_empty(), "{out}");
}
