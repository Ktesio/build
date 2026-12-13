//! A cache that came with a clone is not opened as trusted (int-nw16mw).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ktesio_store::rusqlite::Connection;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-cachegit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&r.root(), &["init", "-q"]);
        r.git(&r.root(), &["config", "user.email", "t@example.com"]);
        r.git(&r.root(), &["config", "user.name", "T"]);
        r.run(&r.root(), &["init", "--host", "claude", "--json"]);
        let mut cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
        cfg.push_str("\n[index]\nmodel = \"off\"\n");
        std::fs::write(r.root().join("ktesio.toml"), cfg).unwrap();
        r.git(&r.root(), &["add", "-A"]);
        r.git(&r.root(), &["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, cwd: &Path, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    fn run(&self, cwd: &Path, args: &[&str]) -> Output {
        let o = self.try_run(cwd, args);
        assert!(
            o.status.success(),
            "ktb {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        o
    }
    fn try_run(&self, cwd: &Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Removes a folder a test made by hand when the test ends, failing or not.
struct Rm(PathBuf);

impl Drop for Rm {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cache(root: &Path) -> PathBuf {
    root.join(".ktesio/cache/index.db")
}

/// A goal run row planted in the cache: run state another machine wrote.
fn plant(db: &Path) {
    let c = Connection::open(db).unwrap();
    c.execute(
        "INSERT INTO goal_runs(id, goal, at, max_usd, max_tokens, status)
         VALUES('run-planted', 'int-aaaaaa', 0, 0, 0, 'running')",
        [],
    )
    .unwrap();
}

fn planted(db: &Path) -> bool {
    let c = Connection::open(db).unwrap();
    c.query_row(
        "SELECT count(*) FROM goal_runs WHERE id='run-planted'",
        [],
        |r| r.get::<_, i64>(0),
    )
    .unwrap()
        == 1
}

/// int-nw16mw#ac2: a clone whose cache git tracks starts a new one, moves
/// the committed one aside and says how to untrack it.
#[test]
fn a_committed_cache_is_moved_aside_in_a_clone() {
    let r = Repo::new("clone");
    r.run(&r.root(), &["sync", "--json"]);
    plant(&cache(&r.root()));
    // Checkpoint the write-ahead log, so the file itself holds the row.
    let c = Connection::open(cache(&r.root())).unwrap();
    c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    drop(c);
    r.git(&r.root(), &["add", "-f", ".ktesio/cache/index.db"]);
    r.git(&r.root(), &["commit", "-qm", "commit the cache"]);

    let clone = r.dir.join("clone");
    r.git(&r.dir, &["clone", "-q", "repo", "clone"]);
    assert!(planted(&cache(&clone)), "the clone holds the planted cache");

    // Readers that write nothing (status) leave it unread and in place.
    assert!(ktesio_store::open_read_only(&clone).is_none());
    r.run(&clone, &["status", "--json"]);
    assert!(planted(&cache(&clone)));

    // The first command that opens the cache to write moves it aside.
    let o = r.run(&clone, &["sync", "--json"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("git tracks .ktesio/cache/index.db"), "{err}");
    assert!(err.contains("git rm -r --cached .ktesio/cache"), "{err}");
    let aside = clone.join(".ktesio/cache/index.db.from-git");
    assert!(planted(&aside), "the committed cache is kept aside");
    assert!(!planted(&cache(&clone)), "the new cache holds none of it");

    // Said once: the new cache is this machine's, and readable.
    assert!(matches!(ktesio_store::open_read_only(&clone), Some(Ok(_))));
    let o = r.run(&clone, &["sync", "--json"]);
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// int-nw16mw#ac2, int-nw16mw#ac3: an untracked cache keeps its run state,
/// copied to another folder too, and is opened without a word.
#[test]
fn an_untracked_cache_keeps_its_state() {
    let r = Repo::new("kept");
    r.run(&r.root(), &["sync", "--json"]);
    plant(&cache(&r.root()));
    let o = r.run(&r.root(), &["status", "--json"]);
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(planted(&cache(&r.root())));

    let copy = r.dir.join("copy");
    let s = Command::new("cp")
        .args(["-R", "repo", "copy"])
        .current_dir(&r.dir)
        .status()
        .unwrap();
    assert!(s.success());
    let o = r.run(&copy, &["status", "--json"]);
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(planted(&cache(&copy)), "a copy keeps its state");
    assert!(!copy.join(".ktesio/cache/index.db.from-git").exists());
}

/// int-nw16mw#ac1: the cache connection is defensive and trusts no schema.
#[test]
fn the_cache_connection_is_hardened() {
    let r = Repo::new("pragmas");
    let s = ktesio_store::Store::open(&r.root()).unwrap();
    let trusted: i64 = s
        .conn
        .query_row("PRAGMA trusted_schema", [], |r| r.get(0))
        .unwrap();
    assert_eq!(trusted, 0);
    let defensive = s
        .conn
        .db_config(ktesio_store::rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE)
        .unwrap();
    assert!(defensive);
    // Defensive: the schema cannot be written to directly.
    let w = s
        .conn
        .execute_batch("PRAGMA writable_schema=ON; UPDATE sqlite_schema SET sql=sql;");
    assert!(w.is_err(), "the schema was writable");
}

/// int-nw16mw#ac2: a committed `.ktesio/cache` that is a symlink to a
/// folder holding a cache is never opened: git lists no file beyond a link,
/// so `ls-files` would call that cache untracked.
#[cfg(unix)]
#[test]
fn a_committed_cache_folder_link_is_never_opened() {
    let r = Repo::new("dirlink");
    r.run(&r.root(), &["sync", "--json"]);
    plant(&cache(&r.root()));
    let c = Connection::open(cache(&r.root())).unwrap();
    c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    drop(c);
    // The planted cache moves to `evil/`, and `.ktesio/cache` links to it.
    let evil = r.root().join("evil");
    std::fs::create_dir_all(&evil).unwrap();
    std::fs::rename(cache(&r.root()), evil.join("index.db")).unwrap();
    std::fs::remove_dir_all(r.root().join(".ktesio/cache")).unwrap();
    std::os::unix::fs::symlink("../evil", r.root().join(".ktesio/cache")).unwrap();
    r.git(&r.root(), &["add", "-f", "evil/index.db", ".ktesio/cache"]);
    r.git(&r.root(), &["commit", "-qm", "commit a linked cache"]);

    let clone = r.dir.join("clone");
    r.git(&r.dir, &["clone", "-q", "repo", "clone"]);
    assert!(
        planted(&cache(&clone)),
        "the link reaches the planted cache"
    );

    assert!(ktesio_store::open_read_only(&clone).is_none());
    let o = r.try_run(&clone, &["sync", "--json"]);
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains(".ktesio/cache is a symlink"), "{err}");
    assert!(err.contains("git rm --cached .ktesio/cache"), "{err}");
    assert!(ktesio_store::Store::open(&clone).is_err());
    assert!(planted(&clone.join("evil/index.db")), "left as it was");
}

/// int-nw16mw#ac2: where git cannot say (no checkout here), a cache this
/// machine did not make is moved aside, not trusted; one it made is kept.
#[test]
fn a_cache_git_cannot_vouch_for_is_moved_aside() {
    let dir = std::env::temp_dir().join(format!("ktesio-cachegit-nogit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _rm = Rm(dir.clone());
    std::fs::create_dir_all(dir.join(".ktesio")).unwrap();
    std::fs::write(dir.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
    let db = cache(&dir);
    drop(ktesio_store::Store::open(&dir).unwrap());
    plant(&db);
    // Made here: kept, without a git call to settle it.
    drop(ktesio_store::Store::open(&dir).unwrap());
    assert!(planted(&db));
    // A copy from elsewhere (a tarball): its identity is not this file's.
    std::fs::remove_file(dir.join(".ktesio/cache/index.db.vetted")).unwrap();
    assert!(ktesio_store::open_read_only(&dir).is_none(), "unread");
    drop(ktesio_store::Store::open(&dir).unwrap());
    assert!(planted(&dir.join(".ktesio/cache/index.db.unvetted")));
    assert!(!planted(&db), "a new cache");
}

/// int-nw16mw#ac3: a read-only open vets an untracked cache, so git runs
/// once, not on every `status`.
#[test]
fn a_read_only_open_vets_an_untracked_cache() {
    let r = Repo::new("rovet");
    r.run(&r.root(), &["sync", "--json"]);
    let vetted = r.root().join(".ktesio/cache/index.db.vetted");
    let id = std::fs::read_to_string(&vetted).unwrap();
    std::fs::remove_file(&vetted).unwrap();
    assert!(matches!(
        ktesio_store::open_read_only(&r.root()),
        Some(Ok(_))
    ));
    assert_eq!(std::fs::read_to_string(&vetted).unwrap(), id);
}
