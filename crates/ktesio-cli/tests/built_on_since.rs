//! `built_on` bounds the adding-commit git walk with `--since=<created - 1 day>`
//! and falls back to the unbounded walk when empty (int-5npzcx#ac6).

#[cfg(unix)]
#[path = "support/exe.rs"]
mod exe;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-built-on-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for d in ["repo", "home", "shim"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        #[cfg(unix)]
        r.write_shim();
        r.git(&["init", "-q"], None);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.rs", "pub fn alpha() {}\n");
        r.git(&["add", "-A"], None);
        r.git(&["commit", "-qm", "init"], Some("2025-01-01T00:00:00Z"));
        r
    }

    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }

    #[cfg(unix)]
    fn log(&self) -> PathBuf {
        self.dir.join("git.log")
    }

    #[cfg(unix)]
    fn write_shim(&self) {
        let real = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("git"))
            .find(|p| p.is_file())
            .expect("git on PATH");
        let shim = self.dir.join("shim/git");
        exe::write_exe(
            &shim,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
                self.log().display(),
                real.display()
            ),
        );
    }

    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn git(&self, args: &[&str], date: Option<&str>) {
        let mut cmd = Command::new("git");
        cmd.args(["-c", "commit.gpgsign=false", "-c", "user.name=T"])
            .args(["-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-gitconfig"))
            .env("HOME", self.dir.join("home"));
        if let Some(d) = date {
            cmd.env("GIT_AUTHOR_DATE", d).env("GIT_COMMITTER_DATE", d);
        }
        let o = cmd.output().unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }

    fn record_supersedes(&self, old_id: &str, title: &str) -> (Value, Vec<String>) {
        use std::io::Write;
        #[cfg(unix)]
        let _ = fs::remove_file(self.log());
        let bin = env!("CARGO_BIN_EXE_ktb");
        let base_path = std::env::var("PATH").unwrap_or_default();
        #[cfg(unix)]
        let path = format!(
            "{}:{}:{base_path}",
            self.dir.join("shim").display(),
            Path::new(bin).parent().unwrap().display(),
        );
        #[cfg(not(unix))]
        let path = format!("{};{base_path}", Path::new(bin).parent().unwrap().display(),);
        let mut child = Command::new(bin)
            .args([
                "record",
                "decision",
                "--title",
                title,
                "--supersedes",
                old_id,
                "--json",
            ])
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-gitconfig"))
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"Replacement body.\n")
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "ktb record failed: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        #[cfg(unix)]
        let calls = fs::read_to_string(self.log())
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect();
        #[cfg(not(unix))]
        let calls = Vec::new();
        (v, calls)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn decision_md(id: &str, created: &str) -> String {
    format!(
        "+++\nid = \"{id}\"\nkind = \"decision\"\ntitle = \"Use alpha\"\n\
         created = \"{created}\"\npaths = [\"src/a.rs\"]\n+++\n\nKeep alpha.\n"
    )
}

