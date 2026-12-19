//! A record's glob can cover files the code index skips.

#[cfg(unix)]
#[path = "support/exe.rs"]
mod exe;

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("ktb-globs-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let r = Self(root);
        fs::create_dir(r.0.join("home")).unwrap();
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(".gitignore", ".ktesio/cache/\nignored/\n");
        r.git(&["init", "-q", "-b", "main"]);
        r.git(&["config", "user.name", "Test"]);
        r.git(&["config", "user.email", "test@example.com"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        r
    }

    fn put(&self, path: &str, data: impl AsRef<[u8]>) {
        let file = self.0.join("repo").join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
    }

    fn record(&self, id: &str, paths: &[&str]) {
        self.put(&format!(".ktesio/decisions/{id}.md"), format!(
            "+++\nid = \"{id}\"\nkind = \"decision\"\ntitle = \"Files\"\ncreated = \"2026-12-01\"\npaths = {paths:?}\n+++\n\nWhy.\n"
        ));
    }

    fn command(&self, bin: &str) -> Command {
        let mut c = Command::new(bin);
        c.current_dir(self.0.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.0.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("KTESIO_HOME", self.0.join("home/ktesio"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", std::env::var_os("PATH").unwrap())
            .stdin(Stdio::null());
        c
    }

    fn git(&self, args: &[&str]) {
        let out = self.command("git").args(args).output().unwrap();
        assert!(out.status.success(), "{out:?}");
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "start"]);
    }

    fn check(&self) -> Command {
        let mut c = self.command(env!("CARGO_BIN_EXE_ktb"));
        c.args(["check", "--json"]);
        c
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn gone(c: &mut Command) -> Vec<String> {
    let out = c.output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut ids: Vec<_> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "gone")
        .map(|f| f["id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

/// int-a5z24j#ac1
#[test]
fn tracked_files_have_to_match_and_still_be_on_disk() {
    let r = Repo::new("paths");
    r.put("docs/en/read me.md", "# Guide");
    r.put("assets/icon.png", b"\x89PNG\0");
    r.record("dec-aaaaaa", &["docs/**/*.md", "assets/*.png"]);
    r.record("dec-bbbbbb", &["docs/*.md", "assets/*.PNG", "missing/**"]);
    r.record("dec-cccccc", &["empty/**", "ignored/*.md", "local/*.md"]);
    r.commit();
    fs::create_dir(r.0.join("repo/empty")).unwrap();
    r.put("ignored/page.md", "ignored");
    r.put("local/page.md", "untracked");
    assert_eq!(
        gone(r.check().arg("--all")),
        [["dec-bbbbbb"; 3], ["dec-cccccc"; 3]].concat()
    );
    fs::remove_file(r.0.join("repo/local/page.md")).unwrap();
    r.put("docs/en/read me.md", "# Revised");
    assert!(gone(&mut r.check()).is_empty());
    fs::remove_file(r.0.join("repo/assets/icon.png")).unwrap();
    r.git(&["rm", "-qf", "docs/en/read me.md"]);
    assert_eq!(gone(&mut r.check()), ["dec-aaaaaa"; 2]);
}

/// int-a5z24j#ac1
#[cfg(unix)]
#[test]
fn a_symlinked_folder_cannot_hide_a_tracked_deletion() {
    let r = Repo::new("symlink");
    r.put("docs/guide.md", "# Guide");
    r.put("docs/en/page.md", "# Page");
    r.record("dec-aaaaaa", &["docs/*.md", "docs/en/*.md"]);
    r.commit();
    let docs = r.0.join("repo/docs");
    for target in [r.0.join("outside"), r.0.join("repo/other")] {
        fs::rename(&docs, &target).unwrap();
        std::os::unix::fs::symlink(&target, &docs).unwrap();
        assert_eq!(gone(r.check().arg("--all")), ["dec-aaaaaa"; 2]);
        fs::remove_file(&docs).unwrap();
        fs::rename(&target, &docs).unwrap();
    }
}

/// int-a5z24j#ac2
#[cfg(unix)]
#[test]
fn one_lazy_listing_and_no_answer_on_git_failure() {
    let r = Repo::new("listing");
    r.put("src/lib.rs", "fn f() {}");
    r.put("ignored/page.md", "ignored");
    r.record(
        "dec-aaaaaa",
        &["src/*.rs", "ignored/page.md", "missing.txt"],
    );
    r.commit();
    // Count only the tracked listing. Sync also asks for untracked files.
    exe::write_exe(
        r.0.join("git"),
        r#"#!/bin/sh
case "$*" in
    *" ls-files -z")
        echo listing >> "$HOME/calls"
        if test -n "$FAIL_LIST"; then
            echo 'fatal: cannot list tracked files' >&2
            exit 128
        fi ;;
esac
PATH=${PATH#*:} exec git "$@"
"#,
    );
    let mut c = r.check();
    c.arg("--all").env(
        "PATH",
        format!("{}:{}", r.0.display(), std::env::var("PATH").unwrap()),
    );
    assert_eq!(gone(&mut c), ["dec-aaaaaa"]);
    let calls = r.0.join("home/calls");
    assert!(!calls.exists());
    r.record("dec-bbbbbb", &["docs/*.md", "assets/**"]);
    r.record("dec-cccccc", &["other/**"]);
    assert_eq!(
        gone(&mut c),
        ["dec-aaaaaa", "dec-bbbbbb", "dec-bbbbbb", "dec-cccccc"]
    );
    assert_eq!(fs::read_to_string(calls).unwrap(), "listing\n");
    let out = c.env("FAIL_LIST", "1").output().unwrap();
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert!(
        format!("{out:?}").contains("cannot list tracked files"),
        "{out:?}"
    );
}

/// int-a5z24j#ac1, int-t3qgk5#ac14: on case-insensitive disks the old
/// spelling still opens, but it no longer matches the tracked path.
#[test]
fn unstaged_case_change_is_not_a_tracked_glob_match() {
    let r = Repo::new("rename");
    r.put("docs/start.md", "# Guide");
    r.record("dec-aaaaaa", &["docs/*.md"]);
    r.commit();
    assert!(gone(r.check().arg("--all")).is_empty());
    let dir = r.0.join("repo/docs");
    fs::rename(dir.join("start.md"), dir.join("start.MD")).unwrap();
    assert_eq!(gone(r.check().arg("--all")), ["dec-aaaaaa"]);
}
