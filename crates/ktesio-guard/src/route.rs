//! Routing: cheap Rust signals pick the tier; a small model (triage) is
//! asked only near a boundary or for vague tasks, and outcomes teach the
//! router which tier each task kind really needs in this repo.

use std::collections::BTreeSet;

use ktesio_model::{Config, Result, path_matches};
use ktesio_store::Store;
use serde::Serialize;

use crate::{TaskIn, st};

pub const TIERS: [&str; 3] = ["fast", "balanced", "deep"];

/// Tags that put a floor of `balanced` under a task.
const FLOOR_TAGS: &[&str] = &[
    "security",
    "auth",
    "money",
    "payment",
    "migration",
    "public-api",
    "schema",
    "data",
];

pub fn rank(t: &str) -> usize {
    TIERS.iter().position(|x| *x == t).unwrap_or(1)
}

pub fn tier_up(t: &str) -> Option<&'static str> {
    TIERS.get(rank(t) + 1).copied()
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Signals {
    pub files: usize,
    pub lines: i64,
    /// Modules that use the touched files.
    pub dependents: i64,
    /// Active contracts covering the touched files.
    pub contracts: usize,
    /// Touched files with a test file nearby, 0..1 (1 when no files are named).
    pub coverage: f64,
    /// Past outcomes of this task kind.
    pub history: i64,
    pub tags: Vec<String>,
    pub words: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Route {
    pub tier: String,
    pub effort: Option<String>,
    pub floor: String,
    pub needs_triage: bool,
    pub why: Vec<String>,
}

fn is_test_path(p: &str) -> bool {
    let l = p.to_ascii_lowercase();
    l.contains("/tests/")
        || l.starts_with("tests/")
        || l.contains("/test/")
        || l.contains("_test.")
        || l.contains(".test.")
        || l.contains(".spec.")
        || l.rsplit('/').next().is_some_and(|n| n.starts_with("test_"))
}

fn stem(p: &str) -> &str {
    let n = p.rsplit('/').next().unwrap_or(p);
    n.split('.').next().unwrap_or(n)
}

pub fn signals(store: &Store, t: &TaskIn, kind: &str, tags: &BTreeSet<String>) -> Result<Signals> {
    let mut s = Signals {
        tags: tags.iter().cloned().collect(),
        words: t.goal.split_whitespace().count(),
        coverage: 1.0,
        ..Default::default()
    };
    let all: Vec<(i64, String, i64)> = {
        let mut q = store
            .conn
            .prepare_cached("SELECT id, path, lines FROM files")
            .map_err(st)?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(st)?;
        rows.collect::<std::result::Result<_, _>>().map_err(st)?
    };
    let touched: Vec<&(i64, String, i64)> = all
        .iter()
        .filter(|(_, p, _)| {
            t.files
                .iter()
                .any(|f| path_matches(f.trim_start_matches("./"), p))
        })
        .collect();
    s.files = touched.len().max(t.files.len());
    s.lines = touched.iter().map(|x| x.2).sum();
    {
        let mut q = store
            .conn
            .prepare_cached("SELECT count(*) FROM edges WHERE dst=?1")
            .map_err(st)?;
        for (id, _, _) in &touched {
            s.dependents += q.query_row([id], |r| r.get::<_, i64>(0)).map_err(st)?;
        }
    }
    {
        let mut q = store
            .conn
            .prepare_cached("SELECT paths FROM recs WHERE kind='contract' AND active=1")
            .map_err(st)?;
        let rows: Vec<String> = q
            .query_map([], |r| r.get(0))
            .map_err(st)?
            .collect::<std::result::Result<_, _>>()
            .map_err(st)?;
        for p in rows {
            let pats: Vec<String> = serde_json::from_str(&p).unwrap_or_default();
            if touched
                .iter()
                .any(|(_, f, _)| pats.iter().any(|pt| path_matches(pt, f)))
            {
                s.contracts += 1;
            }
        }
    }
    let code: Vec<&&(i64, String, i64)> = touched
        .iter()
        .filter(|(_, p, _)| !is_test_path(p))
        .collect();
    if !code.is_empty() {
        let tests: Vec<&str> = all
            .iter()
            .map(|x| x.1.as_str())
            .filter(|p| is_test_path(p))
            .collect();
        let covered = code
            .iter()
            .filter(|(_, p, _)| {
                let st = stem(p);
                tests.iter().any(|tp| tp.contains(st))
            })
            .count();
        // Rust keeps unit tests inside the file; count those as covered.
        s.coverage = covered.max(code.iter().filter(|(_, p, _)| p.ends_with(".rs")).count()) as f64
            / code.len() as f64;
    }
    s.history = store
        .conn
        .query_row(
            "SELECT (SELECT count(*) FROM outcomes WHERE kind=?1)
                  + (SELECT coalesce(sum(n), 0) FROM team WHERE kind=?1)",
            [kind],
            |r| r.get(0),
        )
        .map_err(st)?;
    Ok(s)
}

/// Outcomes per tier that count: the most recent ones, so routing follows
/// model changes instead of averaging over all time.
pub const WINDOW: i64 = 20;

/// First-try pass rate per tier for a task kind: (tier, n, passes). This
/// clone's last [`WINDOW`] outcomes per tier, plus teammates' shared counts.
fn history(store: &Store, kind: &str) -> Result<Vec<(String, i64, i64)>> {
    let mut q = store
        .conn
        .prepare_cached(
            "SELECT tier, sum(n), sum(p) FROM (
               SELECT tier, count(*) AS n, sum(first_try) AS p FROM (
                 SELECT tier, first_try,
                        row_number() OVER (PARTITION BY tier ORDER BY id DESC) AS rn
                 FROM outcomes WHERE kind=?1)
               WHERE rn <= ?2 GROUP BY tier
               UNION ALL
               SELECT tier, sum(n), sum(first) FROM team WHERE kind=?1 GROUP BY tier)
             GROUP BY tier",
        )
        .map_err(st)?;
    let rows = q
        .query_map(ktesio_store::rusqlite::params![kind, WINDOW], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            ))
        })
        .map_err(st)?;
    rows.collect::<std::result::Result<_, _>>().map_err(st)
}

