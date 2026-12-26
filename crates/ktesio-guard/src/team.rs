//! Shared outcomes for teams. Each member's routing record is a small file,
//! `.ktesio/learned/<member>.toml`, committed and merged like code: counts
//! per task kind and tier, no task text, no names. Planning reads every
//! other member's file, so a teammate's runs teach this router too.

use std::path::{Path, PathBuf};

use ktesio_model::{Error, Result};
use ktesio_store::Store;
use ktesio_store::rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::st;

pub const DIR: &str = ".ktesio/learned";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub kind: String,
    /// Dominant programming language of the tasks (empty for legacy or non-code rows).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lang: String,
    pub tier: String,
    pub n: i64,
    /// Outcomes that passed on the first try.
    pub first: i64,
    pub tokens: i64,
    pub usd: f64,
}

impl Row {
    /// As a file that anyone may have edited is counted: nothing below
    /// zero, and no more first passes than outcomes.
    fn sane(mut self) -> Row {
        self.n = self.n.max(0);
        self.first = self.first.clamp(0, self.n);
        self.tokens = self.tokens.max(0);
        if !(self.usd.is_finite() && self.usd > 0.0) {
            self.usd = 0.0;
        }
        self
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    member: String,
    #[serde(default)]
    row: Vec<Row>,
}

#[derive(Debug, Default, Serialize)]
pub struct ShareOut {
    pub member: String,
    pub path: String,
    pub rows: usize,
    /// False when the file already held these numbers.
    pub changed: bool,
}

/// Holds the member id in the checkout's git dir, where `git clean -fdx` and
/// a deleted cache leave it. A linked worktree's git dir is its own.
const KEPT: &str = "ktesio-member";
/// The `meta` row with the counts an earlier cache of this checkout shared.
const BEFORE: &str = "member_before";

/// This checkout's member id: random, never personal, kept in the run state
/// and in the git dir. The run state's wins, since its outcomes were shared
/// under it. A new cache takes the id back from the git dir, with the counts
/// in that member's file: they came from a cache that is gone, and the next
/// `share` writes the file again.
pub fn member(root: &Path, store: &Store) -> Result<String> {
    let kept = root
        .ancestors()
        .find_map(ktesio_model::git_dir)
        .filter(|d| d.join("HEAD").is_file())
        .map(|d| d.join(KEPT));
    let was = kept
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| t.trim().to_string())
        .filter(|m| m.starts_with("mbr-") && ktesio_model::well_formed(m));
    let m = match meta(store, "member") {
        Some(m) => m,
        None => {
            let rows = was
                .as_ref()
                .and_then(|m| read_file(&root.join(format!("{DIR}/{m}.toml"))).ok())
                .map(|f| f.row)
                .unwrap_or_default();
            let before = toml::to_string(&File {
                member: String::new(),
                row: rows,
            })
            .map_err(|e| Error::env(e.to_string()))?;
            let m = was.clone().unwrap_or_else(|| ktesio_model::new_id("mbr"));
            // One statement, so another ktb sees both or neither.
            store
                .conn
                .execute(
                    "INSERT OR IGNORE INTO meta(k, v) VALUES('member', ?1), (?2, ?3)",
                    params![m, BEFORE, before],
                )
                .map_err(st)?;
            meta(store, "member").unwrap_or(m)
        }
    };
    if was.as_ref() != Some(&m)
        && let Some(p) = kept
    {
        // A git dir ktb can't write costs only the id's second copy.
        let _ = ktesio_model::write_atomic(&p, format!("{m}\n").as_bytes());
    }
    Ok(m)
}

fn meta(store: &Store, k: &str) -> Option<String> {
    store
        .conn
        .query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0))
        .ok()
}

/// What this checkout shared before its cache was deleted.
fn before(store: &Store) -> Vec<Row> {
    meta(store, BEFORE)
        .and_then(|t| toml::from_str::<File>(&t).ok())
        .map(|f| f.row.into_iter().map(Row::sane).collect())
        .unwrap_or_default()
}

fn own_rows(store: &Store) -> Result<Vec<Row>> {
    let mut q = store
        .conn
        .prepare_cached(
            "SELECT kind, lang, tier, count(*), sum(first_try), sum(tokens), sum(usd)
             FROM outcomes WHERE task LIKE 'tsk-%' GROUP BY kind, lang, tier ORDER BY kind, lang, tier",
        )
        .map_err(st)?;
    let rows = q
        .query_map([], |r| {
            Ok(Row {
                kind: r.get(0)?,
                lang: r.get(1)?,
                tier: r.get(2)?,
                n: r.get(3)?,
                first: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                tokens: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                usd: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
            })
        })
        .map_err(st)?;
    rows.collect::<std::result::Result<_, _>>().map_err(st)
}

