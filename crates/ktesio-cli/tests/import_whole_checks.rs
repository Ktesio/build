//! End-to-end: import keeps a long acceptance check whole, moving a long
//! document's checks into more parts, and cuts only a check one record
//! could not hold.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const PRD: &str = "_bmad-output/planning-artifacts/prd.md";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio/intents")).unwrap();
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
        let o: Output = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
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
    /// The written files of the intents imported from the PRD.
    fn records(&self, out: &Value) -> Vec<String> {
        self.records_of(out, PRD)
    }
    /// The written files of the intents imported from `file`.
    fn records_of(&self, out: &Value, file: &str) -> Vec<String> {
        out["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|it| it["kind"] == "intent" && it["source"].as_str().unwrap().contains(file))
            .map(|it| {
                let id = it["id"].as_str().unwrap();
                std::fs::read_to_string(self.root().join(format!(".ktesio/intents/{id}.md")))
                    .unwrap()
            })
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Every `acN: text` line of `records`, as (`acN`, text).
fn checks(records: &[String]) -> Vec<(String, String)> {
    let mut v = Vec::new();
    for r in records {
        for l in r.lines() {
            if let Some((n, t)) = l.split_once(": ")
                && n.strip_prefix("ac")
                    .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
            {
                v.push((n.to_string(), t.to_string()));
            }
        }
    }
    v
}

/// A requirement's statement of about `n` bytes, told apart by `k`.
fn statement(k: usize, n: usize) -> String {
    let mut s = format!("Requirement {k} holds");
    let mut w = 0;
    while s.len() < n {
        s.push_str(&format!(" and clause {k}.{w} binds"));
        w += 1;
    }
    s.push('.');
    s
}

/// int-4sdtwe#ac1: checks of 450 to 900 bytes stay whole, a document past
/// one record moves them into parts, and no record passes 8 KB.
#[test]
fn long_checks_stay_whole() {
    let r = Repo::new("import-whole-checks");
    let mut prd = String::from("# PRD: Ledger\n\n## Features\n\n");
    for k in 1..=14 {
        prd.push_str(&format!(
            "#### FR-{k}: Rule {k}\n{}\n\n- {}\n\n",
            statement(k, 450),
            statement(100 + k, 900)
        ));
    }
    r.put(PRD, &prd);
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let recs = r.records(&out);
    assert!(recs.len() > 2, "split into parts: {out}");
    for rec in &recs {
        assert!(rec.len() < 8_192, "{} bytes", rec.len());
    }
    let cs = checks(&recs);
    assert_eq!(cs.len(), 28, "{cs:?}");
    for (_, t) in &cs {
        assert!(!t.contains("..."), "cut: {t}");
    }
    let texts: Vec<&str> = cs.iter().map(|c| c.1.as_str()).collect();
    assert!(
        texts.contains(&format!("FR-1: Rule 1 — {}", statement(1, 450)).as_str()),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with(&format!("FR-14: {}", statement(114, 900)))),
        "{texts:?}"
    );
    assert!(out.get("checks_cut").is_none(), "{out}");
}

/// int-4sdtwe#ac2: a check no record could hold is cut, names its line,
/// and the reply counts it.
#[test]
fn a_check_past_one_record_is_cut_and_counted() {
    let r = Repo::new("import-whole-checks-cut");
    r.put(
        PRD,
        &format!(
            "# PRD: Ledger\n\n## Features\n\n#### FR-1: Huge\n{}\n\n#### FR-2: Small\nThe user can close the ledger.\n",
            statement(1, 9_000)
        ),
    );
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(dry["checks_cut"], 1, "{dry}");
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(out["checks_cut"], 1, "{out}");
    let recs = r.records(&out);
    for rec in &recs {
        assert!(rec.len() < 8_192, "{} bytes", rec.len());
    }
    let cs = checks(&recs);
    let cut: Vec<_> = cs.iter().filter(|c| c.1.contains("... (line")).collect();
    assert_eq!(cut.len(), 1, "{cs:?}");
    assert!(cut[0].1.starts_with("FR-1: Huge — Requirement 1 holds"));
    assert!(cut[0].1.ends_with("... (line 5)"), "{}", cut[0].1);
    assert!(
        cs.iter()
            .any(|c| c.1 == "FR-2: Small — The user can close the ledger.")
    );
}

/// int-4sdtwe#ac3: a re-import over a record whose check an earlier
/// import cut gives the whole text that check's number.
#[test]
fn a_cut_check_keeps_its_number() {
    let r = Repo::new("import-whole-checks-renumber");
    let long = format!("FR-1: Rule 1 — {}", statement(1, 450));
    r.put(
        PRD,
        &format!(
            "# PRD: Ledger\n\n## Features\n\n#### FR-1: Rule 1\n{}\n\n#### FR-2: Close\nThe user can close the ledger.\n",
            statement(1, 450)
        ),
    );
    // As ktb 0.0.16 wrote it: cut at 240 bytes, with its line.
    r.put(
        ".ktesio/intents/int-2adprd.md",
        &format!(
            "+++\nid = \"int-2adprd\"\nkind = \"intent\"\ntitle = \"Ledger\"\ncreated = \"2026-11-30\"\ntags = [\"bmad\"]\nsource = \"{PRD}#0000abcd\"\n+++\n\nThe user keeps a ledger.\n\nAcceptance checks:\nac4: FR-2: Close — The user can close the ledger.\nac7: {}... (line 6)\n\nFull text: {PRD}\n",
            &long[..237]
        ),
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let it = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "intent")
        .unwrap();
    assert_eq!(it["state"], "changed", "{out}");
    assert_eq!(it["old"], "int-2adprd", "{out}");
    let cs = checks(&r.records(&out));
    assert_eq!(
        cs,
        [
            ("ac7".to_string(), long.clone()),
            (
                "ac4".to_string(),
                "FR-2: Close — The user can close the ledger.".to_string()
            ),
        ],
        "{out}"
    );
}

/// int-4sdtwe#ac1, int-4sdtwe#ac2: an epics-file story's checks of nearly
/// 4,000 bytes stay whole in parts under 8 KB; a check of 4,000 bytes is
/// whole and one of 4,001 is the one cut.
#[test]
fn story_checks_up_to_the_limit_stay_whole() {
    let r = Repo::new("import-whole-checks-story");
    let epics = "_bmad-output/planning-artifacts/epics.md";
    let item = |k: usize, n: usize| {
        let mut s = statement(k, n);
        s.truncate(n - 1);
        s.push('.');
        s
    };
    r.put(
        epics,
        &format!(
            "# Ledger - Epic Breakdown\n\n## Epic 1: Entries\n\n### Story 1.1: Record\n\nAs a user, I want to record entries.\n\n**Acceptance Criteria:**\n\n- {}\n- {}\n- {}\n- {}\n",
            item(1, 3_900),
            item(2, 3_900),
            item(3, 4_000),
            item(4, 4_001)
        ),
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(out["checks_cut"], 1, "{out}");
    let recs = r.records_of(&out, epics);
    for rec in &recs {
        assert!(rec.len() < 8_192, "{} bytes", rec.len());
    }
    let cs = checks(&recs);
    let texts: Vec<&str> = cs.iter().map(|c| c.1.as_str()).collect();
    for (k, n) in [(1, 3_900), (2, 3_900), (3, 4_000)] {
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with(&item(k, n)) && !t.contains("...")),
            "check {k}: {texts:?}"
        );
    }
    let cut: Vec<&&str> = texts.iter().filter(|t| t.contains("... (line")).collect();
    assert_eq!(cut.len(), 1, "{texts:?}");
    assert!(cut[0].starts_with("Requirement 4 holds"), "{}", cut[0]);
}