/// Learned floor: below this many samples a tier's record does not count.
pub const MIN_SAMPLES: i64 = 3;
/// First-try pass rate that counts as reliable.
pub const RELIABLE: f64 = 0.8;

pub fn route(cfg: &Config, s: &Signals, store: &Store, kind: &str) -> Result<Route> {
    let _ = cfg;
    let mut why = Vec::new();
    let mut score: i32 = 0;
    if s.files >= 6 || s.lines >= 3000 {
        score += 2;
        why.push(format!("large: {} files, {} lines", s.files, s.lines));
    } else if s.files >= 3 || s.lines >= 1200 {
        score += 1;
        why.push(format!("medium: {} files", s.files));
    }
    if s.dependents >= 12 {
        score += 2;
        why.push(format!(
            "wide blast radius: {} dependent modules",
            s.dependents
        ));
    } else if s.dependents >= 4 {
        score += 1;
        why.push(format!("{} dependent modules", s.dependents));
    }
    if s.contracts > 0 {
        score += 1;
        why.push(format!("touches {} contract(s)", s.contracts));
    }
    if s.coverage < 0.5 && !matches!(kind, "test" | "docs") {
        score += 1;
        why.push("thin test safety net".into());
    }
    match kind {
        "rename" | "docs" | "test" | "chore" => {
            score -= 1;
            why.push(format!("{kind} task"));
        }
        "migration" => {
            score += 2;
            why.push("migration".into());
        }
        "refactor" if s.files >= 3 => score += 1,
        _ => {}
    }
    if s.history == 0 {
        why.push("new task kind here".into());
    }
    let mut tier = match score {
        i32::MIN..=0 => "fast",
        1..=3 => "balanced",
        _ => "deep",
    }
    .to_string();
    let floor = if s.tags.iter().any(|t| FLOOR_TAGS.contains(&t.as_str())) {
        why.push(format!("risk tags {} raise the floor", s.tags.join(",")));
        "balanced"
    } else {
        "fast"
    };
    // Outcomes beat heuristics: the cheapest tier this kind reliably passes.
    let hist = history(store, kind)?;
    let reliable: Vec<&str> = TIERS
        .iter()
        .copied()
        .filter(|t| {
            hist.iter()
                .find(|h| h.0 == *t)
                .is_some_and(|h| h.1 >= MIN_SAMPLES && h.2 as f64 / h.1 as f64 >= RELIABLE)
        })
        .collect();
    let mut learned = false;
    if let Some(best) = reliable.first() {
        if rank(best) < rank(&tier)
            || hist
                .iter()
                .any(|h| h.0 == tier && h.1 >= MIN_SAMPLES && (h.2 as f64 / h.1 as f64) < RELIABLE)
        {
            why.push(format!("learned: {kind} passes first try at {best}"));
            tier = best.to_string();
        }
        learned = true;
        // Probe one tier down about 1 in 10 times to see if it is enough.
        let n: i64 = hist.iter().map(|h| h.1).sum();
        if n % 10 == 9 && rank(&tier) > rank(floor) {
            tier = TIERS[rank(&tier) - 1].to_string();
            why.push("probing one tier down".into());
        }
    } else if let Some(h) = hist
        .iter()
        .find(|h| h.0 == tier && h.1 >= MIN_SAMPLES && (h.2 as f64 / h.1 as f64) < 0.5)
    {
        if let Some(up) = tier_up(&h.0) {
            why.push(format!("learned: {kind} often fails at {}", h.0));
            tier = up.to_string();
        }
        learned = true;
    }
    // A cached triage verdict for this kind settles boundary cases for free.
    let cached: Option<(String, String)> = if learned {
        None
    } else {
        store
            .conn
            .query_row(
                "SELECT tier, effort FROM triage WHERE kind=?1",
                [kind],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()
    };
    let mut effort = None;
    if let Some((t, e)) = &cached {
        if TIERS.contains(&t.as_str()) {
            tier = t.clone();
            why.push(format!("cached triage verdict for {kind}"));
            if !e.is_empty() {
                effort = Some(e.clone());
            }
        }
    }
    if rank(&tier) < rank(floor) {
        tier = floor.to_string();
    }
    // Just past a tier boundary, or vague, with nothing learned or cached: ask triage.
    let boundary = matches!(score, 1 | 4);
    let vague = s.words < 5 && s.files == 0;
    let needs_triage = !learned && cached.is_none() && (boundary || vague);
    Ok(Route {
        tier,
        effort,
        floor: floor.into(),
        needs_triage,
        why,
    })
}
