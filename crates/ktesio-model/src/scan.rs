//! `git grep` over tracked files, made incremental. The matches of each
//! file are cached under its blob id from the git index, so a file whose
//! stat still matches its index entry is never read again; only changed,
//! racy or new files go to `git grep`. The output is the same as one
//! `git grep -z -n -I -F` over the work tree: tracked files, in index
//! order. Anything the reader doesn't handle (split or sparse index,
//! SHA-256 repos, `GIT_DIR` and friends) runs the full grep instead; on
//! a non-Unix system nothing is cached.
//!
//! [`blobs`] answers the same question for a commit or the index from the
//! same cache: a blob it holds is not grepped again, whichever path or
//! revision it sits at.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[cfg(unix)]
use crate::git;
use crate::{GitError, git_find};

/// More files to grep than this: one full grep is cheaper than a long
/// pathspec list.
const PICK_MAX: usize = 256;
/// Upper bound on `.git/index` bytes read into memory; larger indexes fall
/// back to git / regular lstat.
const INDEX_MAX_BYTES: u64 = 64 * 1024 * 1024;
const CACHE: &str = ".ktesio/cache/scan";

/// `git grep` that tells "no matches" (exit 1) from a failure.
fn grep(root: &Path, args: &[&str]) -> Result<String, GitError> {
    // Full scans use :(exclude) and cache misses use :(literal). Both
    // need Git to parse the pathspecs even under GIT_LITERAL_PATHSPECS.
    let mut a = vec!["--no-literal-pathspecs", "-c", "core.quotepath=off"];
    a.extend(args);
    Ok(git_find(root, &a)?.unwrap_or_default())
}

/// The grep command up to its pathspecs: `target` (a revision or
/// `--cached`, or none for the work tree) and `--`.
fn grep_args<'a>(patterns: &[&'a str], target: Option<&'a str>) -> Vec<&'a str> {
    let mut a = vec!["grep", "-z", "-n", "-I", "-F"];
    for p in patterns {
        a.push("-e");
        a.push(p);
    }
    a.extend(target);
    a.push("--");
    a
}

/// Matched lines (`path NUL line NUL text`) of tracked files under
/// `root`, leaving out `skip` (paths and everything under them).
pub(crate) fn tracked(root: &Path, patterns: &[&str], skip: &[&str]) -> Result<String, GitError> {
    match cached(root, patterns, skip)? {
        Some(out) => Ok(out),
        None => full(root, patterns, skip),
    }
}

fn full(root: &Path, patterns: &[&str], skip: &[&str]) -> Result<String, GitError> {
    let ex: Vec<String> = skip.iter().map(|s| format!(":(exclude){s}")).collect();
    let mut a = grep_args(patterns, None);
    a.push(".");
    a.extend(ex.iter().map(String::as_str));
    grep(root, &a)
}

/// Lines of grep output grouped by path, each `line NUL text`.
fn by_path(out: &str) -> HashMap<&str, Vec<&str>> {
    let mut m: HashMap<&str, Vec<&str>> = HashMap::new();
    for l in out.lines() {
        if let Some((p, rest)) = l.split_once('\0') {
            m.entry(p).or_default().push(rest);
        }
    }
    m
}

#[cfg_attr(not(unix), allow(dead_code))]
struct Entry {
    path: String,
    id: [u8; 20],
    /// ctime s, ns, mtime s, ns, ino, size, as git stores them.
    stat: [u32; 6],
    mode: u32,
    /// Conflicted, skip-worktree, intent-to-add or assume-valid.
    special: bool,
    /// Conflicted or intent-to-add: `git grep --cached` doesn't read it.
    unread: bool,
}

/// What [`index`] reads.
#[cfg_attr(not(unix), allow(dead_code))]
struct Index {
    entries: Vec<Entry>,
    /// The index file's mtime (s, ns).
    at: (i64, i64),
    /// The worktree's own git dir.
    gitdir: PathBuf,
    /// The git dir linked worktrees share.
    common: PathBuf,
    /// A sparse index: a path that ends in `/` stands for a whole folder.
    sparse: bool,
}

fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// The index of a repo whose `.git` is at `root`, one entry per file.
/// `None` for anything this reader doesn't handle.
fn index(root: &Path) -> Option<Index> {
    any_index(root).filter(|i| !i.sparse)
}

/// The folders ktb and the hosts it sets up read, for [`sparse_out`].
const FOLDERS: [&str; 7] = [
    ".ktesio",
    ".agents",
    ".claude",
    ".codex",
    ".github/agents",
    ".opencode",
    ".zcode",
];

/// Which [`FOLDERS`] of the repo at `root` git tracks but a sparse checkout
/// leaves off the disk; none unless `.ktesio` is one. Read from git's own
/// files, so no process starts: one `stat` where nothing is sparse. The
/// index decides, not the patterns: it says what git tracks, and a checkout
/// that is no longer sparse keeps its pattern file. With `--sparse-index`,
/// git collapses `.github/` into one entry, so `.github/agents` is included
/// from that entry only when Copilot is configured or active (`copilot`).
pub(crate) fn sparse_out(root: &Path, copilot: bool) -> Vec<&'static str> {
    let Some((top, dir)) = root
        .ancestors()
        .find_map(|d| Some((d, crate::git::git_dir(d)?)))
    else {
        return Vec::new();
    };
    if !dir.join("info/sparse-checkout").is_file() {
        return Vec::new();
    }
    let Some(Index { entries, .. }) = any_index(top) else {
        return Vec::new();
    };
    // The index names files from the repo's top folder.
    let under: String = root
        .strip_prefix(top)
        .into_iter()
        .flat_map(Path::components)
        .map(|c| format!("{}/", c.as_os_str().to_string_lossy()))
        .collect();
    let out: Vec<&str> = FOLDERS
        .into_iter()
        .filter(|f| {
            let at = format!("{under}{f}/");
            let collapsed_parent = f
                .rsplit_once('/')
                .filter(|_| *f != ".github/agents" || copilot)
                .map(|(p, _)| format!("{under}{p}/"));
            entries.iter().any(|e| {
                // A folder that is one entry is left out, though ktb may have
                // made it again for its cache.
                (e.path.starts_with(&at)
                    && (e.path.ends_with('/')
                        || e.special && std::fs::symlink_metadata(top.join(&e.path)).is_err()))
                    || collapsed_parent.as_deref() == Some(e.path.as_str())
            })
        })
        .collect();
    if out.first() == Some(&".ktesio") {
        out
    } else {
        Vec::new()
    }
}

