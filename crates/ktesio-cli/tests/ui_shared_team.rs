//! Offline integration tests for Epic 7 (int-jqm6yp):
//! - ac1: `ktb ui` (`--json`, `--html`, `--html --file`) dashboard
//! - ac2: `[memory] shared = [...]` read-only cross-repo org memory
//! - ac3: `[team] auto_share = true` + cross-language/tier team routing priors

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct EnvDir {
    dir: PathBuf,
}

impl EnvDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktesio-epic7-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        let e = EnvDir { dir };
        e.git(&["init", "-q"]);
        e.git(&["config", "user.email", "t@example.com"]);
        e.git(&["config", "user.name", "T"]);
        e
    }

    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn write_at(&self, base: &Path, rel: &str, body: &str) {
        let p = base.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(p, body).unwrap();
    }

    fn write(&self, rel: &str, body: &str) {
        self.write_at(&self.root(), rel, body);
    }

    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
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

    fn ktb(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(self.root())
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        if !stdin.is_empty() {
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(stdin.as_bytes())
                .unwrap();
        }
        child.wait_with_output().unwrap()
    }

    fn json(&self, args: &[&str], stdin: &str) -> (i32, Value) {
        let o = self.ktb(args, stdin);
        let code = o.status.code().unwrap_or(-1);
        let text = String::from_utf8_lossy(&o.stdout);
        let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
            panic!(
                "ktb {args:?} (exit {code}) bad json: {e}\nout: {text}\nerr: {}",
                String::from_utf8_lossy(&o.stderr)
            )
        });
        (code, v)
    }
}

impl Drop for EnvDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-jqm6yp#ac1: `ktb ui` produces structured snapshot JSON and a
/// self-contained single-file HTML dashboard with zero external URLs showing
/// `[[status]]` kanban columns, decision lineage, open assumptions, drift,
/// and cost trends.
#[test]
fn ui_renders_json_and_self_contained_html_dashboard() {
    let e = EnvDir::new("ui");
    e.write(
        "ktesio.toml",
        r#"[index]
model = "off"

[[status]]
name = "backlog"
label = "Backlog"

[[status]]
name = "doing"
label = "In Flight"

[[status]]
name = "done"
label = "Shipped"
done = true
"#,
    );
    e.write(
        ".ktesio/intents/int-aaa111.md",
        "+++\nid = \"int-aaa111\"\nkind = \"intent\"\ntitle = \"Add search filter\"\ntags = [\"status-doing\"]\n+++\n\nFilter results.\n\nac1: filters by tag\n",
    );
    e.write(
        ".ktesio/decisions/dec-aaa111.md",
        "+++\nid = \"dec-aaa111\"\nkind = \"decision\"\ntitle = \"Use SQLite\"\ncreated = \"2026-12-01\"\n+++\n\nSingle file DB.\n",
    );
    e.write(
        ".ktesio/decisions/dec-bbb222.md",
        "+++\nid = \"dec-bbb222\"\nkind = \"decision\"\ntitle = \"Use SQLite WAL </script>\"\ncreated = \"2026-12-05\"\nsupersedes = [\"dec-aaa111\"]\n+++\n\nWAL mode.\n",
    );
    e.write(
        ".ktesio/assumptions/asm-ccc333.md",
        "+++\nid = \"asm-ccc333\"\nkind = \"assumption\"\ntitle = \"Single region only\"\nconfidence = 0.8\nleash = 3\n+++\n\nOne region for now.\n",
    );
    e.write("src/lib.rs", "pub fn search() {}\n");
    e.git(&["add", "-A"]);
    e.git(&["commit", "-qm", "init"]);

    // 1. JSON snapshot contains all 5 dashboard sections.
    let (code, snap) = e.json(&["ui", "--json"], "");
    assert_eq!(code, 0, "{snap}");
    let cols = snap["columns"].as_array().unwrap();
    assert_eq!(cols.len(), 3);
    assert_eq!(cols[1]["name"].as_str(), Some("doing"));
    assert_eq!(cols[1]["cards"][0]["id"].as_str(), Some("int-aaa111"));
    assert_eq!(cols[1]["cards"][0]["acs"].as_str(), Some("0/1"));

    let decs = snap["decisions"].as_array().unwrap();
    assert_eq!(decs.len(), 2);
    let old_dec = decs
        .iter()
        .find(|d| d["id"].as_str() == Some("dec-aaa111"))
        .unwrap();
    assert_eq!(old_dec["superseded"].as_bool(), Some(true));
    assert_eq!(old_dec["superseded_by"][0].as_str(), Some("dec-bbb222"));

    assert_eq!(snap["assumptions"][0]["id"].as_str(), Some("asm-ccc333"));
    assert!(snap["drift"]["ok"].is_boolean());
    assert!(snap["report"]["releases"].is_array());

    // 2. `--html --file PATH` writes self-contained HTML with zero external URLs
    //    and properly escaped `</script>`.
    let html_path = e.dir.join("dashboard.html");
    let out = e.ktb(&["ui", "--html", "--file", html_path.to_str().unwrap()], "");
    assert_eq!(
        out.status.code(),
        Some(0),
        "err: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = std::fs::read_to_string(&html_path).unwrap();
    assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
    assert!(html.contains("int-aaa111"));
    assert!(html.contains("asm-ccc333"));
    assert!(html.contains("dec-bbb222"));
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "HTML dashboard must be completely self-contained with zero external URLs"
    );
    assert!(
        !html.contains("Use SQLite WAL </script>"),
        "embedded JSON must escape </script>"
    );
}

