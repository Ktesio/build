//! The rebuildable cache at `.ktesio/cache/index.db`: files, symbols,
//! module edges, record copies, full-text search (FTS5) and quantized
//! vectors, plus run state that is not derivable (see `STATE_DDL`). Git
//! holds the truth for the index; a damaged file is reported, never
//! repaired or moved by ktb (see [`DAMAGED_REMEDY`]).
//!
//! Vectors are keyed by the hash of the text they embed, so a re-parsed file
//! whose symbols did not change re-embeds nothing.

use std::path::{Path, PathBuf};

use ktesio_model::{VERSION, newer};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

mod slab;
pub use rusqlite;
pub use slab::VectorSlab;

pub const DB_FILE: &str = "index.db";
/// The `meta` key that holds the version of the newest `ktb` that wrote
/// the cache.
pub const META_KTB: &str = "ktb";
/// How long a `ktb` waits for another one's lock on the cache.
pub const BUSY: std::time::Duration = std::time::Duration::from_secs(10);

/// The write-ahead log is cut back to this many bytes after a checkpoint:
/// what SQLite lets it grow to between two.
const WAL_KEPT: i64 = 4 << 20;

/// Put the cache in WAL mode. Switching a new file to WAL needs every
/// other connection gone, and SQLite answers busy at once instead of
/// waiting, so two `ktb`s opening a new cache together retry here for up
/// to [`BUSY`]. A cache already in WAL mode passes on the first try.
fn wal(conn: &Connection) -> rusqlite::Result<()> {
    let t0 = std::time::Instant::now();
    loop {
        match conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(())) {
            Err(e)
                if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy)
                    && t0.elapsed() < BUSY =>
            {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            r => return r,
        }
    }
}
/// Bump when the schema changes: the index of a cache with an older one is
/// dropped and rebuilt, one with a newer is left alone (see
/// [`Store::rebuild_stale`] and [`refuse_newer`]).
const SCHEMA: i64 = 6;

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

macro_rules! damaged_move {
    () => {
        "(cd .ktesio/cache && d=damaged-$(date +%Y%m%d%H%M%S) && mkdir $d && \
         for f in index.db index.db-wal index.db-shm; do [ ! -e $f ] || mv $f $d/ || exit 1; done)"
    };
}

/// The shell step of [`DAMAGED_REMEDY`], run from the repo root: the file
/// and its `-wal` and `-shm` go into a new folder under the same names, so
/// SQLite pairs them again and commits still in the log are kept. `mkdir`
/// refuses a folder that exists, so an earlier one is never overwritten.
pub const DAMAGED_MOVE: &str = damaged_move!();

/// What to do about a damaged cache. The file is moved aside with its
/// sidecars, never deleted with its folder: run state (slices, tasks,
/// outcomes, spend) lives in it too and cannot be rebuilt. A `ktb mcp`
/// still running would keep writing to the moved file, so it stops first.
/// ktb never moves or repairs the file itself; a person decides
/// (dec-q1k2qb).
pub const DAMAGED_REMEDY: &str = concat!(
    "stop ktb (end the host session running `ktb mcp`), then move the file, \
     its -wal and -shm into a new folder and rebuild the index: ",
    damaged_move!(),
    " && ktb sync (the moved files keep the run state; ktb does not repair them)"
);

/// SQLite found the cache file is not a database, or its pages are
/// malformed. Only these two codes: busy, locked and I/O errors are not
/// damage.
pub fn damaged(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
    )
}

/// Says of a message that the cache took no write: see
/// [`Error::is_unwritable`].
const UNWRITABLE: &str = ".ktesio/cache can't be written";

/// Why a write to the cache failed, where SQLite or the system says so.
#[derive(Clone, Copy)]
enum NoWrite {
    Full,
    ReadOnly,
    /// A failed write, or no way to make the files SQLite wants beside the
    /// cache: either of the two above can be behind it (see
    /// [`NoWrite::probe`]).
    Failed,
}

impl NoWrite {
    fn of_sql(e: &rusqlite::Error) -> Option<NoWrite> {
        use rusqlite::{ErrorCode, ffi};
        const WRITES: [i32; 8] = [
            ffi::SQLITE_IOERR_WRITE,
            ffi::SQLITE_IOERR_FSYNC,
            ffi::SQLITE_IOERR_DIR_FSYNC,
            ffi::SQLITE_IOERR_TRUNCATE,
            ffi::SQLITE_IOERR_DELETE,
            ffi::SQLITE_IOERR_SHMOPEN,
            ffi::SQLITE_IOERR_SHMSIZE,
            ffi::SQLITE_IOERR_SHMMAP,
        ];
        match e.sqlite_error()? {
            f if f.code == ErrorCode::DiskFull => Some(NoWrite::Full),
            f if f.code == ErrorCode::ReadOnly => Some(NoWrite::ReadOnly),
            f if f.code == ErrorCode::CannotOpen || WRITES.contains(&f.extended_code.get()) => {
                Some(NoWrite::Failed)
            }
            _ => None,
        }
    }

    fn of_io(e: &std::io::Error) -> Option<NoWrite> {
        use std::io::ErrorKind;
        match e.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Some(NoWrite::Full),
            ErrorKind::ReadOnlyFilesystem | ErrorKind::PermissionDenied => Some(NoWrite::ReadOnly),
            _ => None,
        }
    }

    /// What the system says to a small file beside the cache, where SQLite
    /// only says it can't open one. `-shm`, the first it needs, is 32 KB.
    fn probe() -> Option<NoWrite> {
        use std::io::Write;
        let at = AT.with_borrow(Clone::clone)?;
        let p = at
            .join(".ktesio/cache")
            .join(format!("probe.tmp{}", std::process::id()));
        let made = std::fs::File::create_new(&p);
        let wrote = made.and_then(|mut f| f.write_all(&[0; 64 * 1024]).and_then(|_| f.sync_all()));
        let _ = std::fs::remove_file(&p);
        NoWrite::of_io(&wrote.err()?)
    }

    /// The message: what SQLite or the system said, and what to do.
    fn say(self, e: &dyn std::fmt::Display) -> String {
        let cause = match self {
            NoWrite::Failed => NoWrite::probe().unwrap_or(self),
            no => no,
        };
        let (why, fix) = match cause {
            NoWrite::Full => ("the disk is full", "free some space"),
            NoWrite::ReadOnly => (
                "it is read-only for this user",
                "make the folder writable, or run ktb in a checkout that is",
            ),
            NoWrite::Failed => (
                "the disk or the folder refused it",
                "free some space, or make the folder writable",
            ),
        };
        format!("{UNWRITABLE}: {why} ({e}{}); {fix}", free())
    }
}

