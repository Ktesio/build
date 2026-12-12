//! End-to-end: a story state a person set by hand survives a re-import of
//! a document that still says what it said, and a new word in the
//! document wins again (#194).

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
    fn path(&self) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        )
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", self.path())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"));
        c
    }
    /// `ktb` at a terminal, through `script`: what the person sees.
    #[cfg(unix)]
    fn tty(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin)
                .chain(args.iter().copied())
                .map(|a| format!("'{a}'"))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        let mut child = c
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", self.path())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("TERM", "dumb")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // `script` ends when its input does: keep it open until ktb exits.
        let stdin = child.stdin.take();
        let o = child.wait_with_output().unwrap();
        drop(stdin);
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
    }
    fn json(&self, args: &[&str]) -> Value {
        let o = self.cmd(args).output().unwrap();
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
    /// `ktb record intent --supersedes id --state state`: the new id.
    fn restate(&self, id: &str, state: &str) -> String {
        let out = self.json(&[
            "record",
            "intent",
            "--supersedes",
            id,
            "--state",
            state,
            "--json",
        ]);
        out["id"].as_str().unwrap().to_string()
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

fn story(status: &str, title: &str, checks: &[&str]) -> String {
    let checks: String = checks
        .iter()
        .enumerate()
        .map(|(n, c)| format!("{}. {c}\n", n + 1))
        .collect();
    format!("# Story {title}\n\nStatus: {status}\n\n## Acceptance Criteria\n\n{checks}")
}

fn item<'a>(out: &'a Value, file: &str) -> &'a Value {
    out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| {
            i["source"]
                .as_str()
                .unwrap()
                .starts_with(&format!("{file}#"))
        })
        .unwrap_or_else(|| panic!("no item for {file}: {out}"))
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

/// A tracker that marks 1.1 done and 1.2 in progress, two story files that
/// still say otherwise, imported once.
fn imported(name: &str) -> (Repo, String) {
    let r = Repo::new(name);
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: done\n  1-2-logout: in-progress\n",
    );
    r.put(
        &format!("{IA}/1-1-login.md"),
        &story("ready-for-dev", "1.1: Login", &["A user signs in."]),
    );
    r.put(
        &format!("{IA}/1-2-logout.md"),
        &story("blocked", "1.2: Logout", &["A user signs out."]),
    );
    let out = r.import();
    let id = item(&out, &format!("{IA}/1-1-login.md"))["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(tags(&r.record(&id)).contains("status-open"));
    (r, id)
}

