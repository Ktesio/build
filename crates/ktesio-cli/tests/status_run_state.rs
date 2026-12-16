//! What `status` says of run state it has to wait for or can't read, and
//! how the cache's files are kept.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use ktesio_store::Store;
use ktesio_store::rusqlite::Connection;
use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A repo with one open slice, `slc-aaaaaa`, in its run state.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-runstate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        std::fs::write(r.root().join(".gitignore"), ".ktesio/cache/\n").unwrap();
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "t@example.com"],
            &["config", "user.name", "T"],
        ] {
            r.git(args);
        }
        r.commit("start");
        let s = Store::open(&r.root()).unwrap();
        s.conn
            .execute_batch(
                "INSERT INTO slices(id, intent, at, base, status) VALUES('slc-aaaaaa', '', 1, '', 'open');
                 INSERT INTO tasks(id, slice, idx, goal, files, chk, depends, kind, tier, asms, acs, grp, status)
                 VALUES('tsk-aaaaaa', 'slc-aaaaaa', 0, 'g', '[]', '', '[]', 'feature', 'small', '[]', '[]', 0, 'planned');",
            )
            .unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn cache(&self, name: &str) -> PathBuf {
        self.root().join(".ktesio/cache").join(name)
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
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", msg]);
    }
    /// The JSON reply of a command that must exit 0.
    fn ktb(&self, args: &[&str]) -> Value {
        let o = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .current_dir(self.root())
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
            .unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Not run: a folder.
            let open = std::fs::Permissions::from_mode(0o755);
            let _ = std::fs::set_permissions(self.cache(""), open);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A connection that keeps every other one out until it is dropped, as a
/// writer that is recovering or closing the cache does for a moment.
fn hold(r: &Repo) -> Connection {
    let c = Connection::open(r.cache("index.db")).unwrap();
    c.execute_batch(
        "PRAGMA locking_mode=EXCLUSIVE; INSERT OR REPLACE INTO meta(k, v) VALUES('held', '1');",
    )
    .unwrap();
    c
}

/// int-t3qgk5#ac4: a cache another ktb holds for a moment is waited for.
#[test]
fn status_waits_for_a_busy_cache() {
    let r = Repo::new("waits");
    let c = hold(&r);
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(c);
    });
    let (slices, _, _, unread) = ktesio_guard::local_at(&r.root());
    t.join().unwrap();
    assert_eq!((slices.len(), unread), (1, None));
}

/// int-t3qgk5#ac4: run state that can't be read is no "no open slice": the
/// reply and its `next` say so. One that was never made is nothing.
#[test]
fn status_says_when_run_state_cannot_be_read() {
    let r = Repo::new("unread");
    let v = r.ktb(&["status"]);
    assert_eq!(v["run_state"], Value::Null, "{v}");
    assert!(v["next"].to_string().contains("slc-aaaaaa"), "{v}");

    // Error inside `open_slices_conn` (after `tasks` check) carries no double prefix.
    {
        let c = Connection::open(r.cache("index.db")).unwrap();
        c.execute_batch("DROP TABLE slices").unwrap();
    }
    let (_, _, _, unread) = ktesio_guard::local_at(&r.root());
    let why = unread.expect("missing slices table should report run_state");
    assert!(why.starts_with("run state unreadable: "), "{why}");
    assert!(
        !why.contains("run state unreadable: state:")
            && !why.contains("run state unreadable: index:"),
        "double prefix in {why}"
    );

    std::fs::write(
        r.cache("index.db"),
        "not a database, by any means\n".repeat(9),
    )
    .unwrap();
    let v = r.ktb(&["status"]);
    let why = v["run_state"].as_str().unwrap();
    assert!(why.contains("run state unreadable"), "{why}");
    assert!(why.contains("is damaged"), "{why}");
    assert!(
        !why.contains("run state unreadable: state:")
            && !why.contains("run state unreadable: index:"),
        "double prefix in {why}"
    );
    let next = v["next"]["why"].as_str().unwrap();
    assert!(next.contains("an open slice may be missing"), "{next}");

    std::fs::remove_dir_all(r.cache("")).unwrap();
    assert_eq!(r.ktb(&["status"])["run_state"], Value::Null);
    // Another ktb has made the file, not yet its tables.
    std::fs::create_dir_all(r.cache("")).unwrap();
    std::fs::write(r.cache("index.db"), "").unwrap();
    assert_eq!(r.ktb(&["status"])["run_state"], Value::Null);
}

