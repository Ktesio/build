//! `status` tree signals leave out the paths of `[index] skip`
//! (int-0xqas5), while citations there still count.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-sigskip-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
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
    fn write(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    fn ktb(&self, args: &[&str]) -> Value {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut ch = Command::new(bin)
            .args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    Path::new(bin).parent().unwrap().display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = ch.stdin.take().unwrap().write_all(b"");
        let o = ch.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// Code with a marker and a skipped test in `src/`, `extern/` and
    /// `gen/`, and `[index] skip` set to `skip`.
    fn tree(&self, skip: &str) {
        let code = "// TODO: finish\nfn a() {}\n#[ignore]\nfn slow() {}\n";
        self.write("src/lib.rs", code);
        self.write("extern/dep/lib.rs", code);
        self.write("gen/out/api.rs", code);
        self.write("gen/out/notes.txt", "- [ ] nothing here\n");
        self.write("docs/plan.md", "- [ ] ship it\n");
        self.write("extern/dep/todo.md", "- [ ] theirs\n");
        self.commit("start");
        self.ktb(&["init", "--host", "claude"]);
        self.write(
            "ktesio.toml",
            &format!("[index]\nmodel = \"off\"\nskip = {skip}\n"),
        );
        self.commit("init");
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn signal(v: &Value, kind: &str) -> Value {
    v["left"]["signals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == kind)
        .cloned()
        .unwrap_or(Value::Null)
}

#[test]
fn skipped_paths_and_globs_give_no_signals() {
    // int-0xqas5#ac1: a folder and a glob, as the index reads them.
    let r = Repo::new("skip");
    r.tree(r#"["extern", "gen/**/*.rs"]"#);
    let st = r.ktb(&["status", "--left"]);
    let marker = signal(&st, "marker");
    assert_eq!(marker["n"], 1, "{st}");
    assert!(marker["top"].to_string().contains("src/lib.rs:1"), "{st}");
    assert_eq!(signal(&st, "skipped-test")["n"], 1, "{st}");
    // `extern/dep/todo.md` is under a skipped folder; `docs/plan.md` is not.
    let unchecked = signal(&st, "unchecked");
    assert_eq!(unchecked["n"], 1, "{st}");
    assert!(
        unchecked["top"].to_string().contains("docs/plan.md"),
        "{st}"
    );
    // With no intents, `next` counts the same signals.
    let why = r.ktb(&["status"])["next"]["why"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(
        why.contains("1 marker") && why.contains("1 skipped test"),
        "{why}"
    );
}

#[test]
fn without_skip_every_path_counts() {
    // int-0xqas5#ac1: the near miss, no `[index] skip`.
    let r = Repo::new("none");
    r.tree("[]");
    let st = r.ktb(&["status", "--left"]);
    assert_eq!(signal(&st, "marker")["n"], 3, "{st}");
    assert_eq!(signal(&st, "skipped-test")["n"], 3, "{st}");
    assert_eq!(signal(&st, "unchecked")["n"], 2, "{st}");
}

#[test]
fn a_citation_under_a_skipped_path_still_counts() {
    // int-0xqas5#ac2: only signals skip those paths.
    let r = Repo::new("cite");
    r.tree(r#"["extern"]"#);
    r.write(
        ".ktesio/intents/int-aaaaaa.md",
        "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Work A\"\ncreated = \"2026-12-01\"\n+++\n\nWhy.\nac1: it works\n",
    );
    r.write("extern/dep/tests.rs", "// int-aaaaaa#ac1\nfn t() {}\n");
    r.commit("Work A\n\nKtesio-Intent: int-aaaaaa");
    let st = r.ktb(&["status", "--left"]);
    let left = st["left"]["intents"].as_array().unwrap();
    assert!(
        left.iter().all(|i| i["id"] != "int-aaaaaa"),
        "int-aaaaaa is built and its check cited: {st}"
    );
}

#[test]
fn the_index_built_in_skips_do_not_apply_to_signals() {
    // int-0xqas5#ac1: only the listed paths are dropped; `vendor/` is one
    // of the index's own skips, and its marker still counts.
    let r = Repo::new("builtin");
    r.write("vendor/lib/a.rs", "// TODO: theirs\nfn a() {}\n");
    r.tree(r#"["extern", "gen/**/*.rs"]"#);
    let st = r.ktb(&["status", "--left"]);
    let marker = signal(&st, "marker");
    assert_eq!(marker["n"], 2, "{st}");
    assert!(
        marker["top"].to_string().contains("vendor/lib/a.rs:1"),
        "{st}"
    );
}

#[test]
fn the_docs_say_which_skips_apply() {
    // int-0xqas5#ac3
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/content/docs");
    let status = std::fs::read_to_string(docs.join("status.md")).unwrap();
    assert!(
        status.contains("listed in `[index] skip`") || status.contains("list in `[index] skip`"),
        "status.md"
    );
    assert!(status.contains("built-in skips"), "status.md");
    let config = std::fs::read_to_string(docs.join("configuration.md")).unwrap();
    assert!(
        config.contains("`status` does not count tree signals"),
        "configuration.md"
    );
}
