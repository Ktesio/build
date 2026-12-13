//! `ktb init` makes links and removes old files only inside the repo
//! (int-pndmxf): a cloned repo's `.claude` may be a link to anywhere.
#![cfg(unix)]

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
            std::env::temp_dir().join(format!("ktesio-initlink-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "outside"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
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
    fn outside(&self) -> PathBuf {
        self.dir.join("outside")
    }
    fn put(&self, abs: &Path, text: &str) {
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(abs, text).unwrap();
    }
    fn init(&self) -> Value {
        let (ok, v, err) = self.run_init();
        assert!(ok, "init: {err}");
        v
    }
    /// init's reply, whether or not it ended well.
    fn init_any(&self) -> Value {
        self.run_init().1
    }
    fn run_init(&self) -> (bool, Value, String) {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(["init", "--host", "claude", "--json"])
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(b"");
        let o = child.wait_with_output().unwrap();
        (
            o.status.success(),
            serde_json::from_slice(&o.stdout).unwrap_or(Value::Null),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Every path under `dir`, links as links, sorted.
fn tree(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            out.push(p.strip_prefix(dir).unwrap().display().to_string());
            if e.file_type().unwrap().is_dir() {
                todo.push(p);
            }
        }
    }
    out.sort();
    out
}

fn step<'a>(v: &'a Value, path: &str) -> &'a Value {
    v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["path"] == path)
        .unwrap_or_else(|| panic!("no step for {path}: {v}"))
}

/// int-pndmxf#ac1: with `.claude` a link to a folder outside the repo, init
/// links no skill there and removes none of the old `kb-*` files there.
#[test]
fn a_linked_out_claude_folder_gets_no_links_and_loses_no_files() {
    let r = Repo::new("out");
    let out = r.outside();
    r.put(
        &out.join("skills/kb-build/SKILL.md"),
        "---\nname: kb-build\n---\n",
    );
    r.put(&out.join("agents/kb-fast.md"), "---\nname: kb-fast\n---\n");
    std::os::unix::fs::symlink(&out, r.root().join(".claude")).unwrap();
    let before = tree(&out);

    let v = r.init();
    assert_eq!(tree(&out), before, "init changed a folder outside the repo");
    for path in [
        ".claude/skills/ktb-build",
        ".claude/skills/kb-build",
        ".claude/agents/kb-fast.md",
    ] {
        let s = step(&v, path);
        assert_eq!(s["state"], "skipped", "{s}");
        assert_eq!(s["note"], "`.claude` resolves outside the repo", "{s}");
    }
}

/// int-pndmxf#ac2: inside the repo init still links skills and removes an
/// old link, even one that points outside: only the link goes.
#[test]
fn links_inside_the_repo_are_made_and_old_ones_removed() {
    let r = Repo::new("in");
    let out = r.outside();
    r.put(&out.join("kb-build/SKILL.md"), "---\nname: kb-build\n---\n");
    std::fs::create_dir_all(r.root().join(".claude/skills")).unwrap();
    std::os::unix::fs::symlink(
        out.join("kb-build"),
        r.root().join(".claude/skills/kb-build"),
    )
    .unwrap();

    let v = r.init();
    assert_eq!(step(&v, ".claude/skills/kb-build")["state"], "removed");
    assert!(
        std::fs::symlink_metadata(r.root().join(".claude/skills/kb-build")).is_err(),
        "the old link is gone"
    );
    assert!(out.join("kb-build/SKILL.md").is_file(), "its target stays");
    assert_eq!(step(&v, ".claude/skills/ktb-build")["state"], "created");
    let link = std::fs::read_link(r.root().join(".claude/skills/ktb-build")).unwrap();
    assert_eq!(link, Path::new("../../.agents/skills/ktb-build"));
}

/// int-pndmxf#ac1: with `.ktesio` a link to a folder outside the repo,
/// init makes no folder there.
#[test]
fn a_linked_out_ktesio_folder_gets_no_cache_folder() {
    let r = Repo::new("dir");
    let out = r.outside();
    std::os::unix::fs::symlink(&out, r.root().join(".ktesio")).unwrap();
    let v = r.init_any();
    assert!(
        !out.join("cache").exists(),
        "init made a folder outside the repo"
    );
    let s = step(&v, ".ktesio/cache");
    assert_eq!(s["state"], "skipped", "{s}");
    assert_eq!(s["note"], "`.ktesio` resolves outside the repo", "{s}");
}