/// int-5npzcx#ac6: a normal committed decision bounds the adding-commit walk
/// with `--since=<created - 1 day>` and does not run an unbounded fallback.
#[test]
fn built_on_bounds_adding_commit_walk_with_since() {
    let r = Repo::new("since");
    r.put(
        ".ktesio/decisions/dec-aaaaaa.md",
        &decision_md("dec-aaaaaa", "2026-12-10"),
    );
    r.git(&["add", "-A"], None);
    r.git(
        &["commit", "-qm", "add decision"],
        Some("2026-12-10T12:00:00Z"),
    );

    r.put("src/a.rs", "pub fn alpha() { /* v2 */ }\n");
    r.git(&["add", "-A"], None);
    r.git(
        &["commit", "-qm", "build on dec-aaaaaa"],
        Some("2026-12-11T12:00:00Z"),
    );

    r.put("src/a.rs", "pub fn alpha() { /* v3 */ }\n");
    r.git(&["add", "-A"], None);
    r.git(
        &["commit", "-qm", "unrelated tweak"],
        Some("2026-12-12T12:00:00Z"),
    );

    #[cfg_attr(not(unix), allow(unused_variables))]
    let (v, calls) = r.record_supersedes("dec-aaaaaa", "Use beta");
    let built = &v["built_on"][0];
    assert_eq!(built["id"], "dec-aaaaaa", "{v}");
    let commits = built["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 1, "{v}");
    assert_eq!(commits[0]["subject"], "build on dec-aaaaaa");
    assert_eq!(built["path_only"], 1, "{v}");

    #[cfg(unix)]
    {
        let add_walks: Vec<&String> = calls
            .iter()
            .filter(|c| c.contains("--diff-filter=A"))
            .collect();
        assert_eq!(
            add_walks.len(),
            1,
            "bounded walk finds adding commit without fallback: {add_walks:?}"
        );
        assert!(
            add_walks[0].contains("--since=2026-12-09T00:00:00Z"),
            "adding-commit walk passes --since=<created - 1 day>: {:?}",
            add_walks[0]
        );
    }
}

/// int-5npzcx#ac6: a decision committed before its `created` date falls back
/// to the unbounded walk and returns the same `built_on` commits.
#[test]
fn built_on_falls_back_when_adding_commit_predates_created() {
    let r = Repo::new("fallback");
    r.put(
        ".ktesio/decisions/dec-bbbbbb.md",
        &decision_md("dec-bbbbbb", "2026-12-10"),
    );
    r.git(&["add", "-A"], None);
    r.git(
        &["commit", "-qm", "backdated decision"],
        Some("2026-06-01T12:00:00Z"),
    );

    r.put("src/a.rs", "pub fn alpha() { /* june */ }\n");
    r.git(&["add", "-A"], None);
    r.git(
        &["commit", "-qm", "june work for dec-bbbbbb"],
        Some("2026-06-02T12:00:00Z"),
    );

    #[cfg_attr(not(unix), allow(unused_variables))]
    let (v, calls) = r.record_supersedes("dec-bbbbbb", "Use gamma");
    let built = &v["built_on"][0];
    assert_eq!(built["id"], "dec-bbbbbb", "{v}");
    let commits = built["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 1, "{v}");
    assert_eq!(commits[0]["subject"], "june work for dec-bbbbbb");

    #[cfg(unix)]
    {
        let add_walks: Vec<&String> = calls
            .iter()
            .filter(|c| c.contains("--diff-filter=A"))
            .collect();
        assert_eq!(
            add_walks.len(),
            2,
            "bounded walk misses, then unbounded fallback runs: {add_walks:?}"
        );
        assert!(
            add_walks[0].contains("--since=2026-12-09T00:00:00Z"),
            "{add_walks:?}"
        );
        assert!(!add_walks[1].contains("--since="), "{add_walks:?}");
    }
}

/// int-5npzcx#ac6: an uncommitted decision still filters commits by `created`.
#[test]
fn built_on_handles_uncommitted_decision() {
    let r = Repo::new("uncommitted");
    r.put("src/a.rs", "pub fn alpha() { /* early */ }\n");
    r.git(&["add", "-A"], None);
    r.git(
        &["commit", "-qm", "before created citing dec-cccccc"],
        Some("2026-12-01T12:00:00Z"),
    );

    r.put("src/a.rs", "pub fn alpha() { /* after */ }\n");
    r.git(&["add", "-A"], None);
    r.git(
        &["commit", "-qm", "after created citing dec-cccccc"],
        Some("2026-12-11T12:00:00Z"),
    );

    // Decision file exists in working tree only (uncommitted).
    r.put(
        ".ktesio/decisions/dec-cccccc.md",
        &decision_md("dec-cccccc", "2026-12-10"),
    );

    let (v, _calls) = r.record_supersedes("dec-cccccc", "Use delta");
    let built = &v["built_on"][0];
    assert_eq!(built["id"], "dec-cccccc", "{v}");
    let commits = built["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 1, "{v}");
    assert_eq!(commits[0]["subject"], "after created citing dec-cccccc");
}