fn any_index(root: &Path) -> Option<Index> {
    if crate::git::has_git_env() {
        return None;
    }
    let dot = root.join(".git");
    let gitdir: PathBuf = if dot.is_dir() {
        dot
    } else {
        let t = std::fs::read_to_string(&dot).ok()?;
        let d = Path::new(t.strip_prefix("gitdir:")?.trim());
        if d.is_absolute() {
            d.to_path_buf()
        } else {
            root.join(d)
        }
    };
    let common = std::fs::read_to_string(gitdir.join("commondir"))
        .ok()
        .map(|c| gitdir.join(c.trim()))
        .unwrap_or_else(|| gitdir.clone());
    let cfg = std::fs::read_to_string(common.join("config")).unwrap_or_default();
    if cfg.to_ascii_lowercase().contains("objectformat") {
        return None;
    }
    let path = gitdir.join("index");
    let lm = std::fs::symlink_metadata(&path).ok()?;
    if lm.file_type().is_symlink() || !lm.is_file() || lm.len() > INDEX_MAX_BYTES {
        return None;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(crate::util::NONBLOCK_NOCTTY);
    }
    let f = opts.open(&path).ok()?;
    let got = f.metadata().ok()?;
    if !got.is_file() || got.len() > INDEX_MAX_BYTES {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (got.dev(), got.ino()) != (lm.dev(), lm.ino()) {
            return None;
        }
    }
    let at = mtime(&got);
    let mut b = Vec::with_capacity(got.len() as usize);
    {
        use std::io::Read;
        f.take(INDEX_MAX_BYTES + 1).read_to_end(&mut b).ok()?;
    }
    if b.len() as u64 > INDEX_MAX_BYTES {
        return None;
    }
    if b.get(..4)? != b"DIRC" {
        return None;
    }
    let ver = be32(&b, 4)?;
    if !(2..=4).contains(&ver) {
        return None;
    }
    let n = be32(&b, 8)? as usize;
    if n > b.len().saturating_sub(12) / 64 {
        return None;
    }
    let mut v = Vec::with_capacity(n);
    let mut i = 12;
    let mut prev = String::new();
    let mut sparse = false;
    for _ in 0..n {
        let s = |k: usize| be32(&b, i + 4 * k);
        let stat = [s(0)?, s(1)?, s(2)?, s(3)?, s(5)?, s(9)?];
        let mode = s(6)?;
        let id: [u8; 20] = b.get(i + 40..i + 60)?.try_into().ok()?;
        let flags = u16::from_be_bytes(b.get(i + 60..i + 62)?.try_into().ok()?);
        let mut j = i + 62;
        // Stage above 0; then assume-valid.
        let mut unread = flags & 0x3000 != 0;
        let mut special = unread || flags & 0x8000 != 0;
        if flags & 0x4000 != 0 {
            if ver < 3 {
                return None;
            }
            let x = u16::from_be_bytes(b.get(j..j + 2)?.try_into().ok()?);
            // Intent-to-add; then skip-worktree.
            unread |= x & 0x2000 != 0;
            special |= x & 0x6000 != 0;
            j += 2;
        }
        let name = if ver == 4 {
            // Prefix-compressed: drop N bytes of the previous path.
            let mut c = *b.get(j)?;
            j += 1;
            let mut drop = (c & 127) as usize;
            while c & 128 != 0 {
                c = *b.get(j)?;
                j += 1;
                drop = drop
                    .checked_add(1)?
                    .checked_mul(128)?
                    .checked_add((c & 127) as usize)?;
            }
            let end = j + b.get(j..)?.iter().position(|&x| x == 0)?;
            let keep = prev.len().checked_sub(drop)?;
            let mut p = prev.as_bytes().get(..keep)?.to_vec();
            p.extend_from_slice(&b[j..end]);
            i = end + 1;
            String::from_utf8(p).ok()?
        } else {
            let end = j + b.get(j..)?.iter().position(|&x| x == 0)?;
            let p = String::from_utf8(b[j..end].to_vec()).ok()?;
            // Entries are NUL-padded to a multiple of 8 bytes.
            let len = end - i;
            i += (len + 8) & !7;
            p
        };
        sparse |= mode & 0o170000 == 0o040000;
        prev.clone_from(&name);
        v.push(Entry {
            path: name,
            id,
            stat,
            mode,
            special,
            unread,
        });
    }
    // A split index keeps entries in another file.
    let mut e = i;
    while e + 8 <= b.len().saturating_sub(20) {
        let sig = &b[e..e + 4];
        if sig == b"link" {
            return None;
        }
        sparse |= sig == b"sdir";
        e = e.checked_add(8)?.checked_add(be32(&b, e + 4)? as usize)?;
    }
    Some(Index {
        entries: v,
        at,
        gitdir,
        common,
        sparse,
    })
}

#[cfg(unix)]
fn mtime(m: &std::fs::Metadata) -> (i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (m.mtime(), m.mtime_nsec())
}

#[cfg(not(unix))]
fn mtime(_: &std::fs::Metadata) -> (i64, i64) {
    (0, 0)
}

/// `(size, mtime_ns)` of every regular, non-special, non-racy entry in
/// `.git/index`, read in one file read without spawning git or calling `lstat`
/// on working-tree files. `None` outside Unix, outside git, when `GIT_*`
/// overrides are set, or for index formats the native reader skips (SHA-256,
/// sparse, split). Callers may trust these only for paths a fresh `git status`
/// did not report as dirty, untracked, deleted, renamed or typechanged.
pub fn clean_index_stats(root: &Path) -> Option<HashMap<String, (i64, i64)>> {
    #[cfg(not(unix))]
    {
        let _ = root;
        None
    }
    #[cfg(unix)]
    {
        let idx = index(root)?;
        let mut out = HashMap::with_capacity(idx.entries.len());
        for e in idx.entries {
            if e.special || e.mode & 0o170000 != 0o100000 || e.stat[2] == 0 {
                continue;
            }
            let racy = if e.stat[3] == 0 {
                e.stat[2] as i64 >= idx.at.0
            } else {
                (e.stat[2] as i64, e.stat[3] as i64) >= idx.at
            };
            if racy {
                continue;
            }
            let mt = (e.stat[2] as i64) * 1_000_000_000 + (e.stat[3] as i64);
            let sz = e.stat[5] as i64;
            out.insert(e.path, (sz, mt));
        }
        Some(out)
    }
}

/// Pure-Rust list of tracked paths from the binary `.git/index` (v2/v3/v4),
/// matching `git ls-files -z`. Returns `None` when `GIT_*` overrides are set,
/// the index is sparse/split/SHA-256/unmerged/special, or unreadable.
pub fn tracked_files_native(root: &Path) -> Option<Vec<String>> {
    let idx = index(root)?;
    if idx.entries.iter().any(|e| e.unread || e.special) {
        return None;
    }
    let mut paths: Vec<String> = idx.entries.into_iter().map(|e| e.path).collect();
    paths.sort();
    paths.dedup();
    Some(paths)
}

/// Working-tree changes derived directly from the binary `.git/index` (v2/v3/v4)
/// and filesystem metadata without spawning `git`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeChanges {
    pub tracked: Vec<String>,
    pub modified: Vec<String>,
    pub deleted: Vec<String>,
    pub untracked: Vec<String>,
}

