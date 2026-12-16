//! Nothing under `.ktesio` is written through a link that leads out of the
//! repo, and a file people keep there is replaced whole.

#![cfg(unix)]

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::Value;

const DEC: &str = "dec-aaaaaa";
const INT: &str = "int-aaaaaa";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// One source, a decision on it and an intent, committed.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-safewrite-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "outside"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(".ktesio/.gitignore", "cache/\n");
        r.put("src/a.rs", "pub fn alpha() {}\n");
        for (kind, id) in [("decision", DEC), ("intent", INT)] {
            r.put(
                &format!(".ktesio/{kind}s/{id}.md"),
                &format!("+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"Alpha {kind}\"\ncreated = \"2026-01-01\"\npaths = [\"src/a.rs\"]\n+++\n\nKeep it.\n"),
            );
        }
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn out(&self) -> PathBuf {
        self.dir.join("outside")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    /// Put a link to `to` in place of `rel`.
    fn link(&self, rel: &str, to: &Path) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let _ = std::fs::remove_file(&p);
        // A folder there is moved aside.
        let _ = std::fs::rename(&p, self.dir.join(rel.replace('/', "-")));
        symlink(to, p).unwrap();
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn run_in(&self, cwd: &Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .current_dir(cwd)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let o = self.run_in(&self.root(), args);
        assert!(o.status.success(), "{args:?}: {o:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// Exit 3, the link named, and nothing in the folder outside.
    fn refused(&self, args: &[&str], link: &str) {
        let o = self.run_in(&self.root(), args);
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(3), "{args:?}: {o:?}");
        assert!(
            err.contains(&format!("{link} is a link")),
            "{args:?}: {err}"
        );
        self.nothing_outside();
    }
    fn nothing_outside(&self) {
        let left: Vec<_> = std::fs::read_dir(self.out())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(left.is_empty(), "outside: {left:?}");
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const RECORD: &[&str] = &["record", "intent", "--title", "Beta is planned"];

/// int-t3qgk5#ac9: a folder of records, of shared outcomes or of
/// confirmations that a link takes out of the repo gets no file.
#[test]
fn no_file_is_written_through_a_link_out_of_the_repo() {
    let r = Repo::new("out");
    r.link(".ktesio/intents", &r.out());
    r.refused(RECORD, ".ktesio/intents");
    r.link(".ktesio/learned", &r.out());
    r.refused(&["share"], ".ktesio/learned");
    r.put("src/a.rs", "pub fn alpha() { changed() }\n");
    r.link(".ktesio/confirmed", &r.out());
    r.refused(&["check", "--confirm", DEC], ".ktesio/confirmed");
    // A link to nothing would be made at its target.
    r.link(".ktesio/intents", &r.out().join("not-there"));
    r.refused(RECORD, ".ktesio/intents");
}

/// int-t3qgk5#ac9: the same with `.ktesio` itself a link out, and with the
/// cache one: not what `status` keeps there, nor the lock of a status move.
#[test]
fn a_ktesio_folder_out_of_the_repo_is_not_written() {
    let r = Repo::new("whole");
    r.link(".ktesio/cache", &r.out());
    // The scan of the sources finds a check to keep.
    r.put("src/a.rs", &format!("// {INT}#ac1\npub fn alpha() {{}}\n"));
    r.git(&["commit", "-qam", "cite"]);
    r.ok(&["status"]);
    r.nothing_outside();
    let done = ["record", "intent", "--supersedes", INT, "--state", "done"];
    r.refused(&done, ".ktesio/cache");
    r.link(".ktesio", &r.out());
    r.refused(RECORD, ".ktesio");
    r.ok(&["status"]);
    r.nothing_outside();
}

/// int-t3qgk5#ac9: an import stops before its first record, and a cleanup
/// before it removes anything.
#[test]
fn import_writes_nothing_through_a_link_out_of_the_repo() {
    let r = Repo::new("import");
    r.put(
        "_bmad-output/planning-artifacts/prd.md",
        "# PRD: Shop\n\n## Functional Requirements\n\n- A cart holds items.\n",
    );
    r.put("_bmad/core/tasks/help.md", "BMAD's help.\n");
    r.link(".ktesio/intents", &r.out());
    r.refused(&["import", "--from", "bmad"], ".ktesio/intents");

    let r = Repo::new("cleanup");
    r.put(
        "_bmad-output/planning-artifacts/prd.md",
        "# PRD: Shop\n\n## Functional Requirements\n\n- A cart holds items.\n",
    );
    r.put("_bmad/core/tasks/help.md", "BMAD's help.\n");
    let rules = "Mine.\n\n<!-- bmad:context -->\nUse BMAD.\n<!-- /bmad:context -->\n";
    let mine = r.dir.join("my-rules.md");
    std::fs::write(&mine, rules).unwrap();
    r.link("AGENTS.md", &mine);
    r.refused(&["import", "--from", "bmad", "--cleanup"], "AGENTS.md");
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), rules);
    assert!(r.root().join("_bmad/core/tasks/help.md").exists());
}

/// int-t3qgk5#ac9: ktb's own files in the cache never land on a file of
/// the user's that a link in a clone names, and the old logs it drops are
/// its own.
#[test]
fn cache_files_stay_in_the_repo() {
    let r = Repo::new("cache");
    r.ok(&["sync"]);
    let mine = |n: &str| r.dir.join(format!("mine-{n}"));
    for n in ["synced", "index.db.vetted", "scan"] {
        std::fs::write(mine(n), "mine\n").unwrap();
        r.link(&format!(".ktesio/cache/{n}"), &mine(n));
    }
    let old = r.out().join("old.txt");
    let f = std::fs::File::create(&old).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(30 * 86_400))
        .unwrap();
    r.link(".ktesio/cache/logs", &r.out());
    r.put("src/a.rs", &format!("// {INT}#ac1\npub fn alpha() {{}}\n"));
    r.git(&["commit", "-qam", "next"]);

    r.ok(&["sync"]);
    r.ok(&["status"]);
    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"echo broken; exit 1\"]\n",
    );
    let o = r.run_in(&r.root(), &["verify", "free text"]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");

    for n in ["synced", "index.db.vetted", "scan"] {
        assert_eq!(std::fs::read_to_string(mine(n)).unwrap(), "mine\n", "{n}");
    }
    assert!(
        old.exists(),
        "a file that is not a log of ktb's was dropped"
    );
    std::fs::remove_file(&old).unwrap();
    r.nothing_outside();
}