/// int-jqm6yp#ac2: `[memory] shared = [...]` lets `recall`, `pack`, and
/// `check` read read-only shared org decisions, contracts, and lessons with
/// explicit `shared:<label>` provenance and zero writes into shared paths.
#[test]
fn shared_memory_is_read_only_with_provenance_across_recall_pack_and_check() {
    let e = EnvDir::new("shared");
    let org = e.dir.join("org-standards");
    e.write_at(
        &org,
        ".ktesio/decisions/dec-s11111.md",
        "+++\nid = \"dec-s11111\"\nkind = \"decision\"\ntitle = \"Org TLS minimum 1.3\"\nsubject = \"tls-policy\"\n+++\n\nAll org services require TLS 1.3.\n",
    );
    e.write_at(
        &org,
        ".ktesio/lessons/les-s22222.md",
        "+++\nid = \"les-s22222\"\nkind = \"lesson\"\ntitle = \"Never log bearer tokens\"\n+++\n\nRedact Authorization headers.\n",
    );
    // Shared intents must NOT be imported (only decisions, contracts, lessons).
    e.write_at(
        &org,
        ".ktesio/intents/int-s33333.md",
        "+++\nid = \"int-s33333\"\nkind = \"intent\"\ntitle = \"Private org roadmap\"\n+++\n\nNot shared.\n",
    );

    e.write(
        "ktesio.toml",
        &format!(
            "[index]\nmodel = \"off\"\n\n[memory]\nshared = [{:?}, \"./nonexistent-shared\"]\n",
            org.to_str().unwrap()
        ),
    );
    e.write(
        ".ktesio/decisions/dec-a11111.md",
        "+++\nid = \"dec-a11111\"\nkind = \"decision\"\ntitle = \"Allow TLS 1.2 locally\"\nsubject = \"tls-policy\"\nlinks = [\"touches:dec-s11111\"]\n+++\n\nLocal exception.\n",
    );
    e.write("src/tls.rs", "pub fn configure_tls() {}\n");
    e.git(&["add", "-A"]);
    e.git(&["commit", "-qm", "init"]);

    // 1. `recall` by ID and `--text` returns shared record with explicit provenance;
    //    shared intent is NOT exposed.
    let (rc1, r1) = e.json(&["recall", "dec-s11111", "--json"], "");
    assert_eq!(rc1, 0, "{r1}");
    assert_eq!(r1["records"][0]["id"].as_str(), Some("dec-s11111"));
    assert_eq!(
        r1["records"][0]["provenance"].as_str(),
        Some("shared:org-standards")
    );

    let (rc2, r2) = e.json(&["recall", "--text", "bearer tokens", "--json"], "");
    assert_eq!(rc2, 0, "{r2}");
    assert!(
        r2["records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"].as_str() == Some("les-s22222")
                && x["provenance"].as_str() == Some("shared:org-standards")),
        "{r2}"
    );

    let (rc3, r3) = e.json(&["recall", "int-s33333", "--json"], "");
    assert_eq!(rc3, 0, "{r3}");
    assert!(r3["records"].as_array().unwrap().is_empty(), "{r3}");
    assert_eq!(r3["missing"][0].as_str(), Some("int-s33333"));

    // 2. `pack` includes shared org records with `[shared:org-standards]` label.
    let (pc, pv) = e.json(&["pack", "configure TLS minimum", "--json"], "");
    assert_eq!(pc, 0, "{pv}");
    let pack_text = pv["pack"].as_str().unwrap();
    assert!(pack_text.contains("dec-s11111"), "{pack_text}");
    assert!(pack_text.contains("shared:org-standards"), "{pack_text}");

    // 3. `check` accepts links to shared IDs (no broken-link!), warns on
    //    cross-repo subject contradiction naming provenance, and warns on missing shared path.
    let (cc, cv) = e.json(&["check", "--all", "--json"], "");
    assert_eq!(cc, 0, "warnings only should exit 0: {cv}");
    let findings = cv["findings"].as_array().unwrap();
    assert!(
        !findings
            .iter()
            .any(|f| f["kind"].as_str() == Some("broken-link")),
        "link to shared record must not be broken-link: {cv}"
    );
    assert!(
        findings
            .iter()
            .any(|f| f["kind"].as_str() == Some("contradiction")
                && f["msg"]
                    .as_str()
                    .unwrap_or("")
                    .contains("shared:org-standards")),
        "expected cross-repo contradiction naming provenance: {cv}"
    );
    assert!(
        findings
            .iter()
            .any(|f| f["kind"].as_str() == Some("shared-missing")),
        "expected shared-missing warning: {cv}"
    );

    // 4. Strictly read-only: NO cache, lock, or extra files written inside `org`.
    assert!(!org.join(".ktesio/cache").exists());
    assert!(!org.join("ktesio.toml").exists());
}

