//! `ktb init` and `ktb doctor` say when git ignores the records: nothing
//! else does, and they would never be committed.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-ignored-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        let o = r.env(Command::new("git").args(["init", "-q"])).output();
        assert!(o.unwrap().status.success());
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        std::fs::write(self.root().join(rel), text).unwrap();
    }
    /// The machine's own ignore rules stay out of it.
    fn env<'a>(&self, c: &'a mut Command) -> &'a mut Command {
        let ktb = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        let mut path = vec![ktb.to_path_buf()];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        c.current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::join_paths(path).unwrap())
            .stdin(Stdio::null())
    }
    fn run(&self, args: &[&str]) -> (Value, Output) {
        let o = self
            .env(
                Command::new(env!("CARGO_BIN_EXE_ktb"))
                    .args(args)
                    .arg("--json"),
            )
            .output()
            .unwrap();
        let v = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {o:?}"));
        (v, o)
    }
    /// What init hints about ignored records.
    fn init(&self) -> Option<String> {
        let (v, _) = self.run(&["init", "--host", "claude"]);
        let hints = v["hints"].as_array().cloned().unwrap_or_default();
        hints
            .iter()
            .filter_map(Value::as_str)
            .find(|h| h.contains("git ignores new records"))
            .map(String::from)
    }
    /// Doctor's row and its exit code.
    fn doctor(&self) -> (Option<Value>, Option<i32>) {
        let (v, o) = self.run(&["doctor"]);
        assert_eq!(v["ok"], o.status.success(), "{v}");
        let rows = v["ktesio"].as_array().unwrap();
        let row = rows.iter().find(|r| r["name"] == "records in git");
        (row.cloned(), o.status.code())
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-t3qgk5#ac12: with `.ktesio/` in .gitignore init says so before and
/// after it made the folder, and doctor is not ok; so with a wider rule.
#[test]
fn an_ignored_ktesio_folder_is_named() {
    let r = Repo::new("rule");
    for (text, rule, line) in [
        ("target/\n.ktesio/\n", "`.ktesio/`", "line 2 of .gitignore"),
        (".*\n!.gitignore\n", "`.*`", "line 1 of .gitignore"),
        ("*.md\n", "`*.md`", "line 1 of .gitignore"),
    ] {
        r.put(".gitignore", text);
        let hint = r.init().unwrap_or_else(|| panic!("no hint: {text:?}"));
        assert!(hint.contains(rule) && hint.contains(line), "{hint}");
        let (row, code) = r.doctor();
        let row = row.unwrap_or_else(|| panic!("no row: {text:?}"));
        assert_eq!(row["state"], "no", "{row}");
        let how = row["how"].as_str().unwrap();
        assert!(how.contains(rule) && how.contains(line), "{how}");
        assert_eq!(code, Some(3));
    }
}

/// int-t3qgk5#ac12: a later rule that lets the records in settles it, and
/// what ktb itself ignores, its cache, is no finding.
#[test]
fn records_git_takes_are_not_named() {
    let r = Repo::new("taken");
    for text in ["target/\n", ".*\n!.ktesio/\n"] {
        r.put(".gitignore", text);
        assert_eq!(r.init(), None, "{text:?}");
        assert_eq!(r.doctor(), (None, Some(0)), "{text:?}");
    }
}

/// int-t3qgk5#ac12: a rule in this clone's own exclude file may be meant:
/// it is said, and doctor stays ok.
#[test]
fn a_private_rule_is_said_and_passes() {
    let r = Repo::new("private");
    r.put(".git/info/exclude", ".ktesio/\n");
    assert!(r.init().is_some());
    let (row, code) = r.doctor();
    let row = row.expect("a row");
    assert_eq!(row["state"], "partial", "{row}");
    assert!(row["how"].as_str().unwrap().contains("info/exclude"));
    assert_eq!(code, Some(0));
}
