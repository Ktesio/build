//! `sync`: bring the cache in step with the working tree and `.ktesio/`.
//!
//! Driven by size and mtime, then content hash, so unchanged files cost a
//! `stat`; a racy mtime is stored smudged, so the file is hashed again.
//! Changed files are parsed in parallel; symbols, module edges, records,
//! embeddings and the generation bump that clears the pack cache are
//! updated in one transaction; a model change embeds everything again.
//! No model work: summaries come from doc comments and signatures.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ktesio_embed::{Fetch, Model, Vector, split_ident};
use ktesio_model::{
    Config, GitError, GitFault, GitRead, Kind, Repo, git, git_start, in_git, path_matches,
};
use ktesio_store::rusqlite::{OptionalExtension, params};
use ktesio_store::{Result, Store};
use rayon::prelude::*;
use serde::Serialize;
use xxhash_rust::xxh3::xxh3_64;

use crate::extract::{self, FileInfo, tok_hash};

/// Folders never indexed: dependencies, build output, caches.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "vendor",
    "third_party",
    "dist",
    "build",
    "target",
    "out",
    ".git",
    ".ktesio",
    "__pycache__",
    ".venv",
    "venv",
    "coverage",
    ".next",
    ".nuxt",
    ".svelte-kit",
    "Pods",
    "bin",
    "obj",
];

/// Generated-file suffixes.
const SKIP_SUFFIX: &[&str] = &[
    ".min.js",
    ".min.css",
    ".pb.go",
    "_pb2.py",
    ".g.cs",
    ".designer.cs",
    ".generated.ts",
    ".bundle.js",
];

/// Names too generic to link modules by.
const GENERIC: &[&str] = &[
    "new", "default", "from", "into", "get", "set", "run", "main", "init", "test", "len", "data",
    "value", "name", "type", "error", "result", "self", "this", "index", "item", "list", "map",
    "key", "next", "push", "pop", "clone", "copy", "update", "create", "delete", "read", "write",
    "open", "close", "start", "stop", "call", "apply", "parse", "format", "load", "save", "handle",
    "build", "render", "props", "state", "string", "number", "object",
];

const AMBIGUOUS: usize = 8;

#[derive(Debug, Default, Serialize)]
pub struct SyncOut {
    /// Files parsed because they changed.
    pub files: usize,
    pub removed: usize,
    pub symbols: u64,
    pub edges: u64,
    /// New vectors computed (cached vectors are reused).
    pub embedded: usize,
    /// Records added, changed or removed.
    pub records: usize,
    /// Active records whose paths cover a changed file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub affected: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced: Option<String>,
    pub embeddings: String,
    pub ms: u64,
    /// Status moves `sync` wrote for commits ktb didn't make.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<ktesio_model::Move>,
    /// What this sync could not do. Git did not list the files, or another
    /// sync held the index (see [`sync_to_read`]), so the index was kept as
    /// it is; or files could not be read, so it keeps what it held of them;
    /// or `.ktesio/cache/moved` could not be
    /// saved: the moves stand, and the next sync reads the same commits
    /// again. Names the moves not made too, when a newer ktb wrote what this
    /// one can't read in them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    /// Nothing was synced and nothing is indexed.
    #[serde(skip)]
    pub empty: bool,
}

impl SyncOut {
    /// For a command that answers from the index: what to say of an answer
    /// from an index that was not brought up to date. An error when
    /// there is nothing in it, as "no match" would be no answer.
    pub fn usable(self) -> Result<Option<String>> {
        match self.warning {
            Some(w) if self.empty => Err(ktesio_store::Error(w)),
            w => Ok(w),
        }
    }
}

/// What a command that only reads has to say of the index it answers from.
#[derive(Debug, Default)]
pub struct Said {
    /// Why the index could not be brought up to date, when the answer comes
    /// from it as last synced.
    pub stale: Option<String>,
    /// Anything else the reader should know: see [`SyncOut::warning`], or
    /// that the index is one in memory.
    pub warning: Option<String>,
}

/// Bring the index in step for a command that only reads, from a store of
/// [`Store::open_to_read`] or the one a server keeps. When the cache can't
/// be written, the index answers as it was last synced. With nothing in it,
/// "no match" would be no answer: `store` becomes an index in memory.
pub fn sync_to_read(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    models: &mut Models,
) -> Result<Said> {
    let why = match &store.unwritable {
        Some(why) => why.clone(),
        None => match sync_with(repo, cfg, store, false, models, Fetch::Quick) {
            Err(e) if e.is_unwritable() => e.0,
            Err(e) if e.is_busy() && ktesio_store::current(&store.conn)? => {
                return Ok(Said {
                    stale: None,
                    warning: kept(store, cfg, HELD, None, Instant::now())?.usable()?,
                });
            }
            r => {
                return Ok(Said {
                    stale: None,
                    warning: r?.usable()?,
                });
            }
        },
    };
    if !store.in_memory() {
        if !bare(store)? {
            let at = meta(&store.conn, "synced")?
                .map_or(String::new(), |h| format!(" at {}", &h[..h.len().min(12)]));
            return Ok(Said {
                stale: Some(format!("{why}. Answered from the index as last synced{at}")),
                warning: None,
            });
        }
        *store = Store::memory()?;
        store.unwritable = Some(why.clone());
    }
    let out = sync_with(repo, cfg, store, false, models, Fetch::No)?.usable()?;
    let mut warning =
        format!("{why}. Answered from an index built in memory, without this checkout's run state");
    if let Some(w) = out {
        warning = format!("{w}. {warning}");
    }
    Ok(Said {
        stale: None,
        warning: Some(warning),
    })
}

/// Nothing is indexed: before the first sync, and after the open that
/// rebuilt the index for this ktb's schema.
fn bare(store: &Store) -> Result<bool> {
    Ok(store.conn.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM files) AND NOT EXISTS(SELECT 1 FROM recs)",
        [],
        |r| r.get(0),
    )?)
}

pub fn skipped(path: &str, extra: &[String]) -> bool {
    path.split('/')
        .rev()
        .skip(1)
        .any(|seg| SKIP_DIRS.contains(&seg) || (seg.starts_with('.') && seg.len() > 1))
        || SKIP_SUFFIX.iter().any(|s| path.ends_with(s))
        || extra.iter().any(|p| path_matches(p, path))
}

fn indexable(path: &str) -> bool {
    crate::lang::Lang::for_path(path).is_some()
        || path.ends_with(".css")
        || path.ends_with(".scss")
        || path.ends_with(".less")
}

/// Repo files to index: tracked plus untracked-not-ignored, as git lists
/// them. Only a folder outside git is walked: in a checkout a walk would
/// take in the files git ignores, so a git that fails is an error.
pub fn list_files(root: &Path, extra: &[String]) -> std::result::Result<Vec<String>, GitError> {
    Ok(listed(root, extra)?.0)
}

/// [`list_files`], with the folders of a walk that could not be listed: what
/// is in them is unknown, not gone.
fn listed(
    root: &Path,
    extra: &[String],
) -> std::result::Result<(Vec<String>, Vec<String>), GitError> {
    let mut blind = Vec::new();
    let mut out: Vec<String> = match git(root, &["ls-files", "-z", "-co", "--exclude-standard"]) {
        Ok(s) => s
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect(),
        Err(e) if in_git(root) => return Err(e),
        Err(_) => {
            let mut v = Vec::new();
            walk(root, root, &mut v, &mut blind);
            v
        }
    };
    out.retain(|p| indexable(p) && !skipped(p, extra));
    out.sort_unstable();
    out.dedup();
    Ok((out, blind))
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>, blind: &mut Vec<String>) {
    let rel = |p: &Path| {
        p.strip_prefix(root)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
    };
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            if e.kind() != ErrorKind::NotFound || dir == root {
                blind.extend(rel(dir));
            }
            return;
        }
    };
    for e in rd {
        let Ok(e) = e else {
            blind.extend(rel(dir));
            return;
        };
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            if !SKIP_DIRS.contains(&name.as_ref()) && !name.starts_with('.') {
                walk(root, &p, out, blind);
            }
        } else if ft.is_file() {
            out.extend(rel(&p));
        }
    }
}

