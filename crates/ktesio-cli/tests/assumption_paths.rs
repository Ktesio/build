//! End-to-end: an assumption `plan` writes watches the code its tasks
//! change, not the shared ledgers every slice appends to (changelogs,
//! release notes, `.ktesio/`, `[check] shared`), and `reject` writes its
//! decision with no paths (#227). Cites int-6hhjdz.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A committed repo with code, a changelog and a ledger; `extra` is
    /// added to `ktesio.toml`.
    fn new(name: &str, extra: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", &format!("[index]\nmodel = \"off\"\n{extra}"));
        r.put(".gitignore", ".ktesio/cache/\n");
        r.put("src/x.rs", "pub fn x() {}\n");
        r.put("CHANGELOG.md", "# Changelog\n");
        r.put("docs/deferred-work.md", "# Deferred\n");
        r.commit("start");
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
    fn append(&self, rel: &str, text: &str) {
        let old = std::fs::read_to_string(self.root().join(rel)).unwrap();
        self.put(rel, &format!("{old}{text}"));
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
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        c.wait_with_output().unwrap()
    }
    /// Run, require success, parse stdout as JSON.
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The assumption `plan` writes for one call over `tasks`: its id.
    fn assume(&self, tasks: Value) -> String {
        let p = self.ok(
            &["plan", "--json"],
            &json!({"tasks": tasks, "calls": [
                {"text": "Keep rows in arrival order", "confidence": 0.9,
                 "recommend": "Rows keep arrival order"}
            ]})
            .to_string(),
        );
        let id = p["calls"][0]["id"].as_str().unwrap_or_default();
        assert!(id.starts_with("asm-"), "the call is assumed: {p}");
        id.to_string()
    }
    /// The `paths` line of record `id`'s front matter, if it has one.
    fn paths(&self, dir: &str, id: &str) -> Option<String> {
        let text =
            std::fs::read_to_string(self.root().join(format!(".ktesio/{dir}/{id}.md"))).unwrap();
        text.lines()
            .find(|l| l.starts_with("paths = "))
            .map(str::to_string)
    }
    /// `check` findings about record `id`, as `kind: msg`.
    fn findings(&self, id: &str, all: bool) -> Vec<String> {
        let mut a = vec!["check", "--json"];
        if all {
            a.push("--all");
        }
        let o = self.run(&a, "");
        let out: Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
            panic!(
                "{a:?}: {}{}",
                String::from_utf8_lossy(&o.stderr),
                String::from_utf8_lossy(&o.stdout)
            )
        });
        out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["id"] == id || f["msg"].as_str().unwrap_or("").contains(id))
            .map(|f| format!("{}: {}", f["kind"], f["msg"]))
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-6hhjdz#ac1, int-6hhjdz#ac2: the assumption watches `src/x.rs`, not
/// the changelog or `.ktesio/`; a later changelog entry leaves it current,
/// and a change to its code still makes it `stale`.
#[test]
fn an_assumption_leaves_the_changelog_out() {
    let r = Repo::new("asm-paths-changelog", "");
    let asm = r.assume(json!([
        {"goal": "Add x", "files": ["src/x.rs", "CHANGELOG.md"]},
        {"goal": "Note it", "files": ["CHANGELOG.md", ".ktesio/intents"]}
    ]));
    assert_eq!(
        r.paths("assumptions", &asm).as_deref(),
        Some("paths = [\"src/x.rs\"]")
    );
    r.commit("slice");

    r.append("CHANGELOG.md", "- Another slice\n");
    assert_eq!(r.findings(&asm, false), Vec::<String>::new());
    r.commit("changelog");
    assert_eq!(r.findings(&asm, true), Vec::<String>::new());

    r.append("src/x.rs", "pub fn y() {}\n");
    let f = r.findings(&asm, false);
    assert!(
        f.len() == 1 && f[0].starts_with("\"stale\"") && f[0].contains("src/x.rs"),
        "{f:?}"
    );
}

/// int-6hhjdz#ac1, int-6hhjdz#ac2, int-6hhjdz#ac3: a ledger `[check]
/// shared` names is left out like a changelog.
#[test]
fn an_assumption_leaves_check_shared_out() {
    let r = Repo::new(
        "asm-paths-shared",
        "\n[check]\nshared = [\"docs/deferred-*.md\"]\n",
    );
    let asm = r.assume(json!([
        {"goal": "Add x", "files": ["src/x.rs", "docs/deferred-work.md"]}
    ]));
    assert_eq!(
        r.paths("assumptions", &asm).as_deref(),
        Some("paths = [\"src/x.rs\"]")
    );
    r.commit("slice");
    r.append("docs/deferred-work.md", "- Later\n");
    assert_eq!(r.findings(&asm, false), Vec::<String>::new());
    r.commit("ledger");
    assert_eq!(r.findings(&asm, true), Vec::<String>::new());
}

/// int-6hhjdz#ac1: tasks that touch only shared files give an assumption
/// no paths, and check finds nothing wrong with it.
#[test]
fn an_assumption_on_shared_files_alone_has_no_paths() {
    let r = Repo::new("asm-paths-none", "");
    let asm = r.assume(json!([
        {"goal": "Note it", "files": ["CHANGELOG.md", ".ktesio/intents"]}
    ]));
    assert_eq!(r.paths("assumptions", &asm), None);
    r.commit("slice");
    r.append("CHANGELOG.md", "- Another slice\n");
    r.commit("changelog");
    let f = r.findings(&asm, true);
    assert!(
        !f.iter().any(|x| x.starts_with("\"stale\"")
            || x.starts_with("\"gone\"")
            || x.starts_with("\"invalid\"")),
        "{f:?}"
    );
}

/// int-6hhjdz#ac4: the "Rejected:" decision has no paths, so the next
/// change to the assumption's code does not make it `stale`.
#[test]
fn reject_writes_a_decision_without_paths() {
    let r = Repo::new("asm-paths-reject", "");
    let asm = r.assume(json!([{"goal": "Add x", "files": ["src/x.rs"]}]));
    assert_eq!(
        r.paths("assumptions", &asm).as_deref(),
        Some("paths = [\"src/x.rs\"]")
    );
    r.commit("slice");
    let s = r.ok(&["reject", &asm, "--note", "Order is by id", "--json"], "");
    let dec = s["id"].as_str().unwrap().to_string();
    assert_eq!(r.paths("decisions", &dec), None);
    r.commit("reject");
    r.append("src/x.rs", "pub fn y() {}\n");
    assert_eq!(r.findings(&dec, false), Vec::<String>::new());
}
