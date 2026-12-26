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
    sync_to_read_with_dirty(repo, cfg, store, models, None)
}

/// Like [sync_to_read], reusing clean stats when the caller just ran git status.
pub fn sync_to_read_with_dirty(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    models: &mut Models,
    dirty: Option<&HashSet<String>>,
) -> Result<Said> {
    let why = match &store.unwritable {
        Some(why) => why.clone(),
        None => match sync_impl(repo, cfg, store, false, models, Fetch::Quick, dirty) {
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

const SKIP_FILES: &[&str] = &["ktesio.toml", "CLAUDE.md", "AGENTS.md"];

pub fn skipped(path: &str, extra: &[String]) -> bool {
    SKIP_FILES.contains(&path)
        || path
            .split('/')
            .rev()
            .skip(1)
            .any(|seg| SKIP_DIRS.contains(&seg) || (seg.starts_with('.') && seg.len() > 1))
        || SKIP_SUFFIX.iter().any(|s| path.ends_with(s))
        || extra.iter().any(|p| path_matches(p, path))
}

fn indexable(path: &str) -> bool {
    crate::lang::is_supported(path)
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
enum Seen<'a, T = Parsed> {
    Parsed(T),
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

impl<'a, T> Seen<'a, T> {
    fn error(root: &Path, path: &'a str, e: std::io::Error) -> Self {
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

// Keep the results of all batches together. Only after the last read can
// we distinguish a lost file from a disk that stopped answering.
struct Reads<'a> {
    on_disk: HashSet<&'a str>,
    lost: Vec<&'a str>,
    failed: Vec<(&'a str, std::io::Error)>,
}

impl<'a> Reads<'a> {
    fn accept<T>(&mut self, seen: Seen<'a, T>) -> Option<T> {
        match seen {
            Seen::Parsed(value) => return Some(value),
            Seen::Refused(p) => {
                self.on_disk.remove(p);
            }
            Seen::Lost(p) => self.lost.push(p),
            Seen::Failed(p, e) => self.failed.push((p, e)),
        }
        None
    }

    fn finish(
        &mut self,
        full: bool,
        listed: usize,
        known: &'a HashMap<String, (i64, i64, i64)>,
        blind: &[String],
    ) -> Option<String> {
        // A disk that stops answering must not empty the index. Deleted files
        // go, but not when not one of the listed files is left: `full` is then
        // the way to say they are gone.
        let all_lost =
            !full && self.lost.len() > 1 && self.lost.len() + self.failed.len() == listed;
        if !all_lost {
            for p in &self.lost {
                self.on_disk.remove(p);
            }
        }
        let unlisted = |p: &str| {
            blind.iter().find(|d| {
                d.is_empty()
                    || p.strip_prefix(d.as_str())
                        .is_some_and(|r| r.starts_with('/'))
            })
        };

        let mut hidden = None;
        if !blind.is_empty() {
            for p in known.keys() {
                if let Some(dir) = unlisted(p) {
                    self.on_disk.insert(p);
                    hidden.get_or_insert(dir);
                }
            }
        }
        if all_lost && self.lost.iter().any(|p| known.contains_key(*p)) {
            Some(format!(
                "none of the {} files listed here could be read, so the index keeps what it held of them; \
             if they are deleted, `ktb sync --full` drops them",
                listed
            ))
        } else if let Some(d) = hidden {
            Some(format!(
                "{} could not be listed, so the index keeps what it held of the files in it",
                if d.is_empty() {
                    "the repo's root"
                } else {
                    d.as_str()
                }
            ))
        } else {
            self.failed.first().map(|(p, e)| {
                format!(
                    "{} file(s) could not be read, so the index keeps what it held of them: {p}: {e}",
                    self.failed.len()
                )
            })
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

/// Binary search on a sorted little-endian `u32` token blob without allocating.
fn blob_contains(b: &[u8], needle: u32) -> bool {
    let mut lo = 0;
    let mut hi = b.len() / 4;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let off = mid * 4;
        let v = u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]);
        match v.cmp(&needle) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => return true,
        }
    }
    false
}

/// Edge-eligible token hash of an exported non-module symbol name.
fn edge_sym_hash(name: &str) -> Option<u32> {
    if name.contains("::") || name.contains('.') || name.len() < 3 {
        return None;
    }
    if GENERIC.contains(&name.to_ascii_lowercase().as_str()) {
        return None;
    }
    Some(tok_hash(name))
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

/// [`sync`], trusting `.git/index` stats for tracked files not in `dirty`
/// (from a fresh `git status --porcelain -z --untracked-files=all` just run
/// by `check`, `digest`, or `verify`) so unchanged files skip a redundant
/// `lstat` pass. Falls back to full `lstat` outside Unix/git, on racy or
/// special entries, and whenever `(size, mtime)` differs.
pub fn sync_with_dirty(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    dirty: &HashSet<String>,
) -> Result<SyncOut> {
    sync_impl(
        repo,
        cfg,
        store,
        false,
        &mut Models::default(),
        Fetch::Quick,
        Some(dirty),
    )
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
    sync_impl(repo, cfg, store, full, models, fetch, None)
}

fn sync_impl(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    full: bool,
    models: &mut Models,
    fetch: Fetch,
    dirty: Option<&HashSet<String>>,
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
        match sync_once(repo, cfg, store, full, models, fetch, dirty) {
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

/// Above this file count, sync switches module edges to incremental updates
/// and amortizes orphan vector GC (`dec-j96xej`, `dec-y33nsy`).
const LARGE_REPO_FILES: usize = 50_000;

/// Max files parsed and inserted per chunk inside the sync transaction on a
/// first or large sync, keeping peak memory bounded.
const SYNC_CHUNK_SIZE: usize = 512;

#[cfg(test)]
thread_local! {
    static LARGE_REPO_OVERRIDE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static CHUNK_SIZE_OVERRIDE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static CHUNKS_RUN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn large_repo_threshold() -> usize {
    #[cfg(test)]
    if let Some(n) = LARGE_REPO_OVERRIDE.get() {
        return n;
    }
    LARGE_REPO_FILES
}

fn sync_chunk_size() -> usize {
    #[cfg(test)]
    if let Some(n) = CHUNK_SIZE_OVERRIDE.get() {
        return n.max(1);
    }
    SYNC_CHUNK_SIZE.max(1)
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
    /// Files `lstat`-ed (`repo_file`) by the most recent `sync_once` on this thread.
    static STATED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn count(f: impl FnOnce(&mut Ops)) {
    let mut o = OPS.get();
    f(&mut o);
    OPS.set(o);
}

/// Hash and parse one path using already-validated `meta` from [`repo_file`].
fn parse_with_meta<'a>(
    root: &Path,
    p: &'a String,
    meta: &fs::Metadata,
    max: u64,
    start: i64,
    full: bool,
    known: &HashMap<String, (i64, i64, i64)>,
) -> Option<Seen<'a>> {
    if meta.len() > max {
        return Some(Seen::Refused(p));
    }
    let (size, mt) = (meta.len() as i64, mtime(meta));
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
    let info = if extract::is_binary(&bytes) {
        Some(FileInfo {
            lang: "binary",
            ..Default::default()
        })
    } else {
        let src = String::from_utf8_lossy(&bytes);
        if extract::is_generated(&src) {
            Some(FileInfo {
                lang: "generated",
                ..Default::default()
            })
        } else {
            extract::extract(p, &src)
        }
    };
    Some(Seen::Parsed(Parsed {
        path: p.clone(),
        hash,
        size,
        mtime: mt,
        info: Some(info.unwrap_or_default()),
    }))
}

/// Stat, hash, and parse one path if it changed relative to `known`.
#[allow(clippy::too_many_arguments)]
fn parse_one<'a>(
    root: &Path,
    p: &'a String,
    max: u64,
    start: i64,
    full: bool,
    known: &HashMap<String, (i64, i64, i64)>,
    dirty: Option<&HashSet<String>>,
    idx_stats: Option<&HashMap<String, (i64, i64)>>,
    #[cfg(test)] stated_count: &std::sync::atomic::AtomicUsize,
) -> Option<Seen<'a>> {
    let meta = if full {
        #[cfg(test)]
        stated_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match stat(root, p) {
            Ok(m) => m,
            Err(e) => return Some(Seen::error(root, p, e)),
        }
    } else {
        match stat_needs_work(
            root,
            p,
            max,
            start,
            known,
            dirty,
            idx_stats,
            #[cfg(test)]
            stated_count,
        )? {
            Seen::Parsed((_, m)) => m,
            Seen::Lost(p) => return Some(Seen::Lost(p)),
            Seen::Refused(p) => return Some(Seen::Refused(p)),
            Seen::Failed(p, e) => return Some(Seen::Failed(p, e)),
        }
    };
    parse_with_meta(root, p, &meta, max, start, full, known)
}

/// Stat-only filter used on large incremental syncs (`paths.len() > chunk_size`)
/// to decide how many files changed before reading or parsing any of them.
/// Returns the validated [`fs::Metadata`] so parsing reuses it without a second
/// `repo_file` stat.
#[allow(clippy::too_many_arguments)]
fn stat_needs_work<'a>(
    root: &Path,
    p: &'a String,
    max: u64,
    start: i64,
    known: &HashMap<String, (i64, i64, i64)>,
    dirty: Option<&HashSet<String>>,
    idx_stats: Option<&HashMap<String, (i64, i64)>>,
    #[cfg(test)] stated_count: &std::sync::atomic::AtomicUsize,
) -> Option<Seen<'a, (&'a String, fs::Metadata)>> {
    if let (Some(dirty), Some(idx_stats)) = (dirty, idx_stats) {
        if !dirty.contains(p.as_str()) {
            if let (Some(prev), Some(&(isize, imt))) = (known.get(p), idx_stats.get(p)) {
                if isize <= max as i64
                    && prev.1 != SMUDGED
                    && prev.0 == isize
                    && prev.1 == imt
                    && !racy(imt, start)
                {
                    return None;
                }
            }
        }
    }
    #[cfg(test)]
    stated_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let meta = match stat(root, p) {
        Ok(m) => m,
        Err(e) => return Some(Seen::error(root, p, e)),
    };
    if meta.len() > max {
        return Some(Seen::Refused(p));
    }
    let (size, mt) = (meta.len() as i64, mtime(&meta));
    if known.get(p).is_some_and(|k| k.0 == size && k.1 == mt) {
        return None;
    }
    Some(Seen::Parsed((p, meta)))
}

struct BatchState<'a> {
    known: &'a HashMap<String, (i64, i64, i64)>,
    track_exports: bool,
    changed_paths: Vec<String>,
    added_paths: Vec<String>,
    changed_files: usize,
    deleted_rows: usize,
    changed_ids: HashSet<i64>,
    old_exports: HashMap<i64, HashSet<u32>>,
    new_exports: HashMap<i64, HashSet<u32>>,
}

/// Write a batch of parsed files (mtime-only touches and full upserts) into `tx`.
/// Returns the `files.id` values upserted with full parsed content in this batch.
fn write_parsed_batch(
    tx: &ktesio_store::rusqlite::Connection,
    batch: &[Parsed],
    state: &mut BatchState<'_>,
) -> Result<Vec<i64>> {
    let mut touch = tx.prepare_cached("UPDATE files SET mtime=?2, size=?3 WHERE path=?1")?;
    for p in batch.iter().filter(|p| p.info.is_none()) {
        touch.execute(params![p.path, p.mtime, p.size])?;
    }
    let mut sel_exp = tx.prepare_cached(
        "SELECT DISTINCT name FROM syms WHERE file=?1 AND exported=1 AND kind != 'module'",
    )?;
    let mut del_fts = tx
        .prepare_cached("DELETE FROM sym_fts WHERE rowid IN (SELECT id FROM syms WHERE file=?1)")?;
    let mut del_syms = tx.prepare_cached("DELETE FROM syms WHERE file=?1")?;
    let mut up_file = tx.prepare_cached(
        "INSERT INTO files(path, hash, size, mtime, lang, lines, doc, tokens, eh, imports)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)
         ON CONFLICT(path) DO UPDATE SET hash=excluded.hash, size=excluded.size,
           mtime=excluded.mtime, lang=excluded.lang, lines=excluded.lines,
           doc=excluded.doc, tokens=excluded.tokens, eh=NULL, imports=excluded.imports
         RETURNING id",
    )?;
    let mut ins_sym = tx.prepare_cached(
        "INSERT INTO syms(file, name, kind, sig, line, exported, doc, eh)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL) RETURNING id",
    )?;
    let mut ins_fts = tx.prepare_cached("INSERT INTO sym_fts(rowid, words) VALUES(?1, ?2)")?;
    let mut written_ids = Vec::new();
    for p in batch.iter().filter(|p| p.info.is_some()) {
        let info = p.info.as_ref().expect("changed");
        let existed = state.known.contains_key(&p.path);
        if !existed {
            state.added_paths.push(p.path.clone());
        }
        let imports_str = info.imports.join("\n");
        let fid: i64 = up_file.query_row(
            params![
                p.path,
                p.hash,
                p.size,
                p.mtime,
                info.lang,
                info.lines,
                info.doc,
                tokens_blob(&info.tokens),
                imports_str
            ],
            |r| r.get(0),
        )?;
        written_ids.push(fid);
        if state.track_exports {
            let mut old_set = HashSet::new();
            let rows = sel_exp.query_map([fid], |r| r.get::<_, String>(0))?;
            for name in rows {
                if let Some(h) = edge_sym_hash(&name?) {
                    old_set.insert(h);
                }
            }
            state.old_exports.insert(fid, old_set);
            state.changed_ids.insert(fid);
        }
        del_fts.execute([fid])?;
        let ds = del_syms.execute([fid])?;
        state.deleted_rows += ds + usize::from(existed);
        let mut new_set = HashSet::new();
        for s in &info.syms {
            if state.track_exports && s.exported && s.kind != "module" {
                if let Some(h) = edge_sym_hash(&s.name) {
                    new_set.insert(h);
                }
            }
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
        if state.track_exports {
            state.new_exports.insert(fid, new_set);
        }
        state.changed_files += 1;
        state.changed_paths.push(p.path.clone());
    }
    Ok(written_ids)
}

/// Prepare embedding model metadata in `tx` before embedding pending rows.
/// Returns `(same_file, clear, reset)`.
fn prepare_model_tx(
    tx: &ktesio_store::rusqlite::Connection,
    m: &Model,
) -> Result<(bool, bool, bool)> {
    let same_id = meta(tx, "embed_model")?.as_deref() == Some(m.id.as_str());
    let same_file = meta(tx, "embed_file")?.as_deref() == Some(m.file.as_str());
    let mut clear = !same_id;
    let mut reset = false;
    if !same_id || !same_file {
        let print = format!("{:016x}", xxh3_64(m.bytes()));
        if same_id && meta(tx, "embed_print")?.is_some_and(|p| p != print) {
            clear = true;
            tx.execute("DELETE FROM emb", [])?;
        }
        set_meta(tx, "embed_print", &print)?;
    }
    if clear {
        for t in ["syms", "files", "recs"] {
            reset |= tx.execute(&format!("UPDATE {t} SET eh=NULL WHERE eh IS NOT NULL"), [])? > 0;
        }
        set_meta(tx, "embed_model", &m.id)?;
    }
    Ok((same_file, clear, reset))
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
    dirty: Option<&HashSet<String>>,
) -> Result<Option<SyncOut>> {
    let t0 = Instant::now();
    // Before any stat: a file racy as of its stat is racy as of this too.
    let start = now_nanos();
    let root = &repo.root;
    let mut out = SyncOut::default();
    let max = cfg.index.max_file_kb as u64 * 1024;
    let chunk_size = sync_chunk_size().max(1);

    // 1. What is on disk, and HEAD alongside (pure-Rust first, git fallback).
    let native_head = ktesio_model::read_head_native(root);
    let head = matches!(native_head, ktesio_model::HeadState::Unknown)
        .then(|| git_start(root, &["rev-parse", "HEAD"]));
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

    // When the caller just ran `git status`, read `.git/index` once (zero
    // lstat) so tracked files git already proved clean skip a duplicate stat.
    let idx_stats = if !full && dirty.is_some() {
        ktesio_model::clean_index_stats(root)
    } else {
        None
    };

    #[cfg(test)]
    let stated_count = std::sync::atomic::AtomicUsize::new(0);

    // 2. Choose unchunked (parse before lock) vs chunked (parse & insert in
    // bounded chunks inside the single transaction to keep peak RSS bounded).

    let mut reads = Reads {
        on_disk: paths.iter().map(String::as_str).collect(),
        lost: Vec::new(),
        failed: Vec::new(),
    };
    let mut parsed = Vec::new();
    let mut chunked_paths: Vec<(&String, Option<fs::Metadata>)> = Vec::new();
    if (known.is_empty() || full) && paths.len() > chunk_size {
        chunked_paths = paths.iter().map(|p| (p, None)).collect();
    } else if paths.len() > chunk_size {
        let cand: Vec<_> = paths
            .par_iter()
            .filter_map(|p| {
                stat_needs_work(
                    root,
                    p,
                    max,
                    start,
                    &known,
                    dirty,
                    idx_stats.as_ref(),
                    #[cfg(test)]
                    &stated_count,
                )
            })
            .collect();
        let work: Vec<_> = cand.into_iter().filter_map(|c| reads.accept(c)).collect();
        if work.len() > chunk_size {
            chunked_paths = work.into_iter().map(|(p, m)| (p, Some(m))).collect();
        } else if !work.is_empty() {
            let seen: Vec<_> = work
                .into_par_iter()
                .filter_map(|(p, meta)| parse_with_meta(root, p, &meta, max, start, false, &known))
                .collect();
            parsed = seen.into_iter().filter_map(|s| reads.accept(s)).collect();
        }
    } else {
        let seen: Vec<_> = paths
            .par_iter()
            .filter_map(|p| {
                parse_one(
                    root,
                    p,
                    max,
                    start,
                    full,
                    &known,
                    dirty,
                    idx_stats.as_ref(),
                    #[cfg(test)]
                    &stated_count,
                )
            })
            .collect();
        parsed = seen.into_iter().filter_map(|s| reads.accept(s)).collect();
    }
    #[cfg(test)]
    STATED.set(stated_count.load(std::sync::atomic::Ordering::Relaxed));

    if chunked_paths.is_empty() {
        out.warning = reads.finish(full, paths.len(), &known, &blind);
    }

    let pre_changed_count = parsed.iter().filter(|p| p.info.is_some()).count();
    let pre_removed_any = known.keys().any(|p| !reads.on_disk.contains(p.as_str()));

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
    } else if !same_file
        || pending
        || pre_changed_count > 0
        || !chunked_paths.is_empty()
        || !recs_same
    {
        Some(models.load(cfg, || model(store, cfg, fetch)).map(|_| ()))
    } else {
        None
    };

    // 2d. Nothing to do: no write lock, no write. HEAD counts only when
    // git names one, as nothing is written without it.
    let head = match native_head {
        ktesio_model::HeadState::Commit(sha) => Some(sha),
        ktesio_model::HeadState::Unborn => None,
        ktesio_model::HeadState::Unknown => {
            match head
                .expect("spawned for unknown head")
                .and_then(GitRead::output)
            {
                Ok(o) if o.status.success() => {
                    Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
                }
                Err(e) if e.fault == GitFault::TimedOut => {
                    return Err(ktesio_store::Error(e.to_string()));
                }
                _ => None,
            }
        }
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
        && chunked_paths.is_empty()
        && !pre_removed_any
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
    let threshold = large_repo_threshold();
    let est_changed = if chunked_paths.is_empty() {
        pre_changed_count
    } else {
        chunked_paths.len()
    };
    let pre_removed_count = known
        .keys()
        .filter(|p| !reads.on_disk.contains(p.as_str()))
        .count();
    let track_exports = !full
        && !known.is_empty()
        && known.len() + est_changed >= threshold
        && (est_changed + pre_removed_count) * 4 <= known.len().max(1);

    // Resolve model handle inside the transaction so chunked sync can embed
    // per chunk (bounding peak memory) while unchunked sync embeds at the end.
    let model: std::result::Result<Option<&Model>, String> = match loaded {
        Some(Err(e)) => Err(e),
        Some(Ok(())) => Ok(models.held()),
        None if meta(&tx, "embed_file")? == file && !waiting(&tx)? => Ok(None),
        None => models
            .load(cfg, || ktesio_embed::open(spec, false).map_err(|e| e.0))
            .map(Some),
    };
    let mut model_state: Option<(bool, bool)> = None; // (same_file, clear)
    let mut reset = false;
    let mut had_todo = false;

    let mut batch_state = BatchState {
        known: &known,
        track_exports,
        changed_paths: Vec::new(),
        added_paths: Vec::new(),
        changed_files: 0,
        deleted_rows: 0,
        changed_ids: HashSet::new(),
        old_exports: HashMap::new(),
        new_exports: HashMap::new(),
    };

    if !chunked_paths.is_empty() {
        if let Ok(Some(m)) = model {
            let (sf, clr, rst) = prepare_model_tx(&tx, m)?;
            model_state = Some((sf, clr));
            reset |= rst;
        }
        #[cfg(test)]
        let chunk_stated = std::sync::atomic::AtomicUsize::new(0);
        for chunk in chunked_paths.chunks(chunk_size) {
            #[cfg(test)]
            CHUNKS_RUN.set(CHUNKS_RUN.get() + 1);
            let seen: Vec<_> = chunk
                .par_iter()
                .filter_map(|(p, pre_meta)| match pre_meta {
                    Some(meta) => parse_with_meta(root, p, meta, max, start, full, &known),
                    None => parse_one(
                        root,
                        p,
                        max,
                        start,
                        full,
                        &known,
                        None,
                        None,
                        #[cfg(test)]
                        &chunk_stated,
                    ),
                })
                .collect();
            let batch: Vec<_> = seen.into_iter().filter_map(|s| reads.accept(s)).collect();
            let chunk_fids = if !batch.is_empty() {
                write_parsed_batch(&tx, &batch, &mut batch_state)?
            } else {
                Vec::new()
            };
            drop(batch);
            // Scope per-chunk embedding strictly to the live files written in
            // this chunk so we never embed soon-to-be-deleted files, old
            // soon-to-be-replaced records, or pull all unchanged rows into RAM.
            if let Ok(Some(m)) = model {
                if !chunk_fids.is_empty() {
                    let (emb, todo_ran) = embed_pending_for_files(&tx, m, &chunk_fids)?;
                    out.embedded += emb;
                    had_todo |= todo_ran;
                }
            }
        }
        out.warning = reads.finish(full, paths.len(), &known, &blind);
        #[cfg(test)]
        if known.is_empty() || full {
            STATED.set(chunk_stated.load(std::sync::atomic::Ordering::Relaxed));
        }
    } else if !parsed.is_empty() {
        let _ = write_parsed_batch(&tx, &parsed, &mut batch_state)?;
    }

    let removed: Vec<&str> = known
        .keys()
        .map(String::as_str)
        .filter(|p| !reads.on_disk.contains(p))
        .collect();
    out.files = batch_state.changed_files;
    out.removed = removed.len();

    // Ordering invariant: all `write_parsed_batch` inserts MUST precede
    // `removed` deletes. SQLite reuses a deleted max `INTEGER PRIMARY KEY`
    // rowid on subsequent inserts; inserting first guarantees `removed_ids`
    // and `batch_state.changed_ids` are strictly disjoint for incremental edges.
    let mut removed_ids: HashSet<i64> = HashSet::new();
    if !removed.is_empty() {
        let mut sel_exp = tx.prepare_cached(
            "SELECT DISTINCT name FROM syms WHERE file=?1 AND exported=1 AND kind != 'module'",
        )?;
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
                if batch_state.track_exports {
                    let mut set = HashSet::new();
                    let rows = sel_exp.query_map([id], |r| r.get::<_, String>(0))?;
                    for name in rows {
                        if let Some(h) = edge_sym_hash(&name?) {
                            set.insert(h);
                        }
                    }
                    batch_state.old_exports.insert(id, set);
                    removed_ids.insert(id);
                }
                del_fts.execute([id])?;
                let ds = del_syms.execute([id])?;
                batch_state.deleted_rows += ds + 1;
            }
        }
        batch_state
            .changed_paths
            .extend(removed.iter().map(|s| (*s).to_string()));
    }

    let mut deleted_rows = batch_state.deleted_rows;
    let total_files: usize =
        tx.query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0))? as usize;

    // 3. Module edges: full pass by default; incremental from 50,000 files up.
    if !batch_state.changed_paths.is_empty() {
        let use_incremental = batch_state.track_exports
            && total_files >= threshold
            && (batch_state.changed_ids.len() + removed_ids.len()) * 4 <= total_files;
        if use_incremental {
            let removed_paths: Vec<String> = removed.iter().map(|s| (*s).to_string()).collect();
            update_edges_incremental(
                &tx,
                &removed_ids,
                &batch_state.changed_ids,
                &batch_state.added_paths,
                &removed_paths,
                &batch_state.old_exports,
                &batch_state.new_exports,
            )?;
        } else {
            rebuild_edges_full(&tx)?;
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
                deleted_rows += 1;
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
                deleted_rows += 1;
                out.records += 1;
            }
        }
    }
    if !batch_state.changed_paths.is_empty() {
        let mut st = tx.prepare("SELECT id, paths FROM recs WHERE active=1 ORDER BY id")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, paths) = row?;
            let paths: Vec<String> = serde_json::from_str(&paths).unwrap_or_default();
            if paths.iter().any(|pat| {
                batch_state
                    .changed_paths
                    .iter()
                    .any(|p| path_matches(pat, p))
            }) {
                out.affected.push(id);
            }
        }
    }

    // 5. Embeddings for remaining rows (all rows on unchunked sync, records on
    // chunked sync) and orphan vector GC.
    out.embeddings = match model {
        Err(e) => format!("off ({e})"),
        Ok(None) => {
            if deleted_rows > 0 || full {
                gc_emb(&tx, deleted_rows, total_files, full)?;
            }
            format!("on ({})", cfg.index.model)
        }
        Ok(Some(m)) => {
            let (same_file, clear) = match model_state {
                Some(st) => st,
                None => {
                    let (sf, clr, rst) = prepare_model_tx(&tx, m)?;
                    reset |= rst;
                    (sf, clr)
                }
            };
            let (embedded, todo_ran) = embed_pending(&tx, m)?;
            out.embedded += embedded;
            had_todo |= todo_ran;
            if had_todo || deleted_rows > 0 || full || clear {
                gc_emb(&tx, deleted_rows, total_files, full || clear)?;
            }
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
    if !in_memory {
        if let Some(h) = moved {
            let _ = ktesio_model::write_in_repo(root, MARKER, h.as_bytes());
        }
        // Keep the mmap'd vector slab aligned with the committed generation.
        if store.open_vector_slab().is_none() {
            store.sync_vector_slab();
        }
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

/// Load all exported non-module code symbol definitions, before the `AMBIGUOUS` cut.
/// Non-code languages (markdown/yaml/toml/css/binary/generated) are excluded so
/// headings and config keys never pollute identifier-fallback edges.
fn load_raw_defs(conn: &ktesio_store::rusqlite::Connection) -> Result<HashMap<u32, Vec<i64>>> {
    let mut defs: HashMap<u32, Vec<i64>> = HashMap::new();
    let mut st = conn.prepare(
        "SELECT DISTINCT s.file, s.name FROM syms s JOIN files f ON f.id = s.file \
         WHERE s.exported=1 AND s.kind != 'module' \
         AND f.lang NOT IN ('markdown', 'yaml', 'toml', 'css', 'binary', 'generated')",
    )?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (f, name) = row?;
        let Some(h) = edge_sym_hash(&name) else {
            continue;
        };
        let v = defs.entry(h).or_default();
        if !v.contains(&f) {
            v.push(f);
        }
    }
    Ok(defs)
}

/// Full module-edge pass (default below 50,000 files and on `--full`).
fn rebuild_edges_full(tx: &ktesio_store::rusqlite::Connection) -> Result<()> {
    tx.execute("DELETE FROM edges", [])?;
    let mut defs = load_raw_defs(tx)?;
    defs.retain(|_, v| v.len() <= AMBIGUOUS);
    let rows: Vec<(i64, String, String, String, Vec<u32>)> = {
        let mut st = tx.prepare("SELECT id, path, lang, imports, tokens FROM files")?;
        st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                blob_tokens(&r.get::<_, Vec<u8>>(4)?),
            ))
        })?
        .collect::<std::result::Result<_, _>>()?
    };
    let path_list: Vec<(i64, String, String)> = rows
        .iter()
        .map(|(id, p, l, _, _)| (*id, p.clone(), l.clone()))
        .collect();
    let path_idx = crate::edges::PathIndex::build(&path_list);
    #[cfg(test)]
    count(|o| o.edge_files += rows.len());
    let edges: Vec<(i64, i64, i64)> = rows
        .par_iter()
        .flat_map_iter(|(f, path, lang, imports, toks)| {
            let w =
                crate::edges::compute_file_edges(*f, path, lang, imports, toks, &path_idx, &defs);
            w.into_iter().map(move |(g, n)| (*f, g, n))
        })
        .collect();
    let mut ins = tx.prepare_cached("INSERT INTO edges(src, dst, w) VALUES(?1, ?2, ?3)")?;
    for (a, b, w) in edges {
        ins.execute(params![a, b, w])?;
    }
    Ok(())
}