fn mtime(m: &fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

/// Stored for a racy mtime in place of it, so the next sync hashes the
/// file again; `mtime` never gives it.
const SMUDGED: i64 = -1;

/// dec-0cr82d's racy rule, for an mtime in ns: in whole seconds and less
/// than 2 s before `start` (or after it). On a file system with one- or
/// two-second times, an edit that keeps the size within that second keeps
/// the mtime too, so the stored mtime could not tell it apart.
fn racy(mt: i64, start: i64) -> bool {
    const NS: i64 = 1_000_000_000;
    mt % NS == 0 && mt > start - 2 * NS
}

fn now_nanos() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Why the model is off when `[index] model` turns it off.
const OFF: &str = "off in ktesio.toml";

/// What a sync that fetched no model says about it.
const NOT_FETCHED: &str = "model not fetched: run ktb sync";

/// [`NOT_FETCHED`] with the reason a fetch failed.
fn not_fetched(why: &str) -> String {
    format!("model not fetched: {why}; run ktb sync")
}

/// Fetch the model `cfg` names with the full limits when it is not on this
/// machine yet, as `ktb init` does after writing its files. `None` when
/// there is nothing to fetch: the model is off, its file is there, or it is
/// a local folder, which no command fetches. Otherwise the reply for
/// `embeddings`: `on (<model>)`, or `off (...)` saying why it was not
/// fetched.
pub fn fetch_model(cfg: &Config) -> Option<std::result::Result<String, String>> {
    let spec = cfg.index.model.trim();
    if spec.is_empty() || spec == "off" || is_local(spec) || ktesio_embed::file_id(spec).is_some() {
        return None;
    }
    Some(match ktesio_embed::open_with(spec, Fetch::Full) {
        Ok(_) => Ok(format!("on ({spec})")),
        Err(e) => Err(format!("off ({})", not_fetched(&e.0))),
    })
}

/// A model spec that names a folder on this machine, not a hub model.
fn is_local(spec: &str) -> bool {
    Path::new(spec).is_absolute() || spec.starts_with('.')
}

/// Load the embedding model named in config, fetching a missing hub model
/// as `how` allows. A sync another command runs ([`Fetch::Quick`]) tries at
/// most once an hour, so an offline machine pays about 3 s an hour; `ktb
/// sync` and MCP sync ([`Fetch::Full`]) always try. A hub model that is not
/// there and was not fetched reports [`NOT_FETCHED`].
pub fn model(store: &Store, cfg: &Config, how: Fetch) -> std::result::Result<Model, String> {
    let store = &store.conn;
    let spec = cfg.index.model.trim();
    if spec.is_empty() || spec == "off" {
        return Err(OFF.into());
    }
    let how = match how {
        Fetch::Quick => {
            let last: i64 = store
                .query_row("SELECT v FROM meta WHERE k='embed_try'", [], |r| {
                    r.get::<_, String>(0)
                })
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            if now_secs() - last > 3600 {
                Fetch::Quick
            } else {
                Fetch::No
            }
        }
        how => how,
    };
    match ktesio_embed::open_with(spec, how) {
        Ok(m) => Ok(m),
        Err(e) => {
            if how != Fetch::No {
                let _ = store.execute(
                    "INSERT INTO meta(k, v) VALUES('embed_try', ?1) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
                    [now_secs().to_string()],
                );
            }
            if is_local(spec) || how == Fetch::Full || ktesio_embed::file_id(spec).is_some() {
                Err(e.0)
            } else if how == Fetch::No {
                Err(NOT_FETCHED.into())
            } else {
                Err(not_fetched(&e.0))
            }
        }
    }
}

/// The embedding model, kept once loaded: a sync loads it only when it has
/// something to embed, and the search after it, or the next call of an MCP
/// server, reuses it while `[index] model` and the identity of its file
/// ([`ktesio_embed::file_id`]) stay the same.
#[derive(Default)]
pub struct Models {
    held: Option<(String, Model)>,
}

impl Models {
    /// The model `cfg` names, as [`model`] loads it without fetching, or the
    /// one kept when it is still that file. `None` when the vectors in the
    /// index are another file's: a sync that changes the model has not
    /// landed, and the two share no space.
    pub fn get(&mut self, store: &Store, cfg: &Config) -> Option<&Model> {
        let m = self.load(cfg, || model(store, cfg, Fetch::No)).ok()?;
        (store.meta("embed_file").ok()?? == m.file).then_some(m)
    }

    /// The kept model when it is still the one `cfg` names, else `open`'s.
    fn load(
        &mut self,
        cfg: &Config,
        open: impl FnOnce() -> std::result::Result<Model, String>,
    ) -> std::result::Result<&Model, String> {
        let spec = cfg.index.model.trim();
        if spec.is_empty() || spec == "off" {
            return Err(OFF.into());
        }
        let kept = self.held.as_ref().is_some_and(|(s, m)| {
            s == spec && ktesio_embed::file_id(spec).as_deref() == Some(m.file.as_str())
        });
        if !kept {
            self.held = None;
            self.held = Some((spec.to_string(), open()?));
        }
        Ok(&self.held.as_ref().expect("kept").1)
    }

    fn held(&self) -> Option<&Model> {
        self.held.as_ref().map(|(_, m)| m)
    }
}

/// What a sync's read of one listed file came to, when it is not as indexed.
enum Seen<'a> {
    Parsed(Parsed),
    /// Not for the index: a link out of the repo or to nothing, no regular
    /// file, or over `max_file_kb`. Its row goes.
    Refused(&'a str),
    /// Not there, or not for this user to read. Its row goes, unless every
    /// file went at once.
    Lost(&'a str),
    /// The read failed, which says nothing of the file: its row stays.
    Failed(&'a str, std::io::Error),
}

fn is_loop(e: &std::io::Error) -> bool {
    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "ios"
    ))]
    const ELOOP: i32 = 62;
    #[cfg(target_os = "linux")]
    const ELOOP: i32 = 40;
    #[cfg(windows)]
    const ELOOP: i32 = 1921; // ERROR_CANT_RESOLVE_FILENAME
    #[cfg(not(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "ios",
        target_os = "linux",
        windows
    )))]
    const ELOOP: i32 = -1;
    e.raw_os_error() == Some(ELOOP)
}

