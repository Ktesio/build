//! End-to-end: the edges of mapping a source status word to the repo's
//! `[[status]]` (int-qn0s8w#ac11), and a kept ktb move taking its state
//! from the `Moved:` line it wrote (int-qn0s8w#ac10).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str, toml: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-imed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", &format!("[index]\nmodel = \"off\"\n{toml}"));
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
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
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
            .arg("--json")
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
    fn import(&self, extra: &[&str]) -> Value {
        let mut a = vec!["import", "--from", "bmad", "--no-statuses"];
        a.extend(extra);
        self.json(&a)
    }
    /// The tags line of the live record whose source starts with `source`
    /// and whose file holds `needle`.
    fn tags(&self, source: &str, needle: &str) -> String {
        for e in std::fs::read_dir(self.root().join(".ktesio/intents"))
            .unwrap()
            .flatten()
        {
            let t = std::fs::read_to_string(e.path()).unwrap();
            if t.contains(&format!("source = \"{source}")) && t.contains(needle) {
                return t
                    .lines()
                    .find(|l| l.starts_with("tags = "))
                    .unwrap_or("")
                    .to_string();
            }
        }
        panic!("no record from {source} with {needle}");
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const IA: &str = "_bmad-output/implementation-artifacts";
const PA: &str = "_bmad-output/planning-artifacts";

fn story(status: &str, title: &str) -> String {
    format!("# Story {title}\n\nStatus: {status}\n\n## Acceptance Criteria\n\n1. It works.\n")
}

const DEFERRED: &str = "# Deferred work\n\n## Deferred from: review of 1-1\n\n- Rotate the session tokens on sign-in.\n- ~~Bound the body size.~~ CLOSED\n- SUPERSEDED by story 9-1: the export job.\n";

fn status(name: &str, flags: &str) -> String {
    format!("[[status]]\nname = \"{name}\"\n{flags}")
}

/// int-qn0s8w#ac11: a deferred-work entry carries ktb's own words; in a
/// repo with `[[status]]` they map to the first done, active or plain
/// status, none of them an unmatched word, and `dropped` stays history.
#[test]
fn deferred_entries_take_the_first_status_of_their_kind() {
    let toml = [
        status("backlog", ""),
        status("started", "active = true\n"),
        status("merged", "done = true\n"),
        status("done", "done = true\n"),
    ]
    .concat();
    let r = Repo::new("deferred", &toml);
    r.put(&format!("{IA}/deferred-work.md"), DEFERRED);
    let at = format!("{IA}/deferred-work.md@");
    let dry = r.import(&["--dry-run"]);
    assert!(dry.get("statuses").is_none(), "{dry}");
    let out = r.import(&[]);
    assert!(out.get("statuses").is_none(), "{out}");
    assert!(r.tags(&at, "Rotate").contains("\"status-backlog\""));
    assert!(r.tags(&at, "Bound").contains("\"status-merged\""));
    assert!(r.tags(&at, "export job").contains("\"status-dropped\""));
}

/// int-qn0s8w#ac11: with no status of a kind, the entry stays untagged and
/// nothing is listed as unmatched.
#[test]
fn deferred_entry_with_no_fitting_status_is_left_untagged() {
    let toml = [
        status("wip", "active = true\n"),
        status("shipped", "done = true\n"),
    ]
    .concat();
    let r = Repo::new("deferred-none", &toml);
    r.put(&format!("{IA}/deferred-work.md"), DEFERRED);
    let out = r.import(&[]);
    assert!(out.get("statuses").is_none(), "{out}");
    let at = format!("{IA}/deferred-work.md@");
    assert!(!r.tags(&at, "Rotate").contains("status-"));
    assert!(r.tags(&at, "Bound").contains("\"status-shipped\""));
}

fn qa_repo(name: &str) -> Repo {
    let toml = [
        status("backlog", ""),
        status("qa-review", "next = false\n"),
        status("done", "done = true\n"),
    ]
    .concat();
    Repo::new(name, &toml)
}

/// int-qn0s8w#ac11: an epic's key, and a tracker key with no file, read a
/// custom status by the rule the stories use.
#[test]
fn epic_and_file_less_keys_read_custom_statuses() {
    let r = qa_repo("keys");
    r.put(
        &format!("{PA}/epics.md"),
        "# Epics\n\n## Epic 1: Access\n\nSign in.\n\n### Story 1.1: Login\n\n**Given** a user **When** they sign in **Then** they are in\n",
    );
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  epic-1: qa-review\n  1-9-ghost: qa-review\n",
    );
    let out = r.import(&["--dry-run"]);
    let t = &out["tracker"];
    assert_eq!(t["matched"], 1, "{out}");
    assert_eq!(t["keys_without_file"], json!(["1-9-ghost"]), "{out}");
    assert!(out.get("statuses").is_none(), "{out}");
}