/// int-x4fk09#ac1, int-x4fk09#ac2, int-x4fk09#ac4, int-x4fk09#ac6
#[test]
fn a_state_set_by_hand_survives_a_reimport() {
    let (r, id) = imported("import-hand-state");
    let login = format!("{IA}/1-1-login.md");
    let hand = r.restate(&id, "done");
    let rec = r.record(&hand);
    assert!(tags(&rec).contains("status-done"), "{rec}");
    assert!(tags(&rec).contains("\"state-by-hand\""), "{rec}");

    // The file still says it is ready: the hand state stays and is named.
    let dry = r.dry();
    assert!(all_same(&dry), "{dry}");
    assert!(dry["state_drift"].is_null(), "{dry}");
    let conflicts = dry["tracker"]["conflicts"].as_array().unwrap();
    let c = conflicts
        .iter()
        .find(|c| c["file"] == login.as_str())
        .unwrap_or_else(|| panic!("{dry}"));
    assert_eq!(c["kept"], "hand", "{dry}");
    assert_eq!(c["hand"], "done", "{dry}");
    assert_eq!(c["ids"], serde_json::json!([hand]), "{dry}");
    assert_eq!(c["file_status"], "ready-for-dev", "{dry}");
    assert_eq!(c["tracker"], "done", "{dry}");
    // A file and tracker row that disagree with no hand state: the file's.
    let other = conflicts
        .iter()
        .find(|c| c["file"] == format!("{IA}/1-2-logout.md").as_str())
        .unwrap_or_else(|| panic!("{dry}"));
    assert_eq!(other["kept"], "file", "{dry}");
    assert!(other.get("hand").is_none(), "{dry}");
    #[cfg(unix)]
    {
        let text = r.tty(&["import", "--from", "bmad", "--no-statuses", "--dry-run"]);
        assert!(
            text.contains(&format!(
                "states set by hand kept (a new status in the file wins): {login} done ({hand}; file says ready-for-dev, tracker says done)"
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "status conflicts (the file's own status is imported; fix the stale one): {IA}/1-2-logout.md says blocked, tracker says in-progress\n"
            )),
            "{text}"
        );
    }

    // The file's text changes but not its status: the rewrite carries the
    // new check and keeps the hand state.
    r.put(
        &login,
        &story(
            "ready-for-dev",
            "1.1: Login",
            &["A user signs in.", "A wrong password is refused."],
        ),
    );
    let dry = r.dry();
    let it = item(&dry, &login);
    assert_eq!(it["state"], "changed", "{dry}");
    assert_eq!(it["old"], hand.as_str(), "{dry}");
    assert!(it["changes"].get("tags_removed").is_none(), "{dry}");
    let out = r.import();
    let new = item(&out, &login)["id"].as_str().unwrap().to_string();
    let rec = r.live(&login);
    assert!(rec.contains(&format!("id = \"{new}\"")), "{rec}");
    assert!(tags(&rec).contains("status-done"), "{rec}");
    assert!(!tags(&rec).contains("status-open"), "{rec}");
    assert!(tags(&rec).contains("\"state-by-hand\""), "{rec}");
    assert!(rec.contains("Status: done"), "{rec}");
    assert!(!rec.contains("Status: ready-for-dev"), "{rec}");
    assert!(rec.contains("A wrong password is refused."), "{rec}");
    let c = &out["tracker"]["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["file"] == login.as_str())
        .cloned()
        .unwrap();
    assert_eq!(c["ids"], serde_json::json!([new]), "{out}");

    // Nothing left to write.
    let again = r.dry();
    assert!(all_same(&again), "{again}");
    assert!(again["state_drift"].is_null(), "{again}");
}

/// int-x4fk09#ac3: a restatement written before the tag (the importer's
/// `source` kept, another status) is a state set by hand too.
#[test]
fn a_restatement_from_before_the_tag_is_kept_too() {
    let (r, id) = imported("import-hand-state-old");
    let login = format!("{IA}/1-1-login.md");
    let old = r.record(&id);
    let t = tags(&old).to_string();
    let restated = old
        .replace(&format!("id = \"{id}\""), "id = \"int-rest94\"")
        .replace(
            &t,
            &format!(
                "supersedes = [\"{id}\"]\n{}",
                t.replace("status-open", "status-done")
            ),
        )
        .replace("Status: ready-for-dev", "Status: done");
    assert!(!restated.contains("state-by-hand"));
    r.put(".ktesio/intents/int-rest94.md", &restated);
    let dry = r.dry();
    assert!(all_same(&dry), "{dry}");
    let c = dry["tracker"]["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["file"] == login.as_str())
        .cloned()
        .unwrap_or_else(|| panic!("{dry}"));
    assert_eq!(c["kept"], "hand", "{dry}");
    assert_eq!(c["ids"], serde_json::json!(["int-rest94"]), "{dry}");

    r.put(
        &login,
        &story(
            "ready-for-dev",
            "1.1: Login",
            &["A user signs in.", "A wrong password is refused."],
        ),
    );
    r.import();
    let rec = r.live(&login);
    assert!(tags(&rec).contains("status-done"), "{rec}");
    assert!(tags(&rec).contains("\"state-by-hand\""), "{rec}");
    assert!(all_same(&r.dry()));
}

/// int-x4fk09#ac5: a new status in the file after the hand restatement is
/// imported, and the mark goes; a file that comes to agree is not named.
#[test]
fn a_new_status_in_the_file_wins_again() {
    let (r, id) = imported("import-hand-state-new");
    let login = format!("{IA}/1-1-login.md");
    r.restate(&id, "done");
    // The file moves on to review: its new word is imported.
    r.put(
        &login,
        &story("review", "1.1: Login", &["A user signs in."]),
    );
    let dry = r.dry();
    let it = item(&dry, &login);
    assert_eq!(it["state"], "changed", "{dry}");
    assert_eq!(
        it["changes"]["tags_removed"],
        serde_json::json!(["state-by-hand", "status-done"]),
        "{dry}"
    );
    r.import();
    let rec = r.live(&login);
    assert!(tags(&rec).contains("status-in-progress"), "{rec}");
    assert!(!tags(&rec).contains("state-by-hand"), "{rec}");
    let dry = r.dry();
    assert!(all_same(&dry), "{dry}");
    assert!(
        !dry["tracker"]["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["kept"] == "hand"),
        "{dry}"
    );

    // A hand state the file later comes to give is no conflict.
    let (r, id) = imported("import-hand-state-agree");
    r.restate(&id, "done");
    r.put(&login, &story("done", "1.1: Login", &["A user signs in."]));
    let dry = r.dry();
    assert!(
        !dry["tracker"]["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["file"] == login.as_str()),
        "{dry}"
    );
    r.import();
    assert!(tags(&r.live(&login)).contains("status-done"));
    assert!(all_same(&r.dry()));
}

/// int-x4fk09#ac4: with no tracker, a kept hand state is named in
/// `state_drift` with `kept: "hand"`.
#[test]
fn with_no_tracker_a_kept_hand_state_is_state_drift() {
    let r = Repo::new("import-hand-state-untracked");
    let login = format!("{IA}/1-1-login.md");
    r.put(
        &login,
        &story("ready-for-dev", "1.1: Login", &["A user signs in."]),
    );
    let out = r.import();
    assert!(out.get("tracker").is_none(), "{out}");
    let id = item(&out, &login)["id"].as_str().unwrap().to_string();
    let hand = r.restate(&id, "done");
    let dry = r.dry();
    assert!(all_same(&dry), "{dry}");
    let d = &dry["state_drift"][0];
    assert_eq!(d["id"], hand.as_str(), "{dry}");
    assert_eq!(d["kept"], "hand", "{dry}");
    assert_eq!(d["record"], "status-done", "{dry}");
    assert_eq!(d["document"], "status-open", "{dry}");
    #[cfg(unix)]
    {
        let text = r.tty(&["import", "--from", "bmad", "--no-statuses", "--dry-run"]);
        assert!(
            text.contains(&format!(
                "state set by hand kept: {hand} is status-done but {login} says status-open"
            )),
            "{text}"
        );
    }
}

/// int-x4fk09#ac1: an intent written by hand (no `source`) restated with
/// `--state` gets no mark.
#[test]
fn a_hand_written_intent_gets_no_mark() {
    let r = Repo::new("import-hand-state-plain");
    let o = r
        .cmd(&["record", "intent", "--title", "Exports", "--json"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write;
            c.stdin
                .take()
                .unwrap()
                .write_all(b"ac1: a user exports a CSV.\n")?;
            c.wait_with_output()
        })
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let id: Value = serde_json::from_slice(&o.stdout).unwrap();
    let hand = r.restate(id["id"].as_str().unwrap(), "done");
    let rec = r.record(&hand);
    assert!(tags(&rec).contains("status-done"), "{rec}");
    assert!(!rec.contains("state-by-hand"), "{rec}");
}

/// int-x4fk09#ac2, int-x4fk09#ac5: a story whose file gives no state
/// keeps the hand state through a rewrite, unnamed; when the file then
/// gives a state, that word wins.
#[test]
fn a_file_that_gave_no_state_keeps_the_hand_state_until_it_gives_one() {
    let r = Repo::new("import-hand-state-none");
    let login = format!("{IA}/1-1-login.md");
    let plain = |checks: &str| format!("# Story 1.1: Login\n\n## Acceptance Criteria\n\n{checks}");
    r.put(&login, &plain("1. A user signs in.\n"));
    let out = r.import();
    let id = item(&out, &login)["id"].as_str().unwrap().to_string();
    assert!(
        !tags(&r.record(&id)).contains("status-"),
        "{}",
        r.record(&id)
    );
    r.restate(&id, "done");
    r.put(
        &login,
        &plain("1. A user signs in.\n2. A wrong password is refused.\n"),
    );
    let out = r.import();
    assert!(out["state_drift"].is_null(), "{out}");
    let rec = r.live(&login);
    assert!(tags(&rec).contains("status-done"), "{rec}");
    assert!(tags(&rec).contains("\"state-by-hand\""), "{rec}");
    assert!(rec.contains("A wrong password is refused."), "{rec}");
    assert!(all_same(&r.dry()));
    // The file now says it is in review: a new statement.
    r.put(
        &login,
        "# Story 1.1: Login\n\nStatus: review\n\n## Acceptance Criteria\n\n1. A user signs in.\n2. A wrong password is refused.\n",
    );
    r.import();
    let rec = r.live(&login);
    assert!(tags(&rec).contains("status-in-progress"), "{rec}");
    assert!(!tags(&rec).contains("state-by-hand"), "{rec}");
    assert!(all_same(&r.dry()));
}

/// int-x4fk09#ac5: with no word in the file, a new tracker row is the
/// document's new state and wins over the hand state.
#[test]
fn a_new_tracker_row_wins_when_the_file_has_no_word() {
    let r = Repo::new("import-hand-state-row");
    let login = format!("{IA}/1-1-login.md");
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: ready-for-dev\n",
    );
    r.put(
        &login,
        "# Story 1.1: Login\n\n## Acceptance Criteria\n\n1. A user signs in.\n",
    );
    let out = r.import();
    let id = item(&out, &login)["id"].as_str().unwrap().to_string();
    r.restate(&id, "done");
    let dry = r.dry();
    assert!(all_same(&dry), "{dry}");
    assert_eq!(dry["tracker"]["conflicts"][0]["kept"], "hand", "{dry}");
    assert_eq!(
        dry["tracker"]["conflicts"][0]["tracker"], "ready-for-dev",
        "{dry}"
    );
    r.put(
        &format!("{IA}/sprint-status.yaml"),
        "development_status:\n  1-1-login: review\n",
    );
    r.import();
    let rec = r.live(&login);
    assert!(tags(&rec).contains("status-in-progress"), "{rec}");
    assert!(!tags(&rec).contains("state-by-hand"), "{rec}");
    assert!(r.dry()["tracker"].get("conflicts").is_none());
}

/// int-x4fk09#ac2: `ktb check` reads a kept hand state as `import` does:
/// a document whose lines only moved gives no `source-changed`, and one
/// whose text changed does until the import.
#[test]
fn check_reads_a_kept_hand_state_as_import_does() {
    let (r, id) = imported("import-hand-state-check");
    let login = format!("{IA}/1-1-login.md");
    r.restate(&id, "done");
    // Lines added above the checks: only their `(line N)` moves.
    r.put(
        &login,
        "# Story 1.1: Login\n\n\n\nStatus: ready-for-dev\n\n## Acceptance Criteria\n\n1. A user signs in.\n",
    );
    let check = r.json(&["check", "--all", "--json"]);
    assert!(!check.to_string().contains("source-changed"), "{check}");
    assert!(all_same(&r.dry()));
    r.put(
        &login,
        &story(
            "ready-for-dev",
            "1.1: Login",
            &["A user signs in.", "A wrong password is refused."],
        ),
    );
    let check = r.json(&["check", "--all", "--json"]);
    assert!(check.to_string().contains("source-changed"), "{check}");
    r.import();
    let check = r.json(&["check", "--all", "--json"]);
    assert!(!check.to_string().contains("source-changed"), "{check}");
    assert!(tags(&r.live(&login)).contains("status-done"));
}

/// int-x4fk09#ac5: restating back to the file's state hands it back: the
/// next rewrite takes the file's word and drops the mark.
#[test]
fn restating_to_the_files_state_hands_it_back() {
    let (r, id) = imported("import-hand-state-back");
    let login = format!("{IA}/1-1-login.md");
    let done = r.restate(&id, "done");
    let open = r.restate(&done, "open");
    assert!(tags(&r.record(&open)).contains("status-open"));
    let dry = r.dry();
    assert!(all_same(&dry), "{dry}");
    // The file and tracker still disagree; the file's word is the record's.
    let c = dry["tracker"]["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["file"] == login.as_str())
        .cloned()
        .unwrap_or_else(|| panic!("{dry}"));
    assert_eq!(c["kept"], "file", "{dry}");
    r.put(
        &login,
        &story(
            "ready-for-dev",
            "1.1: Login",
            &["A user signs in.", "A wrong password is refused."],
        ),
    );
    r.import();
    let rec = r.live(&login);
    assert!(tags(&rec).contains("status-open"), "{rec}");
    assert!(!tags(&rec).contains("state-by-hand"), "{rec}");
    assert!(all_same(&r.dry()));
}