/// Write this member's outcome counts to `.ktesio/learned/<member>.toml`.
pub fn share(root: &Path, store: &Store) -> Result<ShareOut> {
    let m = member(root, store)?;
    let mut rows = own_rows(store)?;
    for b in before(store) {
        match rows
            .iter_mut()
            .find(|r| (&r.kind, &r.lang, &r.tier) == (&b.kind, &b.lang, &b.tier))
        {
            Some(r) => {
                r.n += b.n;
                r.first += b.first;
                r.tokens = r.tokens.saturating_add(b.tokens);
                r.usd += b.usd;
            }
            None => rows.push(b),
        }
    }
    rows.sort_by(|a, b| (&a.kind, &a.lang, &a.tier).cmp(&(&b.kind, &b.lang, &b.tier)));
    let rel = format!("{DIR}/{m}.toml");
    let path = root.join(&rel);
    let mut text = String::from(
        "# Ktesio Build routing outcomes from one clone: counts per task kind and tier.\n# Written by `ktb share`; merge like code.\n",
    );
    text.push_str(
        &toml::to_string(&File {
            member: m.clone(),
            row: rows.clone(),
        })
        .map_err(|e| Error::env(e.to_string()))?,
    );
    let changed = std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str());
    if changed {
        ktesio_model::write_in_repo(root, &rel, text.as_bytes())?;
    }
    Ok(ShareOut {
        member: m,
        path: rel,
        rows: rows.len(),
        changed,
    })
}

/// A learned file larger than this is skipped unread: one row per task kind
/// and tier is a few kilobytes.
pub const MAX_BYTES: u64 = 256 * 1024;
/// A row counting more outcomes than this is not one clone's history, and
/// summed with others it could overflow SQLite: its file is skipped.
pub const MAX_N: i64 = 1_000_000;

/// What [`load`] read from the teammates' files.
#[derive(Debug, Default)]
pub struct Loaded {
    /// Members whose files were read.
    pub members: usize,
    /// One line per file left out, naming it and why.
    pub skipped: Vec<String>,
}

/// Read one learned file: a regular file (never a symlink, FIFO or device)
/// of at most [`MAX_BYTES`], whose counts are in range.
fn read_file(p: &Path) -> std::result::Result<File, String> {
    let meta = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() {
        return Err("not a regular file".into());
    }
    let too_big = || format!("larger than {} KiB", MAX_BYTES / 1024);
    if meta.len() > MAX_BYTES {
        return Err(too_big());
    }
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut std::io::Read::take(
            std::fs::File::open(p).map_err(|e| e.to_string())?,
            MAX_BYTES + 1,
        ),
        &mut text,
    )
    .map_err(|e| e.to_string())?;
    if text.len() as u64 > MAX_BYTES {
        return Err(too_big());
    }
    let f = toml::from_str::<File>(&text)
        .map_err(|e| format!("does not parse: {}", shown(e.message())))?;
    if f.row.iter().any(|r| r.n > MAX_N) {
        return Err(format!("a count over {MAX_N}"));
    }
    Ok(f)
}

/// The longest piece of a learned file's text or name a skip line repeats.
const SHOWN: usize = 120;

/// Text from a teammate's file, fit for one reply line: control characters
/// (newlines too) as `?`, at most [`SHOWN`] characters.
fn shown(text: &str) -> String {
    let mut out: String = text
        .chars()
        .take(SHOWN)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect();
    if text.chars().nth(SHOWN).is_some() {
        out.push('…');
    }
    out
}

/// Load every other member's file into the `team` table. A file that is not
/// a regular file, is too large, does not parse or holds a count out of
/// range is skipped and named in [`Loaded::skipped`], never fatal. So is
/// the folder itself when it is a link or not a folder.
pub fn load(root: &Path, store: &Store) -> Result<Loaded> {
    let me = member(root, store)?;
    let mut out = Loaded::default();
    let dir = root.join(DIR);
    let mut files: Vec<PathBuf> = match std::fs::symlink_metadata(&dir) {
        Ok(m) if m.file_type().is_dir() => std::fs::read_dir(&dir)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default(),
        Ok(_) => {
            out.skipped
                .push(format!("team folder {DIR} skipped: not a folder"));
            Vec::new()
        }
        Err(_) => Vec::new(),
    };
    files.retain(|p| p.extension().is_some_and(|e| e == "toml"));
    // This clone's own file is never read back.
    files.retain(|p| p.file_stem().is_none_or(|s| s != me.as_str()));
    files.sort();
    store.conn.execute("DELETE FROM team", []).map_err(st)?;
    for p in files {
        let f = match read_file(&p) {
            Ok(f) => f,
            Err(why) => {
                let rel = p.strip_prefix(root).unwrap_or(&p);
                out.skipped.push(format!(
                    "team file {} skipped: {why}",
                    shown(&rel.to_string_lossy())
                ));
                continue;
            }
        };
        if f.member == me || f.member.is_empty() {
            continue;
        }
        out.members += 1;
        insert(store, &f.member, f.row)?;
    }
    // This checkout's outcomes are read from its run state; those of a cache
    // that is gone only from here.
    insert(store, &me, before(store))?;
    Ok(out)
}