/// Pure-Rust SHA-1 of a Git blob object (`"blob <len>\0<bytes>"`), used only
/// for racily-clean or stat-changed entries to verify content equality.
fn sha1_git_blob(bytes: &[u8]) -> [u8; 20] {
    let header = format!("blob {}\0", bytes.len());
    let total_len = (header.len() + bytes.len()) as u64;
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let mut block = [0u8; 64];
    let mut bi = 0usize;
    let compress = |h: &mut [u32; 5], blk: &[u8; 64]| {
        let mut w = [0u32; 80];
        for (i, chunk) in blk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = *h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc_u32),
                _ => (b ^ c ^ d, 0xca62_c1d6_u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    };
    for chunk in [header.as_bytes(), bytes] {
        for &byte in chunk {
            block[bi] = byte;
            bi += 1;
            if bi == 64 {
                compress(&mut h, &block);
                bi = 0;
            }
        }
    }
    block[bi] = 0x80;
    bi += 1;
    if bi > 56 {
        block[bi..].fill(0);
        compress(&mut h, &block);
        bi = 0;
    }
    block[bi..56].fill(0);
    block[56..64].copy_from_slice(&(total_len * 8).to_be_bytes());
    compress(&mut h, &block);
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Simple `.gitignore` rule matcher for pure-Rust untracked discovery.
/// Returns `None` when rules contain negations (`!`) or character classes
/// where delegating to `git` is safer.
struct IgnoreRule {
    pat: String,
    dir_only: bool,
    anchored: bool,
}

fn parse_ignore_rules(text: &str) -> Option<Vec<IgnoreRule>> {
    let mut rules = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('!') || line.contains('[') || line.contains('\\') {
            return None;
        }
        let dir_only = line.ends_with('/');
        let mut pat = line.trim_end_matches('/').to_string();
        let anchored = pat.starts_with('/') || pat.contains('/');
        if let Some(stripped) = pat.strip_prefix('/') {
            pat = stripped.to_string();
        }
        if !pat.is_empty() {
            rules.push(IgnoreRule {
                pat,
                dir_only,
                anchored,
            });
        }
    }
    Some(rules)
}

fn glob_match(pat: &str, text: &str) -> bool {
    let (p, t) = (pat.as_bytes(), text.as_bytes());
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' && t[ti] != b'/' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi + 1 < p.len() && p[pi] == b'*' && p[pi + 1] == b'*' {
            let next = if pi + 2 < p.len() && p[pi + 2] == b'/' {
                pi + 3
            } else {
                pi + 2
            };
            for cut in ti..=t.len() {
                if glob_match(&pat[next..], &text[cut..]) {
                    return true;
                }
            }
            return false;
        } else if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            if t[star_t] == b'/' {
                return false;
            }
            star_t += 1;
            ti = star_t;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

fn is_ignored(rel: &str, is_dir: bool, rules: &[IgnoreRule]) -> bool {
    let base = rel.rsplit('/').next().unwrap_or(rel);
    for r in rules {
        if r.dir_only && !is_dir {
            continue;
        }
        if r.anchored {
            if glob_match(&r.pat, rel) {
                return true;
            }
        } else if glob_match(&r.pat, base) || glob_match(&r.pat, rel) {
            return true;
        }
    }
    false
}

/// Detect tracked, modified, deleted, and untracked files directly from the
/// binary `.git/index` (v2/v3/v4) and working tree. Returns `None` on non-safe
/// configurations (`GIT_*` env, sparse/split/SHA-256 index, submodules,
/// `core.autocrlf`, `.gitattributes`, nested `.gitignore`, negated ignore rules,
/// or `core.excludesfile`) so callers fall back to `git`.
pub fn worktree_changes_native(root: &Path) -> Option<WorktreeChanges> {
    let idx = index(root)?;
    if idx
        .entries
        .iter()
        .any(|e| e.unread || e.special || (e.mode & 0o170000 == 0o160000))
    {
        return None;
    }
    let cfg_text = std::fs::read_to_string(idx.common.join("config")).unwrap_or_default();
    let cfg_lower = cfg_text.to_ascii_lowercase();
    if cfg_lower.contains("autocrlf")
        || cfg_lower.contains("excludesfile")
        || cfg_lower.contains("filemode = false")
        || root.join(".gitattributes").exists()
    {
        return None;
    }

    let mut ignore_rules = Vec::new();
    for p in [idx.common.join("info/exclude"), root.join(".gitignore")] {
        if let Ok(text) = std::fs::read_to_string(&p) {
            ignore_rules.extend(parse_ignore_rules(&text)?);
        }
    }

    let mut tracked = Vec::with_capacity(idx.entries.len());
    let mut tracked_set = HashSet::with_capacity(idx.entries.len());
    let mut modified = Vec::new();
    let mut deleted = Vec::new();

    for e in &idx.entries {
        tracked.push(e.path.clone());
        tracked_set.insert(e.path.as_str());
        let full = root.join(&e.path);
        let meta = match std::fs::symlink_metadata(&full) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                deleted.push(e.path.clone());
                continue;
            }
            Err(_) => return None,
        };
        if clean(root, e, idx.at) {
            continue;
        }
        let kind_bits = e.mode & 0o170000;
        if kind_bits == 0o100000 && meta.file_type().is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let idx_exec = e.mode & 0o111 != 0;
                let fs_exec = meta.permissions().mode() & 0o111 != 0;
                if idx_exec != fs_exec {
                    modified.push(e.path.clone());
                    continue;
                }
            }
            if meta.len() != e.stat[5] as u64 {
                modified.push(e.path.clone());
                continue;
            }
            let bytes = std::fs::read(&full).ok()?;
            if sha1_git_blob(&bytes) != e.id {
                modified.push(e.path.clone());
            }
        } else if kind_bits == 0o120000 && meta.file_type().is_symlink() {
            let target = std::fs::read_link(&full).ok()?;
            #[cfg(unix)]
            let target_bytes = {
                use std::os::unix::ffi::OsStrExt;
                target.as_os_str().as_bytes()
            };
            #[cfg(not(unix))]
            let target_bytes = target.to_string_lossy().into_owned();
            #[cfg(not(unix))]
            let target_bytes = target_bytes.as_bytes();
            if sha1_git_blob(target_bytes) != e.id {
                modified.push(e.path.clone());
            }
        } else {
            modified.push(e.path.clone());
        }
    }

    let mut untracked = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let rd = std::fs::read_dir(&dir).ok()?;
        for ent in rd {
            let ent = ent.ok()?;
            let Ok(name) = ent.file_name().into_string() else {
                return None;
            };
            if name == ".git" {
                continue;
            }
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let full = ent.path();
            let ft = ent.file_type().ok()?;
            if ft.is_dir() {
                if full.join(".git").exists() {
                    continue;
                }
                if is_ignored(&rel, true, &ignore_rules) {
                    continue;
                }
                if full.join(".gitignore").exists() {
                    return None;
                }
                stack.push((full, rel));
            } else {
                if tracked_set.contains(rel.as_str()) {
                    continue;
                }
                if is_ignored(&rel, false, &ignore_rules) {
                    continue;
                }
                untracked.push(rel);
            }
        }
    }

    tracked.sort();
    modified.sort();
    deleted.sort();
    untracked.sort();
    Some(WorktreeChanges {
        tracked,
        modified,
        deleted,
        untracked,
    })
}

/// Without Unix stat fields nothing counts as clean: every file is grepped.
#[cfg(not(unix))]
fn clean(_: &Path, _: &Entry, _: (i64, i64)) -> bool {
    false
}