/// int-t3qgk5#ac4: a long-lived MCP server that already opened the cache
/// still answers `status` with `run_state` (not an error) if the cache
/// becomes unreadable in place, and without a double prefix.
#[test]
fn mcp_status_reports_unreadable_run_state_on_open_store() {
    use std::io::Write;
    let r = Repo::new("mcpunread");
    let mut srv = ktesio_mcp::Server::new(r.root());
    // Open `self.store` on the server via `sync`.
    srv.run("sync", serde_json::json!({})).unwrap();
    // Corrupt `index.db` in place (same inode, so `Store::moved()` stays false).
    {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .open(r.cache("index.db"))
            .unwrap();
        let len = f.metadata().unwrap().len() as usize;
        f.write_all(&vec![b'X'; len.max(8192)]).unwrap();
        f.sync_all().unwrap();
    }
    let _ = std::fs::remove_file(r.cache("index.db-wal"));
    let _ = std::fs::remove_file(r.cache("index.db-shm"));

    let v = srv
        .run("status", serde_json::json!({}))
        .expect("MCP status must answer with run_state instead of failing");
    let why = v["run_state"].as_str().expect("run_state should be set");
    assert!(why.contains("run state unreadable"), "{why}");
    assert!(
        !why.contains("run state unreadable: state:")
            && !why.contains("run state unreadable: index:"),
        "double prefix in {why}"
    );
    let next = v["next"]["why"].as_str().unwrap();
    assert!(next.contains("an open slice may be missing"), "{next}");
}

/// int-t3qgk5#ac4: in a read-only cache folder SQLite can't make the files
/// beside the cache that it wants for a read; `status` reads it all the same.
#[cfg(unix)]
#[test]
fn status_reads_a_read_only_cache_folder() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new("rofolder");
    assert!(!r.cache("index.db-wal").exists());
    let mode = |m| std::fs::set_permissions(r.cache(""), std::fs::Permissions::from_mode(m));
    mode(0o555).unwrap();
    let v = r.ktb(&["status"]);
    assert_eq!(v["run_state"], Value::Null, "{v}");
    assert!(v["next"].to_string().contains("slc-aaaaaa"), "{v}");
    mode(0o755).unwrap();

    // Commits in a log that can't be read are not left out in silence.
    let c = Connection::open(r.cache("index.db")).unwrap();
    c.execute_batch("UPDATE slices SET status='done'").unwrap();
    let wal = std::fs::read(r.cache("index.db-wal")).unwrap();
    drop(c);
    std::fs::write(r.cache("index.db-wal"), wal).unwrap();
    if std::fs::write(r.cache("probe"), "").is_ok() && mode(0o555).is_ok() {
        if std::fs::write(r.cache("probe2"), "").is_ok() {
            return; // root writes anywhere
        }
        let v = r.ktb(&["status"]);
        assert!(v["run_state"].is_string(), "{v}");
    }
}

/// int-t3qgk5#ac3: after a write larger than that, the write-ahead log is
/// cut back to 4 MB while another connection keeps it alive.
#[test]
fn the_write_ahead_log_is_cut_back() {
    let r = Repo::new("wal");
    let s = Store::open(&r.root()).unwrap();
    let other = Store::open(&r.root()).unwrap();
    let wal = || std::fs::metadata(r.cache("index.db-wal")).unwrap().len();
    s.put_pack(1, &"x".repeat(9 << 20)).unwrap();
    assert!(wal() > 8 << 20, "{}", wal());
    // The log starts again once it was checkpointed.
    for k in 2..4 {
        s.put_pack(k, "y").unwrap();
    }
    assert!(wal() <= 4 << 20, "{}", wal());
    assert_eq!(other.cached_pack(3).unwrap().as_deref(), Some("y"));
}

/// int-t3qgk5#ac5: a marker is replaced by a whole new file. Another name
/// of the old one still holds the old text; written in place, it would not.
#[test]
fn markers_are_replaced_whole() {
    let r = Repo::new("markers");
    r.ktb(&["sync"]);
    let first = std::fs::read_to_string(r.cache("synced")).unwrap();
    let vetted = std::fs::read_to_string(r.cache("index.db.vetted")).unwrap();
    std::fs::write(r.cache("index.db.vetted"), "another file's").unwrap();
    for name in ["synced", "index.db.vetted"] {
        std::fs::hard_link(r.cache(name), r.dir.join(name)).unwrap();
    }
    r.commit("next");
    r.ktb(&["sync"]);
    let old = |name| std::fs::read_to_string(r.dir.join(name)).unwrap();
    assert_ne!(std::fs::read_to_string(r.cache("synced")).unwrap(), first);
    assert_eq!(old("synced"), first);
    assert_eq!(
        std::fs::read_to_string(r.cache("index.db.vetted")).unwrap(),
        vetted
    );
    assert_eq!(old("index.db.vetted"), "another file's");
}