impl<'a> Seen<'a> {
    fn error(root: &Path, path: &'a str, e: std::io::Error) -> Seen<'a> {
        let link =
            || fs::symlink_metadata(root.join(path)).is_ok_and(|m| m.file_type().is_symlink());
        match e.kind() {
            ErrorKind::InvalidInput => Seen::Refused(path),
            _ if is_loop(&e) => Seen::Refused(path),
            ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::PermissionDenied => {
                if link() {
                    Seen::Refused(path)
                } else {
                    Seen::Lost(path)
                }
            }
            _ => Seen::Failed(path, e),
        }
    }
}

struct Parsed {
    path: String,
    hash: i64,
    size: i64,
    mtime: i64,
    info: Option<FileInfo>,
}

pub fn sym_text(name: &str, kind: &str, sig: &str, doc: &str, path: &str) -> String {
    let stem = path.rsplit('/').next().unwrap_or(path);
    format!(
        "{} {kind} {sig} {doc} {}",
        split_ident(name),
        split_ident(stem)
    )
}

fn tokens_blob(t: &[u32]) -> Vec<u8> {
    t.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn blob_tokens(b: &[u8]) -> Vec<u32> {
    b.chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// Sync the cache before another command reads it. `full` re-parses every
/// file. A missing model is fetched with the short limits
/// ([`Fetch::Quick`]): `ktb sync` itself passes [`Fetch::Full`] to
/// [`sync_with`].
///
/// A `ktb` of another version may have rebuilt the index for its own
/// schema since this one opened the cache. An older one is rebuilt for this
/// build first; a newer one is an error that names both versions, and only
/// `full` rebuilds it. The write checks again under its lock, starting over
/// when the schema changed meanwhile.
///
/// A sync with nothing to do (no file, record or HEAD changed, the model
/// file the same and nothing waiting for a vector) takes no write lock,
/// loads no record and no model, and writes nothing.
pub fn sync(repo: &Repo, cfg: &Config, store: &mut Store, full: bool) -> Result<SyncOut> {
    sync_with(repo, cfg, store, full, &mut Models::default(), Fetch::Quick)
}

/// `ktb sync` and the MCP tool: the status moves of commits ktb didn't make
/// first, so the index sees the records they write, then [`sync_with`] with
/// the model's full fetch. The reply says what either could not do; when the
/// index fails after moves were written, the error names them, since the
/// next sync only finds them in the tree.
pub fn sync_moved(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    full: bool,
    models: &mut Models,
) -> ktesio_model::Result<SyncOut> {
    if !full {
        ktesio_store::refuse_newer(&store.conn)?;
    }
    let moves = ktesio_model::sync_moves(repo)?;
    let mut out = sync_with(repo, cfg, store, full, models, Fetch::Full).map_err(|e| {
        let names: Vec<String> = moves
            .moved
            .iter()
            .map(|m| format!("{} ({} -> {}) in {}", m.from_id, m.from, m.to, m.path))
            .collect();
        ktesio_model::Error::env(if names.is_empty() {
            e.0
        } else {
            format!(
                "{e}. Before that it moved these intents, left in the tree: {}",
                names.join(", ")
            )
        })
    })?;
    let says: Vec<String> = out
        .warning
        .take()
        .into_iter()
        .chain(moves.warning)
        .collect();
    (out.moved, out.warning) = (moves.moved, (!says.is_empty()).then(|| says.join("; ")));
    Ok(out)
}

/// [`sync`], loading the model into `models` only when something is to be
/// embedded, and reusing the one kept there. A missing model is fetched as
/// `fetch` allows.
pub fn sync_with(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    full: bool,
    models: &mut Models,
    fetch: Fetch,
) -> Result<SyncOut> {
    // An inherited `GIT_DIR` would fill this index from another checkout.
    ktesio_model::own_checkout(&repo.root).map_err(|e| ktesio_store::Error(e.to_string()))?;
    if full && ktesio_store::refuse_newer(&store.conn).is_err() {
        // Dropped only when git can list the files to fill it again from.
        list_files(&repo.root, &cfg.index.skip).map_err(|e| {
            ktesio_store::Error(format!(
                "git did not list the files, so the index a newer ktb made was kept: {e}"
            ))
        })?;
    }
    for _ in 0..3 {
        store.rebuild_stale(full)?;
        ktesio_store::refuse_newer(&store.conn)?;
        match sync_once(repo, cfg, store, full, models, fetch) {
            Ok(Some(out)) => return Ok(out),
            Ok(None) => {}
            // Rebuilt by the other version during a read before the
            // lock, or after the commit: start over.
            Err(_) if !ktesio_store::current(&store.conn).unwrap_or(true) => {}
            Err(e) => return Err(e),
        }
    }
    Err(ktesio_store::Error(
        "index: another ktb version keeps rebuilding .ktesio/cache/index.db for its own schema; \
         run one ktb version per checkout, then `ktb sync`"
            .into(),
    ))
}

// Syncs of this root fail to read this file, as on a disk that stopped
// answering. A static, since the files are read on other threads.
#[cfg(test)]
static BAD_DISK: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// The metadata of a listed file (see [`ktesio_model::repo_file`]).
fn stat(root: &Path, path: &str) -> std::io::Result<fs::Metadata> {
    let path = root.join(path);
    #[cfg(test)]
    if BAD_DISK.lock().unwrap().as_ref() == Some(&path) {
        return Err(std::io::Error::other("Input/output error"));
    }
    ktesio_model::repo_file(root, &path)
}

/// How [`sync_to_read`] says that another sync held the index.
const HELD: &str = "another sync is writing the index";

/// Whether `e` is [`sync_to_read`]'s for an index with nothing in it that
/// another sync is writing: that sync's end is worth waiting for.
pub fn unbuilt(e: &str) -> bool {
    e.starts_with(HELD)
}

// Runs once, between the read of the index and the write lock, so a test
// can sync from a second store in that gap.
#[cfg(test)]
thread_local! {
    static BEFORE_LOCK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// What the syncs on this thread did, for the tests that hold the counts.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ops {
    /// Files whose module edges were computed.
    edge_files: usize,
    /// Rows SQLite stepped through to drop the vectors nothing points at:
    /// the vectors, and the rows that may point at one.
    swept: usize,
}

#[cfg(test)]
thread_local! {
    static OPS: std::cell::Cell<Ops> = const { std::cell::Cell::new(Ops { edge_files: 0, swept: 0 }) };
}

#[cfg(test)]
fn count(f: impl FnOnce(&mut Ops)) {
    let mut o = OPS.get();
    f(&mut o);
    OPS.set(o);
}

/// One sync; `None` when the index stopped being this build's schema
/// before the write lock was taken.
fn sync_once(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    full: bool,
    models: &mut Models,
    fetch: Fetch,
) -> Result<Option<SyncOut>> {
    let t0 = Instant::now();
    // Before any stat: a file racy as of its stat is racy as of this too.
    let start = now_nanos();
    let root = &repo.root;
    let mut out = SyncOut::default();
    let max = cfg.index.max_file_kb as u64 * 1024;

    // 1. What is on disk, and HEAD alongside.
    let head = git_start(root, &["rev-parse", "HEAD"]);
    let (paths, blind) = match listed(root, &cfg.index.skip) {
        Ok(p) => p,
        Err(e) if e.fault == GitFault::TimedOut => return Err(ktesio_store::Error(e.to_string())),
        Err(e) => return kept(store, cfg, "git did not list the files", Some(&e), t0).map(Some),
    };
    // Read before the write lock: only to choose what to parse, never for
    // the ids the writes use.
    let known: HashMap<String, (i64, i64, i64)> = {
        let mut st = store
            .conn
            .prepare_cached("SELECT path, size, mtime, hash FROM files")?;
        st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
            .collect::<std::result::Result<_, _>>()?
    };

    // 2. Stat, then hash, then parse only what changed (in parallel).
    let seen: Vec<Seen> = paths
        .par_iter()
        .filter_map(|p| {
            let meta = match stat(root, p) {
                Ok(m) => m,
                Err(e) => return Some(Seen::error(root, p, e)),
            };
            if meta.len() > max {
                return Some(Seen::Refused(p));
            }
            let (size, mt) = (meta.len() as i64, mtime(&meta));
            let prev = known.get(p);
            if !full && prev.is_some_and(|k| k.0 == size && k.1 == mt) {
                return None;
            }
            // A racy mtime is stored smudged, so the next sync hashes the
            // file again rather than trust it.
            let mt = if racy(mt, start) { SMUDGED } else { mt };
            let read = || ktesio_model::read_repo_file(root, &root.join(p), max);
            // An editor may replace the file between its check and its open,
            // which is an `InvalidInput` too: look again once.
            let bytes = match read().or_else(|e| match e.kind() {
                ErrorKind::InvalidInput => read(),
                _ => Err(e),
            }) {
                Ok(b) => b,
                Err(e) => return Some(Seen::error(root, p, e)),
            };
            let hash = xxh3_64(&bytes) as i64;
            if !full && prev.is_some_and(|k| k.2 == hash) {
                if prev.is_some_and(|k| (k.0, k.1) == (size, mt)) {
                    return None;
                }
                return Some(Seen::Parsed(Parsed {
                    path: p.clone(),
                    hash,
                    size,
                    mtime: mt,
                    info: None,
                }));
            }
            let src = String::from_utf8_lossy(&bytes);
            let info = if extract::is_generated(&src) {
                Some(FileInfo {
                    lang: "generated",
                    ..Default::default()
                })
            } else {
                extract::extract(p, &src)
            };
            Some(Seen::Parsed(Parsed {
                path: p.clone(),
                hash,
                size,
                mtime: mt,
                info: Some(info.unwrap_or_default()),
            }))
        })
        .collect();
    let mut on_disk: HashSet<&str> = paths.iter().map(String::as_str).collect();
    let mut parsed: Vec<Parsed> = Vec::new();
    let mut lost: Vec<&str> = Vec::new();
    let mut failed: Vec<(&str, std::io::Error)> = Vec::new();
    for s in seen {
        match s {
            Seen::Parsed(p) => parsed.push(p),
            // Whatever an earlier sync read there goes.
            Seen::Refused(p) => {
                on_disk.remove(p);
            }
            Seen::Lost(p) => lost.push(p),
            Seen::Failed(p, e) => failed.push((p, e)),
        }
    }
    // A disk that stops answering must not empty the index. Deleted files
    // go, but not when not one of the listed files is left: `full` is then
    // the way to say they are gone.
    let all_lost = !full && lost.len() > 1 && lost.len() + failed.len() == paths.len();
    if !all_lost {
        for p in &lost {
            on_disk.remove(p);
        }
    }
    let unlisted = |p: &str| {
        blind.iter().find(|d| {
            d.is_empty()
                || p.strip_prefix(d.as_str())
                    .is_some_and(|r| r.starts_with('/'))
        })
    };
    let removed: Vec<&str> = known
        .keys()
        .map(String::as_str)
        .filter(|p| !on_disk.contains(p) && unlisted(p).is_none())
        .collect();
    out.warning = if all_lost && lost.iter().any(|p| known.contains_key(*p)) {
        Some(format!(
            "none of the {} files listed here could be read, so the index keeps what it held of them; \
             if they are deleted, `ktb sync --full` drops them",
            paths.len()
        ))
    } else if let Some(d) = known.keys().find_map(|p| unlisted(p)) {
        Some(format!(
            "{} could not be listed, so the index keeps what it held of the files in it",
            if d.is_empty() {
                "the repo's root"
            } else {
                d.as_str()
            }
        ))
    } else {
        failed.first().map(|(p, e)| {
            format!(
                "{} file(s) could not be read, so the index keeps what it held of them: {p}: {e}",
                failed.len()
            )
        })
    };

    let changed: Vec<&Parsed> = parsed.iter().filter(|p| p.info.is_some()).collect();
    out.files = changed.len();
    out.removed = removed.len();
    let mut changed_paths: Vec<&str> = changed.iter().map(|p| p.path.as_str()).collect();
    changed_paths.extend(removed.iter().copied());

    // 2b. Records, before the write lock. `rec_print` holds a hash of the
    // listing the record copy was made from and the generation it is good
    // for: any other write to the index bumps or drops the generation, an
    // older ktb's included. A match needs no record read (unless `full`);
    // else they are read and compared row by row. The listing is taken
    // before the read, so a record written in between only makes the next
    // sync read again.
    let listing = repo
        .listing(&Kind::ALL)
        .map_err(|e| ktesio_store::Error(e.to_string()))?
        .map(|l| format!("{:016x}", xxh3_64(l.as_bytes())));
    let gen_read = meta(&store.conn, "gen")?.unwrap_or_default();
    let print = listing.as_ref().map(|h| format!("{h}@{gen_read}"));
    let copied = meta(&store.conn, "rec_print")?;
    let recs = if !full && print.is_some() && print == copied {
        None
    } else {
        Some(rec_rows(repo)?)
    };
    let recs_same = match &recs {
        None => true,
        Some(rows) => rec_hashes(&store.conn)? == rows.hashes(),
    };
    // Kept with the copy it describes; dropped when no listing can.
    let print_stale = recs.is_some() && print != copied;

    // 2c. The model, loaded (or fetched, as `fetch` allows) before the write lock, and
    // only when something will be embedded or its file is new to the cache.
    let spec = cfg.index.model.trim();
    let off = spec.is_empty() || spec == "off";
    let file = (!off).then(|| ktesio_embed::file_id(spec)).flatten();
    let same_file = file.is_some() && file == meta(&store.conn, "embed_file")?;
    let pending = same_file && waiting(&store.conn)?;
    let loaded: Option<std::result::Result<(), String>> = if off {
        Some(Err(OFF.into()))
    } else if !same_file || pending || !changed.is_empty() || !recs_same {
        Some(models.load(cfg, || model(store, cfg, fetch)).map(|_| ()))
    } else {
        None
    };

    // 2d. Nothing to do: no write lock, no write. HEAD counts only when
    // git names one, as nothing is written without it.
    let head = match head.and_then(GitRead::output) {
        Ok(o) if o.status.success() => Some(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Err(e) if e.fault == GitFault::TimedOut => return Err(ktesio_store::Error(e.to_string())),
        _ => None,
    };
    // An index in memory leaves the cache's own marker alone.
    let in_memory = store.in_memory();
    const MARKER: &str = ".ktesio/cache/synced";
    let head_same = match &head {
        None => true,
        Some(h) => {
            meta(&store.conn, "synced")?.as_ref() == Some(h)
                && (in_memory || fs::read_to_string(root.join(MARKER)).is_ok_and(|m| m == *h))
        }
    };
    let model_settled = off || (same_file && !pending) || matches!(loaded, Some(Err(_)));
    // `full` is also the way back to an older ktb: the cache names it then.
    let restamp =
        full && ktesio_store::written_by(&store.conn).as_deref() != Some(ktesio_model::VERSION);
    if parsed.is_empty()
        && removed.is_empty()
        && recs_same
        && !print_stale
        && head_same
        && model_settled
        && !restamp
    {
        out.embeddings = match &loaded {
            Some(Err(e)) => format!("off ({e})"),
            _ => format!("on ({})", cfg.index.model),
        };
        out.synced = head;
        (out.symbols, out.edges) = counts(store)?;
        out.ms = t0.elapsed().as_millis() as u64;
        return Ok(Some(out));
    }

    #[cfg(test)]
    if let Some(f) = BEFORE_LOCK.with(|h| h.borrow_mut().take()) {
        f();
    }

    let tx = store
        .conn
        .transaction_with_behavior(ktesio_store::rusqlite::TransactionBehavior::Immediate)?;
    if !ktesio_store::current(&tx)? {
        return Ok(None);
    }
    let gen_locked = meta(&tx, "gen")?.unwrap_or_default();
    {
        // mtime-only changes.
        let mut touch = tx.prepare_cached("UPDATE files SET mtime=?2, size=?3 WHERE path=?1")?;
        for p in parsed.iter().filter(|p| p.info.is_none()) {
            touch.execute(params![p.path, p.mtime, p.size])?;
        }
        let mut del_fts = tx.prepare_cached(
            "DELETE FROM sym_fts WHERE rowid IN (SELECT id FROM syms WHERE file=?1)",
        )?;
        let mut del_syms = tx.prepare_cached("DELETE FROM syms WHERE file=?1")?;
        // Rows go by path, and symbols by the id the write returns: the
        // `known` ids were read before the lock, and another sync may have
        // added, removed or re-added a file since.
        let mut del_file = tx.prepare_cached("DELETE FROM files WHERE path=?1 RETURNING id")?;
        for p in &removed {
            let id: Option<i64> = del_file.query_row([p], |r| r.get(0)).optional()?;
            if let Some(id) = id {
                del_fts.execute([id])?;
                del_syms.execute([id])?;
            }
        }
        let mut up_file = tx.prepare_cached(
            "INSERT INTO files(path, hash, size, mtime, lang, lines, doc, tokens, eh)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)
             ON CONFLICT(path) DO UPDATE SET hash=excluded.hash, size=excluded.size,
               mtime=excluded.mtime, lang=excluded.lang, lines=excluded.lines,
               doc=excluded.doc, tokens=excluded.tokens, eh=NULL
             RETURNING id",
        )?;
        let mut ins_sym = tx.prepare_cached(
            "INSERT INTO syms(file, name, kind, sig, line, exported, doc, eh)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL) RETURNING id",
        )?;
        let mut ins_fts = tx.prepare_cached("INSERT INTO sym_fts(rowid, words) VALUES(?1, ?2)")?;
        for p in &changed {
            let info = p.info.as_ref().expect("changed");
            let fid: i64 = up_file.query_row(
                params![
                    p.path,
                    p.hash,
                    p.size,
                    p.mtime,
                    info.lang,
                    info.lines,
                    info.doc,
                    tokens_blob(&info.tokens)
                ],
                |r| r.get(0),
            )?;
            del_fts.execute([fid])?;
            del_syms.execute([fid])?;
            for s in &info.syms {
                let sid: i64 = ins_sym.query_row(
                    params![fid, s.name, s.kind, s.sig, s.line, s.exported, s.doc],
                    |r| r.get(0),
                )?;
                let words = format!(
                    "{} {}",
                    s.name,
                    sym_text(&s.name, &s.kind, &s.sig, &s.doc, &p.path)
                );
                ins_fts.execute(params![sid, words])?;
            }
        }
    }

    // 3. Module edges, recomputed when any file changed.
    if !changed_paths.is_empty() {
        tx.execute("DELETE FROM edges", [])?;
        let mut defs: HashMap<u32, Vec<i64>> = HashMap::new();
        {
            let mut st = tx.prepare(
                "SELECT DISTINCT file, name FROM syms WHERE exported=1 AND kind != 'module'",
            )?;
            let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (f, name) = row?;
                if name.contains("::") || name.contains('.') || name.len() < 3 {
                    continue;
                }
                if GENERIC.contains(&name.to_ascii_lowercase().as_str()) {
                    continue;
                }
                let v = defs.entry(tok_hash(&name)).or_default();
                if !v.contains(&f) {
                    v.push(f);
                }
            }
        }
        defs.retain(|_, v| v.len() <= AMBIGUOUS);
        let files: Vec<(i64, Vec<u32>)> = {
            let mut st = tx.prepare("SELECT id, tokens FROM files")?;
            st.query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, blob_tokens(&r.get::<_, Vec<u8>>(1)?)))
            })?
            .collect::<std::result::Result<_, _>>()?
        };
        #[cfg(test)]
        count(|o| o.edge_files += files.len());
        let edges: Vec<(i64, i64, i64)> = files
            .par_iter()
            .flat_map_iter(|(f, toks)| {
                let mut w: HashMap<i64, i64> = HashMap::new();
                for t in toks {
                    if let Some(gs) = defs.get(t) {
                        for g in gs {
                            if g != f {
                                *w.entry(*g).or_default() += 1;
                            }
                        }
                    }
                }
                w.into_iter().map(move |(g, n)| (*f, g, n))
            })
            .collect();
        let mut ins = tx.prepare_cached("INSERT INTO edges(src, dst, w) VALUES(?1, ?2, ?3)")?;
        for (a, b, w) in edges {
            ins.execute(params![a, b, w])?;
        }
    }

    // 4. Records: copy .ktesio/ into the cache for search and walks, by
    // the rows read before the lock, against the copy as it is now.
    if let Some(rows) = &recs {
        let have: HashMap<String, (i64, i64)> = {
            let mut st = tx.prepare("SELECT id, rid, hash FROM recs")?;
            st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
                .collect::<std::result::Result<_, _>>()?
        };
        let mut seen = HashSet::new();
        let mut del = tx.prepare_cached("DELETE FROM recs WHERE rid=?1")?;
        let mut del_fts = tx.prepare_cached("DELETE FROM rec_fts WHERE rowid=?1")?;
        let mut ins = tx.prepare_cached(
            "INSERT INTO recs(id, kind, title, body, paths, tags, links, active, hash, eh)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL) RETURNING rid",
        )?;
        let mut ins_fts =
            tx.prepare_cached("INSERT INTO rec_fts(rowid, head, words) VALUES(?1, ?2, ?3)")?;
        for r in &rows.0 {
            seen.insert(r.id.as_str());
            if let Some((rid, oh)) = have.get(&r.id) {
                if *oh == r.hash {
                    continue;
                }
                del.execute([rid])?;
                del_fts.execute([rid])?;
            }
            let rid: i64 = ins.query_row(
                params![
                    r.id, r.kind, r.title, r.body, r.paths, r.tags, r.links, r.active, r.hash
                ],
                |row| row.get(0),
            )?;
            // Title words weigh more than body words at search time.
            ins_fts.execute(params![rid, r.head, r.words])?;
            out.records += 1;
        }
        for (id, (rid, _)) in &have {
            if !seen.contains(id.as_str()) {
                del.execute([rid])?;
                del_fts.execute([rid])?;
                out.records += 1;
            }
        }
    }
    if !changed_paths.is_empty() {
        let mut st = tx.prepare("SELECT id, paths FROM recs WHERE active=1 ORDER BY id")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, paths) = row?;
            let paths: Vec<String> = serde_json::from_str(&paths).unwrap_or_default();
            if paths
                .iter()
                .any(|pat| changed_paths.iter().any(|p| path_matches(pat, p)))
            {
                out.affected.push(id);
            }
        }
    }

    // 5. Embeddings for exported symbols, module summaries and records.
    // Another model's vectors share no space with this one's, and unchanged
    // rows would keep them: a model change resets every vector. With the
    // model off nothing is reset, so the same model, back on, reuses them.
    // The id hashes only the file's first MiB, so a replaced file is also
    // compared by a hash of all of it (`embed_print`); a model that shares
    // the id gets no vector from the cache either, as its keys collide.
    // The model goes unloaded when its file is the one the cache knows and
    // nothing waits for a vector, which another sync may have changed since
    // the read before the lock.
    let model: std::result::Result<Option<&Model>, String> = match loaded {
        Some(Err(e)) => Err(e),
        Some(Ok(())) => Ok(models.held()),
        None if meta(&tx, "embed_file")? == file && !waiting(&tx)? => Ok(None),
        None => models
            .load(cfg, || ktesio_embed::open(spec, false).map_err(|e| e.0))
            .map(Some),
    };
    let mut reset = false;
    out.embeddings = match model {
        Err(e) => format!("off ({e})"),
        Ok(None) => format!("on ({})", cfg.index.model),
        Ok(Some(m)) => {
            let same_id = meta(&tx, "embed_model")?.as_deref() == Some(m.id.as_str());
            let same_file = meta(&tx, "embed_file")?.as_deref() == Some(m.file.as_str());
            let mut clear = !same_id;
            if !same_id || !same_file {
                let print = format!("{:016x}", xxh3_64(m.bytes()));
                if same_id && meta(&tx, "embed_print")?.is_some_and(|p| p != print) {
                    clear = true;
                    tx.execute("DELETE FROM emb", [])?;
                }
                set_meta(&tx, "embed_print", &print)?;
            }
            if clear {
                for t in ["syms", "files", "recs"] {
                    reset |= tx
                        .execute(&format!("UPDATE {t} SET eh=NULL WHERE eh IS NOT NULL"), [])?
                        > 0;
                }
                set_meta(&tx, "embed_model", &m.id)?;
            }
            out.embedded = embed_pending(&tx, m)?;
            if !same_file {
                set_meta(&tx, "embed_file", &m.file)?;
            }
            format!("on ({})", cfg.index.model)
        }
    };

    // HEAD is written only when it moved since the last sync.
    let moved = head.as_ref().filter(|_| !head_same);
    if let Some(h) = moved {
        set_meta(&tx, "synced", h)?;
    }
    // The pack cache goes with the data it was built from: a crash before
    // the commit leaves both as they were.
    let gen_now = if reset || out.files + out.removed + out.records + out.embedded > 0 {
        ktesio_store::bump_generation(&tx)?.to_string()
    } else {
        gen_locked.clone()
    };
    // The record copy's print moves with the generation: set when the
    // records were read, carried over a bump when nothing else wrote since
    // the read, else left to fail the next match.
    match (&recs, &listing) {
        (Some(_), None) => {
            tx.execute("DELETE FROM meta WHERE k='rec_print'", [])?;
        }
        (Some(_), Some(h)) => set_meta(&tx, "rec_print", &format!("{h}@{gen_now}"))?,
        (None, Some(h)) if gen_locked == gen_read && gen_now != gen_locked => {
            set_meta(&tx, "rec_print", &format!("{h}@{gen_now}"))?
        }
        _ => {}
    }
    ktesio_store::stamp(&tx, full)?;
    tx.commit()?;
    if let Some(h) = moved.filter(|_| !in_memory) {
        let _ = ktesio_model::write_in_repo(root, MARKER, h.as_bytes());
    }
    out.synced = head;
    (out.symbols, out.edges) = counts(store)?;
    out.ms = t0.elapsed().as_millis() as u64;
    Ok(Some(out))
}

