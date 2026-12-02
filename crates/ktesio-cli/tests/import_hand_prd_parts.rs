//! End-to-end: a PRD part that intents recorded by hand already stand for
//! is not imported again, and new parts of a PRD whose record a hand
//! intent superseded hang from that intent.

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
        r.put(PRD, &prd());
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
    /// An intent with no `source`, as `ktb record` writes one.
    fn hand(&self, id: &str, title: &str, extra: &str) {
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"{title}\"\ncreated = \"2026-11-29\"\ntags = [\"bmad\"]\n{extra}+++\n\nPart of the ledger PRD.\n"
            ),
        );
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
    fn record(&self, id: &str) -> String {
        std::fs::read_to_string(self.root().join(format!(".ktesio/intents/{id}.md"))).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A PRD past one record: four requirements with eight rules each, a
/// section of NFRs and one of success metrics.
fn prd() -> String {
    let mut s = String::from("# PRD: Ledger\n\n## Features\n\n");
    let names = ["Record", "Close", "Export", "Audit"];
    for (k, name) in names.iter().enumerate() {
        let k = k + 1;
        s.push_str(&format!("#### FR-{k}: {name}\nThe user can {name}.\n"));
        for r in 1..=8 {
            s.push_str(&format!(
                "- Rule {k}.{r}: the ledger keeps every entry it was given in the order it came, names the user who gave it, and shows the rule number {r} beside it on screen\n"
            ));
        }
        s.push('\n');
    }
    s.push_str("## 5. Cross-Cutting NFRs\n\n- **NFR-1 Speed.** Listing returns in under a second.\n- **NFR-2 Parity.** Every FR behaves the same on each OS.\n\n");
    s.push_str(
        "## 7. Success Metrics\n\n- Nine in ten users close a ledger in their first week.\n",
    );
    s
}

/// `matched` as (part heading, intent id).
fn matched(out: &Value) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = out["matched"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| {
                    let s = m["story"].as_str().unwrap();
                    (
                        s.strip_prefix(&format!("{PRD}@")).unwrap_or(s).to_string(),
                        m["id"].as_str().unwrap().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The parts the reply lists, by title.
fn part_titles(out: &Value) -> Vec<String> {
    let mut v: Vec<String> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["source"].as_str().unwrap().contains(&format!("{PRD}@")))
        .map(|i| i["title"].as_str().unwrap().to_string())
        .collect();
    v.sort();
    v
}

/// int-b343qv#ac1, int-b343qv#ac2, int-b343qv#ac4: hand intents whose `ref`
/// names the PRD stand for the part their title's opening id, or kind of
/// section, names; the rest are imported as before.
#[test]
fn hand_intents_stand_for_prd_parts() {
    let r = Repo::new("import-hand-prd-parts");
    let to_prd = format!("ref = \"{PRD}\"\n");
    r.hand("int-hfr001", "Ledger — FR-1: Record", &to_prd);
    r.hand(
        "int-hnfr0a",
        "Ledger — Cross-cutting non-functional requirements (part 1 of 2)",
        &to_prd,
    );
    r.hand(
        "int-hnfr0b",
        "Ledger — Cross-cutting non-functional requirements (part 2 of 2)",
        &to_prd,
    );
    r.hand("int-hsm001", "Ledger — Success measures", &to_prd);
    // Near misses: another requirement that names FR-3, an NFR with an id
    // of its own, a title that names success but no measure, and FR-4
    // with a `ref` to another document.
    r.hand(
        "int-hfr012",
        "Ledger — FR-12: Archive (delivery of FR-3's export)",
        &to_prd,
    );
    r.hand("int-hnfr09", "Ledger — NFR-9: Success rate", &to_prd);
    r.hand("int-hrsk01", "Ledger — Risks to success", &to_prd);
    r.hand(
        "int-hfr004",
        "Ledger — FR-4: Audit",
        "ref = \"_bmad-output/planning-artifacts/other.md\"\n",
    );
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(
        matched(&dry),
        [
            ("5. Cross-Cutting NFRs", "int-hnfr0a"),
            ("5. Cross-Cutting NFRs", "int-hnfr0b"),
            ("7. Success Metrics", "int-hsm001"),
            ("FR-1: Record", "int-hfr001"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string())),
        "{dry}"
    );
    assert_eq!(
        part_titles(&dry),
        [
            "Ledger: FR-2: Close",
            "Ledger: FR-3: Export",
            "Ledger: FR-4: Audit"
        ],
        "{dry}"
    );
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    assert_eq!(matched(&out), matched(&dry));
    let doc = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| {
            i["source"]
                .as_str()
                .unwrap()
                .starts_with(&format!("{PRD}#"))
        })
        .unwrap();
    let rec = r.record(doc["id"].as_str().unwrap());
    for id in ["int-hfr001", "int-hnfr0a", "int-hnfr0b", "int-hsm001"] {
        assert!(rec.contains(&format!("depends_on:{id}")), "{rec}");
    }
    for id in ["int-hfr012", "int-hnfr09", "int-hrsk01", "int-hfr004"] {
        assert!(!rec.contains(id), "{rec}");
    }
    // int-b343qv#ac4: a part imported already stays, though a hand intent
    // for it is recorded later.
    r.hand("int-hfr002", "Ledger — FR-2: Close", &to_prd);
    let again = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(again["counts"].as_object().unwrap().len(), 1, "{again}");
    assert!(again["counts"]["intent:same"].as_u64().unwrap() > 0);
    assert!(
        !matched(&again).iter().any(|m| m.1 == "int-hfr002"),
        "{again}"
    );
}

/// int-b343qv#ac3: a PRD whose record a hand intent superseded gets its
/// new parts, and that intent is restated to depend on them, keeping what
/// it held.
#[test]
fn new_parts_hang_from_the_hand_parent() {
    let r = Repo::new("import-hand-prd-parent");
    let to_prd = format!("ref = \"{PRD}\"\n");
    // An earlier import's record of the PRD, kept whole.
    r.put(
        ".ktesio/intents/int-prd001.md",
        &format!(
            "+++\nid = \"int-prd001\"\nkind = \"intent\"\ntitle = \"Ledger\"\ncreated = \"2026-11-28\"\ntags = [\"bmad\"]\nsource = \"{PRD}#0000abcd\"\n+++\n\nThe user keeps a ledger.\n"
        ),
    );
    r.hand("int-g0a122", "Keep a ledger", "");
    r.hand("int-hfr001", "Ledger — FR-1: Record", &to_prd);
    r.hand("int-hfr002", "Ledger — FR-2: Close", &to_prd);
    r.hand(
        "int-hpar01",
        "Ledger",
        &format!(
            "links = [\"depends_on:int-hfr001\", \"depends_on:int-hfr002\", \"implements:int-g0a122\"]\nsupersedes = [\"int-prd001\"]\nsubject = \"ledger\"\n{to_prd}"
        ),
    );
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let changed: Vec<&Value> = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["state"] == "changed")
        .collect();
    assert_eq!(changed.len(), 1, "{dry}");
    assert_eq!(changed[0]["old"], "int-hpar01", "{dry}");
    let c = &changed[0]["changes"];
    assert_eq!(c["links_added"].as_array().unwrap().len(), 4, "{c}");
    assert!(c.get("links_removed").is_none(), "{c}");
    assert!(c.get("body").is_none() && c.get("title").is_none(), "{c}");
    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let head = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["state"] == "changed")
        .unwrap();
    let rec = r.record(head["id"].as_str().unwrap());
    assert!(rec.contains("supersedes = [\"int-hpar01\"]"), "{rec}");
    assert!(rec.contains(&format!("ref = \"{PRD}\"")), "{rec}");
    assert!(rec.contains("subject = \"ledger\""), "{rec}");
    assert!(!rec.contains("source = "), "{rec}");
    assert!(rec.contains("Part of the ledger PRD."), "{rec}");
    for l in [
        "depends_on:int-hfr001",
        "depends_on:int-hfr002",
        "implements:int-g0a122",
    ] {
        assert!(rec.contains(l), "{rec}");
    }
    let parts: Vec<&str> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["state"] == "new")
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(parts.len(), 4, "{out}");
    for id in parts {
        assert!(rec.contains(&format!("depends_on:{id}")), "{rec}");
    }
    let again = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    assert_eq!(again["counts"].as_object().unwrap().len(), 1, "{again}");
    assert!(again["counts"]["intent:same"].as_u64().unwrap() > 0);
}