/// int-t3qgk5#ac9: links that stay in the repo, and a repo reached through
/// one, are written as before.
#[test]
fn links_inside_the_repo_are_written_through() {
    let r = Repo::new("inside");
    std::fs::rename(r.root().join(".ktesio"), r.root().join("notes")).unwrap();
    r.link(".ktesio", Path::new("notes"));
    let via = r.dir.join("via");
    symlink(r.root(), &via).unwrap();
    for cwd in [r.root(), via] {
        let o = r.run_in(&cwd, RECORD);
        assert!(o.status.success(), "{o:?}");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        let path = v["path"].as_str().unwrap();
        let file = path.strip_prefix(".ktesio/").unwrap();
        assert!(r.root().join("notes").join(file).is_file(), "{v}");
    }
    // One folder of it kept elsewhere in the repo.
    let r = Repo::new("folder");
    std::fs::create_dir(r.root().join("shared")).unwrap();
    r.link(".ktesio/learned", Path::new("../shared"));
    r.ok(&["share"]);
    let files = std::fs::read_dir(r.root().join("shared")).unwrap().count();
    assert_eq!(files, 1);
}

/// int-t3qgk5#ac10: a confirmation and a shared file are replaced by a
/// whole new file. Another name of the old one still holds the old text;
/// written in place, it would not.
#[test]
fn files_people_keep_are_replaced_whole() {
    let r = Repo::new("whole-files");
    let confirm = || r.ok(&["check", "--confirm", DEC]);
    r.put("src/a.rs", "pub fn alpha() { one() }\n");
    let rel = confirm()["path"].as_str().unwrap().to_string();
    let shared = r.ok(&["share"])["path"].as_str().unwrap().to_string();
    let first = std::fs::read_to_string(r.root().join(&rel)).unwrap();
    // `share` writes only what changed.
    r.put(&shared, "half a fi");
    for (p, n) in [(&rel, "confirmed"), (&shared, "shared")] {
        std::fs::hard_link(r.root().join(p), r.dir.join(n)).unwrap();
    }
    r.put("src/a.rs", "pub fn alpha() { two() }\n");
    confirm();
    r.ok(&["share"]);
    let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
    assert_ne!(read(r.root().join(&rel)), first);
    assert_eq!(read(r.dir.join("confirmed")), first);
    assert!(read(r.root().join(&shared)).contains("member = "));
    assert_eq!(read(r.dir.join("shared")), "half a fi");
}