// A worker can report errors while another opens a different checkout.
thread_local! {
    static AT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn opening(root: &Path) {
    AT.set(Some(root.to_path_buf()));
}

/// `, 12 MB free` where the cache is; empty when unknown. Runs `df`, so only
/// for an error.
fn free() -> String {
    let at = AT.with_borrow(Clone::clone);
    match at.and_then(|root| ktesio_model::free_kb(&root)) {
        Some(kb) if kb < 10 * 1024 => format!(", {kb} KB free"),
        Some(kb) => format!(", {} MB free", kb / 1024),
        None => String::new(),
    }
}

/// A SQLite error as a message after `prefix`. A damaged cache names the
/// file and [`DAMAGED_REMEDY`], and one that can't be written says why and
/// what to do, so every caller that uses the cache says the same.
pub fn sql_error(prefix: &str, e: &rusqlite::Error) -> String {
    if damaged(e) {
        format!("{prefix}: .ktesio/cache/{DB_FILE} is damaged ({e}); {DAMAGED_REMEDY}")
    } else if let Some(no) = NoWrite::of_sql(e) {
        format!("{prefix}: {}", no.say(e))
    } else if e.sqlite_error_code() == Some(rusqlite::ErrorCode::SystemIoFailure) {
        format!(
            "{prefix}: the disk failed to read .ktesio/cache/{DB_FILE} ({e}{}); check the disk",
            free()
        )
    } else {
        format!("{prefix}: {e}")
    }
}

impl Error {
    /// This error says the cache file is damaged (see [`damaged`]).
    pub fn is_damaged(&self) -> bool {
        self.0.ends_with(DAMAGED_REMEDY)
    }

    /// This error says the cache can't be written: a full disk, a read-only
    /// folder or a failed write. What is in it may still be read.
    pub fn is_unwritable(&self) -> bool {
        self.0.contains(UNWRITABLE)
    }

    /// Another connection held the write lock for longer than this one
    /// waits for it (see [`Store::patience`]).
    pub fn is_busy(&self) -> bool {
        self.0.ends_with("database is locked")
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error(sql_error("index", &e))
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error(match NoWrite::of_io(&e) {
            Some(no) => format!("index: {}", no.say(&e)),
            None => format!("index: {e}"),
        })
    }
}

impl From<Error> for ktesio_model::Error {
    fn from(e: Error) -> Self {
        ktesio_model::Error::env(e.0)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The path of a store in memory.
const MEMORY: &str = ":memory:";

pub struct Store {
    pub conn: Connection,
    pub path: PathBuf,
    /// The cache file's [`file_id`] when this store opened it.
    opened: Option<String>,
    /// Why the cache takes no write: this store is then the cache opened
    /// read-only, or an index in memory (see [`Store::open_to_read`]).
    pub unwritable: Option<String>,
}

/// The index: derived from git and the working tree, dropped and rebuilt
/// when this build's schema is newer.
const INDEX_DDL: &str = r#"
CREATE TABLE files(
  id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, hash INTEGER NOT NULL,
  size INTEGER NOT NULL, mtime INTEGER NOT NULL, lang TEXT NOT NULL,
  lines INTEGER NOT NULL, doc TEXT NOT NULL, tokens BLOB NOT NULL, eh INTEGER,
  imports TEXT NOT NULL DEFAULT '');
CREATE TABLE syms(
  id INTEGER PRIMARY KEY, file INTEGER NOT NULL, name TEXT NOT NULL,
  kind TEXT NOT NULL, sig TEXT NOT NULL, line INTEGER NOT NULL,
  exported INTEGER NOT NULL, doc TEXT NOT NULL, eh INTEGER);
CREATE INDEX syms_file ON syms(file);
CREATE INDEX syms_name ON syms(name);
CREATE TABLE edges(src INTEGER NOT NULL, dst INTEGER NOT NULL, w INTEGER NOT NULL,
  PRIMARY KEY(src, dst)) WITHOUT ROWID;
CREATE INDEX edges_dst ON edges(dst);
CREATE TABLE recs(
  rid INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, kind TEXT NOT NULL,
  title TEXT NOT NULL, body TEXT NOT NULL, paths TEXT NOT NULL, tags TEXT NOT NULL,
  links TEXT NOT NULL, active INTEGER NOT NULL, hash INTEGER NOT NULL, eh INTEGER);
CREATE TABLE emb(h INTEGER PRIMARY KEY, v BLOB NOT NULL);
CREATE TABLE packs(key INTEGER PRIMARY KEY, out TEXT NOT NULL);
CREATE VIRTUAL TABLE sym_fts USING fts5(words, content='', contentless_delete=1, tokenize='unicode61');
-- head: a record's id, title and subject; words: its body and paths.
CREATE VIRTUAL TABLE rec_fts USING fts5(head, words, content='', contentless_delete=1, tokenize='unicode61');
"#;

const INDEX_TABLES: &[&str] = &[
    "files", "syms", "edges", "recs", "emb", "packs", "sym_fts", "rec_fts",
];

/// Run state: slices, tasks, outcomes, leash use. Not derivable, so it is
/// never dropped; tables and columns are only ever added.
const STATE_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS outcomes(
  id INTEGER PRIMARY KEY, at INTEGER NOT NULL, task TEXT NOT NULL, kind TEXT NOT NULL,
  tier TEXT NOT NULL, pass INTEGER NOT NULL, first_try INTEGER NOT NULL,
  tokens INTEGER NOT NULL, estimated INTEGER NOT NULL, ms INTEGER NOT NULL,
  retries INTEGER NOT NULL, slice TEXT NOT NULL, sha TEXT NOT NULL, planning INTEGER NOT NULL,
  wasted INTEGER NOT NULL DEFAULT 0, host TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
  usd REAL NOT NULL DEFAULT 0, note TEXT NOT NULL DEFAULT '', lang TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS pending_calls(slice TEXT PRIMARY KEY, body TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS slices(
  id TEXT PRIMARY KEY, intent TEXT NOT NULL, at INTEGER NOT NULL, base TEXT NOT NULL,
  status TEXT NOT NULL, planning_tokens INTEGER NOT NULL DEFAULT 0,
  untracked TEXT NOT NULL DEFAULT '') WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS tasks(
  id TEXT PRIMARY KEY, slice TEXT NOT NULL, idx INTEGER NOT NULL, goal TEXT NOT NULL,
  files TEXT NOT NULL, chk TEXT NOT NULL, depends TEXT NOT NULL, kind TEXT NOT NULL,
  tier TEXT NOT NULL, asms TEXT NOT NULL, acs TEXT NOT NULL, grp INTEGER NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL, tokens INTEGER NOT NULL DEFAULT 0,
  mat TEXT NOT NULL DEFAULT '', risk INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS tasks_slice ON tasks(slice);
CREATE TABLE IF NOT EXISTS asm_uses(asm TEXT NOT NULL, task TEXT NOT NULL, PRIMARY KEY(asm, task)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS verify_cache(key INTEGER PRIMARY KEY, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS goal_runs(
  id TEXT PRIMARY KEY, goal TEXT NOT NULL, at INTEGER NOT NULL, max_usd REAL NOT NULL,
  max_tokens INTEGER NOT NULL, status TEXT NOT NULL, counted INTEGER NOT NULL DEFAULT 1,
  ask TEXT NOT NULL DEFAULT '', answer TEXT NOT NULL DEFAULT '', ask_at INTEGER NOT NULL DEFAULT 0,
  ask_part TEXT NOT NULL DEFAULT '') WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS spend(
  id INTEGER PRIMARY KEY, run TEXT NOT NULL, at INTEGER NOT NULL, what TEXT NOT NULL,
  tokens INTEGER NOT NULL, usd REAL, open INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS spend_run ON spend(run);
-- triage: verdicts by kind from earlier builds, no longer read; triaged: by task (#267).
CREATE TABLE IF NOT EXISTS triage(kind TEXT PRIMARY KEY, tier TEXT NOT NULL, effort TEXT NOT NULL, at INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS triaged(task TEXT PRIMARY KEY, kind TEXT NOT NULL, tier TEXT NOT NULL, effort TEXT NOT NULL, at INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS team(
  member TEXT NOT NULL, kind TEXT NOT NULL, lang TEXT NOT NULL DEFAULT '', tier TEXT NOT NULL,
  n INTEGER NOT NULL, first INTEGER NOT NULL, tokens INTEGER NOT NULL, usd REAL NOT NULL,
  PRIMARY KEY(member, kind, lang, tier)) WITHOUT ROWID;
"#;

/// Beside the cache: the identity its file had when this machine made or
/// vetted it ([`file_id`]). A cache file with another (a clone's committed
/// one, a copy) is vetted again before it is opened.
const VETTED: &str = "index.db.vetted";
/// Where a cache that git tracks is moved, to start a new one.
const FROM_GIT: &str = "index.db.from-git";
/// Where a cache nothing can vouch for (no git checkout here), or one that
/// is a symlink, is moved, to start a new one.
const UNVETTED: &str = "index.db.unvetted";
/// Held while a cache file is vetted, moved or created; never on the usual
/// open of a vetted cache. The file stays; only its OS lock comes and goes.
const LOCK: &str = "vet.lock";

/// What tells this cache file from a copy of it: device and inode on unix,
/// the creation time elsewhere, else its real path. A file checked out of
/// git, or copied, gets a new one that a committed [`VETTED`] cannot name.
/// A bind mount, an overlay copy-up or a restored CI cache can change it
/// too: such a file is vetted once more, and kept when git does not track it.
fn file_id(path: &Path) -> Option<String> {
    id_of(&std::fs::metadata(path).ok()?, path)
}

/// [`file_id`] from metadata already read.
fn id_of(m: &std::fs::Metadata, path: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path; // only the fallback below names the file by its path
        Some(format!("{}:{}", m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        match m
            .created()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        {
            Some(t) => Some(t.as_nanos().to_string()),
            None => Some(format!(
                "path:{}",
                std::fs::canonicalize(path).ok()?.display()
            )),
        }
    }
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

// A sibling can supply a special file, symlink or oversized marker.
// Require a regular file before opening it, and bound the read as well.
fn marker_matches(marker: &Path, id: &str) -> bool {
    use std::io::Read;
    let Ok(meta) = marker.symlink_metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() != id.len() as u64 {
        return false;
    }
    let Ok(file) = std::fs::File::open(marker) else {
        return false;
    };
    let mut bytes = Vec::new();
    file.take(id.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .is_ok()
        && bytes == id.as_bytes()
}

/// Whether this machine made or vetted the cache file at `path`.
fn vetted(dir: &Path, path: &Path) -> bool {
    !is_link(path) && file_id(path).is_some_and(|id| marker_matches(&dir.join(VETTED), &id))
}

fn mark(root: &Path, path: &Path) {
    if let Some(id) = file_id(path) {
        let rel = format!(".ktesio/cache/{VETTED}");
        if !marker_matches(&root.join(&rel), &id) {
            let _ = ktesio_model::write_in_repo(root, &rel, id.as_bytes());
        }
    }
}

/// What git says of the cache files.
#[derive(PartialEq)]
enum Git {
    Tracked,
    Untracked,
    /// No git checkout here, so nothing to ask.
    Unknown,
    /// There is a checkout, and git gave no answer, or would answer for
    /// another one: why.
    Silent(String),
}

fn tracked(root: &Path) -> Git {
    let names = [DB_FILE, "index.db-wal", "index.db-shm"].map(|n| format!(".ktesio/cache/{n}"));
    let mut args = vec!["ls-files", "-z", "--"];
    args.extend(names.iter().map(String::as_str));
    // With an inherited `GIT_INDEX_FILE` or `GIT_DIR` of another repo, the
    // listing is that repo's, which tracks no cache of this one: no answer.
    let listed = ktesio_model::own_checkout(root)
        .and_then(|()| ktesio_model::git(root, &args).map_err(Into::into));
    match listed {
        Err(e) if ktesio_model::in_git(root) => Git::Silent(e.to_string()),
        Err(_) => Git::Unknown,
        Ok(o) if o.is_empty() => Git::Untracked,
        Ok(_) => Git::Tracked,
    }
}

/// `.ktesio` or `.ktesio/cache` when it is a symlink. Git lists no file
/// beyond a link, so a committed `.ktesio/cache -> elsewhere/` would pass
/// [`tracked`] with whatever cache it points at: such a cache is never used.
fn linked_dir(root: &Path) -> Option<&'static str> {
    [".ktesio", ".ktesio/cache"]
        .into_iter()
        .find(|rel| is_link(&root.join(rel)))
}

/// Why a cache file not vetted here must not be used, where it goes, and
/// what makes it usable again. An error when a git that should know does not
/// answer (it hangs, or refuses the checkout): the file may be this
/// checkout's own, with a plan in it, so it is neither read nor moved.
fn untrusted(root: &Path, path: &Path) -> Result<Option<(&'static str, String, &'static str)>> {
    let p = format!(".ktesio/cache/{DB_FILE}");
    if is_link(path) {
        return Ok(Some((
            UNVETTED,
            format!("{p} is a symlink"),
            "put the file itself in place of the link",
        )));
    }
    Ok(match tracked(root) {
        Git::Untracked => None,
        Git::Tracked => Some((
            FROM_GIT,
            format!("git tracks {p}; a cache from a clone is not trusted"),
            "untrack it (`git rm -r --cached .ktesio/cache`)",
        )),
        Git::Unknown => Some((
            UNVETTED,
            format!(
                "there is no git checkout here to vouch for {p}, and this machine did not make it"
            ),
            "run ktb in a git checkout that doesn't track it",
        )),
        Git::Silent(why) => {
            return Err(Error(format!(
                "{p} is not used until git can say whether it tracks it, and was left where it is: {why}"
            )));
        }
    })
}

/// An OS lock on [`LOCK`], held until dropped; the OS lets go of it when
/// its ktb dies, so it is never stale (see `ktesio_model::lock_file`).
struct VetLock {
    _held: ktesio_model::FileLock,
}

impl VetLock {
    fn take(dir: &Path) -> Result<VetLock> {
        let p = dir.join(LOCK);
        match ktesio_model::lock_file(&p, BUSY) {
            Ok(Some(l)) => Ok(VetLock { _held: l }),
            Ok(None) => {
                let who = ktesio_model::lock_holder(&p)
                    .map_or(String::new(), |pid| format!(" (pid {pid})"));
                Err(Error(format!(
                    ".ktesio/cache/{LOCK}: another ktb{who} is still opening the cache after {}s; try again when it is done",
                    BUSY.as_secs()
                )))
            }
            Err(e) if NoWrite::of_io(&e).is_some() => Err(e.into()),
            Err(e) => Err(Error(format!(".ktesio/cache/{LOCK}: {e}"))),
        }
    }
}

/// Move the cache file and its sidecars to `to`: a write-ahead log left
/// beside a new cache would be replayed into it.
fn move_aside(dir: &Path, path: &Path, to: &str) -> Result<()> {
    let failed = |e: std::io::Error| {
        Error(format!(
            ".ktesio/cache/{DB_FILE} is not trusted and could not be moved aside ({e}); remove it, or untrack it: git rm -r --cached .ktesio/cache"
        ))
    };
    for n in ["-wal", "-shm"] {
        match std::fs::rename(
            dir.join(format!("{DB_FILE}{n}")),
            dir.join(format!("{to}{n}")),
        ) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failed(e)),
            _ => {}
        }
    }
    std::fs::rename(path, dir.join(to)).map_err(failed)
}

/// The cache opened read-only, for readers that write no state (`status`):
/// `None` when there is none, or when it is not vetted and git does not
/// say it is untracked (a cache git tracks waits for [`Store::open`] to
/// move it). An untracked one is vetted here, so git runs once. A cache
/// another ktb holds is waited for, up to rusqlite's own 5 s.
pub fn open_read_only(root: &Path) -> Option<rusqlite::Result<Connection>> {
    opening(root);
    let dir = root.join(".ktesio/cache");
    let path = dir.join(DB_FILE);
    if linked_dir(root).is_some() || is_link(&path) || !path.is_file() {
        return None;
    }
    if !vetted(&dir, &path) {
        if tracked(root) != Git::Untracked {
            return None;
        }
        mark(root, &path);
    }
    let open = |path: &Path, more: OpenFlags| -> rusqlite::Result<Connection> {
        let ro = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let c = Connection::open_with_flags(path, ro | more)?;
        harden(&c)?;
        // The first read: a cache SQLite can't read says so here.
        c.query_row("PRAGMA schema_version", [], |_| Ok(()))?;
        Ok(c)
    };
    Some(open(&path, OpenFlags::empty()).or_else(|e| {
        use rusqlite::ErrorCode::{CannotOpen, DiskFull, ReadOnly, SystemIoFailure};
        // SQLite reads a WAL cache with the help of a `-shm` beside it, which
        // it can't make in a read-only folder or on a full disk. With no
        // commit left in a `-wal`, the file is all there is to read.
        let wal = dir.join(format!("{DB_FILE}-wal"));
        let logged = wal_logged(&wal);
        match (e.sqlite_error_code(), immutable(&path)) {
            (Some(CannotOpen | DiskFull | ReadOnly | SystemIoFailure), Some(uri)) if !logged => {
                open(&uri, OpenFlags::SQLITE_OPEN_URI).map_err(|_| e)
            }
            _ => Err(e),
        }
    }))
}

/// Check for a matching local outcome without touching the other checkout.
/// Never create a cache, vet a new file, take a lock or create WAL sidecars.
/// When we cannot safely read a settled snapshot, show references only.
pub fn passed_commit(root: &Path, task: &str, sha: &str) -> bool {
    let dir = root.join(".ktesio/cache");
    let path = dir.join(DB_FILE);
    let wal = dir.join(format!("{DB_FILE}-wal"));
    if linked_dir(root).is_some() || !path.is_file() || !vetted(&dir, &path) || wal_logged(&wal) {
        return false;
    }
    let Some(uri) = immutable(&path) else {
        return false;
    };
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_URI;
    let found = Connection::open_with_flags(uri, flags).and_then(|c| {
        harden(&c)?;
        c.query_row(
            "SELECT 1 FROM outcomes WHERE task=?1 AND sha=?2 AND pass=1 AND planning=0 LIMIT 1",
            [task, sha],
            |_| Ok(()),
        )
    });
    found.is_ok() && !wal_logged(&wal) && vetted(&dir, &path)
}

/// Whether a WAL beside the cache may hold uncheckpointed commits. Any error
/// other than `NotFound` counts as logged: we must not open `immutable=1`
/// without knowing the WAL is absent or empty.
fn wal_logged(wal: &Path) -> bool {
    match std::fs::metadata(wal) {
        Ok(m) => m.len() > 0,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

fn immutable_uri(p: &str, windows: bool) -> String {
    let mut uri = String::from("file:");
    let body = if windows {
        if let Some(unc) = p
            .strip_prefix(r"\\?\UNC\")
            .or_else(|| p.strip_prefix(r"\\?\unc\"))
        {
            uri.push_str("//");
            unc
        } else if let Some(rest) = p.strip_prefix(r"\\?\") {
            uri.push('/');
            rest
        } else if let Some(unc) = p.strip_prefix(r"\\") {
            uri.push_str("//");
            unc
        } else {
            uri.push('/');
            p
        }
    } else {
        p
    };
    for c in body.chars() {
        match c {
            '\\' if windows => uri.push('/'),
            '%' | '?' | '#' => uri.push_str(&format!("%{:02x}", c as u32)),
            c => uri.push(c),
        }
    }
    uri.push_str("?immutable=1");
    uri
}

/// `path` as an SQLite URI that reads the file alone: no lock, no `-shm`.
fn immutable(path: &Path) -> Option<PathBuf> {
    Some(immutable_uri(path.to_str()?, cfg!(windows)).into())
}

/// The newest `ktb` that wrote the cache behind `conn`, as its
/// [`META_KTB`] names it; `None` without one, or when it can't be read.
pub fn written_by(conn: &Connection) -> Option<String> {
    conn.prepare_cached("SELECT v FROM meta WHERE k=?1")
        .and_then(|mut q| q.query_row([META_KTB], |r| r.get(0)))
        .ok()
}

/// What a cache file may make SQLite do: no SQL functions with side
/// effects from its schema (views, triggers, defaults), no writes to its
/// schema or shadow tables, and pages checked for cell sizes that point
/// outside them. Set before the first read.
fn harden(conn: &Connection) -> rusqlite::Result<()> {
    conn.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA cell_size_check=ON;")
}

/// Checkout-local tables cleared when seeding a new worktree's cache from a
/// sibling: run state and cached packs belong to the sibling checkout only.
const SEED_CLEAR_TABLES: &[&str] = &[
    "packs",
    "outcomes",
    "slices",
    "tasks",
    "asm_uses",
    "verify_cache",
    "goal_runs",
    "spend",
    "triage",
    "triaged",
    "pending_calls",
    "team",
];

/// Best-effort seeding of a missing cache from a vetted, same-schema sibling
/// worktree, called under [`VetLock`] before `index.db` is created. Uses
/// SQLite `VACUUM INTO` into a temp file in `dir`, clears checkout-local run
/// state, and renames atomically into `path`. Also seeds the blob-keyed scan
/// cache if absent. Any failure leaves `path` absent so the normal open starts
/// fresh.
fn seed_from_sibling(root: &Path, dir: &Path, path: &Path) {
    let mut siblings: Vec<(std::time::SystemTime, PathBuf)> = ktesio_model::sibling_worktrees(root)
        .into_iter()
        .filter(|sib| linked_dir(sib).is_none())
        .filter_map(|sib| {
            let sib_dir = sib.join(".ktesio/cache");
            let sib_db = sib_dir.join(DB_FILE);
            if !vetted(&sib_dir, &sib_db) {
                return None;
            }
            let mt = [sib_db, sib_dir.join(format!("{DB_FILE}-wal"))]
                .iter()
                .filter_map(|p| std::fs::metadata(p).ok()?.modified().ok())
                .max()
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((mt, sib))
        })
        .collect();
    // Most recently active vetted sibling first.
    siblings.sort_by_key(|a| std::cmp::Reverse(a.0));

    // Seed index.db from the first usable sibling.
    for (_, sib) in &siblings {
        let sib_db = sib.join(".ktesio/cache").join(DB_FILE);
        if seed_db_from(&sib_db, dir, path).is_ok() {
            break;
        }
    }

    // Seed the blob-keyed scan cache if not present yet.
    let scan_dst = dir.join("scan");
    if !scan_dst.exists() && !is_link(&scan_dst) {
        for (_, sib) in &siblings {
            let scan_src = sib.join(".ktesio/cache/scan");
            if is_link(&scan_src) || !scan_src.is_file() {
                continue;
            }
            let tmp = dir.join(format!("scan.seed-{}.tmp", std::process::id()));
            let Ok(mut src) = std::fs::File::open(&scan_src) else {
                continue;
            };
            let Ok(mut dst) = std::fs::File::create_new(&tmp) else {
                // A collision belongs to someone else. Leave it untouched.
                break;
            };
            let copied = std::io::copy(&mut src, &mut dst);
            drop(dst);
            if copied.is_ok() && std::fs::rename(&tmp, &scan_dst).is_ok() {
                break;
            }
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

fn seed_db_from(sib_db: &Path, dir: &Path, path: &Path) -> Result<()> {
    let src = Connection::open_with_flags(
        sib_db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    harden(&src)?;
    src.busy_timeout(std::time::Duration::from_millis(250))?;
    if schema(&src)? != Some(SCHEMA) {
        return Err(Error("sibling schema differs".into()));
    }
    let has_rows: bool = src
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM files) OR EXISTS(SELECT 1 FROM recs)",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has_rows {
        return Err(Error("sibling index empty".into()));
    }
    let tmp = dir.join(format!("{DB_FILE}.seed-{}.tmp", std::process::id()));
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            for suf in ["-wal", "-shm", "-journal"] {
                let mut s = self.0.as_os_str().to_os_string();
                s.push(suf);
                let _ = std::fs::remove_file(PathBuf::from(s));
            }
        }
    }
    let _cleanup = Cleanup(tmp.clone());
    let _ = std::fs::remove_file(&tmp);
    let tmp_str = tmp
        .to_str()
        .ok_or_else(|| Error("non-utf8 seed path".into()))?;
    src.execute("VACUUM INTO ?1", [tmp_str])?;
    drop(src);

    // Strip sibling checkout-local run state and checkout-specific meta keys.
    {
        let mut dst = Connection::open(&tmp)?;
        harden(&dst)?;
        let tx = dst.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // Equal size and mtime across worktrees can hide different bytes.
        // SMUDGED forces a local hash check while retaining reusable symbols.
        tx.execute("UPDATE files SET mtime = -1", [])?;
        for t in SEED_CLEAR_TABLES {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                    [t],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if exists {
                tx.execute(&format!("DELETE FROM \"{t}\""), [])?;
            }
        }
        tx.execute(
            "DELETE FROM meta WHERE k NOT IN ('schema', 'embed_model', 'embed_file', 'embed_print', 'tidy_slices')",
            [],
        )?;
        tx.commit()?;
    }

    std::fs::rename(&tmp, path)?;
    Ok(())
}

impl Store {
    /// Open (or create) the cache under `root/.ktesio/cache/`.
    pub fn open(root: &Path) -> Result<Store> {
        opening(root);
        if let Some(rel) = linked_dir(root) {
            return Err(Error(format!(
                "{rel} is a symlink; ktb keeps its cache in a real folder inside the repo: \
                 remove the link (git rm --cached {rel}, if it is committed) and run ktb again"
            )));
        }
        let dir = root.join(".ktesio/cache");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(DB_FILE);
        // The usual open: a cache this machine made. Anything else is
        // settled under the lock, one ktb at a time.
        let lock = if vetted(&dir, &path) {
            None
        } else {
            let l = VetLock::take(&dir)?;
            match std::fs::symlink_metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    // A new cache replays no write-ahead log it did not
                    // write; under the lock no other ktb is making it.
                    for n in ["-wal", "-shm"] {
                        let _ = std::fs::remove_file(dir.join(format!("{DB_FILE}{n}")));
                    }
                    seed_from_sibling(root, &dir, &path);
                }
                _ if vetted(&dir, &path) => {}
                _ => {
                    if let Some((to, why, fix)) = untrusted(root, &path)? {
                        move_aside(&dir, &path, to)?;
                        eprintln!(
                            "ktb: {why}, so it was moved to .ktesio/cache/{to} and a new one started. \
                             It holds run state (plans, tasks, spend): if it is yours and you want that back, {fix}, \
                             then move it, its -wal and its -shm back over {DB_FILE}"
                        );
                    }
                }
            }
            Some(l)
        };
        let conn = Connection::open(&path)?;
        harden(&conn)?;
        if lock.is_some() {
            mark(root, &path);
        }
        drop(lock);
        conn.busy_timeout(BUSY)?;
        wal(&conn)?;
        conn.execute_batch(
            "PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY;
             PRAGMA mmap_size=268435456; PRAGMA cache_size=-32000;",
        )?;
        // Else the log keeps the size of the largest write (a full sync's is
        // the index's) for as long as a `ktb mcp` has the cache open.
        conn.pragma_update(None, "journal_size_limit", WAL_KEPT)?;
        let opened = file_id(&path);
        let mut s = Store {
            conn,
            path,
            opened,
            unwritable: None,
        };
        s.migrate()?;
        Ok(s)
    }

    /// [`Store::open`] for a command that only reads. A cache that can't be
    /// written is opened read-only; where there is none to read (or only one
    /// this ktb can't use: not vetted, or an older schema), the store is in
    /// memory, empty. Either way `unwritable` says why. Never a file
    /// somewhere else: in a shared temp folder another user could plant it.
    pub fn open_to_read(root: &Path) -> Result<Store> {
        let why = match Store::open(root) {
            Err(e) if e.is_unwritable() => e.0,
            r => return r,
        };
        let mut s = Store::memory()?;
        if let Some(conn) = open_read_only(root) {
            // Damage is said as ever. A cache with no schema, or none that
            // SQLite opens for this user, holds nothing to read.
            let found = conn.map_err(Error::from).and_then(|c| Ok((schema(&c)?, c)));
            match found {
                Err(e) if e.is_damaged() => return Err(e),
                Ok((v, conn)) if v >= Some(SCHEMA) => {
                    refuse_newer(&conn)?;
                    s.path = root.join(".ktesio/cache").join(DB_FILE);
                    s.opened = file_id(&s.path);
                    s.conn = conn;
                }
                _ => {}
            }
        }
        s.unwritable = Some(why);
        Ok(s)
    }

    /// Whether this is no cache file but an index kept in memory.
    pub fn in_memory(&self) -> bool {
        self.opened.is_none() && self.path.as_os_str() == MEMORY
    }

    /// How long to wait for another connection's lock, in place of [`BUSY`].
    pub fn patience(&self, wait: std::time::Duration) -> Result<()> {
        Ok(self.conn.busy_timeout(wait)?)
    }

    /// Whether the file this store opened is no longer at its path:
    /// deleted (`rm -rf .ktesio/cache`, `git clean -fdx`), replaced by
    /// another file, or turned into a symlink. In WAL mode SQLite keeps
    /// taking writes into a deleted file, so a long-lived holder (the MCP
    /// server) asks this before each call and opens the cache again. One
    /// lstat; never true for an in-memory store.
    pub fn moved(&self) -> bool {
        self.opened.is_some()
            && match std::fs::symlink_metadata(&self.path) {
                Ok(m) if !m.file_type().is_symlink() => id_of(&m, &self.path) != self.opened,
                _ => true,
            }
    }

    /// An in-memory store: for tests, and to read from when there is no
    /// cache and none can be made.
    pub fn memory() -> Result<Store> {
        let conn = Connection::open_in_memory()?;
        harden(&conn)?;
        let mut s = Store {
            conn,
            path: PathBuf::from(MEMORY),
            opened: None,
            unwritable: None,
        };
        s.migrate()?;
        Ok(s)
    }

    fn migrate(&mut self) -> Result<()> {
        self.conn.execute_batch(STATE_DDL)?;
        // Additive state migrations for caches made by earlier builds.
        for (t, c, decl) in [
            ("outcomes", "wasted", "INTEGER NOT NULL DEFAULT 0"),
            ("outcomes", "host", "TEXT NOT NULL DEFAULT ''"),
            ("outcomes", "model", "TEXT NOT NULL DEFAULT ''"),
            ("outcomes", "usd", "REAL NOT NULL DEFAULT 0"),
            ("outcomes", "note", "TEXT NOT NULL DEFAULT ''"),
            ("outcomes", "lang", "TEXT NOT NULL DEFAULT ''"),
            ("goal_runs", "counted", "INTEGER NOT NULL DEFAULT 1"),
            ("goal_runs", "ask", "TEXT NOT NULL DEFAULT ''"),
            ("goal_runs", "answer", "TEXT NOT NULL DEFAULT ''"),
            ("goal_runs", "ask_at", "INTEGER NOT NULL DEFAULT 0"),
            ("goal_runs", "ask_part", "TEXT NOT NULL DEFAULT ''"),
            ("slices", "untracked", "TEXT NOT NULL DEFAULT ''"),
            ("tasks", "risk", "INTEGER NOT NULL DEFAULT 0"),
            ("tasks", "mat", "TEXT NOT NULL DEFAULT ''"),
        ] {
            let has: bool = self
                .conn
                .prepare(&format!(
                    "SELECT 1 FROM pragma_table_info('{t}') WHERE name=?1"
                ))?
                .exists([c])?;
            if !has {
                self.conn
                    .execute_batch(&format!("ALTER TABLE {t} ADD COLUMN {c} {decl};"))?;
            }
        }
        // Migrate `team` table to include `lang` in its primary key without losing existing rows.
        let team_has_lang: bool = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('team') WHERE name='lang'")?
            .exists([])?;
        if !team_has_lang {
            self.conn.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE team_v2(
                   member TEXT NOT NULL, kind TEXT NOT NULL, lang TEXT NOT NULL DEFAULT '',
                   tier TEXT NOT NULL, n INTEGER NOT NULL, first INTEGER NOT NULL,
                   tokens INTEGER NOT NULL, usd REAL NOT NULL,
                   PRIMARY KEY(member, kind, lang, tier)) WITHOUT ROWID;
                 INSERT INTO team_v2(member, kind, lang, tier, n, first, tokens, usd)
                   SELECT member, kind, '', tier, n, first, tokens, usd FROM team;
                 DROP TABLE team;
                 ALTER TABLE team_v2 RENAME TO team;
                 COMMIT;",
            )?;
        }
        self.tidy_slices()?;
        self.rebuild_stale(false)?;
        Ok(())
    }

    /// Drop and rebuild the index tables when the cache holds an older
    /// schema than this build's. A newer one is kept, for [`refuse_newer`]
    /// to report, unless `force`: `ktb sync --full`, the deliberate way
    /// back to an older `ktb`. State stays. Returns whether it rebuilt.
    /// Open does this, and so does every sync: a `ktb` of another version
    /// may have rebuilt the index while this one has the cache open.
    pub fn rebuild_stale(&mut self, force: bool) -> Result<bool> {
        let keep = |conn: &Connection| -> Result<bool> {
            let v = schema(conn)?;
            Ok(v == Some(SCHEMA) || (!force && v > Some(SCHEMA)))
        };
        if keep(&self.conn)? {
            return Ok(false);
        }
        // The index is rebuildable: drop it and start over. State stays.
        // Take the write lock first (waiting on another `ktb`), then look
        // again: that one may have rebuilt it meanwhile.
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if keep(&tx)? {
            return Ok(false);
        }
        for t in INDEX_TABLES {
            tx.execute_batch(&format!("DROP TABLE IF EXISTS \"{t}\";"))?;
        }
        tx.execute_batch(INDEX_DDL)?;
        tx.execute(
            "INSERT INTO meta(k, v) VALUES('schema', ?1) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            [SCHEMA.to_string()],
        )?;
        tx.execute(
            "DELETE FROM meta WHERE k IN ('gen', 'synced', 'rec_print')",
            [],
        )?;
        stamp(&tx, force)?;
        tx.commit()?;
        Ok(true)
    }

    /// Once per cache: tidy what earlier builds left in the run state.
    /// Their re-plans gave a task a new row at the same position instead
    /// of continuing it, and no slice stopped being open when its tasks
    /// were done. Of the copies of one task, the done one stays, else the
    /// one tried most; a slice whose tasks are all done is done.
    fn tidy_slices(&mut self) -> Result<()> {
        const KEY: &str = "tidy_slices";
        if self.meta(KEY).unwrap_or(None).is_some() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM tasks WHERE status!='done' AND EXISTS (
                 SELECT 1 FROM tasks d
                 WHERE d.slice=tasks.slice AND d.idx=tasks.idx AND d.id!=tasks.id
                   AND trim(d.goal)=trim(tasks.goal)
                   AND (d.status='done' OR d.attempts>tasks.attempts
                        OR (d.attempts=tasks.attempts AND d.id<tasks.id)));
             UPDATE slices SET status='done' WHERE status='open'
                 AND EXISTS (SELECT 1 FROM tasks WHERE slice=slices.id)
                 AND NOT EXISTS (SELECT 1 FROM tasks WHERE slice=slices.id AND status!='done');",
        )?;
        tx.execute(
            "INSERT INTO meta(k, v) VALUES(?1, '1') ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            [KEY],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn meta(&self, k: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta(&self, k: &str, v: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(k, v) VALUES(?1, ?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            params![k, v],
        )?;
        Ok(())
    }

    /// Generation counter: bumped on every sync that changed something, so
    /// cached packs keyed on it never go stale.
    pub fn generation(&self) -> Result<u64> {
        Ok(self.meta("gen")?.and_then(|s| s.parse().ok()).unwrap_or(0))
    }

    /// Open the memory-mapped quantized vector slab if present and matching
    /// this store's current generation. Returns `None` for in-memory stores or
    /// when missing/stale/corrupt so callers fall back to SQLite `emb`.
    pub fn open_vector_slab(&self) -> Option<VectorSlab> {
        if self.path == Path::new(MEMORY) {
            return None;
        }
        let generation = self.generation().ok()?;
        slab::open(&self.path, generation)
    }

    /// Atomically rebuild `.ktesio/cache/vectors.slab` from SQLite `emb`.
    /// Best-effort: no-op for in-memory or read-only stores.
    pub fn sync_vector_slab(&self) -> bool {
        if self.path == Path::new(MEMORY) || self.unwritable.is_some() {
            return false;
        }
        let Ok(generation) = self.generation() else {
            return false;
        };
        slab::rebuild(&self.conn, &self.path, generation)
    }

    pub fn bump_generation(&self) -> Result<u64> {
        let tx = self.conn.unchecked_transaction()?;
        let g = bump_generation(&tx)?;
        tx.commit()?;
        Ok(g)
    }

    /// SQLite's `quick_check`, stopped at the first problem: `None` when the
    /// file is sound, else what is wrong. A busy or I/O error is not
    /// damage. Reads every page, so only doctor calls it.
    pub fn damage(&self) -> Option<String> {
        match self
            .conn
            .query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0))
        {
            Ok(s) if s == "ok" => None,
            Ok(s) => Some(s),
            Err(e) if damaged(&e) => Some(e.to_string()),
            Err(_) => None,
        }
    }

    pub fn counts(&self) -> Result<(u64, u64, u64, u64)> {
        let c = |t: &str| -> Result<u64> {
            let n: i64 = self
                .conn
                .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))?;
            Ok(n as u64)
        };
        Ok((c("files")?, c("syms")?, c("edges")?, c("emb")?))
    }

    pub fn cached_pack(&self, key: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT out FROM packs WHERE key=?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn put_pack(&self, key: i64, out: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO packs(key, out) VALUES(?1, ?2)",
            params![key, out],
        )?;
        Ok(())
    }
}

/// Bump the generation counter and clear the pack cache on `conn`, in one
/// statement each so no other writer's bump is lost. Run it inside the
/// transaction that changed the index, so the data and the cache it
/// invalidates commit together or not at all.
pub fn bump_generation(conn: &Connection) -> Result<u64> {
    let g: i64 = conn.query_row(
        "INSERT INTO meta(k, v) VALUES('gen', '1') \
         ON CONFLICT(k) DO UPDATE SET v = CAST(CAST(v AS INTEGER) + 1 AS TEXT) \
         RETURNING CAST(v AS INTEGER)",
        [],
        |r| r.get(0),
    )?;
    conn.execute("DELETE FROM packs", [])?;
    Ok(g as u64)
}

/// The schema of the index tables on `conn`: `None` when it is not named,
/// or not as a number.
fn schema(conn: &Connection) -> Result<Option<i64>> {
    let v: Option<String> = conn
        .query_row("SELECT v FROM meta WHERE k='schema'", [], |r| r.get(0))
        .optional()?;
    Ok(v.and_then(|s| s.parse().ok()))
}

/// Whether the index tables on `conn` are this build's schema. Run it
/// inside a write transaction to know they stay so until it ends.
pub fn current(conn: &Connection) -> Result<bool> {
    Ok(schema(conn)? == Some(SCHEMA))
}

/// An error when the index on `conn` has a newer schema than this build's:
/// a newer `ktb` made it, and rebuilding it here would have the two take
/// turns at it. Names both versions and the ways out. Run state reads and
/// writes do not need it: those tables only ever gain columns (dec-c01ssz).
pub fn refuse_newer(conn: &Connection) -> Result<()> {
    let Some(theirs) = schema(conn)?.filter(|v| *v > SCHEMA) else {
        return Ok(());
    };
    let by = written_by(conn)
        .filter(|v| newer(v, VERSION))
        .map_or("a newer ktb".into(), |v| format!("ktb {v}"));
    Err(Error(format!(
        "index: {by} made .ktesio/cache/{DB_FILE} (schema {theirs}) and this is ktb {VERSION} (schema {SCHEMA}), so it was left alone. \
         Run `ktb update` (or move the mise pin), then restart any session whose `ktb mcp` is older. \
         To stay on ktb {VERSION}, run its `ktb sync --full`: it rebuilds the index and keeps the run state"
    )))
}

/// Name this `ktb` as the writer of the cache in [`META_KTB`], inside the
/// transaction that writes: when the stored version is older, missing or
/// no version, or whatever it is when `force` takes a newer one's place.
pub fn stamp(conn: &Connection, force: bool) -> Result<()> {
    let by = written_by(conn);
    let keep = |v: &str| v == VERSION || (!force && newer(v, VERSION));
    if !by.as_deref().is_some_and(keep) {
        conn.execute(
            "INSERT INTO meta(k, v) VALUES(?1, ?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            [META_KTB, VERSION],
        )?;
    }
    Ok(())
}

/// Build an FTS5 MATCH expression from free text: distinct words of 2+
/// characters, quoted and OR-ed. `None` when nothing is left.
pub fn fts_query(text: &str, max_terms: usize) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    let mut terms = Vec::new();
    for w in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 2)
    {
        let w = w.to_lowercase();
        if STOP.contains(&w.as_str()) || !seen.insert(w.clone()) {
            continue;
        }
        terms.push(format!("\"{w}\""));
        if terms.len() >= max_terms {
            break;
        }
    }
    (!terms.is_empty()).then(|| terms.join(" OR "))
}

/// Words too common to rank on.
pub const STOP: &[&str] = &[
    "a", "an", "the", "and", "or", "of", "to", "in", "on", "for", "with", "is", "it", "be", "as",
    "at", "by", "we", "so", "do", "if", "add", "make", "use", "new", "fix", "this", "that", "from",
    "into", "when", "should", "can", "all", "any", "our", "its", "not", "but", "are", "was",
    "will", "has", "have", "get", "set",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_and_rebuilds() {
        let s = Store::memory().unwrap();
        assert_eq!(s.generation().unwrap(), 0);
        s.bump_generation().unwrap();
        assert_eq!(s.generation().unwrap(), 1);
        s.conn
            .execute(
                "INSERT INTO sym_fts(rowid, words) VALUES(7, 'parse config file')",
                [],
            )
            .unwrap();
        let q = fts_query("Parse the CONFIG", 8).unwrap();
        assert_eq!(q, "\"parse\" OR \"config\"");
        let id: i64 = s
            .conn
            .query_row(
                "SELECT rowid FROM sym_fts WHERE sym_fts MATCH ?1",
                [q],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(id, 7);
        s.conn
            .execute("DELETE FROM sym_fts WHERE rowid=7", [])
            .unwrap();
        assert_eq!(s.counts().unwrap(), (0, 0, 0, 0));
        assert!(fts_query("a to the", 8).is_none());
    }

    /// int-gr9eha#ac5: only "not a database" and "malformed" name the file
    /// as damaged. int-t3qgk5#ac8: a full disk, a read-only cache and a
    /// failed write or read are named, with the free space and what to do;
    /// busy and locked keep the plain message.
    #[test]
    fn only_damage_names_the_remedy() {
        let sq = |c: i32| rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(c), None);
        for c in [rusqlite::ffi::SQLITE_CORRUPT, rusqlite::ffi::SQLITE_NOTADB] {
            let e = Error::from(sq(c));
            assert!(e.is_damaged(), "{e}");
            assert!(
                e.0.starts_with("index: .ktesio/cache/index.db is damaged ("),
                "{e}"
            );
            let m = sql_error("state", &sq(c));
            assert!(
                m.starts_with("state: .ktesio/cache/index.db is damaged (")
                    && m.ends_with(DAMAGED_REMEDY),
                "{m}"
            );
        }
        for c in [rusqlite::ffi::SQLITE_BUSY, rusqlite::ffi::SQLITE_LOCKED] {
            let e = Error::from(sq(c));
            assert!(!e.is_damaged() && !e.is_unwritable(), "{e}");
            assert!(!e.0.contains("damaged"), "{e}");
            assert_eq!(sql_error("state", &sq(c)), format!("state: {}", sq(c)));
        }
        opening(Path::new(env!("CARGO_MANIFEST_DIR")));
        std::thread::spawn(|| opening(Path::new("missing-other-checkout")))
            .join()
            .unwrap();
        for (c, why, fix) in [
            (
                rusqlite::ffi::SQLITE_FULL,
                "the disk is full",
                "free some space",
            ),
            (
                rusqlite::ffi::SQLITE_READONLY,
                "read-only for this user",
                "make the folder writable",
            ),
            (
                rusqlite::ffi::SQLITE_IOERR_WRITE,
                "refused it",
                "free some space",
            ),
            (
                rusqlite::ffi::SQLITE_CANTOPEN,
                "refused it",
                "make the folder writable",
            ),
            (
                rusqlite::ffi::SQLITE_IOERR_READ,
                "the disk failed to read",
                "check the disk",
            ),
        ] {
            let e = Error::from(sq(c));
            assert!(!e.is_damaged(), "{e}");
            assert_eq!(e.is_unwritable(), c != rusqlite::ffi::SQLITE_IOERR_READ);
            assert!(e.0.contains(why) && e.0.contains(fix), "{e}");
            assert!(cfg!(windows) || e.0.contains("B free)"), "{e}");
            assert!(sql_error("state", &sq(c)).starts_with("state: "));
        }
        for (kind, why) in [
            (std::io::ErrorKind::StorageFull, "the disk is full"),
            (std::io::ErrorKind::ReadOnlyFilesystem, "read-only"),
            (std::io::ErrorKind::PermissionDenied, "read-only"),
        ] {
            let e = Error::from(std::io::Error::from(kind));
            assert!(e.is_unwritable() && e.0.contains(why), "{e}");
        }
        assert!(DAMAGED_REMEDY.contains(DAMAGED_MOVE), "{DAMAGED_REMEDY}");
        assert_eq!(Store::memory().unwrap().damage(), None);
    }

    #[test]
    fn immutable_uri_strips_windows_verbatim_and_handles_unc() {
        assert_eq!(
            immutable_uri("/tmp/a%b?c#d/index.db", false),
            "file:/tmp/a%25b%3fc%23d/index.db?immutable=1"
        );
        assert_eq!(
            immutable_uri(r"C:\repo\.ktesio\cache\index.db", true),
            "file:/C:/repo/.ktesio/cache/index.db?immutable=1"
        );
        assert_eq!(
            immutable_uri(r"\\?\C:\repo\.ktesio\cache\index.db", true),
            "file:/C:/repo/.ktesio/cache/index.db?immutable=1"
        );
        assert_eq!(
            immutable_uri(r"\\?\C:\a#b\index.db", true),
            "file:/C:/a%23b/index.db?immutable=1"
        );
        assert_eq!(
            immutable_uri(r"\\?\UNC\srv\share\repo\index.db", true),
            "file://srv/share/repo/index.db?immutable=1"
        );
        assert_eq!(
            immutable_uri(r"\\srv\share\repo\index.db", true),
            "file://srv/share/repo/index.db?immutable=1"
        );
    }

    #[test]
    fn wal_logged_treats_non_notfound_errors_as_logged() {
        let dir = std::env::temp_dir().join(format!("ktesio-wal-logged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        struct Rm(PathBuf);
        impl Drop for Rm {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _rm = Rm(dir.clone());

        assert!(!wal_logged(&dir.join("missing-wal")));
        let empty = dir.join("empty-wal");
        std::fs::write(&empty, b"").unwrap();
        assert!(!wal_logged(&empty));
        let nonempty = dir.join("full-wal");
        std::fs::write(&nonempty, b"x").unwrap();
        assert!(wal_logged(&nonempty));
        // Stat under a regular file yields NotADirectory (not NotFound) on Unix:
        // must count as logged. Windows maps ERROR_PATH_NOT_FOUND to NotFound.
        #[cfg(unix)]
        assert!(wal_logged(&empty.join("index.db-wal")));
    }

    /// int-gc2p19#ac2: seeding copies index tables and embeddings from a
    /// vetted, same-schema sibling via VACUUM INTO, clears all checkout-local
    /// run-state tables and meta keys, vets the new file, and skips unvetted
    /// or schema-mismatched siblings.
    #[test]
    fn seed_from_sibling_strips_run_state_and_enforces_vetting_and_schema() {
        let base = std::env::temp_dir().join(format!("ktesio-store-seed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Guard(base.clone());
        let main = base.join("main");
        std::fs::create_dir_all(&main).unwrap();
        let git_in = |dir: &Path, args: &[&str]| {
            let o = std::process::Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(o.status.success(), "git {args:?}: {o:?}");
        };
        git_in(&main, &["init", "-q"]);
        git_in(&main, &["config", "user.email", "t@example.com"]);
        git_in(&main, &["config", "user.name", "T"]);
        std::fs::write(main.join("a.txt"), "hi\n").unwrap();
        git_in(&main, &["add", "a.txt"]);
        git_in(&main, &["commit", "-qm", "init"]);

        {
            let s = Store::open(&main).unwrap();
            s.conn
                .execute(
                    "INSERT INTO files(path, hash, size, mtime, lang, lines, doc, tokens, eh) \
                     VALUES('src/a.rs', 42, 10, 100, 'rust', 1, 'doc', X'', 7)",
                    [],
                )
                .unwrap();
            s.conn
                .execute(
                    "INSERT INTO syms(file, name, kind, sig, line, exported, doc) \
                     SELECT id, 'foo', 'fn', 'fn foo()', 1, 0, '' FROM files",
                    [],
                )
                .unwrap();
            s.conn
                .execute("INSERT INTO emb(h, v) VALUES(7, X'01020304')", [])
                .unwrap();
            s.conn
                .execute("INSERT INTO packs(key, out) VALUES(1, '{}')", [])
                .unwrap();
            s.conn
                .execute(
                    "INSERT INTO slices(id, intent, at, base, status) VALUES('slc-1', 'int-1', 1, 'abc', 'open')",
                    [],
                )
                .unwrap();
            s.conn
                .execute(
                    "INSERT INTO goal_runs(id, goal, at, max_usd, max_tokens, status) \
                     VALUES('gol-1', 'g', 1, 1.0, 100, 'open')",
                    [],
                )
                .unwrap();
            s.conn
                .execute(
                    "INSERT INTO spend(run, at, what, tokens, usd, open) VALUES('gol-1', 1, 'x', 5, 0.1, 0)",
                    [],
                )
                .unwrap();
            s.conn
                .execute("INSERT INTO verify_cache(key, at) VALUES(99, 1)", [])
                .unwrap();
            s.set_meta("embed_model", "m1").unwrap();
            s.set_meta("embed_file", "f1").unwrap();
            s.set_meta("embed_print", "p1").unwrap();
            s.set_meta("synced", "deadbeef").unwrap();
            s.set_meta("gen", "9").unwrap();
            s.set_meta("member", "alice").unwrap();
            s.set_meta("digest_at", "12345").unwrap();
        }

        // 1. Closed, vetted, same-schema sibling seeds cleanly.
        let wt1 = base.join("wt1");
        git_in(
            &main,
            &["worktree", "add", "-q", "-b", "wt1", wt1.to_str().unwrap()],
        );
        std::fs::write(main.join(".ktesio/cache/scan"), b"scan data").unwrap();
        let cache = wt1.join(".ktesio/cache");
        std::fs::create_dir_all(&cache).unwrap();
        let tmp = cache.join(format!("scan.seed-{}.tmp", std::process::id()));
        let sentinel = base.join("sentinel");
        std::fs::write(&sentinel, b"untouched").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&sentinel, &tmp).unwrap();
        #[cfg(not(unix))]
        std::fs::hard_link(&sentinel, &tmp).unwrap();
        let ws1 = Store::open(&wt1).unwrap();
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"untouched");
        assert!(tmp.exists());
        #[cfg(unix)]
        assert!(is_link(&tmp));
        assert!(!cache.join("scan").exists());
        assert!(vetted(&wt1.join(".ktesio/cache"), &ws1.path));
        let count = |s: &Store, t: &str| -> i64 {
            s.conn
                .query_row(&format!("SELECT count(*) FROM \"{t}\""), [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count(&ws1, "files"), 1);
        let seeded: (i64, i64, String) = ws1
            .conn
            .query_row(
                "SELECT mtime, hash, name FROM files JOIN syms ON syms.file = files.id",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(seeded, (-1, 42, "foo".to_owned()));
        assert_eq!(count(&ws1, "emb"), 1);
        for t in SEED_CLEAR_TABLES {
            assert_eq!(count(&ws1, t), 0, "table {t} should be cleared");
        }
        assert_eq!(ws1.meta("embed_model").unwrap().as_deref(), Some("m1"));
        assert_eq!(ws1.meta("embed_file").unwrap().as_deref(), Some("f1"));
        assert_eq!(ws1.meta("embed_print").unwrap().as_deref(), Some("p1"));
        for k in ["synced", "gen", "rec_print", "digest_at", "member"] {
            assert_eq!(ws1.meta(k).unwrap(), None, "meta {k} should be cleared");
        }
        drop(ws1);

        // A fresh destination without a collision gets the scan bytes.
        let fresh = base.join("fresh");
        std::fs::create_dir(&fresh).unwrap();
        seed_from_sibling(&wt1, &fresh, &fresh.join(DB_FILE));
        assert_eq!(std::fs::read(fresh.join("scan")).unwrap(), b"scan data");

        // 2. Unvetted sibling is skipped (remove vetting from main and wt1).
        std::fs::remove_file(main.join(".ktesio/cache").join(VETTED)).unwrap();
        std::fs::remove_file(wt1.join(".ktesio/cache").join(VETTED)).unwrap();
        let wt2 = base.join("wt2");
        git_in(
            &main,
            &["worktree", "add", "-q", "-b", "wt2", wt2.to_str().unwrap()],
        );
        let ws2 = Store::open(&wt2).unwrap();
        assert_eq!(count(&ws2, "files"), 0, "unvetted siblings must not seed");
        drop(ws2);

        // 3. Newer-schema sibling is skipped.
        mark(
            &main.join(".ktesio/cache"),
            &main.join(".ktesio/cache").join(DB_FILE),
        );
        {
            let ms = Store::open(&main).unwrap();
            ms.set_meta("schema", &(SCHEMA + 1).to_string()).unwrap();
        }
        let wt3 = base.join("wt3");
        git_in(
            &main,
            &["worktree", "add", "-q", "-b", "wt3", wt3.to_str().unwrap()],
        );
        let ws3 = Store::open(&wt3).unwrap();
        assert_eq!(
            count(&ws3, "files"),
            0,
            "newer-schema sibling must not seed"
        );
    }
}