/// The file still holds its index entry's blob: same stat, and not
/// written in the same instant as the index (git's racy case).
#[cfg(unix)]
fn clean(root: &Path, e: &Entry, at: (i64, i64)) -> bool {
    use std::os::unix::fs::MetadataExt;
    if e.special || e.mode & 0o170000 != 0o100000 {
        return false;
    }
    let Ok(m) = std::fs::symlink_metadata(root.join(&e.path)) else {
        return false;
    };
    let ns = |want: u32, got: i64| want == 0 || want as i64 == got;
    let same = e.stat[0] as i64 == m.ctime()
        && ns(e.stat[1], m.ctime_nsec())
        && e.stat[2] as i64 == m.mtime()
        && ns(e.stat[3], m.mtime_nsec())
        && e.stat[4] == m.ino() as u32
        && e.stat[5] == m.size() as u32
        && m.is_file();
    let racy = if e.stat[3] == 0 {
        e.stat[2] as i64 >= at.0
    } else {
        (e.stat[2] as i64, e.stat[3] as i64) >= at
    };
    same && !racy
}

fn hex(id: &[u8; 20]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(40);
    for b in id {
        s.push(D[(b >> 4) as usize] as char);
        s.push(D[(b & 15) as usize] as char);
    }
    s
}

/// What the cache was made with: a different set of patterns is a
/// different cache.
fn fingerprint(patterns: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in patterns.join("\0").bytes().chain(*b"v1") {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Cached lines per blob id (hex), from the cache file's text.
fn parse(text: &str, fp: u64) -> HashMap<&str, Vec<&str>> {
    let mut m = HashMap::new();
    let mut lines = text.lines();
    if lines.next() != Some(format!("ktb-scan {fp:x}").as_str()) {
        return m;
    }
    while let Some(h) = lines.next() {
        let Some((id, n)) = h.split_once(' ') else {
            return HashMap::new();
        };
        let Ok(n) = n.parse::<usize>() else {
            return HashMap::new();
        };
        let v: Vec<&str> = lines.by_ref().take(n).collect();
        if v.len() != n {
            return HashMap::new();
        }
        m.insert(id, v);
    }
    m
}

/// The answer with the cache's help; `None` for an index it can't read.
fn cached(root: &Path, patterns: &[&str], skip: &[&str]) -> Result<Option<String>, GitError> {
    let Some(Index { entries, at, .. }) = index(root) else {
        return Ok(None);
    };
    let fp = fingerprint(patterns);
    let file = root.join(CACHE);
    let (text, seeded) = match std::fs::read_to_string(&file) {
        Ok(t) => (t, false),
        Err(_) => match seed_scan_from_sibling(root, fp) {
            Some(t) => (t, true),
            None => (String::new(), false),
        },
    };
    let old = parse(&text, fp);
    // Per entry: its blob id when the file is clean.
    let mut seen = HashSet::new();
    let mut rows: Vec<(&str, Option<String>)> = Vec::new();
    let mut pick: Vec<&str> = Vec::new();
    for e in &entries {
        if skipped(skip, &e.path) || e.mode & 0o170000 == 0o160000 || !seen.insert(e.path.as_str())
        {
            continue;
        }
        let id = clean(root, e, at).then(|| hex(&e.id));
        if id.as_deref().is_none_or(|i| !old.contains_key(i)) {
            pick.push(&e.path);
        }
        rows.push((&e.path, id));
    }
    let fresh = if pick.len() > PICK_MAX {
        full(root, patterns, skip)?
    } else if pick.is_empty() {
        String::new()
    } else {
        let lit: Vec<String> = pick.iter().map(|p| format!(":(literal){p}")).collect();
        let mut a = grep_args(patterns, None);
        a.extend(lit.iter().map(String::as_str));
        grep(root, &a)?
    };
    let got = by_path(&fresh);
    let mut out = String::with_capacity(fresh.len() + text.len());
    let mut keep: Vec<(&str, &[&str])> = Vec::new();
    let mut added = false;
    for (path, id) in &rows {
        let lines: &[&str] = match id.as_deref().and_then(|i| old.get(i)) {
            Some(v) => v,
            None => got.get(path).map(Vec::as_slice).unwrap_or(&[]),
        };
        for l in lines {
            out.push_str(path);
            out.push('\0');
            out.push_str(l);
            out.push('\n');
        }
        if let Some(i) = id.as_deref() {
            added |= !old.contains_key(i);
            keep.push((i, lines));
        }
    }
    keep.sort_by_key(|k| k.0);
    keep.dedup_by_key(|k| k.0);
    if seeded || added || keep.len() != old.len() {
        store(root, fp, &keep);
    }
    Ok(Some(out))
}

/// Read a sibling worktree's blob-keyed scan cache when this checkout has none
/// yet. Never follows a symlink for `.ktesio`, `.ktesio/cache`, or `scan`.
fn seed_scan_from_sibling(root: &Path, fp: u64) -> Option<String> {
    let header = format!("ktb-scan {fp:x}");
    for sib in crate::sibling_worktrees(root) {
        if [".ktesio", ".ktesio/cache", CACHE].iter().any(|rel| {
            std::fs::symlink_metadata(sib.join(rel)).is_ok_and(|m| m.file_type().is_symlink())
        }) {
            continue;
        }
        let Ok(t) = std::fs::read_to_string(sib.join(CACHE)) else {
            continue;
        };
        if t.lines().next() == Some(header.as_str()) {
            return Some(t);
        }
    }
    None
}

/// Write the cache: lines per blob id, sorted by id.
fn store(root: &Path, fp: u64, keep: &[(&str, &[&str])]) {
    let mut t = format!("ktb-scan {fp:x}\n");
    for (id, lines) in keep {
        t.push_str(&format!("{id} {}\n", lines.len()));
        for l in *lines {
            t.push_str(l);
            t.push('\n');
        }
    }
    // Best effort: a status that can't write still answers.
    if root.join(".ktesio").is_dir() {
        let _ = crate::record::write_in_repo(root, CACHE, t.as_bytes());
    }
}

/// `p` is one of `skip` or under one.
pub(crate) fn skipped(skip: &[&str], p: &str) -> bool {
    skip.iter()
        .any(|s| p == *s || p.strip_prefix(s).is_some_and(|r| r.starts_with('/')))
}

/// Where [`blobs`] reads files from.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Blobs<'a> {
    /// The tree of a commit.
    Rev(&'a str),
    /// The index: what a commit made now would hold.
    Index,
}

impl<'a> Blobs<'a> {
    fn arg(self) -> &'a str {
        match self {
            Blobs::Rev(r) => r,
            Blobs::Index => "--cached",
        }
    }
}

/// Matched lines (`path NUL line NUL text`) of the files `target` holds,
/// leaving out `skip`: the lines of one `git grep <rev>` (each path
/// without its `<rev>:`) or `git grep --cached`, in the same order. A
/// blob the scan cache holds at a path where the index holds it is not
/// grepped again; a grepped blob is added only when the index holds it at
/// that path, so old revisions don't grow it.
pub(crate) fn blobs(
    root: &Path,
    target: Blobs,
    patterns: &[&str],
    skip: &[&str],
) -> Result<String, GitError> {
    #[cfg(unix)]
    if let Some(out) = blobs_cached(root, target, patterns, skip)? {
        return Ok(out);
    }
    let ex: Vec<String> = skip.iter().map(|s| format!(":(exclude){s}")).collect();
    let mut spec = vec!["."];
    spec.extend(ex.iter().map(String::as_str));
    grep_at(root, target, patterns, &spec)
}

/// `git grep` of `target`, each path without the `<rev>:` git puts first.
fn grep_at(
    root: &Path,
    target: Blobs,
    patterns: &[&str],
    spec: &[&str],
) -> Result<String, GitError> {
    let mut a = grep_args(patterns, Some(target.arg()));
    a.extend(spec);
    let out = grep(root, &a)?;
    let Blobs::Rev(r) = target else {
        return Ok(out);
    };
    let pre = format!("{r}:");
    let mut s = String::with_capacity(out.len());
    for l in out.lines() {
        s.push_str(l.strip_prefix(pre.as_str()).unwrap_or(l));
        s.push('\n');
    }
    Ok(s)
}

/// Paths and blob ids (hex) of the regular files in commit `rev`, in tree
/// order: the files `git grep <rev>` reads, in its order. It reads no
/// symlink or submodule. `None` for a path that isn't UTF-8.
#[cfg(unix)]
fn ls_tree(root: &Path, rev: &str) -> Result<Option<Vec<(String, String)>>, GitError> {
    let text = git(root, &["ls-tree", "-r", "-z", "--full-tree", rev, "--"])?;
    Ok(tree_files(&text))
}

#[cfg(unix)]
fn tree_files(text: &str) -> Option<Vec<(String, String)>> {
    if text.contains('\u{FFFD}') {
        return None;
    }
    let mut v = Vec::new();
    for rec in text.split('\0').filter(|r| !r.is_empty()) {
        // mode SP type SP id TAB path
        let (meta, path) = rec.split_once('\t')?;
        let mut f = meta.split(' ');
        let (mode, kind, id) = (f.next()?, f.next()?, f.next()?);
        if kind == "blob" && mode.starts_with("100") {
            v.push((path.to_string(), id.to_string()));
        }
    }
    Some(v)
}

/// Nothing may make a work-tree file differ from its blob: no attribute
/// names a `filter`, a `working-tree-encoding` or `ident`. Only then are
/// a blob's matches as the work tree showed them its matches in git.
/// Careful, not exact: those words anywhere in an attributes file, an
/// unreadable one, a `core.attributesFile` setting or config from the
/// environment all count as no. Not read: files a config `[include]`
/// names, and an untracked `.gitattributes` below the top folder (that
/// would take a walk of the tree).
#[cfg(unix)]
fn plain(root: &Path, gitdir: &Path, common: &Path, entries: &[Entry]) -> bool {
    let transforms = |t: &str| {
        ["filter", "encoding", "ident"]
            .iter()
            .any(|w| t.contains(w))
    };
    if [
        "GIT_CONFIG",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_ATTR_SOURCE",
    ]
    .iter()
    .any(|v| std::env::var_os(v).is_some())
    {
        return false;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".config")))
        .map(|x| x.join("git"));
    let system = ["/etc", "/usr/local/etc", "/opt/homebrew/etc"].map(Path::new);
    // A linked worktree keeps its config.worktree in its own git dir.
    let mut configs = vec![common.join("config"), gitdir.join("config.worktree")];
    configs.extend(system.iter().map(|d| d.join("gitconfig")));
    configs.extend(home.map(|h| h.join(".gitconfig")));
    configs.extend(xdg.as_ref().map(|x| x.join("config")));
    if configs.iter().any(|c| {
        std::fs::read_to_string(c).is_ok_and(|t| t.to_ascii_lowercase().contains("attributesfile"))
    }) {
        return false;
    }
    let mut files = vec![common.join("info/attributes"), root.join(".gitattributes")];
    files.extend(system.iter().map(|d| d.join("gitattributes")));
    files.extend(xdg.map(|x| x.join("attributes")));
    let ok = |f: &Path, missing_ok: bool| match std::fs::read_to_string(f) {
        Ok(t) => !transforms(&t),
        Err(e) => missing_ok && e.kind() == std::io::ErrorKind::NotFound,
    };
    files.iter().all(|f| ok(f, true))
        && entries
            .iter()
            .filter(|e| e.path == ".gitattributes" || e.path.ends_with("/.gitattributes"))
            .all(|e| ok(&root.join(&e.path), false))
}