fn insert(store: &Store, member: &str, rows: Vec<Row>) -> Result<()> {
    for r in rows {
        let r = r.sane();
        store
            .conn
            .execute(
                "INSERT OR REPLACE INTO team(member, kind, lang, tier, n, first, tokens, usd)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    member, r.kind, r.lang, r.tier, r.n, r.first, r.tokens, r.usd
                ],
            )
            .map_err(st)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Signals, route};

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn outcome(s: &Store, kind: &str, tier: &str, first: bool) {
        s.conn
            .execute(
                "INSERT INTO outcomes(at, task, kind, tier, pass, first_try, tokens, estimated, ms,
                 retries, slice, sha, planning, usd) VALUES(0, 'tsk-aaaaaa', ?1, ?2, 1, ?3, 1000, 0, 1, 0, '', '', 0, 0.01)",
                params![kind, tier, first],
            )
            .unwrap();
    }

    #[test]
    fn a_teammates_outcomes_teach_this_router() {
        let root = std::env::temp_dir().join(format!("kt-team-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _rm = Rm(root.clone());
        std::fs::create_dir_all(&root).unwrap();
        let cfg = ktesio_model::Config::default();
        // Medium-sized feature work routes to balanced by its signals.
        let sig = Signals {
            files: 4,
            coverage: 1.0,
            history: 0,
            ..Default::default()
        };
        let mine = Store::memory().unwrap();
        assert_eq!(
            route(&cfg, &sig, &mine, "feature").unwrap().tier,
            "balanced"
        );

        // A teammate found that fast passes first try, and shared it.
        let theirs = Store::memory().unwrap();
        for _ in 0..4 {
            outcome(&theirs, "feature", "fast", true);
        }
        let out = share(&root, &theirs).unwrap();
        assert!(out.changed && out.rows == 1, "{out:?}");
        assert!(
            !share(&root, &theirs).unwrap().changed,
            "same numbers, same file"
        );
        assert_eq!(load(&root, &mine).unwrap().members, 1);
        let r = route(&cfg, &sig, &mine, "feature").unwrap();
        assert_eq!(r.tier, "fast", "{:?}", r.why);
        // Their own file never counts twice for them.
        assert_eq!(load(&root, &theirs).unwrap().members, 0);
    }

    /// int-t3qgk5#ac11: what this checkout shared before its cache was
    /// deleted still routes its plans, once.
    #[test]
    fn counts_of_a_deleted_cache_still_route() {
        let root = std::env::temp_dir().join(format!("kt-team-before-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _rm = Rm(root.clone());
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let old = Store::memory().unwrap();
        for _ in 0..4 {
            outcome(&old, "feature", "fast", true);
        }
        let me = share(&root, &old).unwrap().member;

        let new = Store::memory().unwrap();
        for _ in 0..2 {
            assert_eq!(load(&root, &new).unwrap().members, 0);
            let n: i64 = new
                .conn
                .query_row("SELECT sum(n) FROM team WHERE member=?1", [&me], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(n, 4);
        }

        // Edited by hand, the file adds nothing it can't.
        let file = root.join(format!("{DIR}/{me}.toml"));
        let text = std::fs::read_to_string(&file).unwrap();
        let text = text.replace("first = 4", &format!("first = {}", i64::MAX));
        std::fs::write(&file, text).unwrap();
        let last = Store::memory().unwrap();
        outcome(&last, "feature", "fast", true);
        share(&root, &last).unwrap();
        let f = read_file(&file).unwrap();
        assert_eq!((f.row[0].n, f.row[0].first), (5, 5));
    }

    #[test]
    fn only_recent_outcomes_count() {
        let cfg = ktesio_model::Config::default();
        let sig = Signals {
            files: 1,
            coverage: 1.0,
            ..Default::default()
        };
        let s = Store::memory().unwrap();
        // Fast used to fail for refactors, then a better model made it pass.
        for _ in 0..30 {
            outcome(&s, "refactor", "fast", false);
        }
        for _ in 0..crate::route::WINDOW {
            outcome(&s, "refactor", "fast", true);
        }
        for _ in 0..3 {
            outcome(&s, "refactor", "balanced", true);
        }
        let r = route(&cfg, &sig, &s, "refactor").unwrap();
        assert_eq!(r.tier, "fast", "{:?}", r.why);
    }
}
