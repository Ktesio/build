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

/// Load every other member's file into the `team` table. Returns how many
/// members were read. Unreadable files are skipped, not fatal.
pub fn load(root: &Path, store: &Store) -> Result<usize> {
    let me = member(store)?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join(DIR))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|e| e == "toml"));
    files.sort();
    store.conn.execute("DELETE FROM team", []).map_err(st)?;
    let mut n = 0;
    for p in files {
        let Ok(f) = std::fs::read_to_string(&p)
            .map_err(|_| ())
            .and_then(|t| toml::from_str::<File>(&t).map_err(|_| ()))
        else {
            continue;
        };
        if f.member == me || f.member.is_empty() {
            continue;
        }
        n += 1;
        for r in f.row {
            store
                .conn
                .execute(
                    "INSERT OR REPLACE INTO team(member, kind, tier, n, first, tokens, usd)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        f.member,
                        r.kind,
                        r.tier,
                        r.n.max(0),
                        r.first.clamp(0, r.n.max(0)),
                        r.tokens,
                        r.usd
                    ],
                )
                .map_err(st)?;
        }
    }
    Ok(n)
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
        assert_eq!(load(&root, &mine).unwrap(), 1);
        let r = route(&cfg, &sig, &mine, "feature").unwrap();
        assert_eq!(r.tier, "fast", "{:?}", r.why);
        // Their own file never counts twice for them.
        assert_eq!(load(&root, &theirs).unwrap(), 0);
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