#[cfg(all(test, unix))]
thread_local! {
    /// Paths the last [`blobs_cached`] call didn't find in the cache; more
    /// than [`PICK_MAX`] of them took a full grep.
    static GREPPED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(unix)]
fn blobs_cached(
    root: &Path,
    target: Blobs,
    patterns: &[&str],
    skip: &[&str],
) -> Result<Option<String>, GitError> {
    let Some(Index {
        entries,
        gitdir,
        common,
        ..
    }) = index(root)
    else {
        return Ok(None);
    };
    if !plain(root, &gitdir, &common, &entries) {
        return Ok(None);
    }
    // The files git grep reads, with their blob ids: regular files, and
    // in the index neither conflicted nor intent-to-add.
    let list: Vec<(String, String)> = match target {
        Blobs::Rev(r) => match ls_tree(root, r)? {
            Some(v) => v,
            None => return Ok(None),
        },
        Blobs::Index => entries
            .iter()
            .filter(|e| !e.unread && e.mode & 0o170000 == 0o100000)
            .map(|e| (e.path.clone(), hex(&e.id)))
            .collect(),
    };
    // Git decides per path, from attributes, whether a file is binary, so
    // a cached blob serves, and a grepped one is stored, only at the path
    // where the index holds it as a plain regular file. Moved files and
    // skip-worktree or assume-valid entries are grepped.
    let held: HashMap<&str, String> = entries
        .iter()
        .filter(|e| !e.special && e.mode & 0o170000 == 0o100000)
        .map(|e| (e.path.as_str(), hex(&e.id)))
        .collect();
    let fp = fingerprint(patterns);
    let text = std::fs::read_to_string(root.join(CACHE)).unwrap_or_default();
    let old = parse(&text, fp);
    let mut seen = HashSet::new();
    // Path, blob id, held by the index there, served from the cache.
    let mut rows: Vec<(&str, &str, bool, bool)> = Vec::new();
    let mut pick: Vec<&str> = Vec::new();
    for (path, id) in &list {
        if skipped(skip, path) || !seen.insert(path.as_str()) {
            continue;
        }
        let here = held.get(path.as_str()) == Some(id);
        let hit = here && old.contains_key(id.as_str());
        if !hit {
            pick.push(path);
        }
        rows.push((path, id, here, hit));
    }
    #[cfg(all(test, unix))]
    GREPPED.set(pick.iter().map(|p| p.to_string()).collect());
    let fresh = if pick.len() > PICK_MAX {
        let ex: Vec<String> = skip.iter().map(|s| format!(":(exclude){s}")).collect();
        let mut spec = vec!["."];
        spec.extend(ex.iter().map(String::as_str));
        grep_at(root, target, patterns, &spec)?
    } else if pick.is_empty() {
        String::new()
    } else {
        let lit: Vec<String> = pick.iter().map(|p| format!(":(literal){p}")).collect();
        let spec: Vec<&str> = lit.iter().map(String::as_str).collect();
        grep_at(root, target, patterns, &spec)?
    };
    let got = by_path(&fresh);
    let mut out = String::with_capacity(fresh.len());
    let mut add: Vec<(&str, &[&str])> = Vec::new();
    for (path, id, here, hit) in &rows {
        let lines: &[&str] = match old.get(id) {
            Some(v) if *hit => v,
            _ => got.get(path).map(Vec::as_slice).unwrap_or(&[]),
        };
        for l in lines {
            out.push_str(path);
            out.push('\0');
            out.push_str(l);
            out.push('\n');
        }
        if !hit && *here && !old.contains_key(id) {
            add.push((id, lines));
        }
    }
    if !add.is_empty() {
        let mut keep: Vec<(&str, &[&str])> = old
            .iter()
            .map(|(k, v)| (*k, v.as_slice()))
            .chain(add)
            .collect();
        keep.sort_by_key(|k| k.0);
        keep.dedup_by_key(|k| k.0);
        store(root, fp, &keep);
    }
    Ok(Some(out))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;

    const PATS: &[&str] = &["#ac", "TODO"];
    const SKIP: &[&str] = &[".ktesio"];

    fn git(root: &Path, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=T"])
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }

    /// Date every work-tree file 10 s back, so the index the next commit
    /// writes holds no entry as new as itself. An entry written in the
    /// same clock tick as the index is racy and read again from the work
    /// tree, and on a fast machine that made blob counts flake.
    fn backdate(root: &Path) {
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
        let mut dirs = vec![root.to_path_buf()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let (p, t) = (e.path(), e.file_type().unwrap());
                if t.is_dir() && e.file_name() != ".git" {
                    dirs.push(p);
                } else if t.is_file() {
                    let f = std::fs::File::options().write(true).open(&p).unwrap();
                    f.set_modified(then).unwrap();
                }
            }
        }
    }

    fn write(root: &Path, p: &str, t: &str) {
        let f = root.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, t).unwrap();
    }

    /// The cached answer always equals one full `git grep`.
    fn same(root: &Path, when: &str) {
        let full = full(root, PATS, SKIP).unwrap();
        for round in 0..2 {
            let got = tracked(root, PATS, SKIP).unwrap();
            assert_eq!(got, full, "{when}, round {round}");
        }
    }

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn repo(name: &str, init: &[&str]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ktesio-scan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".ktesio")).unwrap();
        let mut a = vec!["init", "-q"];
        a.extend(init);
        git(&root, &a);
        // More than PICK_MAX, so the first scan is a full grep.
        for i in 0..300 {
            write(
                &root,
                &format!("src/f{i}.rs"),
                &format!("fn f{i}() {{}}\n// TODO {i}\n"),
            );
        }
        write(&root, "a.rs", "// int-abcdef#ac1\n");
        write(&root, ".ktesio/intents/x.md", "TODO not scanned\n");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "one"]);
        root
    }

    #[test]
    fn cache_matches_a_full_grep() {
        let root = repo("match", &[]);
        let _rm = Rm(root.clone());
        same(&root, "cold");
        let t = std::fs::read_to_string(root.join(CACHE)).unwrap();
        assert_eq!(parse(&t, fingerprint(PATS)).len(), 301, "every clean blob");
        // Same size and mtime, new content: ctime still differs.
        write(&root, "src/f1.rs", "fn f1() {}\n// TODO 9\n");
        same(&root, "edited");
        write(&root, "src/new.rs", "// TODO untracked\n");
        same(&root, "untracked");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "two"]);
        same(&root, "committed");
        std::fs::remove_file(root.join("src/f2.rs")).unwrap();
        same(&root, "deleted");
        git(&root, &["mv", "src/f3.rs", "src/g3.rs"]);
        same(&root, "renamed");
        git(&root, &["update-index", "--index-version", "4"]);
        same(&root, "index v4");
        write(&root, "src/new2.rs", "// TODO intent to add\n");
        git(&root, &["add", "-N", "src/new2.rs"]);
        same(&root, "intent to add");
    }

    #[test]
    fn linked_worktree_and_sha256_are_read_right() {
        let root = repo("wt", &[]);
        let _rm = Rm(root.clone());
        let wt = root.with_extension("wt");
        let _ = std::fs::remove_dir_all(&wt);
        let _rm_wt = Rm(wt.clone());
        git(&root, &["worktree", "add", "-q", wt.to_str().unwrap()]);
        std::fs::create_dir_all(wt.join(".ktesio")).unwrap();
        assert!(index(&wt).is_some());
        same(&wt, "linked worktree");
        // A linked worktree's config.worktree lives in its own git dir.
        let main = shared(&root);
        git(&root, &["config", "extensions.worktreeConfig", "true"]);
        git(
            &wt,
            &["config", "--worktree", "core.attributesFile", "/none"],
        );
        assert!(!shared(&wt), "the worktree's attributesFile is read");
        assert_eq!(shared(&root), main, "the main worktree is apart");
        let sha = repo("sha256", &["--object-format=sha256"]);
        let _rm_sha = Rm(sha.clone());
        assert!(index(&sha).is_none());
        same(&sha, "sha256");
    }

    /// Removes the test's repos however the test ends.
    struct Gone(Vec<PathBuf>);

    impl Drop for Gone {
        fn drop(&mut self) {
            for d in &self.0 {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    /// One uncached grep of `target`: how revision and index scans ran
    /// before the cache served them.
    fn full_blobs(root: &Path, target: Blobs) -> String {
        let ex: Vec<String> = SKIP.iter().map(|s| format!(":(exclude){s}")).collect();
        let mut spec = vec!["."];
        spec.extend(ex.iter().map(String::as_str));
        grep_at(root, target, PATS, &spec).unwrap()
    }

    /// Paths the last cached blob scan grepped (`usize::MAX`: all).
    fn grepped(root: &Path, target: Blobs) -> usize {
        GREPPED.take();
        blobs(root, target, PATS, SKIP).unwrap();
        match GREPPED.with_borrow(Vec::len) {
            n if n > PICK_MAX => usize::MAX,
            n => n,
        }
    }

    /// The last cached blob scan of `target` greps nothing: the work-tree
    /// scan before it cached every blob. It failed once in CI, with one
    /// blob left out, so a failure names each blob and why that scan took
    /// it for changed: its stat in the index beside the file's.
    fn none_grepped(root: &Path, target: Blobs) {
        use std::os::unix::fs::MetadataExt;
        let cached = cache_ids(root);
        let n = grepped(root, target);
        let i = index(root).unwrap();
        let why: Vec<String> = GREPPED
            .take()
            .iter()
            .map(|p| {
                let Some(e) = i.entries.iter().find(|e| e.path == *p) else {
                    return format!("{p}: not in the index");
                };
                let f = std::fs::symlink_metadata(root.join(p)).map(|m| {
                    (
                        m.ctime(),
                        m.ctime_nsec(),
                        m.mtime(),
                        m.mtime_nsec(),
                        m.ino(),
                        m.size(),
                    )
                });
                format!(
                    "{p}: cached {}, clean {}, special {}, index {:?}, file {f:?}",
                    cached.contains(&hex(&e.id)),
                    clean(root, e, i.at),
                    e.special,
                    e.stat,
                )
            })
            .collect();
        assert_eq!(
            n,
            0,
            "{target:?} grepped, index written at {:?}:\n{}",
            i.at,
            why.join("\n")
        );
    }

    /// int-asf52b#ac15: when a blob is grepped again, the failure names it
    /// and shows the stat that differs.
    #[test]
    fn a_grepped_blob_is_named_with_its_stat() {
        let root = repo("named", &[]);
        let _gone = Gone(vec![root.clone()]);
        backdate(&root);
        git(&root, &["update-index", "-q", "--refresh"]);
        if !shared(&root) {
            return; // this machine's git config turns the cache off
        }
        // Changed since the index saw it, though its blob is the same.
        write(&root, "src/f7.rs", "fn f7() {}\n// TODO 7\n");
        tracked(&root, PATS, SKIP).unwrap();
        let failed = std::panic::catch_unwind(|| none_grepped(&root, Blobs::Rev("HEAD")));
        let said = *failed.unwrap_err().downcast::<String>().unwrap();
        assert!(
            said.contains("\nsrc/f7.rs: cached false, clean false, special false, index ["),
            "{said}"
        );
        assert_eq!(said.matches("cached false").count(), 1, "{said}");
        // The scan that failed cached the blob.
        none_grepped(&root, Blobs::Rev("HEAD"));
    }

    fn same_blobs(root: &Path, target: Blobs, when: &str) {
        let full = full_blobs(root, target);
        assert!(!full.is_empty(), "{when}: the grep finds something");
        for round in 0..2 {
            let got = blobs(root, target, PATS, SKIP).unwrap();
            assert_eq!(got, full, "{when} {target:?}, round {round}");
        }
    }

    /// Blob scans may share the cache in this repo.
    fn shared(root: &Path) -> bool {
        let i = index(root).unwrap();
        plain(root, &i.gitdir, &i.common, &i.entries)
    }

    fn cache_ids(root: &Path) -> HashSet<String> {
        let t = std::fs::read_to_string(root.join(CACHE)).unwrap_or_default();
        parse(&t, fingerprint(PATS))
            .keys()
            .map(|k| k.to_string())
            .collect()
    }

    fn blob_id(root: &Path, spec: &str) -> String {
        let o = Command::new("git")
            .args(["rev-parse", spec])
            .current_dir(root)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    }

    /// int-ax39nt#ac3: revision and index scans read cached blobs and grep
    /// only the missing ones, with the lines of a full grep.
    #[test]
    fn revision_and_index_scans_match_a_full_grep() {
        let root = repo("blobs", &[]);
        let _gone = Gone(vec![root.clone()]);
        write(&root, "src/f1.rs", "fn f1() {}\n// int-abcdef#ac2 TODO\n");
        git(&root, &["commit", "-qam", "two"]);
        git(&root, &["mv", "src/f3.rs", "src/g3.rs"]);
        git(&root, &["rm", "-q", "src/f4.rs"]);
        write(&root, "src/new.rs", "// int-abcdef#ac3\n");
        std::os::unix::fs::symlink("a.rs", root.join("link.rs")).unwrap();
        backdate(&root);
        git(&root, &["update-index", "-q", "--refresh"]);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "three"]);
        let revs = [
            Blobs::Rev("HEAD"),
            Blobs::Rev("HEAD~1"),
            Blobs::Rev("HEAD~2"),
        ];

        // Cold: more misses than PICK_MAX, one full grep.
        for t in revs.into_iter().chain([Blobs::Index]) {
            same_blobs(&root, t, "cold");
        }
        // The work tree reads entries the blob scans wrote.
        same(&root, "work tree after blob scans");
        let counted = shared(&root);
        std::fs::remove_file(root.join(CACHE)).unwrap();
        if counted {
            assert_eq!(grepped(&root, Blobs::Rev("HEAD~2")), usize::MAX);
            // Old blobs are not kept: only those the index holds.
            assert!(!cache_ids(&root).contains(&blob_id(&root, "HEAD~2:src/f1.rs")));
            assert!(cache_ids(&root).contains(&blob_id(&root, "HEAD:src/f5.rs")));
            // Only the shared-cache probe above recreated the file.
            std::fs::remove_file(root.join(CACHE)).unwrap();
        }

        // Warm from the work tree: revisions grep only what changed.
        tracked(&root, PATS, SKIP).unwrap();
        if counted {
            // Nothing changed; git reads no symlink.
            none_grepped(&root, Blobs::Rev("HEAD"));
            none_grepped(&root, Blobs::Index);
            // f1 and f4 as they were, and f3 before its move, never kept.
            assert_eq!(grepped(&root, Blobs::Rev("HEAD~2")), 3);
            assert_eq!(grepped(&root, Blobs::Rev("HEAD~2")), 3);
            assert!(!cache_ids(&root).contains(&blob_id(&root, "HEAD~2:src/f4.rs")));
        }
        for t in revs.into_iter().chain([Blobs::Index]) {
            same_blobs(&root, t, "warm");
        }

        // The index apart from the work tree: staged, unstaged, intent to
        // add, a skipped path.
        write(&root, "src/f5.rs", "// int-abcdef#ac4 staged\n");
        git(&root, &["add", "src/f5.rs"]);
        write(&root, "src/f5.rs", "// int-abcdef#ac5 not staged\n");
        write(&root, "src/f6.rs", "// int-abcdef#ac6 not staged\n");
        write(&root, "src/ita.rs", "// int-abcdef#ac7\n");
        git(&root, &["add", "-N", "src/ita.rs"]);
        write(&root, ".ktesio/y.md", "// int-abcdef#ac8\n");
        git(&root, &["add", "-f", ".ktesio/y.md"]);
        same_blobs(&root, Blobs::Index, "staged");
        if counted {
            // Intent-to-add and the symlink are not read; f5 is new.
            assert_eq!(grepped(&root, Blobs::Index), 0, "f5 stored");
        }
        tracked(&root, PATS, SKIP).unwrap();
        same_blobs(&root, Blobs::Index, "staged, work tree scanned");
        same_blobs(&root, Blobs::Rev("HEAD"), "staged, HEAD");

        // An attribute that changes content on checkout: nothing is shared.
        write(&root, ".gitattributes", "*.md filter=none\n");
        assert!(!shared(&root), "untracked at the top");
        git(&root, &["add", ".gitattributes"]);
        assert!(!shared(&root), "tracked");
        for t in revs.into_iter().chain([Blobs::Index]) {
            same_blobs(&root, t, "filter");
        }
    }

    /// int-ax39nt#ac3: git decides per path whether a file is binary, so a
    /// blob moved out of a binary path is read there as git reads it, at
    /// the staged move and in both commits, cold and warm.
    #[test]
    fn a_blob_moved_out_of_a_binary_path_matches_a_full_grep() {
        let root = repo("binary", &[]);
        let _gone = Gone(vec![root.clone()]);
        write(&root, ".gitattributes", "*.bin binary\n");
        write(&root, "notes.bin", "// int-abcdef#ac9\n");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "two"]);
        git(&root, &["mv", "notes.bin", "notes.md"]);
        let staged = [Blobs::Rev("HEAD"), Blobs::Index];
        let committed = [Blobs::Rev("HEAD~1"), Blobs::Rev("HEAD")];
        for (when, targets) in [("staged", staged), ("committed", committed)] {
            if when == "committed" {
                git(&root, &["commit", "-qm", "three"]);
            }
            let _ = std::fs::remove_file(root.join(CACHE));
            for t in targets {
                same_blobs(&root, t, &format!("{when}, cold"));
            }
            let _ = std::fs::remove_file(root.join(CACHE));
            tracked(&root, PATS, SKIP).unwrap();
            for t in targets {
                same_blobs(&root, t, &format!("{when}, warm"));
            }
        }
        let full = full_blobs(&root, Blobs::Rev("HEAD"));
        assert!(
            full.contains("notes.md\u{0}1\u{0}// int-abcdef#ac9"),
            "{full}"
        );
        assert!(!full_blobs(&root, Blobs::Rev("HEAD~1")).contains("notes.bin"));
    }

    #[test]
    fn index_reader_rejects_malformed_and_symlink_indexes() {
        let dir = std::env::temp_dir().join(format!("ktesio-scan-hard-{}", std::process::id()));
        let _gone = Gone(vec![dir.clone()]);
        std::fs::create_dir_all(dir.join(".git")).unwrap();

        // 1. Oversized entry count `n` in header must return None without OOM.
        let mut bogus_n = Vec::new();
        bogus_n.extend_from_slice(b"DIRC");
        bogus_n.extend_from_slice(&2u32.to_be_bytes());
        bogus_n.extend_from_slice(&u32::MAX.to_be_bytes());
        std::fs::write(dir.join(".git/index"), &bogus_n).unwrap();
        assert!(index(&dir).is_none());

        // 2. v4 varint overflow must return None without panicking.
        let mut v4_ovf = Vec::new();
        v4_ovf.extend_from_slice(b"DIRC");
        v4_ovf.extend_from_slice(&4u32.to_be_bytes());
        v4_ovf.extend_from_slice(&1u32.to_be_bytes());
        v4_ovf.resize(12 + 62, 0);
        // 12 continuation bytes overflow usize in checked_mul(128).
        v4_ovf.extend_from_slice(&[0xff; 12]);
        v4_ovf.push(0x00);
        v4_ovf.extend_from_slice(b"a\0");
        v4_ovf.resize(v4_ovf.len() + 20, 0);
        std::fs::write(dir.join(".git/index"), &v4_ovf).unwrap();
        assert!(index(&dir).is_none());

        // 3. Entry with mtime_sec == 0 is skipped by clean_index_stats.
        let mut zero_mt = Vec::new();
        zero_mt.extend_from_slice(b"DIRC");
        zero_mt.extend_from_slice(&2u32.to_be_bytes());
        zero_mt.extend_from_slice(&1u32.to_be_bytes());
        let mut ent = [0u8; 64];
        // mode at offset 24 (field 6): 0o100644
        ent[24..28].copy_from_slice(&0o100644u32.to_be_bytes());
        // path at offset 62: "a\0"
        ent[62] = b'a';
        ent[63] = 0;
        zero_mt.extend_from_slice(&ent);
        zero_mt.resize(zero_mt.len() + 20, 0);
        std::fs::write(dir.join(".git/index"), &zero_mt).unwrap();
        #[cfg(unix)]
        {
            let stats = clean_index_stats(&dir).unwrap();
            assert!(
                !stats.contains_key("a"),
                "entry with stat[2] == 0 must be skipped"
            );
        }

        // 4. Symlink `.git/index` must be rejected.
        #[cfg(unix)]
        {
            let target = dir.join("real-index");
            std::fs::write(&target, &zero_mt).unwrap();
            std::fs::remove_file(dir.join(".git/index")).unwrap();
            std::os::unix::fs::symlink(&target, dir.join(".git/index")).unwrap();
            assert!(index(&dir).is_none());
        }
    }

    /// int-dt2t6z#ac2: pure-Rust .git/index (v2/v3/v4) tracked list and
    /// working-tree change detection match git for tracked, modified (including
    /// same-size racily-clean edits), deleted, and untracked files.
    #[test]
    fn native_index_tracked_and_worktree_changes_match_git_across_versions() {
        let dir = std::env::temp_dir().join(format!("ktesio-idx-v234-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Clean(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let run_git = |args: &[&str]| -> String {
            let o = std::process::Command::new("git")
                .args([
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "user.name=T",
                    "-c",
                    "user.email=t@e",
                ])
                .args(args)
                .current_dir(&dir)
                .output()
                .unwrap();
            assert!(
                o.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&o.stderr)
            );
            String::from_utf8_lossy(&o.stdout).into_owned()
        };

        run_git(&["init", "-q"]);
        std::fs::write(dir.join(".gitignore"), "*.log\nignored_dir/\n").unwrap();
        std::fs::create_dir_all(dir.join("src/sub")).unwrap();
        std::fs::write(dir.join("src/a.txt"), "alpha\n").unwrap();
        std::fs::write(dir.join("src/b.txt"), "bravo\n").unwrap();
        std::fs::write(dir.join("src/sub/c.txt"), "charlie\n").unwrap();
        run_git(&["add", "-A"]);
        run_git(&["commit", "-qm", "init"]);

        for ver in ["2", "3", "4"] {
            run_git(&["checkout", "-q", "--", "."]);
            let _ = std::fs::remove_file(dir.join("new.txt"));
            let _ = std::fs::remove_file(dir.join("skip.log"));
            let _ = std::fs::remove_dir_all(dir.join("ignored_dir"));
            run_git(&["update-index", "--index-version", ver]);

            // 1. Clean tree tracked list matches `git ls-files -z`.
            let expected_tracked: Vec<String> = run_git(&["ls-files", "-z"])
                .split('\0')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            let got_tracked = tracked_files_native(&dir)
                .unwrap_or_else(|| panic!("index v{ver} should parse natively"));
            assert_eq!(got_tracked, expected_tracked, "v{ver} tracked");

            // 2. Introduce same-size edit (racy!), deletion, untracked, and ignored files.
            std::fs::write(dir.join("src/a.txt"), "ALPHA\n").unwrap();
            std::fs::remove_file(dir.join("src/b.txt")).unwrap();
            std::fs::write(dir.join("new.txt"), "untracked\n").unwrap();
            std::fs::write(dir.join("skip.log"), "ignored\n").unwrap();
            std::fs::create_dir_all(dir.join("ignored_dir")).unwrap();
            std::fs::write(dir.join("ignored_dir/x.txt"), "ignored\n").unwrap();

            let changes = worktree_changes_native(&dir)
                .unwrap_or_else(|| panic!("index v{ver} changes should parse natively"));
            let porcelain = run_git(&["status", "--porcelain=v1", "-z", "-uall"]);
            let (mut git_mod, mut git_del, mut git_untracked) =
                (Vec::new(), Vec::new(), Vec::new());
            for rec in porcelain.split('\0').filter(|s| !s.is_empty()) {
                let status = &rec[..2];
                let path = rec[3..].to_string();
                match status {
                    " M" => git_mod.push(path),
                    " D" => git_del.push(path),
                    "??" => git_untracked.push(path),
                    other => panic!("unexpected status {other:?} for {path}"),
                }
            }
            git_mod.sort();
            git_del.sort();
            git_untracked.sort();

            assert_eq!(changes.tracked, expected_tracked, "v{ver} tracked");
            assert_eq!(changes.modified, git_mod, "v{ver} modified");
            assert_eq!(changes.deleted, git_del, "v{ver} deleted");
            assert_eq!(changes.untracked, git_untracked, "v{ver} untracked");
        }

        // Fallback when `.gitattributes` is present.
        std::fs::write(dir.join(".gitattributes"), "* text=auto\n").unwrap();
        assert!(worktree_changes_native(&dir).is_none());
    }
}