/// Incremental module-edge update (from 50,000 files up): removes edges
/// touching deleted files, recomputes outgoing edges of changed files and any
/// untouched files whose resolved imports could be affected by added/removed
/// paths, and applies exact weight deltas for identifier-matching changes.
#[allow(clippy::too_many_arguments)]
fn update_edges_incremental(
    tx: &ktesio_store::rusqlite::Connection,
    removed_ids: &HashSet<i64>,
    changed_ids: &HashSet<i64>,
    added_paths: &[String],
    removed_paths: &[String],
    old_exports: &HashMap<i64, HashSet<u32>>,
    new_exports: &HashMap<i64, HashSet<u32>>,
) -> Result<()> {
    debug_assert!(
        removed_ids.is_disjoint(changed_ids),
        "removed_ids and changed_ids must be disjoint (inserts precede deletes)"
    );

    let mut recompute_srcs: HashSet<i64> = changed_ids.clone();

    // 1. Collect files that pointed to removed files (their explicit-vs-fallback
    // mode may transition), then drop all edges touching deleted files.
    if !removed_ids.is_empty() {
        let mut sel_in = tx.prepare_cached("SELECT DISTINCT src FROM edges WHERE dst=?1")?;
        let mut del_both = tx.prepare_cached("DELETE FROM edges WHERE src=?1 OR dst=?1")?;
        for &fid in removed_ids {
            let rows = sel_in.query_map([fid], |r| r.get::<_, i64>(0))?;
            for r in rows {
                let src = r?;
                if !removed_ids.contains(&src) {
                    recompute_srcs.insert(src);
                }
            }
            del_both.execute([fid])?;
        }
    }

    // Build PathIndex and current definitions.
    let path_list: Vec<(i64, String, String)> = {
        let mut st = tx.prepare("SELECT id, path, lang FROM files")?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?
    };
    let path_idx = crate::edges::PathIndex::build(&path_list);

    // On added or removed paths, recompute untouched files whose raw `imports`
    // reference any path segment of the mutated files. Zero work on pure edits.
    if !added_paths.is_empty() || !removed_paths.is_empty() {
        let mut mutated = Vec::with_capacity(added_paths.len() + removed_paths.len());
        mutated.extend(added_paths.iter().cloned());
        mutated.extend(removed_paths.iter().cloned());
        let keys = crate::edges::mutated_path_keys(&mutated);
        if !keys.is_empty() {
            let mut st = tx.prepare("SELECT id, imports FROM files WHERE imports != ''")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            for r in rows {
                let (id, imports) = r?;
                if !recompute_srcs.contains(&id)
                    && crate::edges::imports_touch_keys(&imports, &keys)
                {
                    recompute_srcs.insert(id);
                }
            }
        }
    }

    let raw_defs = load_raw_defs(tx)?;
    let mut defs: HashMap<u32, Vec<i64>> = HashMap::with_capacity(raw_defs.len());
    for (&h, v) in &raw_defs {
        if v.len() <= AMBIGUOUS {
            defs.insert(h, v.clone());
        }
    }

    // 2. Recompute outgoing edges for changed / import-affected files.
    if !recompute_srcs.is_empty() {
        let mut del_src = tx.prepare_cached("DELETE FROM edges WHERE src=?1")?;
        let mut sel_file =
            tx.prepare_cached("SELECT path, lang, imports, tokens FROM files WHERE id=?1")?;
        let mut ins = tx.prepare_cached("INSERT INTO edges(src, dst, w) VALUES(?1, ?2, ?3)")?;
        for &fid in &recompute_srcs {
            del_src.execute([fid])?;
            let (path, lang, imports, blob): (String, String, String, Vec<u8>) =
                sel_file.query_row([fid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            let toks = blob_tokens(&blob);
            let w = crate::edges::compute_file_edges(
                fid, &path, &lang, &imports, &toks, &path_idx, &defs,
            );
            for (g, n) in w {
                ins.execute(params![fid, g, n])?;
            }
        }
        #[cfg(test)]
        count(|o| o.edge_files += recompute_srcs.len());
    }

    // 3. Determine exported hashes whose definer set changed.
    let mut dirty_hashes: HashSet<u32> = HashSet::new();
    for &fid in removed_ids {
        if let Some(old) = old_exports.get(&fid) {
            dirty_hashes.extend(old.iter().copied());
        }
    }
    for &fid in changed_ids {
        let old = old_exports.get(&fid);
        let new = new_exports.get(&fid);
        if let Some(o) = old {
            for &h in o {
                if !new.is_some_and(|n| n.contains(&h)) {
                    dirty_hashes.insert(h);
                }
            }
        }
        if let Some(n) = new {
            for &h in n {
                if !old.is_some_and(|o| o.contains(&h)) {
                    dirty_hashes.insert(h);
                }
            }
        }
    }
    if dirty_hashes.is_empty() {
        return Ok(());
    }

    let mut old_by_hash: HashMap<u32, Vec<i64>> = HashMap::new();
    for (&fid, old) in old_exports {
        for &h in old {
            old_by_hash.entry(h).or_default().push(fid);
        }
    }
    let mut new_by_hash: HashMap<u32, Vec<i64>> = HashMap::new();
    for (&fid, new) in new_exports {
        for &h in new {
            new_by_hash.entry(h).or_default().push(fid);
        }
    }

    let mut deltas: Vec<(u32, Vec<i64>, Vec<i64>)> = Vec::new();
    for h in dirty_hashes {
        let mut old_set: HashSet<i64> = raw_defs
            .get(&h)
            .map(|v| v.iter().copied().collect())
            .unwrap_or_default();
        if let Some(fids) = new_by_hash.get(&h) {
            for &fid in fids {
                old_set.remove(&fid);
            }
        }
        if let Some(fids) = old_by_hash.get(&h) {
            for &fid in fids {
                old_set.insert(fid);
            }
        }
        let old_active: HashSet<i64> = if old_set.len() <= AMBIGUOUS {
            old_set
        } else {
            HashSet::new()
        };
        let new_active: HashSet<i64> = defs
            .get(&h)
            .map(|v| v.iter().copied().collect())
            .unwrap_or_default();
        if old_active == new_active {
            continue;
        }
        let rem: Vec<i64> = old_active
            .difference(&new_active)
            .copied()
            .filter(|id| !removed_ids.contains(id))
            .collect();
        let add: Vec<i64> = new_active.difference(&old_active).copied().collect();
        if !rem.is_empty() || !add.is_empty() {
            deltas.push((h, rem, add));
        }
    }
    if deltas.is_empty() {
        return Ok(());
    }

    type DeltaSlices<'a> = (&'a [i64], &'a [i64]);
    let delta_map: Option<HashMap<u32, DeltaSlices<'_>>> = (deltas.len() > 64).then(|| {
        deltas
            .iter()
            .map(|(h, rem, add)| (*h, (rem.as_slice(), add.as_slice())))
            .collect()
    });
    let mut updates: Vec<(i64, Vec<(i64, i64)>)> = Vec::new();
    let mut recompute_explicit: Vec<(i64, String, String, String, Vec<u8>)> = Vec::new();
    {
        let mut st = tx.prepare("SELECT id, path, lang, imports, tokens FROM files")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let src: i64 = r.get(0)?;
            if recompute_srcs.contains(&src) {
                continue;
            }
            let lang: String = r.get(2)?;
            if crate::edges::is_non_code_lang(&lang) {
                continue;
            }
            let blob = r.get_ref(4)?.as_blob().unwrap_or(&[]);
            let mut dw: HashMap<i64, i64> = HashMap::new();
            if let Some(map) = &delta_map {
                for c in blob.chunks_exact(4) {
                    let tok = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                    if let Some(&(rem, add)) = map.get(&tok) {
                        for &dst in rem {
                            if dst != src {
                                *dw.entry(dst).or_default() -= 1;
                            }
                        }
                        for &dst in add {
                            if dst != src {
                                *dw.entry(dst).or_default() += 1;
                            }
                        }
                    }
                }
            } else {
                for (h, rem, add) in &deltas {
                    if blob_contains(blob, *h) {
                        for &dst in rem {
                            if dst != src {
                                *dw.entry(dst).or_default() -= 1;
                            }
                        }
                        for &dst in add {
                            if dst != src {
                                *dw.entry(dst).or_default() += 1;
                            }
                        }
                    }
                }
            }
            dw.retain(|_, v| *v != 0);
            if dw.is_empty() {
                continue;
            }
            // If this untouched file has resolved explicit imports, recompute its
            // exact outgoing edges when any explicit target or same-dir peer's
            // exported symbols changed (preserves the min-1 import floor).
            let imports: String = r.get(3)?;
            if !imports.is_empty() {
                let path: String = r.get(1)?;
                let explicit =
                    crate::edges::resolve_imports(src, &path, &lang, &imports, &path_idx);
                if !explicit.is_empty() {
                    let same_dir_pkg = crate::edges::is_same_dir_pkg_lang(&lang);
                    if dw.keys().any(|dst| {
                        explicit.contains_key(dst) || (same_dir_pkg && path_idx.same_dir(src, *dst))
                    }) {
                        recompute_explicit.push((src, path, lang, imports, blob.to_vec()));
                    }
                    continue;
                }
            }
            updates.push((src, dw.into_iter().collect()));
        }
    }
    #[cfg(test)]
    count(|o| o.edge_files += updates.len() + recompute_explicit.len());
    if !recompute_explicit.is_empty() {
        let mut del_src = tx.prepare_cached("DELETE FROM edges WHERE src=?1")?;
        let mut ins = tx.prepare_cached("INSERT INTO edges(src, dst, w) VALUES(?1, ?2, ?3)")?;
        for (src, path, lang, imports, blob) in recompute_explicit {
            del_src.execute([src])?;
            let toks = blob_tokens(&blob);
            let w = crate::edges::compute_file_edges(
                src, &path, &lang, &imports, &toks, &path_idx, &defs,
            );
            for (g, n) in w {
                ins.execute(params![src, g, n])?;
            }
        }
    }
    let mut sel_w = tx.prepare_cached("SELECT w FROM edges WHERE src=?1 AND dst=?2")?;
    let mut del_e = tx.prepare_cached("DELETE FROM edges WHERE src=?1 AND dst=?2")?;
    let mut up_e = tx.prepare_cached(
        "INSERT INTO edges(src, dst, w) VALUES(?1, ?2, ?3) \
         ON CONFLICT(src, dst) DO UPDATE SET w=excluded.w",
    )?;
    for (src, changes) in updates {
        for (dst, delta) in changes {
            let cur: i64 = sel_w
                .query_row(params![src, dst], |r| r.get(0))
                .optional()?
                .unwrap_or(0);
            let nw = cur + delta;
            if nw <= 0 {
                del_e.execute(params![src, dst])?;
            } else {
                up_e.execute(params![src, dst, nw])?;
            }
        }
    }
    Ok(())
}

