//! `git grep` over tracked files, made incremental. The matches of each
//! file are cached under its blob id from the git index, so a file whose
//! stat still matches its index entry is never read again; only changed,
//! racy or new files go to `git grep`. The output is the same as one
//! `git grep -z -n -I -F` over the work tree: tracked files, in index
//! order. Anything the reader doesn't handle (split or sparse index,
//! SHA-256 repos, `GIT_DIR` and friends) runs the full grep instead; on
//! a non-Unix system nothing is cached.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// More files to grep than this: one full grep is cheaper than a long
/// pathspec list.
const PICK_MAX: usize = 256;
const CACHE: &str = ".ktesio/cache/scan";

/// `git grep` that tells "no matches" (exit 1) from a failure.
fn grep(root: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    match out.status.code() {
        Some(0) | Some(1) => Some(String::from_utf8_lossy(&out.stdout).into_owned()),
        _ => None,
    }
}

fn grep_args<'a>(patterns: &[&'a str]) -> Vec<&'a str> {
    let mut a = vec!["grep", "-z", "-n", "-I", "-F"];
    for p in patterns {
        a.push("-e");
        a.push(p);
    }
    a.push("--");
    a
}

/// Matched lines (`path NUL line NUL text`) of tracked files under
/// `root`, leaving out `skip` (paths and everything under them).
pub(crate) fn tracked(root: &Path, patterns: &[&str], skip: &[&str]) -> Option<String> {
    if let Some(out) = cached(root, patterns, skip) {
        return Some(out);
    }
    full(root, patterns, skip)
}

fn full(root: &Path, patterns: &[&str], skip: &[&str]) -> Option<String> {
    let ex: Vec<String> = skip.iter().map(|s| format!(":(exclude){s}")).collect();
    let mut a = grep_args(patterns);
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
}

fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// The index of a repo whose `.git` is at `root`, and the index file's
/// mtime (s, ns). `None` for anything this reader doesn't handle.
fn index(root: &Path) -> Option<(Vec<Entry>, (i64, i64))> {
    if [
        "GIT_DIR",
        "GIT_INDEX_FILE",
        "GIT_WORK_TREE",
        "GIT_OBJECT_DIRECTORY",
    ]
    .iter()
    .any(|v| std::env::var_os(v).is_some())
    {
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
    let b = std::fs::read(&path).ok()?;
    let at = mtime(&std::fs::symlink_metadata(&path).ok()?);
    if b.get(..4)? != b"DIRC" {
        return None;
    }
    let ver = be32(&b, 4)?;
    if !(2..=4).contains(&ver) {
        return None;
    }
    let n = be32(&b, 8)? as usize;
    let mut v = Vec::with_capacity(n);
    let mut i = 12;
    let mut prev = String::new();
    for _ in 0..n {
        let s = |k: usize| be32(&b, i + 4 * k);
        let stat = [s(0)?, s(1)?, s(2)?, s(3)?, s(5)?, s(9)?];
        let mode = s(6)?;
        let id: [u8; 20] = b.get(i + 40..i + 60)?.try_into().ok()?;
        let flags = u16::from_be_bytes(b.get(i + 60..i + 62)?.try_into().ok()?);
        let mut j = i + 62;
        let mut special = flags & 0x8000 != 0 || flags & 0x3000 != 0;
        if flags & 0x4000 != 0 {
            if ver < 3 {
                return None;
            }
            let x = u16::from_be_bytes(b.get(j..j + 2)?.try_into().ok()?);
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
                drop = ((drop + 1) << 7) + (c & 127) as usize;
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
        if mode & 0o170000 == 0o040000 {
            // A sparse index: directories stand for their files.
            return None;
        }
        prev.clone_from(&name);
        v.push(Entry {
            path: name,
            id,
            stat,
            mode,
            special,
        });
    }
    // A split index keeps entries in another file.
    let mut e = i;
    while e + 8 <= b.len().saturating_sub(20) {
        let sig = &b[e..e + 4];
        if sig == b"link" || sig == b"sdir" {
            return None;
        }
        e += 8 + be32(&b, e + 4)? as usize;
    }
    Some((v, at))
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

fn cached(root: &Path, patterns: &[&str], skip: &[&str]) -> Option<String> {
    let (entries, at) = index(root)?;
    let skipped = |p: &str| {
        skip.iter()
            .any(|s| p == *s || p.strip_prefix(s).is_some_and(|r| r.starts_with('/')))
    };
    let fp = fingerprint(patterns);
    let file = root.join(CACHE);
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let old = parse(&text, fp);
    // Per entry: its blob id when the file is clean.
    let mut seen = HashSet::new();
    let mut rows: Vec<(&str, Option<String>)> = Vec::new();
    let mut pick: Vec<&str> = Vec::new();
    for e in &entries {
        if skipped(&e.path) || e.mode & 0o170000 == 0o160000 || !seen.insert(e.path.as_str()) {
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
        let mut a = grep_args(patterns);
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
    if added || keep.len() != old.len() {
        let mut t = format!("ktb-scan {fp:x}\n");
        for (id, lines) in &keep {
            t.push_str(&format!("{id} {}\n", lines.len()));
            for l in *lines {
                t.push_str(l);
                t.push('\n');
            }
        }
        // Best effort: a status that can't write still answers.
        let tmp = file.with_extension(format!("tmp{}", std::process::id()));
        if root.join(".ktesio").is_dir()
            && std::fs::create_dir_all(root.join(".ktesio/cache")).is_ok()
            && std::fs::write(&tmp, t).is_ok()
            && std::fs::rename(&tmp, &file).is_err()
        {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    Some(out)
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
        let sha = repo("sha256", &["--object-format=sha256"]);
        let _rm_sha = Rm(sha.clone());
        assert!(index(&sha).is_none());
        same(&sha, "sha256");
    }
}
