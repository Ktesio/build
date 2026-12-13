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
    pub tier: String,
    pub n: i64,
    /// Outcomes that passed on the first try.
    pub first: i64,
    pub tokens: i64,
    pub usd: f64,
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

/// This clone's member id: random, kept in the run state, never personal.
pub fn member(store: &Store) -> Result<String> {
    let cur: Option<String> = store
        .conn
        .query_row("SELECT v FROM meta WHERE k='member'", [], |r| r.get(0))
        .ok();
    if let Some(m) = cur {
        return Ok(m);
    }
    let m = ktesio_model::new_id("mbr");
    store
        .conn
        .execute(
            "INSERT OR IGNORE INTO meta(k, v) VALUES('member', ?1)",
            params![m],
        )
        .map_err(st)?;
    Ok(m)
}

fn own_rows(store: &Store) -> Result<Vec<Row>> {
    let mut q = store
        .conn
        .prepare_cached(
            "SELECT kind, tier, count(*), sum(first_try), sum(tokens), sum(usd)
             FROM outcomes WHERE task LIKE 'tsk-%' GROUP BY kind, tier ORDER BY kind, tier",
        )
        .map_err(st)?;
    let rows = q
        .query_map([], |r| {
            Ok(Row {
                kind: r.get(0)?,
                tier: r.get(1)?,
                n: r.get(2)?,
                first: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                tokens: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                usd: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
            })
        })
        .map_err(st)?;
    rows.collect::<std::result::Result<_, _>>().map_err(st)
}

/// Write this member's outcome counts to `.ktesio/learned/<member>.toml`.
pub fn share(root: &Path, store: &Store) -> Result<ShareOut> {
    let m = member(store)?;
    let rows = own_rows(store)?;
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
        std::fs::create_dir_all(root.join(DIR))?;
        std::fs::write(&path, &text)?;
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
    let me = member(store)?;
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
        for r in f.row {
            let n = r.n.max(0);
            store
                .conn
                .execute(
                    "INSERT OR REPLACE INTO team(member, kind, tier, n, first, tokens, usd)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        f.member,
                        r.kind,
                        r.tier,
                        n,
                        r.first.clamp(0, n),
                        r.tokens.max(0),
                        if r.usd.is_finite() {
                            r.usd.max(0.0)
                        } else {
                            0.0
                        }
                    ],
                )
                .map_err(st)?;
        }
    }
    Ok(out)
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