/// The reply of a sync that could not run, for the reason `why`: the index
/// as it is, nothing written. It is empty before the first sync, and after the open
/// that rebuilt it for this ktb's schema.
fn kept(
    store: &Store,
    cfg: &Config,
    why: &str,
    git: Option<&GitError>,
    t0: Instant,
) -> Result<SyncOut> {
    let spec = cfg.index.model.trim();
    let (symbols, edges) = counts(store)?;
    let empty = bare(store)?;
    let what = if empty {
        "and nothing is indexed here yet (or this ktb had to start the index again)"
    } else {
        "so the index was kept as it was"
    };
    Ok(SyncOut {
        empty,
        symbols,
        edges,
        synced: meta(&store.conn, "synced")?,
        embeddings: if spec.is_empty() || spec == "off" {
            format!("off ({OFF})")
        } else {
            "as last synced".into()
        },
        warning: Some(match git {
            Some(e) => format!("{why}, {what}: {e}"),
            None => format!("{why}, {what}"),
        }),
        ms: t0.elapsed().as_millis() as u64,
        ..Default::default()
    })
}

/// Symbols and module edges in the index.
fn counts(store: &Store) -> Result<(u64, u64)> {
    let c = |t: &str| -> Result<u64> {
        let n: i64 = store
            .conn
            .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))?;
        Ok(n as u64)
    };
    Ok((c("syms")?, c("edges")?))
}