/// Embed the collected `(table, rowid, text)` items, writing any missing
/// vectors into `emb` and updating each item's `eh`. Uses per-item PK lookups
/// in `emb` when `todo` is under 5% of `emb` instead of loading every hash.
fn embed_todo(
    conn: &ktesio_store::rusqlite::Connection,
    m: &Model,
    todo: Vec<(&'static str, i64, String)>,
) -> Result<(usize, bool)> {
    if todo.is_empty() {
        return Ok((0, false));
    }
    let salt = xxh3_64(m.id.as_bytes());
    let h = |t: &str| (xxh3_64(t.as_bytes()) ^ salt) as i64;
    let hashes: Vec<i64> = todo.iter().map(|(_, _, t)| h(t)).collect();
    let emb_count: usize =
        conn.query_row("SELECT count(*) FROM emb", [], |r| r.get::<_, i64>(0))? as usize;
    let have: HashSet<i64> = if emb_count == 0 {
        HashSet::new()
    } else if todo.len().saturating_mul(20) < emb_count {
        let mut exists = conn.prepare_cached("SELECT 1 FROM emb WHERE h=?1")?;
        let mut set = HashSet::with_capacity(hashes.len());
        let mut checked = HashSet::with_capacity(hashes.len());
        for &hh in &hashes {
            if checked.insert(hh) && exists.exists([hh])? {
                set.insert(hh);
            }
        }
        set
    } else {
        let mut st = conn.prepare("SELECT h FROM emb")?;
        st.query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    let mut seen_missing: HashSet<i64> = HashSet::new();
    let to_embed: Vec<(i64, &str)> = todo
        .iter()
        .zip(hashes.iter())
        .filter(|(_, hh)| !have.contains(hh) && seen_missing.insert(**hh))
        .map(|((_, _, t), hh)| (*hh, t.as_str()))
        .collect();
    let fresh: Vec<(i64, Vec<u8>)> = to_embed
        .par_iter()
        .filter_map(|(hh, t)| m.embed(t).map(|v| (*hh, Vector::quantize(&v))))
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
    Ok((n, true))
}

/// Compute vectors for pending rows belonging strictly to `file_ids` (used per
/// chunk during chunked sync so removed files and stale records are never
/// embedded and peak memory stays bounded to one chunk).
fn embed_pending_for_files(
    conn: &ktesio_store::rusqlite::Connection,
    m: &Model,
    file_ids: &[i64],
) -> Result<(usize, bool)> {
    let mut todo: Vec<(&'static str, i64, String)> = Vec::new();
    {
        let mut sel_syms = conn.prepare_cached(
            "SELECT s.id, s.name, s.kind, s.sig, s.doc, f.path FROM syms s JOIN files f ON f.id=s.file
             WHERE s.file=?1 AND s.exported=1 AND s.eh IS NULL",
        )?;
        let mut sel_file = conn.prepare_cached(
            "SELECT f.id, f.path, f.doc, (SELECT group_concat(name, ' ') FROM
               (SELECT name FROM syms WHERE file=f.id AND exported=1 LIMIT 24))
             FROM files f WHERE f.id=?1 AND f.eh IS NULL",
        )?;
        for &fid in file_ids {
            let rows = sel_syms.query_map([fid], |r| {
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
            if let Some((id, t)) = sel_file
                .query_row([fid], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        format!(
                            "{} {} {}",
                            split_ident(&r.get::<_, String>(1)?.replace('/', " ")),
                            r.get::<_, String>(2)?,
                            split_ident(&r.get::<_, Option<String>>(3)?.unwrap_or_default())
                        ),
                    ))
                })
                .optional()?
            {
                todo.push(("files", id, t));
            }
        }
    }
    embed_todo(conn, m, todo)
}

/// Compute vectors for all remaining rows whose text hash has none yet.
/// Returns `(new_vectors, had_todo)`.
fn embed_pending(conn: &ktesio_store::rusqlite::Connection, m: &Model) -> Result<(usize, bool)> {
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
    embed_todo(conn, m, todo)
}

/// Drop vectors nothing points at any more. Runs every sync below 50,000 files;
/// from 50,000 files up, amortizes until deleted/replaced row churn reaches
/// 10% of `emb`, or on `--full` / model change.
fn gc_emb(
    conn: &ktesio_store::rusqlite::Connection,
    deleted_rows: usize,
    total_files: usize,
    force: bool,
) -> Result<()> {
    let threshold = large_repo_threshold();
    if !force && total_files >= threshold {
        let prev: usize = meta(conn, "emb_churn")?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let churn = prev.saturating_add(deleted_rows);
        let emb_count: usize =
            conn.query_row("SELECT count(*) FROM emb", [], |r| r.get::<_, i64>(0))? as usize;
        if emb_count == 0 || churn.saturating_mul(10) < emb_count {
            if churn != prev {
                set_meta(conn, "emb_churn", &churn.to_string())?;
            }
            return Ok(());
        }
    }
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
    if meta(conn, "emb_churn")?.is_some() {
        conn.execute("DELETE FROM meta WHERE k='emb_churn'", [])?;
    }
    Ok(())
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
    fn one_edit_ops(tag: &str, files: usize) -> Ops {
        let t = Tmp::new(&format!("{tag}-{files}"));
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
            [one_edit_ops("ops", 10), one_edit_ops("ops", 40)],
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
        for (size, full) in [(512, false), (512, true), (1, false), (1, true)] {
            let _guard = ChunkGuard::set(size);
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
            Seen::<Parsed>::error(&t.0, "src/alias.rs", eio),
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
                    Seen::<Parsed>::error(&t.0, "src/alias.rs", e),
                    Seen::Refused("src/alias.rs")
                ),
                "expected Refused for {kind:?}"
            );
        }
        let loop_err = fs::metadata(t.0.join("src/loop.rs")).unwrap_err();
        assert!(matches!(
            Seen::<Parsed>::error(&t.0, "src/loop.rs", loop_err),
            Seen::Refused("src/loop.rs")
        ));
        assert!(matches!(
            Seen::<Parsed>::error(
                &t.0,
                "src/real.rs",
                std::io::Error::from(ErrorKind::NotFound)
            ),
            Seen::Lost("src/real.rs")
        ));
    }

    /// int-gc2p19#ac1: a binary file with a code extension (random bytes
    /// containing NUL in the first 8 KiB) is indexed as `lang = "binary"` with
    /// zero symbols while valid sibling files still parse normally.
    #[test]
    fn sync_classifies_binary_file_as_binary_with_zero_symbols() {
        let t = Tmp::new("binary");
        let mut blob = vec![0xFFu8, 0xFE, 0x00, 0x80];
        let mut x: u64 = 0x1234_5678_9abc_def0;
        for _ in 0..32_768 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            blob.push(x as u8);
        }
        fs::write(t.0.join("src/x.ts"), &blob).unwrap();
        fs::write(
            t.0.join("src/good.ts"),
            "export function realFn(): number { return 1; }\n",
        )
        .unwrap();
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut s = Store::open(&t.0).unwrap();
        let out = sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(out.files, 2);
        let lang: String = s
            .conn
            .query_row("SELECT lang FROM files WHERE path='src/x.ts'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(lang, "binary");
        assert_eq!(
            n(
                &s,
                "SELECT count(*) FROM syms s JOIN files f ON f.id=s.file WHERE f.path='src/x.ts'"
            ),
            0
        );
        assert_eq!(
            n(
                &s,
                "SELECT count(*) FROM syms s JOIN files f ON f.id=s.file \
                 WHERE f.path='src/good.ts' AND s.name='realFn'"
            ),
            1
        );
    }

    /// int-gc2p19#ac2: a linked worktree with no cache seeds from its vetted
    /// sibling, inherits zero sibling run state, skips re-parsing unchanged
    /// files on its first sync, and matches a full sync row-for-row.
    #[test]
    fn seeded_worktree_sync_skips_unchanged_files_and_matches_full_sync() {
        let base = std::env::temp_dir().join(format!("ktesio-wt-seed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Guard(base.clone());
        let main = base.join("main");
        let wt = base.join("wt1");
        fs::create_dir_all(main.join("src")).unwrap();
        fs::write(main.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        for i in 0..15 {
            let next = (i + 1) % 15;
            fs::write(
                main.join(format!("src/m{i}.rs")),
                format!("//! Module {i}.\npub fn alpha_{i}() {{ alpha_{next}(); }}\n"),
            )
            .unwrap();
        }
        fs::create_dir_all(main.join(".ktesio/decisions")).unwrap();
        fs::write(
            main.join(".ktesio/decisions/dec-111111.md"),
            "+++\nid = \"dec-111111\"\nkind = \"decision\"\ntitle = \"Seed decision\"\n+++\n\nKeep state local.\n",
        )
        .unwrap();
        git_in(&main, &["init", "-q"]);
        git_in(&main, &["config", "core.autocrlf", "false"]);
        git_in(&main, &["config", "user.email", "t@example.com"]);
        git_in(&main, &["config", "user.name", "T"]);
        git_in(&main, &["add", "src", "ktesio.toml", ".ktesio/decisions"]);
        git_in(&main, &["commit", "-qm", "start"]);

        let cfg = Config::load(&main).unwrap();
        let mut ms = Store::open(&main).unwrap();
        let out = sync(&Repo::new(&main), &cfg, &mut ms, false).unwrap();
        assert_eq!(out.files, 15);
        // Add sibling run state that MUST NOT leak into wt1.
        ms.conn
            .execute(
                "INSERT INTO slices(id, intent, at, base, status) VALUES('slc-1', 'int-1', 1, 'abc', 'open')",
                [],
            )
            .unwrap();
        ms.conn
            .execute(
                "INSERT INTO tasks(id, slice, idx, goal, files, chk, depends, kind, tier, asms, acs, grp, status) \
                 VALUES('tsk-1', 'slc-1', 0, 'g', '[]', '', '[]', 'code', 'fast', '[]', '[]', 0, 'open')",
                [],
            )
            .unwrap();
        fs::write(main.join(".ktesio/cache/scan"), "ktb-scan deadbeef\n").unwrap();

        git_in(
            &main,
            &["worktree", "add", "-q", "-b", "wt1", wt.to_str().unwrap()],
        );
        // Edit 1 of 15 files in wt1; the other 14 are unchanged in content.
        fs::write(
            wt.join("src/m0.rs"),
            "//! Module 0 edited.\npub fn alpha_0() { alpha_1(); }\npub fn extra_0() {}\n",
        )
        .unwrap();

        let wt_cfg = Config::load(&wt).unwrap();
        let mut ws = Store::open(&wt).unwrap();
        assert_eq!(n(&ws, "SELECT count(*) FROM slices"), 0);
        assert_eq!(n(&ws, "SELECT count(*) FROM tasks"), 0);
        assert_eq!(
            fs::read_to_string(wt.join(".ktesio/cache/scan")).unwrap_or_default(),
            "ktb-scan deadbeef\n"
        );
        let wt_out = sync(&Repo::new(&wt), &wt_cfg, &mut ws, false).unwrap();
        assert_eq!(wt_out.files, 1, "only the 1 edited file should be parsed");

        let dump = |s: &Store| {
            let files: Vec<(String, i64, String, i64, String, Vec<u8>)> = s
                .conn
                .prepare("SELECT path, hash, lang, lines, doc, tokens FROM files ORDER BY path")
                .unwrap()
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                })
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap();
            let syms: Vec<(String, String, String, String, i64, bool, String)> = s
                .conn
                .prepare(
                    "SELECT f.path, s.name, s.kind, s.sig, s.line, s.exported, s.doc \
                     FROM syms s JOIN files f ON f.id=s.file ORDER BY f.path, s.line, s.name",
                )
                .unwrap()
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                })
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap();
            let edges: Vec<(String, String, i64)> = s
                .conn
                .prepare(
                    "SELECT a.path, b.path, e.w FROM edges e \
                     JOIN files a ON a.id=e.src JOIN files b ON b.id=e.dst \
                     ORDER BY a.path, b.path",
                )
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap();
            (files, syms, edges)
        };
        let seeded_rows = dump(&ws);
        sync(&Repo::new(&wt), &wt_cfg, &mut ws, true).unwrap();
        let full_rows = dump(&ws);
        assert_eq!(seeded_rows, full_rows);
    }

    struct ThresholdGuard(Option<usize>);
    impl ThresholdGuard {
        fn set(n: usize) -> Self {
            let prev = LARGE_REPO_OVERRIDE.get();
            LARGE_REPO_OVERRIDE.set(Some(n));
            ThresholdGuard(prev)
        }
    }
    impl Drop for ThresholdGuard {
        fn drop(&mut self) {
            LARGE_REPO_OVERRIDE.set(self.0);
        }
    }

    /// int-gc2p19#ac3, int-gc2p19#ac4: above the large-repo threshold, a
    /// one-file edit recomputes edges for only that file and sweeps 0 emb rows.
    #[test]
    fn one_edit_counts_above_threshold() {
        let _g = ThresholdGuard::set(5);
        let cap = |edge_files, swept| Ops { edge_files, swept };
        assert_eq!(
            [one_edit_ops("ops-hi", 15), one_edit_ops("ops-hi", 40)],
            [cap(1, 0), cap(1, 0)],
            "above threshold, a one-file edit should update 1 edge file and sweep 0 emb rows"
        );
    }

    /// int-gc2p19#ac3: randomized edits, additions, deletions, renames and
    /// AMBIGUOUS (8 <-> 9) crossings on the incremental edge path produce
    /// edges identical to `sync --full` at every step.
    #[test]
    fn incremental_edges_match_full_sync_under_random_mutations() {
        let _g = ThresholdGuard::set(5);
        let t = Tmp::new("inc-edges-prop");
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut s = Store::open(&t.0).unwrap();

        let dump_edges = |conn: &ktesio_store::rusqlite::Connection| -> Vec<(String, String, i64)> {
            conn.prepare(
                "SELECT a.path, b.path, e.w FROM edges e \
                 JOIN files a ON a.id=e.src JOIN files b ON b.id=e.dst \
                 ORDER BY a.path, b.path",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap()
        };

        // Start with 16 files; first 7 export `shared_ambig` (just under AMBIGUOUS=8).
        let mut active: Vec<usize> = (0..16).collect();
        let mut has_ambig: std::collections::BTreeSet<usize> = (0..7).collect();
        let mut extras: HashMap<usize, &'static str> = HashMap::new();
        let mut next_id = 16usize;
        let write_file =
            |idx: usize, ambig: bool, extra_sym: Option<&str>, body_refs: &[String]| {
                let mut src = format!("pub fn uniq_{idx}() {{}}\n");
                if ambig {
                    src.push_str("pub fn shared_ambig() {}\n");
                }
                if let Some(ex) = extra_sym {
                    src.push_str(&format!("pub fn {ex}() {{}}\n"));
                }
                src.push_str("fn caller() {\n");
                for r in body_refs {
                    src.push_str(&format!("    {r}();\n"));
                }
                src.push_str("}\n");
                fs::write(t.0.join(format!("src/f{idx}.rs")), src).unwrap();
            };
        for &i in &active {
            let refs = vec![
                format!("uniq_{}", (i + 1) % 16),
                "shared_ambig".into(),
                "extra_alpha".into(),
            ];
            write_file(i, has_ambig.contains(&i), None, &refs);
        }
        sync(&repo, &cfg, &mut s, false).unwrap();

        // Deterministic PRNG over 30 mutation rounds exercising:
        // - body-only edits (exported names unchanged)
        // - AMBIGUOUS boundary crossings (7 -> 8 -> 9 -> 10 -> 8 -> 7)
        // - adding/removing extra exported names
        // - adding and deleting files
        let mut rng: u64 = 0x517c_c1b7_2722_0a95;
        let mut next_u64 = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };

        for step in 0..36 {
            let op = step % 6;
            match op {
                0 => {
                    // Body-only edit on 1 file: exports unchanged -> edge_files must be 1.
                    let idx = active[(next_u64() as usize) % active.len()];
                    let target = active[(next_u64() as usize) % active.len()];
                    let refs = vec![
                        format!("uniq_{target}"),
                        "shared_ambig".into(),
                        format!("extra_{}", step % 3),
                        format!("body_step_{step}"),
                    ];
                    write_file(
                        idx,
                        has_ambig.contains(&idx),
                        extras.get(&idx).copied(),
                        &refs,
                    );
                    OPS.set(Ops::default());
                    sync(&repo, &cfg, &mut s, false).unwrap();
                    assert_eq!(
                        OPS.get().edge_files,
                        1,
                        "step {step}: body-only edit should recompute only 1 file"
                    );
                }
                1 => {
                    // Push shared_ambig across AMBIGUOUS=8 upward (or toggle).
                    for _ in 0..2 {
                        let idx = active[(next_u64() as usize) % active.len()];
                        if has_ambig.len() <= 9 {
                            has_ambig.insert(idx);
                        } else {
                            has_ambig.remove(&idx);
                        }
                        extras.insert(idx, "extra_alpha");
                        let refs = vec![format!("uniq_{}", active[0]), "shared_ambig".into()];
                        write_file(idx, has_ambig.contains(&idx), Some("extra_alpha"), &refs);
                    }
                    sync(&repo, &cfg, &mut s, false).unwrap();
                }
                2 => {
                    // Pull shared_ambig back below AMBIGUOUS=8.
                    if let Some(&idx) = has_ambig.iter().next() {
                        has_ambig.remove(&idx);
                        extras.remove(&idx);
                        let refs = vec!["shared_ambig".into(), "extra_alpha".into()];
                        write_file(idx, false, None, &refs);
                    }
                    sync(&repo, &cfg, &mut s, false).unwrap();
                }
                3 => {
                    // Add a new file referencing existing symbols and exporting shared_ambig.
                    let idx = next_id;
                    next_id += 1;
                    active.push(idx);
                    if step % 2 == 0 {
                        has_ambig.insert(idx);
                    }
                    extras.insert(idx, "extra_beta");
                    let r1 = active[(next_u64() as usize) % active.len()];
                    let refs = vec![
                        format!("uniq_{r1}"),
                        "shared_ambig".into(),
                        "extra_alpha".into(),
                    ];
                    write_file(idx, has_ambig.contains(&idx), Some("extra_beta"), &refs);
                    sync(&repo, &cfg, &mut s, false).unwrap();
                }
                4 => {
                    // Delete a file (keeping at least 10 files so we stay above threshold).
                    if active.len() > 10 {
                        let pos = (next_u64() as usize) % active.len();
                        let idx = active.remove(pos);
                        has_ambig.remove(&idx);
                        extras.remove(&idx);
                        fs::remove_file(t.0.join(format!("src/f{idx}.rs"))).unwrap();
                        sync(&repo, &cfg, &mut s, false).unwrap();
                    }
                }
                _ => {
                    // Simultaneous delete-newest-file + add-new-file (rename),
                    // exercising the SQLite rowid-reuse ordering invariant.
                    if let Some((pos, &newest)) = active.iter().enumerate().max_by_key(|&(_, &i)| i)
                    {
                        active.remove(pos);
                        has_ambig.remove(&newest);
                        extras.remove(&newest);
                        fs::remove_file(t.0.join(format!("src/f{newest}.rs"))).unwrap();
                    }
                    let idx = next_id;
                    next_id += 1;
                    active.push(idx);
                    if step % 2 == 0 {
                        has_ambig.insert(idx);
                    }
                    extras.insert(idx, "extra_gamma");
                    let r1 = active[(next_u64() as usize) % active.len()];
                    let refs = vec![
                        format!("uniq_{r1}"),
                        "shared_ambig".into(),
                        "extra_alpha".into(),
                    ];
                    write_file(idx, has_ambig.contains(&idx), Some("extra_gamma"), &refs);
                    sync(&repo, &cfg, &mut s, false).unwrap();
                }
            }

            // Compare incremental edges against a full rebuild on a fresh in-memory
            // check: run full rebuild in a separate temp store on the same repo!
            let inc_edges = dump_edges(&s.conn);
            let mut oracle = Store::memory().unwrap();
            sync(&repo, &cfg, &mut oracle, true).unwrap();
            let full_edges = dump_edges(&oracle.conn);
            assert_eq!(
                inc_edges, full_edges,
                "step {step} (op {op}): incremental edges diverged from full sync"
            );
        }
    }

    /// int-gc2p19#ac3: incremental edges with `deltas.len() > 64` use the
    /// token-lookup hash map path and match `sync --full` identically.
    #[test]
    fn incremental_edges_large_delta_set_matches_full_sync() {
        let _g = ThresholdGuard::set(5);
        let t = Tmp::new("inc-edges-large-deltas");
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut s = Store::open(&t.0).unwrap();

        let mut def_v1 = String::new();
        for i in 0..80 {
            def_v1.push_str(&format!("pub fn sym_old_{i}() {{}}\n"));
        }
        fs::write(t.0.join("src/defs.rs"), def_v1).unwrap();
        for f in 0..10 {
            let mut caller = format!("pub fn caller_{f}() {{\n");
            for i in 0..80 {
                if (i + f) % 3 == 0 {
                    caller.push_str(&format!("    sym_old_{i}();\n"));
                }
                if (i + f) % 4 == 0 {
                    caller.push_str(&format!("    sym_new_{i}();\n"));
                }
            }
            caller.push_str("}\n");
            fs::write(t.0.join(format!("src/u{f}.rs")), caller).unwrap();
        }
        sync(&repo, &cfg, &mut s, false).unwrap();

        // Replace all 80 exported symbols (> 64 deltas) in one file edit.
        let mut def_v2 = String::new();
        for i in 0..80 {
            def_v2.push_str(&format!("pub fn sym_new_{i}() {{}}\n"));
        }
        fs::write(t.0.join("src/defs.rs"), def_v2).unwrap();
        sync(&repo, &cfg, &mut s, false).unwrap();

        let dump = |conn: &ktesio_store::rusqlite::Connection| -> Vec<(String, String, i64)> {
            conn.prepare(
                "SELECT a.path, b.path, e.w FROM edges e \
                 JOIN files a ON a.id=e.src JOIN files b ON b.id=e.dst \
                 ORDER BY a.path, b.path",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap()
        };
        let mut oracle = Store::memory().unwrap();
        sync(&repo, &cfg, &mut oracle, true).unwrap();
        assert_eq!(dump(&s.conn), dump(&oracle.conn));
    }

    /// int-gc2p19#ac4: above the large-repo threshold, vector GC sweeps 0 rows
    /// on a one-file edit, keeps shared vectors alive across sweeps, collects
    /// orphans once churn reaches 10% of `emb`, and always sweeps on `--full`.
    #[test]
    fn amortized_emb_gc_above_threshold_keeps_shared_and_collects_orphans() {
        let _g = ThresholdGuard::set(5);
        let t = Tmp::new("amortized-gc");
        let m = t.0.join(".models/a");
        tiny_model(&m, 8);
        fs::write(
            t.0.join("ktesio.toml"),
            format!("[index]\nmodel = {:?}\n", m.display().to_string()),
        )
        .unwrap();
        // Two files in different folders with the same stem and exported symbol
        // so their symbol text (and vector hash) is identical.
        fs::create_dir_all(t.0.join("src/a")).unwrap();
        fs::create_dir_all(t.0.join("src/b")).unwrap();
        let shared_src = "//! Shared.\npub fn parse_config_shared() {}\n";
        fs::write(t.0.join("src/a/shared.rs"), shared_src).unwrap();
        fs::write(t.0.join("src/b/shared.rs"), shared_src).unwrap();
        for i in 0..14 {
            fs::write(
                t.0.join(format!("src/f{i}.rs")),
                format!("//! File {i}.\npub fn parse_item_{i}() {{}}\n"),
            )
            .unwrap();
        }
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut s = Store::open(&t.0).unwrap();
        sync(&repo, &cfg, &mut s, false).unwrap();

        let shared_eh: i64 = s
            .conn
            .query_row(
                "SELECT eh FROM syms WHERE name='parse_config_shared' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let shared_refs: i64 = s
            .conn
            .query_row("SELECT count(*) FROM syms WHERE eh=?1", [shared_eh], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(shared_refs, 2, "both files must share the same vector");

        let orphan_eh: i64 = s
            .conn
            .query_row("SELECT eh FROM syms WHERE name='parse_item_0'", [], |r| {
                r.get(0)
            })
            .unwrap();

        // 1. One-file edit changes symbol name -> creates orphan, sweeps 0 rows.
        fs::write(
            t.0.join("src/f0.rs"),
            "//! File 0.\npub fn parse_money_pay_0() {}\n",
        )
        .unwrap();
        OPS.set(Ops::default());
        sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(OPS.get().swept, 0, "1-file edit above threshold sweeps 0");
        assert_eq!(
            n(&s, &format!("SELECT count(*) FROM emb WHERE h={orphan_eh}")),
            1,
            "orphan remains until amortized sweep triggers"
        );

        // 2. Delete src/a/shared.rs and edit enough files to cross 10% churn.
        fs::remove_file(t.0.join("src/a/shared.rs")).unwrap();
        for i in 1..4 {
            fs::write(
                t.0.join(format!("src/f{i}.rs")),
                format!("//! File {i} v2.\npub fn parse_money_pay_{i}() {{}}\n"),
            )
            .unwrap();
        }
        OPS.set(Ops::default());
        sync(&repo, &cfg, &mut s, false).unwrap();
        assert!(OPS.get().swept > 0, "threshold sweep must trigger");
        assert_eq!(
            n(&s, &format!("SELECT count(*) FROM emb WHERE h={shared_eh}")),
            1,
            "shared vector still referenced by src/b/shared.rs must survive"
        );
        assert_eq!(
            n(&s, &format!("SELECT count(*) FROM emb WHERE h={orphan_eh}")),
            0,
            "orphan vector must be collected once threshold sweep runs"
        );

        // 3. One more orphan, then `--full` forces immediate collection.
        let orphan2_eh: i64 = s
            .conn
            .query_row("SELECT eh FROM syms WHERE name='parse_item_5'", [], |r| {
                r.get(0)
            })
            .unwrap();
        fs::write(
            t.0.join("src/f5.rs"),
            "//! File 5 v2.\npub fn parse_money_pay_5() {}\n",
        )
        .unwrap();
        OPS.set(Ops::default());
        sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(OPS.get().swept, 0);
        OPS.set(Ops::default());
        sync(&repo, &cfg, &mut s, true).unwrap();
        assert!(OPS.get().swept > 0, "--full must force sweep");
        assert_eq!(
            n(
                &s,
                &format!("SELECT count(*) FROM emb WHERE h={orphan2_eh}")
            ),
            0
        );
    }

    /// int-gc2p19#ac6: `sync_with_dirty` skips `lstat` on clean tracked files
    /// already verified by `git status`, while still catching edits, deletions,
    /// untracked files, racy mtimes, and working outside git.
    #[test]
    fn sync_with_dirty_skips_lstat_on_clean_files_and_catches_all_changes() {
        let t = Tmp::new("dirty-lstat");
        for i in 0..20 {
            fs::write(
                t.0.join(format!("src/f{i}.rs")),
                format!("pub fn item_{i}() {{}}\n"),
            )
            .unwrap();
        }
        git_in(&t.0, &["init", "-q"]);
        git_in(&t.0, &["config", "user.email", "t@example.com"]);
        git_in(&t.0, &["config", "user.name", "T"]);
        git_in(&t.0, &["add", "src", "ktesio.toml"]);
        git_in(&t.0, &["commit", "-qm", "start"]);
        // Refresh git index stat cache cleanly past its mtime.
        let old = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for i in 0..20 {
            let f = t.0.join(format!("src/f{i}.rs"));
            fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        git_in(&t.0, &["status", "--porcelain"]);

        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut s = Store::open(&t.0).unwrap();
        sync(&repo, &cfg, &mut s, false).unwrap();

        // Plain sync stats every tracked file (20).
        sync(&repo, &cfg, &mut s, false).unwrap();
        assert_eq!(STATED.get(), 20, "plain sync stats all 20 files");

        // sync_with_dirty on a clean tree skips lstat on all 20 clean files on Unix.
        let empty = HashSet::new();
        sync_with_dirty(&repo, &cfg, &mut s, &empty).unwrap();
        #[cfg(unix)]
        assert_eq!(STATED.get(), 0, "clean sync_with_dirty should stat 0 files");

        // 1. Edit 1 file: only that 1 file is stat'd and parsed.
        fs::write(t.0.join("src/f0.rs"), "pub fn item_0_edited() {}\n").unwrap();
        let dirty_edit: HashSet<String> = ["src/f0.rs".to_string()].into_iter().collect();
        let out = sync_with_dirty(&repo, &cfg, &mut s, &dirty_edit).unwrap();
        assert_eq!(out.files, 1);
        #[cfg(unix)]
        assert_eq!(STATED.get(), 1);
        assert_eq!(
            n(&s, "SELECT count(*) FROM syms WHERE name='item_0_edited'"),
            1
        );

        // 2. Delete 1 file (`git rm`): caught and removed from `files`.
        git_in(&t.0, &["rm", "-q", "src/f1.rs"]);
        let dirty_del: HashSet<String> = ["src/f0.rs".to_string(), "src/f1.rs".to_string()]
            .into_iter()
            .collect();
        let out = sync_with_dirty(&repo, &cfg, &mut s, &dirty_del).unwrap();
        assert_eq!(out.removed, 1);
        assert_eq!(
            n(&s, "SELECT count(*) FROM files WHERE path='src/f1.rs'"),
            0
        );

        // 3. Untracked file: caught when listed in dirty.
        fs::write(t.0.join("src/untracked.rs"), "pub fn brand_new() {}\n").unwrap();
        let dirty_new: HashSet<String> = [
            "src/f0.rs".to_string(),
            "src/f1.rs".to_string(),
            "src/untracked.rs".to_string(),
        ]
        .into_iter()
        .collect();
        let out = sync_with_dirty(&repo, &cfg, &mut s, &dirty_new).unwrap();
        assert_eq!(out.files, 1);
        assert_eq!(n(&s, "SELECT count(*) FROM syms WHERE name='brand_new'"), 1);

        // 4. A smudged (racy) mtime is still stat'd even if not in dirty.
        s.conn
            .execute(
                "UPDATE files SET mtime=?1 WHERE path='src/f2.rs'",
                [SMUDGED],
            )
            .unwrap();
        sync_with_dirty(&repo, &cfg, &mut s, &dirty_new).unwrap();
        let restored: i64 = s
            .conn
            .query_row("SELECT mtime FROM files WHERE path='src/f2.rs'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_ne!(
            restored, SMUDGED,
            "smudged file must be re-checked even when not in dirty"
        );

        // 5. Outside git, sync_with_dirty falls back to normal lstat seamlessly.
        let nogit = Tmp::new("dirty-nogit");
        fs::write(nogit.0.join("src/a.rs"), "pub fn solo() {}\n").unwrap();
        let (nr, nc) = (Repo::new(&nogit.0), Config::load(&nogit.0).unwrap());
        let mut ns = Store::open(&nogit.0).unwrap();
        let out = sync_with_dirty(&nr, &nc, &mut ns, &empty).unwrap();
        assert_eq!(out.files, 1);
        assert_eq!(STATED.get(), 1);
    }

    struct ChunkGuard(Option<usize>);
    impl ChunkGuard {
        fn set(n: usize) -> Self {
            let prev = CHUNK_SIZE_OVERRIDE.get();
            CHUNK_SIZE_OVERRIDE.set(Some(n));
            ChunkGuard(prev)
        }
    }
    impl Drop for ChunkGuard {
        fn drop(&mut self) {
            CHUNK_SIZE_OVERRIDE.set(self.0);
        }
    }

    /// int-gc2p19#ac7: a chunked first sync produces byte-for-byte identical
    /// `files`, `syms`, `edges`, `recs`, and `emb` rows to an unchunked sync,
    /// and rolls back atomically when an error hits mid-sync.
    #[test]
    fn chunked_first_sync_matches_unchunked_and_rolls_back_on_error() {
        let t = Tmp::new("chunked-sync");
        let m = t.0.join(".models/a");
        tiny_model(&m, 8);
        fs::write(
            t.0.join("ktesio.toml"),
            format!("[index]\nmodel = {:?}\n", m.display().to_string()),
        )
        .unwrap();
        for i in 0..15 {
            let next = (i + 1) % 15;
            let mut src = format!(
                "//! Module {i} parse config.\npub fn parse_fn_{i}() {{ parse_fn_{next}(); }}\n"
            );
            for j in 0..12 {
                src.push_str(&format!(
                    "/// Helper {i}_{j} for config parsing.\npub fn helper_{i}_{j}(v: usize) -> usize {{ v + {j} }}\n"
                ));
            }
            fs::write(t.0.join(format!("src/c{i:02}.rs")), src).unwrap();
        }
        fs::create_dir_all(t.0.join(".ktesio/decisions")).unwrap();
        fs::write(
            t.0.join(".ktesio/decisions/dec-222222.md"),
            "+++\nid = \"dec-222222\"\nkind = \"decision\"\ntitle = \"Chunked sync\"\n+++\n\nParse config in chunks.\n",
        )
        .unwrap();
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());

        #[derive(Debug, PartialEq)]
        struct FileDump(String, i64, String, i64, String, Vec<u8>, Option<i64>);
        #[derive(Debug, PartialEq)]
        struct SymDump(
            String,
            String,
            String,
            String,
            i64,
            bool,
            String,
            Option<i64>,
        );
        #[derive(Debug, PartialEq)]
        struct RecDump(String, String, String, String, bool, i64, Option<i64>);

        let dump = |s: &Store| {
            let files: Vec<FileDump> = s
                .conn
                .prepare("SELECT path, hash, lang, lines, doc, tokens, eh FROM files ORDER BY path")
                .unwrap()
                .query_map([], |r| {
                    Ok(FileDump(
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                })
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap();
            let syms: Vec<SymDump> = s
                .conn
                .prepare(
                    "SELECT f.path, s.name, s.kind, s.sig, s.line, s.exported, s.doc, s.eh \
                     FROM syms s JOIN files f ON f.id=s.file ORDER BY f.path, s.line, s.name",
                )
                .unwrap()
                .query_map([], |r| {
                    Ok(SymDump(
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                    ))
                })
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap();
            let edges: Vec<(String, String, i64)> = s
                .conn
                .prepare(
                    "SELECT a.path, b.path, e.w FROM edges e \
                     JOIN files a ON a.id=e.src JOIN files b ON b.id=e.dst \
                     ORDER BY a.path, b.path",
                )
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap();
            let recs: Vec<RecDump> = s
                .conn
                .prepare("SELECT id, kind, title, body, active, hash, eh FROM recs ORDER BY id")
                .unwrap()
                .query_map([], |r| {
                    Ok(RecDump(
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                })
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap();
            let emb: Vec<(i64, Vec<u8>)> = s
                .conn
                .prepare("SELECT h, v FROM emb ORDER BY h")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap();
            (files, syms, edges, recs, emb)
        };

        // Unchunked baseline.
        let mut unchunked = Store::memory().unwrap();
        let u_out = {
            let _g = ChunkGuard::set(10_000);
            CHUNKS_RUN.set(0);
            sync(&repo, &cfg, &mut unchunked, false).unwrap()
        };

        // Chunked (4 files per chunk -> 4 chunks for 15 files).
        let mut chunked = Store::memory().unwrap();
        let c_out = {
            let _g = ChunkGuard::set(4);
            CHUNKS_RUN.set(0);
            sync(&repo, &cfg, &mut chunked, false).unwrap()
        };
        assert!(
            CHUNKS_RUN.get() >= 4,
            "expected >= 4 chunks, got {}",
            CHUNKS_RUN.get()
        );
        assert_eq!(c_out.files, u_out.files);
        assert_eq!(c_out.symbols, u_out.symbols);
        assert_eq!(c_out.edges, u_out.edges);
        assert_eq!(c_out.embedded, u_out.embedded);
        assert_eq!(dump(&chunked), dump(&unchunked));

        // Rollback atomicity: cap SQLite pages so a later chunk fails with SQLITE_FULL.
        let mut tight = Store::open(&t.0).unwrap();
        let pages: i64 = tight
            .conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap();
        tight
            .conn
            .query_row(
                &format!("PRAGMA max_page_count = {}", pages + 2),
                [],
                |_| Ok(()),
            )
            .unwrap();
        let err = {
            let _g = ChunkGuard::set(4);
            sync(&repo, &cfg, &mut tight, false)
        };
        assert!(err.is_err(), "expected SQLITE_FULL rollback");
        assert_eq!(n(&tight, "SELECT count(*) FROM files"), 0);
        assert_eq!(n(&tight, "SELECT count(*) FROM syms"), 0);
        assert_eq!(n(&tight, "SELECT count(*) FROM edges"), 0);
        assert_eq!(n(&tight, "SELECT count(*) FROM emb"), 0);
        assert_eq!(tight.damage(), None);

        // Populated-index chunked sync with a model change + deleted file +
        // modified record must match unchunked sync identically and must not
        // embed the deleted file or replaced record.
        let m2 = t.0.join(".models/b");
        tiny_model(&m2, 16);
        fs::write(
            t.0.join("ktesio.toml"),
            format!("[index]\nmodel = {:?}\n", m2.display().to_string()),
        )
        .unwrap();
        let cfg2 = Config::load(&t.0).unwrap();
        // Delete c00.rs, edit c01..c09 (> chunk size 4), and modify dec-222222.
        fs::remove_file(t.0.join("src/c00.rs")).unwrap();
        for i in 1..10 {
            fs::write(
                t.0.join(format!("src/c{i:02}.rs")),
                format!("//! Updated {i} money pay.\npub fn pay_updated_{i}() {{}}\n"),
            )
            .unwrap();
        }
        fs::write(
            t.0.join(".ktesio/decisions/dec-222222.md"),
            "+++\nid = \"dec-222222\"\nkind = \"decision\"\ntitle = \"Money pay\"\n+++\n\nUpdated body for model b.\n",
        )
        .unwrap();
        let u2 = {
            let _g = ChunkGuard::set(10_000);
            sync(&repo, &cfg2, &mut unchunked, false).unwrap()
        };
        let c2 = {
            let _g = ChunkGuard::set(4);
            CHUNKS_RUN.set(0);
            sync(&repo, &cfg2, &mut chunked, false).unwrap()
        };
        assert!(CHUNKS_RUN.get() >= 2, "populated sync must run chunked");
        assert_eq!(c2.files, u2.files);
        assert_eq!(c2.removed, u2.removed);
        assert_eq!(c2.records, u2.records);
        assert_eq!(
            c2.embedded, u2.embedded,
            "chunked populated sync must not embed deleted files or replaced records"
        );
        assert_eq!(dump(&chunked), dump(&unchunked));
    }

    /// int-3pwkc6#ac2, int-3pwkc6#ac3: explicit imports suppress spurious
    /// common-symbol edges in full sync AND incremental edge updates stay
    /// bit-for-bit identical to full sync across target adds, edits, and
    /// deletions.
    #[test]
    fn incremental_explicit_import_edges_match_full_sync() {
        let t = Tmp::new("inc-explicit-edges");
        fs::create_dir_all(t.0.join("src")).unwrap();
        fs::write(t.0.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        fs::write(
            t.0.join("src/auth.ts"),
            "export class Config {}\nexport function loginUser() {}\n",
        )
        .unwrap();
        fs::write(
            t.0.join("src/unrelated.ts"),
            "export class Config {}\nexport function unrelatedHelper() {}\n",
        )
        .unwrap();
        fs::write(
            t.0.join("src/app.ts"),
            "import { Config, loginUser } from './auth';\nexport function boot() { return new Config() && loginUser(); }\n",
        )
        .unwrap();
        fs::write(
            t.0.join("src/late.ts"),
            "import { lateFn } from './future';\nexport function runLate() { return lateFn(); }\n",
        )
        .unwrap();

        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut inc = Store::memory().unwrap();
        let _g = ThresholdGuard::set(1);
        sync(&repo, &cfg, &mut inc, false).unwrap();

        let dump_edges = |s: &Store| -> Vec<(String, String, i64)> {
            s.conn
                .prepare(
                    "SELECT a.path, b.path, e.w FROM edges e \
                     JOIN files a ON a.id=e.src JOIN files b ON b.id=e.dst \
                     ORDER BY a.path, b.path",
                )
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap()
        };

        // ac2: app.ts -> auth.ts exists (weight 2); spurious app.ts -> unrelated.ts is suppressed.
        let e0 = dump_edges(&inc);
        assert!(
            e0.contains(&("src/app.ts".into(), "src/auth.ts".into(), 2)),
            "{e0:?}"
        );
        assert!(
            !e0.iter()
                .any(|(s, d, _)| s == "src/app.ts" && d == "src/unrelated.ts"),
            "spurious edge on common Config must be absent: {e0:?}"
        );

        // Step 1: add `src/future.ts` (previously unresolved import in untouched `src/late.ts`).
        fs::write(t.0.join("src/future.ts"), "export function lateFn() {}\n").unwrap();
        sync(&repo, &cfg, &mut inc, false).unwrap();
        let mut full = Store::memory().unwrap();
        sync(&repo, &cfg, &mut full, true).unwrap();
        assert_eq!(dump_edges(&inc), dump_edges(&full));
        assert!(dump_edges(&inc).contains(&("src/late.ts".into(), "src/future.ts".into(), 1)));

        // Step 2: remove `loginUser` from `src/auth.ts` (untouched `src/app.ts` weight drops 2 -> 1).
        fs::write(t.0.join("src/auth.ts"), "export class Config {}\n").unwrap();
        sync(&repo, &cfg, &mut inc, false).unwrap();
        let mut full = Store::memory().unwrap();
        sync(&repo, &cfg, &mut full, true).unwrap();
        assert_eq!(dump_edges(&inc), dump_edges(&full));

        // Step 3: remove ALL matching exports from `src/auth.ts` (min-1 import floor holds!).
        fs::write(
            t.0.join("src/auth.ts"),
            "export function somethingElse() {}\n",
        )
        .unwrap();
        sync(&repo, &cfg, &mut inc, false).unwrap();
        let mut full = Store::memory().unwrap();
        sync(&repo, &cfg, &mut full, true).unwrap();
        assert_eq!(dump_edges(&inc), dump_edges(&full));
        assert!(dump_edges(&inc).contains(&("src/app.ts".into(), "src/auth.ts".into(), 1)));

        // Step 4: delete `src/future.ts` (edge `late.ts -> future.ts` disappears cleanly).
        fs::remove_file(t.0.join("src/future.ts")).unwrap();
        sync(&repo, &cfg, &mut inc, false).unwrap();
        let mut full = Store::memory().unwrap();
        sync(&repo, &cfg, &mut full, true).unwrap();
        assert_eq!(dump_edges(&inc), dump_edges(&full));
    }
}