/// int-jqm6yp#ac3: `[team] auto_share = true` automatically exports sanitized
/// per-member routing outcomes (with `lang`) and applies cross-language/tier
/// team priors to eliminate cold-start retries on fresh clones.
#[test]
fn team_auto_share_exports_and_applies_cross_language_tier_priors() {
    let e = EnvDir::new("team");
    e.write(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[team]\nauto_share = true\n",
    );
    e.write("src/lib.rs", "pub fn alpha() -> i32 { 1 }\n");
    // Teammate's committed sanitized file: fast fails on Rust (0/4), balanced passes (4/4)
    // across `code` tasks (NOT `refactor` — testing cold-start prior on a brand-new kind!).
    e.write(
        ".ktesio/learned/mbr-tm1111.toml",
        r#"member = "mbr-tm1111"

[[row]]
kind = "code"
lang = "rust"
tier = "fast"
n = 4
first = 0
tokens = 8000
usd = 0.04

[[row]]
kind = "code"
lang = "rust"
tier = "balanced"
n = 4
first = 4
tokens = 12000
usd = 0.12
"#,
    );
    e.git(&["add", "-A"]);
    e.git(&["commit", "-qm", "init"]);

    // 1. Plan a small Rust `refactor` task (0 direct `refactor` samples -> cold-start!).
    //    Without team prior, 1 tiny file would route to `fast`; with `[team] auto_share = true`
    //    and the Rust team prior, it routes straight to `balanced`!
    let plan_in = r#"{"intent":"","tasks":[{"goal":"rename helper function in src/lib.rs","files":["src/lib.rs"],"check":"true","kind":"refactor"}]}"#;
    let (pc, pv) = e.json(&["plan", "--json"], plan_in);
    assert_eq!(pc, 0, "{pv}");
    let task = &pv["tasks"][0];
    assert_eq!(
        task["tier"].as_str(),
        Some("balanced"),
        "cold-start task should use Rust team prior to skip failing fast tier: {pv}"
    );
    assert!(
        task["why"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap_or("").contains("team prior (rust)")),
        "expected team prior reason: {pv}"
    );

    // 2. Edit src/lib.rs and verify the task: `auto_share = true` automatically
    //    writes this clone's own `.ktesio/learned/mbr-*.toml` (distinct filename
    //    from teammate's `mbr-tm1111.toml` -> zero merge conflicts) with `lang = "rust"`.
    let tid = task["id"].as_str().unwrap();
    e.write("src/lib.rs", "pub fn alpha() -> i32 { 2 }\n");
    let (vc, vv) = e.json(&["verify", tid, "--json"], "");
    assert_eq!(vc, 0, "{vv}");

    let learned_dir = e.root().join(".ktesio/learned");
    let files: Vec<String> = std::fs::read_dir(&learned_dir)
        .unwrap()
        .flatten()
        .map(|d| d.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        files.len(),
        2,
        "expected teammate + own learned file: {files:?}"
    );
    let own = files.iter().find(|f| *f != "mbr-tm1111.toml").unwrap();
    let content = std::fs::read_to_string(learned_dir.join(own)).unwrap();
    assert!(content.contains("kind = \"refactor\""), "{content}");
    assert!(content.contains("lang = \"rust\""), "{content}");
    assert!(content.contains("tier = \"balanced\""), "{content}");
    assert!(
        !content.contains("rename helper"),
        "learned file must stay sanitized (no task prose): {content}"
    );
}
