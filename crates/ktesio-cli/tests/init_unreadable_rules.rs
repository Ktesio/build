//! End-to-end: `ktb init` refuses to rewrite a rules or MCP file it cannot
//! read, and `ktb doctor` calls it unreadable. Cites int-c0kkth.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// Not UTF-8: a Windows-1252 apostrophe.
const BAD: &[u8] = b"# R\x92\n";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        let o = Command::new("git")
            .args(["init", "-q"])
            .current_dir(r.root())
            .output()
            .unwrap();
        assert!(o.status.success());
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .output()
            .unwrap()
    }
    fn put(&self, rel: &str, bytes: &[u8]) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    fn bytes(&self, rel: &str) -> Vec<u8> {
        std::fs::read(self.root().join(rel)).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stderr),
        String::from_utf8_lossy(&o.stdout)
    )
}

/// The init run fails with exit 3, names `rel` and leaves its bytes alone.
fn refuses(r: &Repo, rel: &str, args: &[&str]) {
    let o = r.run(args);
    let out = text(&o);
    assert_eq!(o.status.code(), Some(3), "{args:?}: {out}");
    assert!(out.contains(rel), "{args:?}: {out}");
    assert!(out.contains("ktb init leaves it alone"), "{args:?}: {out}");
    assert_eq!(r.bytes(rel), BAD, "{args:?} changed {rel}");
}

/// int-c0kkth#ac1: AGENTS.md, CLAUDE.md, `.mcp.json`, `.agents/mcp.json`
/// and `.codex/config.toml` that are not UTF-8 stop the plan and the
/// apply (dry run included) with exit 3; each file keeps its bytes.
#[test]
fn init_leaves_a_file_it_cannot_read() {
    for (rel, host) in [
        ("AGENTS.md", "claude"),
        ("CLAUDE.md", "claude"),
        (".mcp.json", "claude"),
        (".agents/mcp.json", "zcode"),
        (".codex/config.toml", "codex"),
    ] {
        let r = Repo::new("init-unreadable");
        r.put(rel, BAD);
        refuses(&r, rel, &["init", "--yes", "--host", host, "--dry-run"]);
        refuses(&r, rel, &["init", "--yes", "--host", host]);
        refuses(&r, rel, &["init", "--yes", "--host", host, "--json"]);
    }
}

fn caps(v: &Value) -> Vec<&Value> {
    let mut all: Vec<&Value> = v["ktesio"].as_array().into_iter().flatten().collect();
    for h in v["hosts"].as_array().into_iter().flatten() {
        all.extend(h["caps"].as_array().into_iter().flatten());
    }
    all
}

fn row<'a>(v: &'a Value, name: &str) -> &'a Value {
    caps(v)
        .into_iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {name} row: {v}"))
}

/// The `name` row of `host` (a key such as `claude` or `codex`).
fn host_row<'a>(v: &'a Value, host: &str, name: &str) -> &'a Value {
    v["hosts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|h| {
            h["host"]
                .as_str()
                .is_some_and(|k| k.eq_ignore_ascii_case(host))
        })
        .flat_map(|h| h["caps"].as_array().into_iter().flatten())
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {host} {name} row: {v}"))
}

/// `row` says `rel` is unreadable, and its fallback is not a bare
/// `ktb init`, which would refuse the file.
fn says_unreadable(row: &Value, rel: &str) {
    let how = row["how"].as_str().unwrap();
    assert!(how.contains("unreadable") && how.contains(rel), "{row}");
    assert!(
        !row["fallback"]
            .as_str()
            .unwrap()
            .starts_with("run `ktb init`"),
        "{row}"
    );
}

fn doctor(r: &Repo) -> Value {
    let o = r.run(&["doctor", "--json"]);
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", text(&o)))
}

fn corrupt(root: &Path, rel: &str) {
    std::fs::write(root.join(rel), BAD).unwrap();
}

/// int-c0kkth#ac1: after a good init, doctor reports an AGENTS.md,
/// CLAUDE.md, `.mcp.json`, `.agents/mcp.json` or `.codex/config.toml` it
/// cannot read as unreadable, not as something `ktb init` would fix. With
/// the stamp behind, the installed files row names the file init would
/// stop on instead of sending the person to `ktb init`.
#[test]
fn doctor_names_an_unreadable_rules_file() {
    let r = Repo::new("doctor-unreadable");
    let o = r.run(&["init", "--yes", "--host", "claude,zcode,codex", "--json"]);
    assert!(o.status.success(), "{}", text(&o));
    let keep = |rel: &str| r.bytes(rel);
    let put_back = |rel: &str, b: &[u8]| std::fs::write(r.root().join(rel), b).unwrap();

    let agents = keep("AGENTS.md");
    corrupt(&r.root(), "AGENTS.md");
    let v = doctor(&r);
    let rules = row(&v, "rules");
    assert_eq!(rules["state"], "no", "{rules}");
    says_unreadable(rules, "AGENTS.md");
    // A stamp behind this ktb plans a rerun; that plan stops on AGENTS.md.
    std::fs::remove_file(r.root().join(".ktesio/installed")).unwrap();
    let v = doctor(&r);
    let inst = row(&v, "installed files");
    let how = inst["how"].as_str().unwrap();
    assert!(
        how.contains("would stop") && how.contains("AGENTS.md"),
        "{inst}"
    );
    assert!(
        !inst["fallback"]
            .as_str()
            .unwrap()
            .starts_with("run `ktb init`"),
        "{inst}"
    );
    put_back("AGENTS.md", &agents);

    let claude = keep("CLAUDE.md");
    corrupt(&r.root(), "CLAUDE.md");
    says_unreadable(row(&doctor(&r), "rules import"), "CLAUDE.md");
    put_back("CLAUDE.md", &claude);

    for (rel, host) in [
        (".mcp.json", "claude"),
        (".agents/mcp.json", "zcode"),
        (".codex/config.toml", "codex"),
    ] {
        let was = keep(rel);
        corrupt(&r.root(), rel);
        let v = doctor(&r);
        let mcp = host_row(&v, host, "mcp client");
        assert_eq!(mcp["state"], "no", "{mcp}");
        says_unreadable(mcp, rel);
        put_back(rel, &was);
    }
}
