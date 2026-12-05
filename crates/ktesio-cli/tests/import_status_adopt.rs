//! End-to-end: a first BMAD import into a repo with no `[[status]]` takes
//! sprint-status.yaml's `Story Status` legend as the repo's statuses (#203).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

const IA: &str = "_bmad-output/implementation-artifacts";
const BASE: &str = "[index]\nmodel = \"off\"\n";

const TRACKER: &str = "# STATUS DEFINITIONS:\n# ==================\n# Epic Status:\n#   - backlog: Epic not yet started\n#   - in-progress: Epic actively being worked on\n#   - done: All stories in epic completed\n#\n# Story Status:\n#   - backlog: Story only exists in epic file\n#   - ready-for-dev: Story file created in stories folder\n#   - in-progress: Developer actively working on implementation\n#   - review: Ready for code review\n#   - done: Story completed\n#\n# Retrospective Status:\n#   - optional: Can be done\n\ndevelopment_status:\n  epic-1: in-progress\n  1-1-login: done\n  1-2-logout: review\n  1-3-audit: QA sign-off\n  epic-1-retrospective: optional\n";

impl Repo {
    fn new(name: &str, toml: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-imad-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", toml);
        r.put(&format!("{IA}/sprint-status.yaml"), TRACKER);
        for (f, t) in [
            ("1-1-login.md", "1.1: Login"),
            ("1-2-logout.md", "1.2: Logout"),
            ("1-3-audit.md", "1.3: Audit"),
        ] {
            r.put(
                &format!("{IA}/{f}"),
                &format!("# Story {t}\n\n## Acceptance Criteria\n\n1. It works.\n"),
            );
        }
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
    fn run(&self, extra: &[&str]) -> std::process::Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(["import", "--from", "bmad", "--json"])
            .args(extra)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .output()
            .unwrap()
    }
    fn import(&self, extra: &[&str]) -> Value {
        let o = self.run(extra);
        assert!(
            o.status.success(),
            "{extra:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The status tags of the live record imported from `file`.
    fn statuses_of(&self, file: &str) -> Vec<String> {
        for e in std::fs::read_dir(self.root().join(".ktesio/intents"))
            .unwrap()
            .flatten()
        {
            let t = std::fs::read_to_string(e.path()).unwrap();
            if t.contains(&format!("source = \"{IA}/{file}#")) {
                let tags = t.lines().find(|l| l.starts_with("tags = ")).unwrap_or("");
                return tags
                    .split('"')
                    .filter(|x| x.starts_with("status-"))
                    .map(str::to_string)
                    .collect();
            }
        }
        panic!("no record from {file}");
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-qn0s8w#ac11: the dry run proposes the legend's five statuses with
/// BMAD's flags and writes nothing.
#[test]
fn dry_run_proposes_the_legend_and_writes_nothing() {
    let r = Repo::new("dry", BASE);
    let out = r.import(&["--dry-run"]);
    let a = out["statuses"]["adopted"].as_array().unwrap();
    let got: Vec<(&str, bool, bool, bool)> = a
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap(),
                s["done"].as_bool().unwrap(),
                s["active"].as_bool().unwrap(),
                s["next"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("backlog", false, false, true),
            ("ready-for-dev", false, false, true),
            ("in-progress", false, true, true),
            ("review", false, false, false),
            ("done", true, false, true),
        ],
        "{out}"
    );
    assert_eq!(a[0]["description"], "Story only exists in epic file");
    assert!(out["statuses"].get("written").is_none(), "{out}");
    assert_eq!(r.toml(), BASE);
    assert!(
        !r.root().join(".ktesio/intents").exists() || {
            std::fs::read_dir(r.root().join(".ktesio/intents"))
                .unwrap()
                .next()
                .is_none()
        }
    );
}

/// int-qn0s8w#ac11: the real run appends the tables, leaves the rest of
/// ktesio.toml as it was, tags the records with those names, and lists a
/// word the legend lacks as unmatched.
#[test]
fn real_run_writes_the_statuses_and_tags_with_them() {
    let before = format!("{BASE}\n# mine, kept as written\n\n");
    let r = Repo::new("real", &before);
    let out = r.import(&[]);
    assert_eq!(out["statuses"]["written"], true, "{out}");
    let t = r.toml();
    assert!(t.starts_with(&before), "{t}");
    for n in ["backlog", "ready-for-dev", "in-progress", "review", "done"] {
        assert!(t.contains(&format!("name = \"{n}\"")), "{t}");
    }
    assert_eq!(t.matches("[[status]]").count(), 5, "{t}");
    assert!(t.contains("name = \"review\"\ndescription = \"Ready for code review\"\nnext = false"));
    assert_eq!(r.statuses_of("1-1-login.md"), ["status-done"], "{out}");
    assert_eq!(r.statuses_of("1-2-logout.md"), ["status-review"], "{out}");
    assert!(r.statuses_of("1-3-audit.md").is_empty());
    let un = out["statuses"]["unmatched"].as_array().unwrap();
    assert_eq!(un.len(), 1, "{out}");
    assert_eq!(un[0]["word"], "qa-sign-off");
    // The table now reads back: a second import adopts nothing more.
    let again = r.import(&[]);
    assert!(again["statuses"].get("adopted").is_none(), "{again}");
    assert_eq!(r.toml(), t);
}

/// int-qn0s8w#ac11: `--no-statuses` keeps the built-in four.
#[test]
fn no_statuses_keeps_the_built_in_four() {
    let r = Repo::new("no", BASE);
    let out = r.import(&["--no-statuses"]);
    assert!(out.get("statuses").is_none(), "{out}");
    assert_eq!(r.toml(), BASE);
    assert_eq!(r.statuses_of("1-1-login.md"), ["status-done"]);
    assert_eq!(r.statuses_of("1-2-logout.md"), ["status-in-progress"]);
}

/// int-qn0s8w#ac11: an existing `[[status]]` is matched against and never
/// rewritten.
#[test]
fn an_existing_table_is_not_rewritten() {
    let own = format!(
        "{BASE}[[status]]\nname = \"todo\"\naliases = [\"backlog\"]\n[[status]]\nname = \"shipped\"\ndone = true\naliases = [\"done\"]\n"
    );
    let r = Repo::new("own", &own);
    let out = r.import(&[]);
    assert!(out["statuses"].get("adopted").is_none(), "{out}");
    assert_eq!(r.toml(), own);
    assert_eq!(r.statuses_of("1-1-login.md"), ["status-shipped"], "{out}");
}

/// int-qn0s8w#ac11: a table that does not read is an error, not the
/// built-in four.
#[test]
fn a_broken_table_is_an_error() {
    let bad = format!("{BASE}[[status]]\nname = \"Not Valid!\"\n");
    let r = Repo::new("bad", &bad);
    for extra in [&["--dry-run"][..], &[]] {
        let o = r.run(extra);
        assert!(!o.status.success(), "{extra:?}");
        assert!(!String::from_utf8_lossy(&o.stderr).is_empty());
    }
    assert_eq!(r.toml(), bad);
}
