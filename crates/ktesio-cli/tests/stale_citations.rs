//! End-to-end: `ktb check` names files that cite a superseded record id,
//! with the live id to cite instead (#199).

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
        r.git(&["init", "-q"]);
        r.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\nmax_file_kb = 1\n\n[check]\nkeep_citations = [\"kept/**\"]\n",
        );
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
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// A record of `kind` with extra front matter lines. Each body is its
    /// own, so a restatement here is a rewrite, not only another status.
    fn record(&self, kind: &str, id: &str, extra: &str) {
        self.put(
            &format!(".ktesio/{kind}s/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"Record {id}\"\ncreated = \"2026-01-05\"\n{extra}+++\n\nRecord {id} holds.\n"
            ),
        );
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
    /// The `stale-citation` findings of `check` with `args`, by file.
    fn citations(&self, args: &[&str]) -> Vec<Value> {
        let mut a = vec!["check", "--json"];
        a.extend(args);
        let o = self.run(&a);
        assert!(
            o.status.success(),
            "{a:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        let out: Value = serde_json::from_slice(&o.stdout).unwrap();
        let mut v: Vec<Value> = out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "stale-citation")
            .cloned()
            .collect();
        v.sort_by_key(|f| f["msg"].as_str().unwrap().to_string());
        v
    }
    /// A repo whose records restate an intent once and a decision twice,
    /// with files that cite them in every way the check reads or skips.
    fn start(name: &str) -> Repo {
        let r = Repo::new(name);
        r.record("intent", OLD, "");
        r.record("intent", NEW, &format!("supersedes = [\"{OLD}\"]\n"));
        r.record("decision", FIRST, "");
        r.record("decision", SECOND, &format!("supersedes = [\"{FIRST}\"]\n"));
        r.record("decision", HEAD, &format!("supersedes = [\"{SECOND}\"]\n"));
        r.record("decision", LIVE, "");
        // A record imported from one document, one written from another.
        r.record(
            "decision",
            "dec-z1y2x3",
            "source = \"docs/prd.md@FR-1#0123abcd\"\n",
        );
        r.record("decision", "dec-w9v8t7", "ref = \"docs/adr.md\"\n");
        r.put(
            "src/app.rs",
            &format!("// Story: {OLD}\nfn main() {{}}\n// per {FIRST} and {LIVE}\n"),
        );
        r.put("docs/notes.md", &format!("# Notes\n\nSee {OLD}.\n"));
        let cites = format!("Cites {OLD} and {FIRST}.\n");
        r.put("docs/prd.md", &format!("# PRD\n\n## FR-1\n\n{cites}"));
        r.put("docs/adr.md", &format!("# ADR\n\n{cites}"));
        r.put("docs/apply/2026-11-20-auth.md", &cites);
        r.put("CHANGELOG.md", &format!("## 0.1.0\n\n{cites}"));
        r.put(
            "docs/dated.md",
            &format!("---\ntitle: Dated\ndate: 2026-11-01\n---\n\n{cites}"),
        );
        r.put("kept/notes.md", &cites);
        // An image is never opened, whatever it holds.
        r.put("docs/logo.png", &cites);
        // Over `[index] max_file_kb`.
        r.put("docs/big.md", &format!("{cites}{}", "x".repeat(2048)));
        #[cfg(unix)]
        std::os::unix::fs::symlink("../docs/notes.md", r.root().join("src/notes.md")).unwrap();
        r.put("src/word.rs", &format!("// x{OLD} {OLD}9 {OLD}_ {OLD}-b\n"));
        let mut bin = b"\0\x01binary ".to_vec();
        bin.extend(cites.as_bytes());
        std::fs::write(r.root().join("src/blob.bin"), bin).unwrap();
        r.commit("start");
        r
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const OLD: &str = "int-a2b3c4";
const NEW: &str = "int-d5e6f7";
const FIRST: &str = "dec-g8h9j0";
const SECOND: &str = "dec-k1m2n3";
const HEAD: &str = "dec-p4q5r6";
const LIVE: &str = "dec-s7t8v9";

fn files(v: &[Value]) -> Vec<&str> {
    v.iter()
        .map(|f| f["msg"].as_str().unwrap().split([' ', ':']).next().unwrap())
        .collect()
}

/// int-mj0dnw#ac1, int-mj0dnw#ac3
#[test]
fn all_names_each_file_citing_a_superseded_record_and_its_head() {
    let r = Repo::start("citations-all");
    let found = r.citations(&["--all"]);
    // int-mj0dnw#ac3: sources, ref documents, dated files, changelogs,
    // kept paths, longer words, binaries and records give none.
    assert_eq!(files(&found), ["docs/notes.md", "src/app.rs"], "{found:?}");
    let app = &found[1];
    // int-mj0dnw#ac1: one warning per file, each id with its line and
    // the head at the end of its chain; a live id is not named.
    assert_eq!(app["severity"], "warn");
    assert_eq!(app["id"], OLD);
    let msg = app["msg"].as_str().unwrap();
    assert!(
        msg.starts_with(&format!("src/app.rs:1 cites {OLD}, now {NEW}; "))
            && msg.contains(&format!("; {FIRST} (line 3), now {HEAD}"))
            && !msg.contains(LIVE),
        "{msg}"
    );
    assert!(
        found[0]["msg"]
            .as_str()
            .unwrap()
            .starts_with(&format!("docs/notes.md:3 cites {OLD}, now {NEW}"))
    );
}

/// int-mj0dnw#ac2
#[test]
fn by_default_changed_files_and_ids_changed_records_supersede() {
    let r = Repo::start("citations-touched");
    assert!(r.citations(&[]).is_empty());

    // A changed file, and a new one: every superseded id they cite.
    r.put(
        "docs/notes.md",
        &format!("# Notes\n\nSee {OLD}.\nAnd {SECOND}.\n"),
    );
    r.put("docs/new.md", &format!("{FIRST}\n"));
    let found = r.citations(&[]);
    assert_eq!(files(&found), ["docs/new.md", "docs/notes.md"]);
    assert!(
        found[1]["msg"]
            .as_str()
            .unwrap()
            .contains(&format!("{SECOND} (line 4), now {HEAD}")),
        "{found:?}"
    );
    r.commit("notes");
    assert!(r.citations(&[]).is_empty());

    // A restatement not yet committed: every file citing what it replaced,
    // for that id only.
    r.record(
        "decision",
        "dec-w1x2y3",
        &format!("supersedes = [\"{LIVE}\"]\n"),
    );
    let found = r.citations(&[]);
    assert_eq!(files(&found), ["src/app.rs"], "{found:?}");
    let msg = found[0]["msg"].as_str().unwrap();
    assert!(
        msg.starts_with(&format!("src/app.rs:3 cites {LIVE}, now dec-w1x2y3;"))
            && !msg.contains(OLD),
        "{msg}"
    );
}

/// int-mj0dnw#ac4
#[test]
fn the_check_tool_schema_is_unchanged() {
    let tools = ktesio_mcp::tools();
    let check = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "check")
        .unwrap();
    let props: Vec<&String> = check["inputSchema"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(props, ["scope"]);
}