/// int-qn0s8w#ac11: a story merged while the tracker names a custom,
/// not-done status is listed as merged.
#[test]
fn merged_open_reads_custom_statuses() {
    let r = qa_repo("merged");
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: qa-review\n  1-2-logout: done\n",
    );
    for k in ["1-1-login", "1-2-logout"] {
        r.put(&format!("{IA}/{k}.md"), &story("", k));
    }
    r.git(&["add", "-A"]);
    r.git(&["commit", "-q", "-m", "chore: plan"]);
    for m in ["feat: login (1-1) (#12)", "feat: logout (1-2) (#13)"] {
        r.git(&["commit", "-q", "--allow-empty", "-m", m]);
    }
    let out = r.import(&["--dry-run"]);
    let keys: Vec<&str> = out["tracker"]["merged"]
        .as_array()
        .unwrap_or_else(|| panic!("{out}"))
        .iter()
        .map(|m| m["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["1-1-login"], "{out}");
}

fn words_repo(name: &str) -> Repo {
    let toml = [
        status("draft", ""),
        status("ready-for-dev", ""),
        status("done", "done = true\n"),
    ]
    .concat();
    Repo::new(name, &toml)
}

fn tag_of(r: &Repo, file: &str) -> String {
    r.tags(&format!("{IA}/{file}#"), "It works")
}

/// int-qn0s8w#ac11: leading symbols are stripped before the words are read
/// (`(draft)`, an emoji), and a value of symbols only is counted as
/// unmatched by its text.
#[test]
fn leading_symbols_are_stripped_and_symbol_only_values_counted() {
    let r = words_repo("symbols");
    for (f, s) in [
        ("1-1-a.md", "(draft)"),
        ("1-2-b.md", "✅ done"),
        ("1-3-c.md", "✅"),
        ("1-4-d.md", "🚧"),
    ] {
        r.put(&format!("{IA}/{f}"), &story(s, &f.replace(".md", "")));
    }
    let out = r.import(&[]);
    assert!(tag_of(&r, "1-1-a.md").contains("\"status-draft\""));
    assert!(tag_of(&r, "1-2-b.md").contains("\"status-done\""));
    assert!(!tag_of(&r, "1-3-c.md").contains("status-"));
    let words: Vec<&str> = out["statuses"]["unmatched"]
        .as_array()
        .unwrap_or_else(|| panic!("{out}"))
        .iter()
        .map(|u| u["word"].as_str().unwrap())
        .collect();
    assert_eq!(words, ["✅", "🚧"], "{out}");
}

/// int-qn0s8w#ac11: a shorter opening counts only before a separator:
/// `Done pending QA`, `Done?` and `done-ish` are not done, `Ready for Dev -
/// see #12` and `Done: shipped` are.
#[test]
fn a_shorter_opening_needs_a_separator() {
    let r = words_repo("prefix");
    for (f, s) in [
        ("1-1-a.md", "Done pending QA"),
        ("1-2-b.md", "Done?"),
        ("1-3-c.md", "done-ish"),
        ("1-4-d.md", "Ready for Dev - see #12"),
        ("1-5-e.md", "Done: shipped"),
        ("1-6-f.md", "Done (see #3)"),
    ] {
        r.put(&format!("{IA}/{f}"), &story(s, &f.replace(".md", "")));
    }
    let out = r.import(&[]);
    for f in ["1-1-a.md", "1-2-b.md", "1-3-c.md"] {
        assert!(!tag_of(&r, f).contains("status-"), "{f}");
    }
    assert!(tag_of(&r, "1-4-d.md").contains("\"status-ready-for-dev\""));
    assert!(tag_of(&r, "1-5-e.md").contains("\"status-done\""));
    assert!(tag_of(&r, "1-6-f.md").contains("\"status-done\""));
    let words: Vec<&str> = out["statuses"]["unmatched"]
        .as_array()
        .unwrap_or_else(|| panic!("{out}"))
        .iter()
        .map(|u| u["word"].as_str().unwrap())
        .collect();
    assert_eq!(words, ["done", "done-ish", "done-pending-qa"], "{out}");
}

/// int-qn0s8w#ac11: a repo whose every word matches has no `statuses`
/// report, and one with an unmatched word lists it, nothing else.
#[test]
fn the_statuses_report_is_absent_when_empty() {
    let r = words_repo("report");
    r.put(&format!("{IA}/1-1-a.md"), &story("done", "1-1-a"));
    let out = r.import(&[]);
    assert!(out.get("statuses").is_none(), "{out}");
    r.put(&format!("{IA}/1-2-b.md"), &story("QA sign-off", "1-2-b"));
    let out = r.import(&[]);
    let report = out["statuses"]
        .as_object()
        .unwrap_or_else(|| panic!("{out}"));
    assert_eq!(report["unmatched"][0]["word"], "qa-sign-off", "{out}");
    assert!(!report.contains_key("adopted") && !report.contains_key("notes"));
}

const MOVED: &str = "Moved: open -> in-progress on built (abc1234)";

/// int-qn0s8w#ac10: a kept move's state is the status its `Moved:` line
/// moved to, not the first of several status tags, and the line is written
/// again from its parse.
#[test]
fn a_kept_move_takes_its_state_from_the_moved_line() {
    let r = Repo::new("moved", "");
    let doc = format!("{IA}/1-1-login.md");
    r.put(&doc, &story("ready-for-dev", "1.1: Login"));
    let out = r.import(&[]);
    let id = out["items"][0]["id"].as_str().unwrap().to_string();
    let old = std::fs::read_to_string(r.root().join(format!(".ktesio/intents/{id}.md"))).unwrap();
    let t = old.lines().find(|l| l.starts_with("tags = ")).unwrap();
    let new = old
        .replace(&format!("id = \"{id}\""), "id = \"int-mvq9kz\"")
        .replace(
            t,
            &format!(
                "supersedes = [\"{id}\"]\n{}",
                t.replace(
                    "status-open",
                    "status-aaa\", \"status-in-progress\", \"moved-by-ktb"
                )
            ),
        )
        .replace("Status: ready-for-dev", "Status: in-progress");
    r.put(
        ".ktesio/intents/int-mvq9kz.md",
        &format!("{}\n{MOVED}   \n", new.trim_end()),
    );
    r.put(
        &doc,
        &format!(
            "{}2. A wrong password is refused.\n",
            story("ready-for-dev", "1.1: Login")
        ),
    );
    r.import(&[]);
    let live = r.tags(&format!("{doc}#"), "A wrong password");
    assert!(live.contains("moved-by-ktb"), "{live}");
    let all = std::fs::read_dir(r.root().join(".ktesio/intents"))
        .unwrap()
        .flatten()
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .find(|t| t.contains("A wrong password"))
        .unwrap();
    assert!(all.contains("Status: in-progress"), "{all}");
    assert!(all.ends_with(&format!("{MOVED}\n")), "{all:?}");
}