/// Whether any row waits for a vector, as [`embed_pending`] picks them.
fn waiting(conn: &ktesio_store::rusqlite::Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM syms WHERE exported=1 AND eh IS NULL)
             OR EXISTS(SELECT 1 FROM files WHERE eh IS NULL)
             OR EXISTS(SELECT 1 FROM recs WHERE eh IS NULL AND active=1)",
        [],
        |r| r.get(0),
    )?)
}

/// One record as the cache copies it, with the hash it is compared by.
struct RecRow {
    id: String,
    kind: &'static str,
    title: String,
    body: String,
    paths: String,
    tags: String,
    links: String,
    active: bool,
    hash: i64,
    head: String,
    words: String,
}

/// Every record as the cache would copy it.
struct RecRows(Vec<RecRow>);

impl RecRows {
    fn hashes(&self) -> HashMap<String, i64> {
        self.0.iter().map(|r| (r.id.clone(), r.hash)).collect()
    }
}

/// Read `.ktesio/` and shape each record as the cache keeps it.
fn rec_rows(repo: &Repo) -> Result<RecRows> {
    let (records, _bad) = repo
        .load(&Kind::ALL)
        .map_err(|e| ktesio_store::Error(e.to_string()))?;
    let gone: HashSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    // The copy's links name live heads, so a pack follows a link to a
    // superseded record to the record that stands for it now.
    let heads = ktesio_model::heads(&records);
    let rows = records
        .iter()
        .map(|r| {
            let m = &r.meta;
            let active = !gone.contains(m.id.as_str());
            let paths = serde_json::to_string(&m.paths).unwrap_or_default();
            let tags = serde_json::to_string(&m.tags).unwrap_or_default();
            let links: Vec<String> = m
                .links
                .iter()
                .map(|l| ktesio_model::follow(l, &heads))
                .collect();
            let links = serde_json::to_string(&links).unwrap_or_default();
            let hash = xxh3_64(
                format!(
                    "{}\0{}\0{}\0{paths}\0{tags}\0{links}\0{active}\0{}",
                    m.title,
                    r.body,
                    m.subject,
                    m.kind.as_str()
                )
                .as_bytes(),
            ) as i64;
            RecRow {
                id: m.id.clone(),
                kind: m.kind.as_str(),
                title: m.title.clone(),
                body: r.body.clone(),
                paths,
                tags,
                links,
                active,
                hash,
                head: format!("{} {} {}", m.id, m.title, m.subject),
                words: format!("{} {}", r.body, m.paths.join(" ")),
            }
        })
        .collect();
    Ok(RecRows(rows))
}

/// The cache's records by id, with the hash each was copied with.
fn rec_hashes(conn: &ktesio_store::rusqlite::Connection) -> Result<HashMap<String, i64>> {
    let mut st = conn.prepare("SELECT id, hash FROM recs")?;
    let out = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(out)
}

fn meta(conn: &ktesio_store::rusqlite::Connection, k: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0))
        .optional()?)
}

fn set_meta(conn: &ktesio_store::rusqlite::Connection, k: &str, v: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta(k, v) VALUES(?1, ?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
        [k, v],
    )?;
    Ok(())
}

/// The text a record's vector is computed from: the title twice, then the
/// start of the body without its `acN` checks. The vector is a mean over
/// tokens, so this keeps what the record is about from being drowned out by
/// a long list of the details its checks name.
fn rec_text(title: &str, body: &str) -> String {
    let prose: String = body
        .lines()
        .filter(|l| ktesio_model::ac_id(l).is_none())
        .collect::<Vec<_>>()
        .join("\n");
    let cut: String = prose.chars().take(600).collect();
    format!("{title} {title} {cut}")
}

