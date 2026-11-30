//! End-to-end: an intent that is done counts as closed. `check` does not
//! call it dropped, and a re-import leaves a done or dropped deferred
//! entry as it is when the ledger marks it given up.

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
    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "records"]);
    }
    /// An intent with `source` (none when empty), `tags` and `body`.
    fn intent(&self, id: &str, title: &str, source: &str, tags: &[&str], body: &str) {
        let source = if source.is_empty() {
            String::new()
        } else {
            format!("source = \"{source}\"\n")
        };
        let tags: Vec<String> = tags.iter().map(|t| format!("\"{t}\"")).collect();
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"{title}\"\ncreated = \"2026-11-30\"\n{source}tags = [{}]\n+++\n\n{body}\n",
                tags.join(", ")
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
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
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

fn dropped(check: &Value) -> Vec<String> {
    let mut ids: Vec<String> = check["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "dropped")
        .map(|f| f["id"].as_str().unwrap().to_string())
        .collect();
    ids.sort();
    ids
}

/// int-w9a16t#ac1
#[test]
fn check_is_quiet_about_intents_that_are_done() {
    let r = Repo::new("check-done-closed");
    let deferred = ["bmad", "deferred", "status-open"];
    // Restated done by hand.
    r.intent(
        "int-c00001",
        "Deferred: SUPERSEDED 2026-10-07 by spec-9-2",
        "",
        &["bmad", "deferred", "status-done"],
        "Why.",
    );
    // Done by its cited check.
    r.intent(
        "int-c00002",
        "Deferred: HANDED TO HACR-12.6, for its AC2",
        "",
        &deferred,
        "ac1: rate limits hold",
    );
    // Open: still warned about.
    r.intent(
        "int-c00003",
        "Deferred: CHARTERED as HACR-14.8",
        "",
        &deferred,
        "Why.",
    );
    // One of two checks cited is not done.
    r.intent(
        "int-c00004",
        "Deferred: Tokens → MOVED to HACR-6.9's AC4",
        "",
        &deferred,
        "ac1: tokens rotate\nac2: old tokens fail",
    );
    // The tag rule: done by its cited check, or not.
    r.intent(
        "int-c00005",
        "Rate limits",
        "",
        &["bmad", "status-dropped"],
        "ac1: limits hold",
    );
    r.intent(
        "int-c00006",
        "Exports",
        "",
        &["bmad", "status-rejected"],
        "Why.",
    );
    r.put(
        "tests/cite.rs",
        "// int-c00002#ac1, int-c00004#ac1, int-c00005#ac1\n",
    );
    r.commit();
    let v = r.json(&["check", "--json"]);
    assert_eq!(
        dropped(&v),
        ["int-c00003", "int-c00004", "int-c00006"],
        "{v}"
    );
}

const PATH: &str = "_bmad-output/implementation-artifacts/deferred-work.md";

const LEDGER: &str = "# Deferred work

## Deferred from: review of 6-9 (2026-08-01)

- HANDED TO HACR-12.6, for its AC2: rate limits on sign-in.
- CHARTERED as HACR-14.8: the export job.
- SUPERSEDED 2026-10-07 by spec-9-2-sessions.
- Session tokens are not rotated → MOVED to HACR-6.9's AC4.
- RETIRED: the old audit job.
";

/// int-w9a16t#ac2
#[test]
fn import_leaves_a_closed_deferred_entry_as_it_is() {
    let r = Repo::new("import-done-closed");
    r.put(PATH, LEDGER);
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let entry = |start: &str| -> (String, String) {
        let it = dry["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"].as_str().unwrap().starts_with(start))
            .unwrap_or_else(|| panic!("{start}: {dry}"));
        let at = it["source"].as_str().unwrap().split('#').next().unwrap();
        (it["title"].as_str().unwrap().to_string(), at.to_string())
    };
    // What earlier versions left at each entry, before its mark was read.
    let heads = [
        ("int-d00001", "Deferred: HANDED", "status-done", "Why."),
        (
            "int-d00002",
            "Deferred: CHARTERED",
            "status-open",
            "ac1: export runs",
        ),
        (
            "int-d00003",
            "Deferred: SUPERSEDED",
            "status-dropped",
            "Why.",
        ),
        (
            "int-d00004",
            "Deferred: Session tokens",
            "status-open",
            "Why.",
        ),
        // Tagged dropped, but done by its cited check.
        (
            "int-d00005",
            "Deferred: RETIRED",
            "status-dropped",
            "ac1: audit job stops",
        ),
    ];
    let kept = || heads.iter().filter(|h| h.0 != "int-d00004");
    for (id, start, status, body) in heads {
        let (title, at) = entry(start);
        r.intent(
            id,
            &title,
            &format!("{at}#00000000"),
            &["bmad", "deferred", status],
            body,
        );
    }
    r.put("tests/cite.rs", "// int-d00002#ac1, int-d00005#ac1\n");
    r.commit();

    let state = |v: &Value, start: &str| -> (String, String) {
        let it = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == "intent" && i["title"].as_str().unwrap().starts_with(start))
            .unwrap_or_else(|| panic!("{start}: {v}"));
        (
            it["state"].as_str().unwrap().to_string(),
            it["id"].as_str().unwrap_or("").to_string(),
        )
    };
    let histories = |v: &Value| -> usize {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "decision")
            .count()
    };
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    for (id, start, _, _) in kept() {
        assert_eq!(state(&dry, start), ("same".into(), id.to_string()), "{dry}");
    }
    // The open one is still superseded by a dropped copy and its history;
    // the open one tagged dropped gets only the history record.
    assert_eq!(
        state(&dry, "Deferred: Session tokens").0,
        "changed",
        "{dry}"
    );
    assert_eq!(histories(&dry), 2, "{dry}");

    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(histories(&out), 2, "{out}");
    let text = |dir: &str| -> String {
        std::fs::read_dir(r.root().join(dir))
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (intents, decisions) = (text(".ktesio/intents"), text(".ktesio/decisions"));
    for (id, ..) in kept() {
        // Named only by its own file: no intent supersedes it.
        assert_eq!(intents.matches(id).count(), 1, "{id}: {intents}");
        assert_eq!(
            decisions.contains(id),
            *id == "int-d00003",
            "{id}: {decisions}"
        );
    }
    let (_, moved) = state(&out, "Deferred: Session tokens");
    assert!(decisions.contains(&moved), "{decisions}");
    assert!(
        r.read(&format!(".ktesio/intents/{moved}.md"))
            .contains("int-d00004")
    );
    r.commit();
    let check = r.json(&["check", "--json"]);
    let findings = check["findings"].as_array().unwrap();
    assert!(
        !findings
            .iter()
            .any(|f| f["kind"] == "dropped" || f["kind"] == "source-changed"),
        "{check}"
    );
    let again = r.json(&["import", "--from", "bmad", "--json"]);
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["state"] == "same"),
        "{again}"
    );
}
