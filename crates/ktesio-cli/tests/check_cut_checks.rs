//! End-to-end: `check` warns about a live intent an older import cut at
//! 20 checks, with a `(N more in path)` pointer for the rest.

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
    fn intent(&self, id: &str, title: &str, extra: &str, body: &str) {
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"{title}\"\ncreated = \"2026-11-27\"\n{extra}+++\n\n{body}"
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

/// An intent body as import wrote it before 0.0.5: 20 checks, then the
/// pointer to the rest.
fn cut(src: &str, more: usize) -> String {
    let mut b = String::from("Users sign in.\n\nAcceptance checks:\n");
    for n in 1..=20 {
        b.push_str(&format!("ac{n}: check {n}\n"));
    }
    b.push_str(&format!(
        "({more} more in {src})\n\nStatus: open\nFull text: {src}\n"
    ));
    b
}

/// int-gk52f9#ac1, int-gk52f9#ac2: a live intent imported from a document
/// whose body still points at it is a `cut-checks` warning that names it
/// and says a re-import restores the checks; one superseded or dropped, one
/// that only uses such words, or one import did not write, is not.
#[test]
fn check_warns_about_intents_cut_at_twenty_checks() {
    let r = Repo::new("check-cut-checks");
    let src = "_bmad-output/planning-artifacts/prd.md";
    let imported = format!("source = \"{src}#0a1b2c3d\"\ntags = [\"bmad\", \"status-open\"]\n");
    r.intent("int-c00001", "Sign in", &imported, &cut(src, 14));
    // Superseded by a later import that kept every check.
    r.intent("int-c00002", "Sign out", &imported, &cut(src, 3));
    r.intent(
        "int-c00003",
        "Sign out",
        "supersedes = [\"int-c00002\"]\n",
        "ac1: one\n",
    );
    // Near misses: the words in a check, or a pointer with no checks before it.
    r.intent(
        "int-c00004",
        "Notes",
        &imported,
        &format!("ac1: the list shows (2 more in {src})\nac2: two\n"),
    );
    r.intent(
        "int-c00005",
        "Plain",
        &imported,
        &format!("Text.\n(4 more in {src})\n"),
    );
    // A pointer at another document, or none at all: not from an import of
    // it, so a re-import cannot restore it.
    r.intent("int-c00006", "Menu", &imported, &cut("the menu", 2));
    r.intent("int-c00007", "Pasted", "", &cut(src, 2));
    // Dropped: the `dropped` finding says what to do.
    r.intent(
        "int-c00008",
        "Old flow",
        &format!("source = \"{src}#0a1b2c3d\"\ntags = [\"bmad\", \"status-superseded\"]\n"),
        &cut(src, 2),
    );

    let v = r.json(&["check", "--json"]);
    assert_eq!(v["ok"], true, "a warning does not fail the check: {v}");
    let found: Vec<&Value> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "cut-checks")
        .collect();
    assert_eq!(found.len(), 1, "{v}");
    let f = found[0];
    assert_eq!(f["id"], "int-c00001", "{v}");
    assert_eq!(f["severity"], "warn", "{v}");
    let m = f["msg"].as_str().unwrap();
    assert!(m.contains("int-c00001") && m.contains("Sign in"), "{m}");
    assert!(
        m.contains("first 20 checks; 14 more are in") && m.contains(src),
        "{m}"
    );
    assert!(m.contains("`ktb import --from bmad`"), "{m}");
}

/// int-gk52f9#ac1: importing the document again supersedes the cut record
/// with one that keeps every check, and the warning goes.
#[test]
fn a_reimport_restores_the_cut_checks() {
    let r = Repo::new("check-cut-reimport");
    let src = "_bmad-output/planning-artifacts/prd.md";
    let mut prd = String::from("# Sign in\n\nUsers sign in.\n\n## Acceptance criteria\n\n");
    for n in 1..=25 {
        prd.push_str(&format!("- The sign-in form meets rule {n}.\n"));
    }
    r.put(src, &prd);
    let dry = r.json(&["import", "--from", "bmad", "--dry-run", "--json"]);
    let item = dry["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "intent")
        .unwrap_or_else(|| panic!("{dry}"));
    let at = item["source"].as_str().unwrap().split('#').next().unwrap();
    // What an import before 0.0.5 wrote for it.
    r.intent(
        "int-c00010",
        item["title"].as_str().unwrap(),
        &format!("source = \"{at}#00000000\"\ntags = [\"bmad\", \"prd\"]\n"),
        &cut(src, 5),
    );
    let cut_found = |v: &Value| {
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "cut-checks")
    };
    assert!(cut_found(&r.json(&["check", "--json"])));

    let out = r.json(&["import", "--from", "bmad", "--json"]);
    let new = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "intent" && i["state"] == "changed")
        .unwrap_or_else(|| panic!("the cut record is not superseded: {out}"));
    let text = std::fs::read_to_string(r.root().join(format!(
        ".ktesio/intents/{}.md",
        new["id"].as_str().unwrap()
    )))
    .unwrap();
    assert!(
        text.contains("int-c00010") && text.contains("ac25:"),
        "{text}"
    );
    let v = r.json(&["check", "--json"]);
    assert!(!cut_found(&v), "{v}");
}