/// Compute vectors for rows whose text hash has none yet. Returns how many
/// new vectors were computed.
fn embed_pending(conn: &ktesio_store::rusqlite::Connection, m: &Model) -> Result<usize> {
    let salt = xxh3_64(m.id.as_bytes());
    let h = |t: &str| (xxh3_64(t.as_bytes()) ^ salt) as i64;
    // (table, rowid, text)
    let mut todo: Vec<(&'static str, i64, String)> = Vec::new();
    {
        let mut st = conn.prepare(
            "SELECT s.id, s.name, s.kind, s.sig, s.doc, f.path FROM syms s JOIN files f ON f.id=s.file
             WHERE s.exported=1 AND s.eh IS NULL",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                sym_text(
                    &r.get::<_, String>(1)?,
                    &r.get::<_, String>(2)?,
                    &r.get::<_, String>(3)?,
                    &r.get::<_, String>(4)?,
                    &r.get::<_, String>(5)?,
                ),
            ))
        })?;
        for row in rows {
            let (id, t) = row?;
            todo.push(("syms", id, t));
        }
        let mut st = conn.prepare(
            "SELECT f.id, f.path, f.doc, (SELECT group_concat(name, ' ') FROM
               (SELECT name FROM syms WHERE file=f.id AND exported=1 LIMIT 24))
             FROM files f WHERE f.eh IS NULL",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                format!(
                    "{} {} {}",
                    split_ident(&r.get::<_, String>(1)?.replace('/', " ")),
                    r.get::<_, String>(2)?,
                    split_ident(&r.get::<_, Option<String>>(3)?.unwrap_or_default())
                ),
            ))
        })?;
        for row in rows {
            let (id, t) = row?;
            todo.push(("files", id, t));
        }
        let mut st =
            conn.prepare("SELECT rid, title, body FROM recs WHERE eh IS NULL AND active=1")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                rec_text(&r.get::<_, String>(1)?, &r.get::<_, String>(2)?),
            ))
        })?;
        for row in rows {
            let (id, t) = row?;
            todo.push(("recs", id, t));
        }
    }
    if todo.is_empty() {
        return Ok(0);
    }
    let have: HashSet<i64> = {
        let mut st = conn.prepare("SELECT h FROM emb")?;
        st.query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    let hashes: Vec<i64> = todo.iter().map(|(_, _, t)| h(t)).collect();
    let fresh: Vec<(i64, Vec<u8>)> = todo
        .par_iter()
        .zip(hashes.par_iter())
        .filter(|(_, hh)| !have.contains(hh))
        .filter_map(|((_, _, t), hh)| m.embed(t).map(|v| (*hh, Vector::quantize(&v))))
        .collect();
    let mut ins = conn.prepare_cached("INSERT OR IGNORE INTO emb(h, v) VALUES(?1, ?2)")?;
    let mut n = 0;
    for (hh, v) in &fresh {
        n += ins.execute(params![hh, v])?;
    }
    for ((table, id, _), hh) in todo.iter().zip(&hashes) {
        let key = if *table == "recs" { "rid" } else { "id" };
        conn.prepare_cached(&format!("UPDATE {table} SET eh=?2 WHERE {key}=?1"))?
            .execute(params![id, hh])?;
    }
    // Drop vectors nothing points at any more.
    let mut sweep = conn.prepare(
        "DELETE FROM emb WHERE h NOT IN (SELECT eh FROM syms WHERE eh IS NOT NULL
           UNION SELECT eh FROM files WHERE eh IS NOT NULL UNION SELECT eh FROM recs WHERE eh IS NOT NULL)",
    )?;
    sweep.execute([])?;
    #[cfg(test)]
    count(|o| {
        use ktesio_store::rusqlite::StatementStatus::FullscanStep;
        o.swept += sweep.get_status(FullscanStep) as usize;
    });
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A repo folder with the model off, removed on drop.
    struct Tmp(PathBuf);

    impl Tmp {
        fn new(name: &str) -> Tmp {
            let dir =
                std::env::temp_dir().join(format!("ktesio-sync-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("src")).unwrap();
            fs::write(dir.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
            Tmp(dir)
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Sync `dir` from a store of its own.
    fn sync_dir(dir: &Path) {
        let mut store = Store::open(dir).unwrap();
        sync(
            &Repo::new(dir),
            &Config::load(dir).unwrap(),
            &mut store,
            false,
        )
        .unwrap();
    }

    /// Have the next sync on this thread run `f` after it reads the index
    /// and before it takes the write lock.
    fn before_lock(f: impl FnOnce() + 'static) {
        BEFORE_LOCK.with(|h| *h.borrow_mut() = Some(Box::new(f)));
    }

    fn n(store: &Store, sql: &str) -> i64 {
        store.conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// int-gr9eha#ac2: a sync that read the index before another sync added
    /// a file still leaves one row per symbol, because the old rows go by
    /// the id the upsert returns.
    #[test]
    fn interleaved_syncs_leave_one_row_per_symbol() {
        let t = Tmp::new("dup");
        let src = "pub fn alpha_one() {}\npub fn alpha_two() {}\n";
        fs::write(t.0.join("src/a.rs"), src).unwrap();
        let want = extract::extract("src/a.rs", src).unwrap().syms.len() as i64;
        assert!(want >= 2);
        let mut a = Store::open(&t.0).unwrap();
        let dir = t.0.clone();
        before_lock(move || sync_dir(&dir));
        sync(
            &Repo::new(&t.0),
            &Config::load(&t.0).unwrap(),
            &mut a,
            false,
        )
        .unwrap();
        assert!(
            BEFORE_LOCK.with(|h| h.borrow().is_none()),
            "the hook never ran"
        );
        assert_eq!(n(&a, "SELECT count(*) FROM files"), 1);
        assert_eq!(n(&a, "SELECT count(*) FROM syms"), want);
        assert_eq!(n(&a, "SELECT count(*) FROM sym_fts"), want);
    }

    /// A sync that saw a file removed deletes it by path, so a file another
    /// sync added meanwhile, which can take the removed file's id, stays.
    #[test]
    fn a_removal_never_deletes_a_file_added_meanwhile() {
        let t = Tmp::new("reuse");
        fs::write(t.0.join("src/a.rs"), "pub fn alpha_one() {}\n").unwrap();
        fs::write(t.0.join("src/b.rs"), "pub fn beta_one() {}\n").unwrap();
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut a = Store::open(&t.0).unwrap();
        sync(&repo, &cfg, &mut a, false).unwrap();
        fs::remove_file(t.0.join("src/b.rs")).unwrap();
        let dir = t.0.clone();
        before_lock(move || {
            fs::write(dir.join("src/c.rs"), "pub fn gamma_one() {}\n").unwrap();
            sync_dir(&dir);
        });
        sync(&repo, &cfg, &mut a, false).unwrap();
        let paths: Vec<String> = a
            .conn
            .prepare("SELECT path FROM files ORDER BY path")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert_eq!(paths, ["src/a.rs", "src/c.rs"]);
        assert_eq!(
            n(
                &a,
                "SELECT count(*) FROM syms s JOIN files f ON f.id=s.file \
                 WHERE f.path='src/c.rs' AND s.name='gamma_one'"
            ),
            1
        );
    }

    /// int-gr9eha#ac3: a file rewritten with the same size and the same
    /// whole-second mtime, as a one-second file system leaves it, is hashed
    /// again because its mtime was racy when synced, so its new symbol is
    /// found.
    #[test]
    fn a_same_size_edit_in_the_racy_second_is_seen() {
        let t = Tmp::new("racy");
        let f = t.0.join("src/a.rs");
        // A whole second a minute ahead: after the sync's start, so racy
        // however late the sync starts.
        let at = UNIX_EPOCH + std::time::Duration::from_secs(now_secs() as u64 + 60);
        let write = |src: &str| {
            fs::write(&f, src).unwrap();
            fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut a = Store::open(&t.0).unwrap();
        write("pub fn alpha_one() {}\n");
        sync(&repo, &cfg, &mut a, false).unwrap();
        write("pub fn gamma_one() {}\n");
        let out = sync(&repo, &cfg, &mut a, false).unwrap();
        assert_eq!(out.files, 1);
        let names: Vec<String> = a
            .conn
            .prepare("SELECT name FROM syms ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert_eq!(names, ["gamma_one"]);
    }

    /// An mtime that is old, or not in whole seconds, is stored as is, and
    /// a racy one is smudged, then stored once it is no longer racy.
    #[test]
    fn only_a_racy_mtime_is_smudged() {
        let t = Tmp::new("smudge");
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut a = Store::open(&t.0).unwrap();
        let set = |name: &str, at: SystemTime| {
            let f = t.0.join("src").join(name);
            fs::write(&f, "pub fn alpha_one() {}\n").unwrap();
            let h = fs::File::options().write(true).open(&f).unwrap();
            h.set_modified(at).unwrap();
        };
        // A minute ahead, so still racy however late the sync starts.
        let near = UNIX_EPOCH + std::time::Duration::from_secs(now_secs() as u64 + 60);
        let old = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        set("near.rs", near);
        set("old.rs", old);
        set("fine.rs", near + std::time::Duration::from_nanos(123));
        sync(&repo, &cfg, &mut a, false).unwrap();
        let stored = |a: &Store, p: &str| {
            a.conn
                .query_row(
                    "SELECT mtime FROM files WHERE path=?1",
                    [format!("src/{p}")],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap()
        };
        assert_eq!(stored(&a, "near.rs"), SMUDGED);
        assert_eq!(stored(&a, "old.rs"), 1_700_000_000 * 1_000_000_000);
        assert_eq!(
            stored(&a, "fine.rs"),
            mtime(&fs::metadata(t.0.join("src/fine.rs")).unwrap())
        );
        set("near.rs", old);
        let out = sync(&repo, &cfg, &mut a, false).unwrap();
        assert_eq!(out.files, 0, "same content: hashed, not parsed");
        assert_eq!(stored(&a, "near.rs"), 1_700_000_000 * 1_000_000_000);
    }

    /// A tiny WordPiece model of `dim` dimensions in `dir`, converted on
    /// first load.
    fn tiny_model(dir: &Path, dim: usize) {
        tiny_model_with(dir, dim, 0, 0.0);
    }

    /// [`tiny_model`] with `extra` filler words and `shift` added to every
    /// row value off the diagonal.
    fn tiny_model_with(dir: &Path, dim: usize, extra: usize, shift: f32) {
        fs::create_dir_all(dir).unwrap();
        let words: Vec<String> = [
            "[PAD]", "[UNK]", "parse", "config", "file", "##s", "money", "pay", "fn", "pub",
        ]
        .into_iter()
        .map(String::from)
        .chain((0..extra).map(|i| format!("w{i:06}")))
        .collect();
        let mut data = Vec::new();
        for i in 0..words.len() {
            for d in 0..dim {
                let v: f32 = if d == i % dim {
                    1.0
                } else {
                    0.05 * d as f32 + shift
                };
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
        let header = serde_json::json!({
            "embeddings": {"dtype": "F32", "shape": [words.len(), dim], "data_offsets": [0, data.len()]}
        })
        .to_string();
        let mut st = (header.len() as u64).to_le_bytes().to_vec();
        st.extend_from_slice(header.as_bytes());
        st.extend_from_slice(&data);
        fs::write(dir.join("model.safetensors"), st).unwrap();
        let vocab: serde_json::Map<String, serde_json::Value> = words
            .iter()
            .enumerate()
            .map(|(i, w)| (w.to_string(), serde_json::json!(i)))
            .collect();
        let tok = serde_json::json!({
            "normalizer": {"type": "BertNormalizer", "lowercase": true},
            "model": {"type": "WordPiece", "unk_token": "[UNK]", "continuing_subword_prefix": "##", "vocab": vocab}
        });
        fs::write(dir.join("tokenizer.json"), tok.to_string()).unwrap();
        fs::write(dir.join("config.json"), r#"{"normalize": true}"#).unwrap();
    }

    /// What a sync does after one edit to one of `files` files, one exported
    /// symbol each, with a vector per symbol, module and record.
    fn one_edit_ops(files: usize) -> Ops {
        let t = Tmp::new(&format!("ops-{files}"));
        let m = t.0.join(".models/a");
        tiny_model(&m, 8);
        fs::write(
            t.0.join("ktesio.toml"),
            format!("[index]\nmodel = {:?}\n", m.display().to_string()),
        )
        .unwrap();
        let src = |i: usize| format!("//! Module {i}.\n\npub fn parse_{i}() {{}}\n");
        for i in 0..files {
            fs::write(t.0.join(format!("src/f{i}.rs")), src(i)).unwrap();
        }
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut s = Store::open(&t.0).unwrap();
        sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(n(&s, "SELECT count(*) FROM emb"), 2 * files as i64);
        fs::write(t.0.join("src/f0.rs"), format!("{}// edit\n", src(0))).unwrap();
        OPS.set(Ops::default());
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!((out.files, out.embedded), (1, 0));
        OPS.get()
    }

    /// int-asf52b#ac7: what a sync does beyond the one file that changed, at
    /// two repo sizes. A count over its cap is a regression; one under it
    /// lowers the cap here, in the change that made the sync do less.
    #[test]
    fn one_edit_counts() {
        let cap = |edge_files, swept| Ops { edge_files, swept };
        assert_eq!(
            [one_edit_ops(10), one_edit_ops(40)],
            [cap(10, 37), cap(40, 157)],
            "lower a cap that is too high; raise none without a measured reason"
        );
    }

    /// int-gr9eha#ac8: init has nothing to fetch for a local model folder
    /// that is missing, so it names no `ktb sync` remedy for it.
    #[test]
    fn init_fetches_no_local_model() {
        let t = Tmp::new("local");
        for spec in [
            "./models/m".to_string(),
            t.0.join("none").display().to_string(),
        ] {
            fs::write(
                t.0.join("ktesio.toml"),
                format!("[index]\nmodel = {spec:?}\n"),
            )
            .unwrap();
            assert_eq!(fetch_model(&Config::load(&t.0).unwrap()), None, "{spec}");
        }
    }

    /// int-gr9eha#ac4: after a switch to a model of another size, every
    /// symbol, module and record is embedded again, the vector table holds
    /// only the new model's vectors, and a record search by vector finds
    /// the record. Unchanged rows used to keep the old model's vectors, which
    /// score 0 against the new model's query.
    #[test]
    fn a_model_switch_re_embeds_everything() {
        let t = Tmp::new("model");
        let (a, b) = (t.0.join(".models/a"), t.0.join(".models/b"));
        tiny_model(&a, 8);
        tiny_model(&b, 16);
        fs::write(
            t.0.join("src/a.rs"),
            "//! Parse config files.\n\npub fn parse_config_file() {}\n",
        )
        .unwrap();
        fs::create_dir_all(t.0.join(".ktesio/decisions")).unwrap();
        fs::write(
            t.0.join(".ktesio/decisions/dec-aaaaaa.md"),
            "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"Parse config files\"\n+++\n\nConfig files are parsed once.\n",
        )
        .unwrap();
        let use_model = |dir: &Path| {
            fs::write(
                t.0.join("ktesio.toml"),
                format!("[index]\nmodel = {:?}\n", dir.display().to_string()),
            )
            .unwrap();
            Config::load(&t.0).unwrap()
        };
        let repo = Repo::new(&t.0);
        let mut s = Store::open(&t.0).unwrap();
        let cfg = use_model(&a);
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        assert!(out.embedded > 0, "{}", out.embeddings);
        assert_eq!(n(&s, "SELECT count(*) FROM emb WHERE length(v) != 12"), 0);

        let cfg = use_model(&b);
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        assert!(out.embeddings.starts_with("on"), "{}", out.embeddings);
        let m = model(&s, &cfg, Fetch::No).unwrap();
        assert_eq!(n(&s, "SELECT count(*) FROM emb WHERE length(v) != 20"), 0);
        for table in ["syms WHERE exported=1", "files", "recs"] {
            assert_eq!(
                n(
                    &s,
                    &format!(
                        "SELECT count(*) FROM {table} \
                         {} eh IS NULL OR eh NOT IN (SELECT h FROM emb)",
                        if table.contains("WHERE") {
                            "AND"
                        } else {
                            "WHERE"
                        }
                    )
                ),
                0,
                "{table}"
            );
        }
        // The record's vector scores against the new model's query.
        let q = Vector::quantize(&m.embed("config").unwrap());
        let v: Vec<u8> = s
            .conn
            .query_row(
                "SELECT e.v FROM recs r JOIN emb e ON e.h=r.eh WHERE r.id='dec-aaaaaa'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(Vector::dot(&q, &v) > 0.12, "{}", Vector::dot(&q, &v));
        // The model and its file's identity are kept for the next sync.
        let meta = |k: &str| -> String {
            s.conn
                .query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(meta("embed_model"), m.id);
        assert_eq!(meta("embed_file"), m.file);
        assert_eq!(
            Some(m.file.clone()),
            ktesio_embed::file_id(&b.display().to_string())
        );
        // Back to the first model: its vectors are made again.
        let cfg = use_model(&a);
        sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(n(&s, "SELECT count(*) FROM emb WHERE length(v) != 12"), 0);
        assert!(n(&s, "SELECT count(*) FROM emb") > 0);
    }

    /// int-gr9eha#ac4: a model whose id matches the old one (its first MiB,
    /// all vocabulary, and its length are the same) but whose rows differ
    /// still gets every vector made again, none taken from the cache.
    #[test]
    fn a_model_sharing_the_id_re_embeds_everything() {
        let t = Tmp::new("model-id");
        let (a, b) = (t.0.join(".models/a"), t.0.join(".models/b"));
        // 120,000 filler words fill well over the first MiB.
        tiny_model_with(&a, 8, 120_000, 0.0);
        tiny_model_with(&b, 8, 120_000, 0.3);
        fs::write(
            t.0.join("src/a.rs"),
            "//! Parse config files.\n\npub fn parse_config_file() {}\n",
        )
        .unwrap();
        fs::create_dir_all(t.0.join(".ktesio/decisions")).unwrap();
        fs::write(
            t.0.join(".ktesio/decisions/dec-aaaaaa.md"),
            "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"Parse config files\"\n+++\n\nConfig files are parsed once.\n",
        )
        .unwrap();
        let use_model = |dir: &Path| {
            fs::write(
                t.0.join("ktesio.toml"),
                format!("[index]\nmodel = {:?}\n", dir.display().to_string()),
            )
            .unwrap();
            Config::load(&t.0).unwrap()
        };
        let rec = |s: &Store| -> (String, String, Vec<u8>) {
            s.conn
                .query_row(
                    "SELECT r.title, r.body, e.v FROM recs r JOIN emb e ON e.h=r.eh \
                     WHERE r.id='dec-aaaaaa'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap()
        };
        let repo = Repo::new(&t.0);
        let mut s = Store::open(&t.0).unwrap();
        let cfg = use_model(&a);
        sync(&repo, &cfg, &mut s, false).unwrap();
        let ma = model(&s, &cfg, Fetch::No).unwrap();
        let (_, _, va) = rec(&s);

        let cfg = use_model(&b);
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        let mb = model(&s, &cfg, Fetch::No).unwrap();
        assert_eq!(ma.id, mb.id, "the two models must share an id");
        assert!(out.embedded > 0, "{}", out.embeddings);
        let (title, body, vb) = rec(&s);
        let want = Vector::quantize(&mb.embed(&rec_text(&title, &body)).unwrap());
        assert_ne!(va, want);
        assert_eq!(vb, want);
        // The same file again changes nothing.
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(out.embedded, 0);
    }

    /// Run git in `dir`, requiring success.
    fn git_in(dir: &Path, args: &[&str]) {
        let o = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }

    /// A committed git repo with the tiny model on, one source file and one
    /// decision, synced once.
    fn quiet_repo(name: &str) -> (Tmp, Config) {
        let t = Tmp::new(name);
        let m = t.0.join(".models/a");
        tiny_model(&m, 8);
        fs::write(
            t.0.join("ktesio.toml"),
            format!("[index]\nmodel = {:?}\n", m.display().to_string()),
        )
        .unwrap();
        fs::write(
            t.0.join("src/a.rs"),
            "//! Parse config files.\n\npub fn parse_config_file() {}\n",
        )
        .unwrap();
        fs::create_dir_all(t.0.join(".ktesio/decisions")).unwrap();
        fs::write(
            t.0.join(".ktesio/decisions/dec-aaaaaa.md"),
            "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"Parse config files\"\n+++\n\nConfig files are parsed once.\n",
        )
        .unwrap();
        git_in(&t.0, &["init", "-q"]);
        git_in(&t.0, &["config", "user.email", "t@example.com"]);
        git_in(&t.0, &["config", "user.name", "T"]);
        git_in(&t.0, &["add", "src", "ktesio.toml", ".ktesio/decisions"]);
        git_in(&t.0, &["commit", "-qm", "start"]);
        let cfg = Config::load(&t.0).unwrap();
        let mut s = Store::open(&t.0).unwrap();
        let out = sync(&Repo::new(&t.0), &cfg, &mut s, false).unwrap();
        assert!(out.embedded > 0, "{}", out.embeddings);
        (t, cfg)
    }

    /// int-gr9eha#ac7: a sync with nothing to do takes no write lock (it
    /// succeeds while another connection holds it), loads no record and no
    /// model, and writes nothing: the cache file, its log and the HEAD
    /// marker are left as they were. It still reports the index as it is.
    #[test]
    fn a_sync_with_nothing_to_do_takes_no_lock_and_loads_nothing() {
        let (t, cfg) = quiet_repo("noop");
        let cache = t.0.join(".ktesio/cache");
        let stamp = || -> Vec<(u64, Option<SystemTime>)> {
            ["index.db", "index.db-wal", "synced"]
                .iter()
                .map(|f| {
                    fs::metadata(cache.join(f))
                        .map(|m| (m.len(), m.modified().ok()))
                        .unwrap_or((0, None))
                })
                .collect()
        };
        let mut s = Store::open(&t.0).unwrap();
        s.conn
            .busy_timeout(std::time::Duration::from_millis(50))
            .unwrap();
        let holder = Store::open(&t.0).unwrap();
        let before = stamp();
        holder.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        let repo = Repo::new(&t.0);
        let out = sync(&repo, &cfg, &mut s, false).expect("no write lock taken");
        assert_eq!(repo.parsed(), 0, "no record read");
        assert_eq!(
            (out.files, out.removed, out.records, out.embedded),
            (0, 0, 0, 0)
        );
        assert!(out.symbols > 0, "{out:?}");
        assert!(out.synced.is_some(), "{out:?}");
        assert!(out.embeddings.starts_with("on"), "{}", out.embeddings);
        let mut models = Models::default();
        sync_with(&repo, &cfg, &mut s, false, &mut models, Fetch::No).unwrap();
        assert!(models.held().is_none(), "no model loaded");
        holder.conn.execute_batch("ROLLBACK").unwrap();
        assert_eq!(stamp(), before, "nothing written");
    }

    /// After a quiet sync, an edited record, a new commit and a row that
    /// lost its vector are each still seen: the record is copied again,
    /// HEAD is stored, and the vector is made again with the model kept for
    /// the search after it.
    #[test]
    fn a_quiet_sync_still_sees_records_head_and_missing_vectors() {
        let (t, cfg) = quiet_repo("noop-see");
        let mut s = Store::open(&t.0).unwrap();
        let repo = Repo::new(&t.0);
        let title = |s: &Store| -> String {
            s.conn
                .query_row("SELECT title FROM recs WHERE id='dec-aaaaaa'", [], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        fs::write(
            t.0.join(".ktesio/decisions/dec-aaaaaa.md"),
            "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"Parse every config file\"\n+++\n\nConfig files are parsed once.\n",
        )
        .unwrap();
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(out.records, 1);
        assert_eq!(title(&s), "Parse every config file");

        git_in(&t.0, &["add", ".ktesio/decisions"]);
        git_in(&t.0, &["commit", "-qm", "edit"]);
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        let head = out.synced.expect("HEAD");
        assert_eq!(meta(&s.conn, "synced").unwrap().as_deref(), Some(&*head));
        assert_eq!(
            fs::read_to_string(t.0.join(".ktesio/cache/synced")).unwrap(),
            head
        );

        s.conn
            .execute("UPDATE recs SET eh=NULL WHERE id='dec-aaaaaa'", [])
            .unwrap();
        let mut models = Models::default();
        let out = sync_with(&repo, &cfg, &mut s, false, &mut models, Fetch::No).unwrap();
        assert_eq!(n(&s, "SELECT count(*) FROM recs WHERE eh IS NULL"), 0);
        assert!(out.embeddings.starts_with("on"), "{}", out.embeddings);
        let kept = models.held().map(|m| m.file.clone()).expect("model kept");
        assert_eq!(models.get(&s, &cfg).map(|m| m.file.clone()), Some(kept));
        // Vectors of another model's file: nothing to compare with.
        s.set_meta("embed_file", "another model's").unwrap();
        assert!(models.get(&s, &cfg).is_none());
    }

    /// The record print is good for one generation: a sync that only
    /// changed a file carries it over its own bump, so the next quiet sync
    /// still reads no record; a copy another writer emptied (an older ktb
    /// drops or bumps the generation) is read and copied again.
    #[test]
    fn the_record_print_follows_the_generation() {
        let (t, cfg) = quiet_repo("noop-gen");
        let mut s = Store::open(&t.0).unwrap();
        fs::write(t.0.join("src/b.rs"), "pub fn beta_one() {}\n").unwrap();
        let out = sync(&Repo::new(&t.0), &cfg, &mut s, false).unwrap();
        assert_eq!((out.files, out.records), (1, 0));
        let repo = Repo::new(&t.0);
        sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(repo.parsed(), 0, "print carried over the bump");

        s.conn
            .execute_batch("DELETE FROM recs; DELETE FROM meta WHERE k='gen';")
            .unwrap();
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(out.records, 1);
        assert_eq!(n(&s, "SELECT count(*) FROM recs"), 1);
    }

    /// int-t08761#ac9, int-t08761#ac15: git lists no files: the reply says
    /// whether an index is left to answer from. One this build had to start
    /// again for its own schema has nothing in it.
    #[test]
    fn a_refused_sync_says_when_nothing_is_indexed() {
        let (t, cfg) = quiet_repo("refused");
        let repo = Repo::new(&t.0);
        let mut s = Store::open(&t.0).unwrap();
        sync(&repo, &cfg, &mut s, false).unwrap();
        // A worktree whose repo is gone.
        fs::remove_dir_all(t.0.join(".git")).unwrap();
        fs::write(t.0.join(".git"), "gitdir: /nonexistent\n").unwrap();
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        let said = out.warning.clone().unwrap_or_default();
        assert!(said.contains("the index was kept"), "{said}");
        assert_eq!(out.usable().unwrap(), Some(said));

        s.conn
            .execute("UPDATE meta SET v='0' WHERE k='schema'", [])
            .unwrap();
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        let said = out.warning.clone().unwrap_or_default();
        assert!(
            said.contains("nothing is indexed") && !said.contains("was kept"),
            "{said}"
        );
        assert!(out.usable().is_err());
    }

    #[test]
    fn skips() {
        assert!(skipped("node_modules/x/a.js", &[]));
        assert!(skipped("web/dist/a.js", &[]));
        assert!(skipped("a/.hidden/b.rs", &[]));
        assert!(skipped("app.min.js", &[]));
        assert!(!skipped("src/lib.rs", &[]));
        assert!(skipped("src/gen/x.rs", &["src/gen".into()]));
    }

    #[test]
    fn record_vector_text_leaves_out_checks() {
        let body = "Why it matters.\nac1: one detail\n- ac2: another\nac: not a check\nMore prose.";
        assert_eq!(
            rec_text("A title", body),
            "A title A title Why it matters.\nac: not a check\nMore prose."
        );
        let long = "x".repeat(700);
        assert_eq!(rec_text("T", &long).len(), "T T ".len() + 600);
    }

    /// int-t3qgk5#ac2: a file the disk fails to read keeps its row and
    /// symbols, `full` or not, and the reply names it and why.
    #[test]
    fn a_failed_read_keeps_the_row() {
        let t = Tmp::new("baddisk");
        for n in ["a", "b"] {
            let src = format!("pub fn {n}_thing() {{}}\n");
            fs::write(t.0.join(format!("src/{n}.rs")), src).unwrap();
        }
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut s = Store::open(&t.0).unwrap();
        assert_eq!(sync(&repo, &cfg, &mut s, false).unwrap().symbols, 2);
        *BAD_DISK.lock().unwrap() = Some(t.0.join("src/a.rs"));
        for full in [false, true] {
            let out = sync(&repo, &cfg, &mut s, full).unwrap();
            assert_eq!((out.removed, out.symbols), (0, 2));
            let w = out.warning.unwrap();
            assert!(
                w.contains("1 file(s)") && w.ends_with("src/a.rs: Input/output error"),
                "{w}"
            );
        }
        *BAD_DISK.lock().unwrap() = None;
        assert_eq!(sync(&repo, &cfg, &mut s, false).unwrap().warning, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_with_transient_io_error_is_failed_not_refused() {
        let t = Tmp::new("linkio");
        fs::write(t.0.join("src/real.rs"), "pub fn real() {}\n").unwrap();
        std::os::unix::fs::symlink("real.rs", t.0.join("src/alias.rs")).unwrap();
        std::os::unix::fs::symlink("loop.rs", t.0.join("src/loop.rs")).unwrap();

        let eio = std::io::Error::other("Input/output error");
        assert!(matches!(
            Seen::error(&t.0, "src/alias.rs", eio),
            Seen::Failed("src/alias.rs", _)
        ));
        for kind in [
            ErrorKind::NotFound,
            ErrorKind::NotADirectory,
            ErrorKind::PermissionDenied,
            ErrorKind::InvalidInput,
        ] {
            let e = std::io::Error::new(kind, "link resolution");
            assert!(
                matches!(
                    Seen::error(&t.0, "src/alias.rs", e),
                    Seen::Refused("src/alias.rs")
                ),
                "expected Refused for {kind:?}"
            );
        }
        let loop_err = fs::metadata(t.0.join("src/loop.rs")).unwrap_err();
        assert!(matches!(
            Seen::error(&t.0, "src/loop.rs", loop_err),
            Seen::Refused("src/loop.rs")
        ));
        assert!(matches!(
            Seen::error(
                &t.0,
                "src/real.rs",
                std::io::Error::from(ErrorKind::NotFound)
            ),
            Seen::Lost("src/real.rs")
        ));
    }
}
