//! Routing: cheap Rust signals pick the tier; a small model (triage) is
//! asked only near a boundary or for vague tasks, and outcomes teach the
//! router which tier each task kind really needs in this repo.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use ktesio_model::{Config, Result, path_matches};
use ktesio_store::Store;
use serde::Serialize;

use crate::{TaskIn, st};

pub const TIERS: [&str; 3] = ["fast", "balanced", "deep"];

/// Tags that put a floor of `balanced` under a task.
pub const FLOOR_TAGS: &[&str] = &[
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

/// The `why` line of a task that is not sent to triage because task
/// `from`, of the same kind, was: it names that task, and says the tier
/// is not that task's verdict.
pub fn kin_line(kind: &str, from: &str) -> String {
    format!("{NOT_TRIAGED}{from}, also {kind}, was; tier from this task's own signals")
}

/// How [`kin_line`] opens.
pub const NOT_TRIAGED: &str = "not triaged: ";

#[derive(Clone, Debug, Default, Serialize)]
pub struct Signals {
    /// Files the task changes: the ones named, or with `match` the ones in
    /// scope that hold its text. A folder without `match` counts as one.
    pub files: usize,
    pub lines: i64,
    /// Distinct modules outside the touched files that use them.
    pub dependents: i64,
    /// Active contracts covering the touched files.
    pub contracts: usize,
    /// Touched files with a test file nearby, 0..1 (1 when no files are named).
    pub coverage: f64,
    /// Past outcomes of this task kind.
    pub history: i64,
    pub tags: Vec<String>,
    pub words: usize,
    /// Indexed files under the listed paths.
    pub scope: usize,
    /// With `match`: how many files in scope hold its text.
    pub matched: Option<usize>,
    /// Files under listed folders or globs that nothing narrows: how many
    /// of them the task changes is unknown.
    pub loose: usize,
    /// Dominant programming language inferred from touched files (empty when none).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lang: String,
}

/// Infer the dominant programming language of a task from its file paths.
pub fn task_lang(files: &[String]) -> &'static str {
    let mut counts: std::collections::BTreeMap<&'static str, usize> =
        std::collections::BTreeMap::new();
    for f in files {
        let ext = f
            .rsplit('/')
            .next()
            .unwrap_or(f)
            .rsplit_once('.')
            .map_or("", |(_, e)| e);
        let lang = match ext.to_ascii_lowercase().as_str() {
            "rs" => "rust",
            "ts" | "tsx" | "mts" | "cts" => "typescript",
            "js" | "jsx" | "mjs" | "cjs" => "javascript",
            "py" | "pyi" => "python",
            "go" => "go",
            "java" => "java",
            "cs" => "csharp",
            "kt" | "kts" => "kotlin",
            "c" | "h" => "c",
            "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => "cpp",
            "swift" => "swift",
            "rb" => "ruby",
            "php" => "php",
            "dart" => "dart",
            "sql" => "sql",
            "sh" | "bash" | "zsh" => "shell",
            "tf" | "hcl" => "hcl",
            "ex" | "exs" => "elixir",
            "zig" => "zig",
            "proto" => "protobuf",
            "graphql" | "gql" => "graphql",
            _ => continue,
        };
        *counts.entry(lang).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by(|(la, ca), (lb, cb)| ca.cmp(cb).then_with(|| lb.cmp(la)))
        .map_or("", |(l, _)| l)
}

#[derive(Clone, Debug, Default)]
pub struct Route {
    pub tier: String,
    pub effort: Option<String>,
    pub floor: String,
    pub needs_triage: bool,
    pub why: Vec<String>,
    /// The tier came from this kind's outcomes.
    pub learned: bool,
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

/// Whether the folder holding `path` resolves inside the repo. A path a
/// task names comes from records, and a committed `docs -> ~/.ssh` makes
/// `docs/config` a file of the user's.
fn folder_inside(root: &Path, path: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    match (path.parent().and_then(real), real(root)) {
        (Some(d), Some(r)) => d.starts_with(r),
        _ => false,
    }
}

/// The most of a file [`holds`] reads; a larger one holds nothing.
const MAX_HOLDS: u64 = 32 * 1024 * 1024;

/// Whether the file at `path` holds `text`. Unreadable files do not, nor
/// what is no regular file in the repo ([`ktesio_model::repo_file`]).
fn holds(root: &Path, path: &Path, text: &str) -> bool {
    ktesio_model::read_repo_file(root, path, MAX_HOLDS)
        .is_ok_and(|b| String::from_utf8_lossy(&b).contains(text))
}

/// Lines in the working-tree file at `path`, for a named file the index
/// doesn't hold (new, untracked, under `.ktesio/`, not synced yet). A file
/// with a NUL byte in its first block is binary: no lines, and so is what
/// is no regular file in the repo.
fn lines_on_disk(root: &Path, path: &Path) -> i64 {
    use std::io::Read;
    if ktesio_model::repo_file(root, path).is_err() {
        return 0;
    }
    let Ok(mut f) = std::fs::File::open(path) else {
        return 0;
    };
    let mut buf = [0u8; 64 * 1024];
    let (mut lines, mut last, mut first) = (0i64, b'\n', true);
    loop {
        let n = match f.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if first && buf[..n.min(8192)].contains(&0) {
            return 0;
        }
        first = false;
        lines += buf[..n].iter().filter(|c| **c == b'\n').count() as i64;
        last = buf[n - 1];
    }
    lines + i64::from(last != b'\n')
}

/// Calls of [`signals_in`] made inside a transaction, and scans of the
/// `files` table, on this thread: what a test of plan checks.
#[cfg(test)]
pub(crate) mod probe {
    use std::cell::Cell;
    thread_local! {
        pub static IN_TX: Cell<usize> = const { Cell::new(0) };
        pub static CALLS: Cell<usize> = const { Cell::new(0) };
        pub static SCANS: Cell<usize> = const { Cell::new(0) };
    }
    pub fn bump(c: &'static std::thread::LocalKey<Cell<usize>>) {
        c.with(|n| n.set(n.get() + 1));
    }
}

/// An indexed file: id, path and line count.
pub(crate) type IndexedFile = (i64, String, i64);

/// Every file the index holds, read once for all the tasks of a plan.
pub(crate) fn indexed_files(store: &Store) -> Result<Vec<IndexedFile>> {
    #[cfg(test)]
    probe::bump(&probe::SCANS);
    let mut q = store
        .conn
        .prepare_cached("SELECT id, path, lines FROM files")
        .map_err(st)?;
    let rows = q
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(st)?;
    rows.collect::<std::result::Result<_, _>>().map_err(st)
}

pub fn signals(
    root: &Path,
    store: &Store,
    t: &TaskIn,
    kind: &str,
    tags: &BTreeSet<String>,
) -> Result<Signals> {
    signals_in(root, store, &indexed_files(store)?, t, kind, tags)
}

/// [`signals`] over the indexed files `all`, as [`indexed_files`] gives them.
pub(crate) fn signals_in(
    root: &Path,
    store: &Store,
    all: &[IndexedFile],
    t: &TaskIn,
    kind: &str,
    tags: &BTreeSet<String>,
) -> Result<Signals> {
    #[cfg(test)]
    {
        probe::bump(&probe::CALLS);
        if !store.conn.is_autocommit() {
            probe::bump(&probe::IN_TX);
        }
    }
    let mut s = Signals {
        tags: tags.iter().cloned().collect(),
        words: t.goal.split_whitespace().count(),
        coverage: 1.0,
        ..Default::default()
    };
    let pats: BTreeSet<&str> = t
        .files
        .iter()
        .map(|f| f.trim_start_matches("./").trim_end_matches('/'))
        .collect();
    let scope: Vec<&IndexedFile> = all
        .iter()
        .filter(|(_, p, _)| pats.iter().any(|f| path_matches(f, p)))
        .collect();
    s.scope = scope.len();
    // The listed paths are where the task may edit, not what it edits: a
    // folder holds far more than a sweep touches. Count the files that hold
    // the task's `match` text, or without one only the files named exactly.
    let narrowed = !t.matching.is_empty();
    let touched: Vec<&IndexedFile> = scope
        .iter()
        .copied()
        .filter(|(_, p, _)| {
            if narrowed {
                holds(root, &root.join(p), &t.matching)
            } else {
                pats.contains(p.as_str())
            }
        })
        .collect();
    if narrowed {
        s.matched = Some(touched.len());
    }
    // A match that hits nothing sizes nothing: the scope is as unknown as
    // without one.
    if touched.is_empty() || !narrowed {
        s.loose = scope.len() - touched.len();
    }
    // A path that adds no touched file still counts as one: a new file, a
    // file the index does not hold, or a folder nothing narrows.
    let other: Vec<&&str> = pats
        .iter()
        .filter(|f| {
            if narrowed {
                !all.iter().any(|(_, p, _)| path_matches(f, p))
            } else {
                !all.iter().any(|(_, p, _)| p == *f)
            }
        })
        .collect();
    s.files = touched.len() + other.len();
    s.lines = touched.iter().map(|x| x.2).sum();
    // Such a path that is a file in the working tree is sized from disk.
    for f in other {
        let p = root.join(f);
        let inside = !Path::new(f).has_root() && !Path::new(f).is_absolute();
        if inside
            && !f.split('/').any(|c| c == "..")
            && folder_inside(root, &p)
            && p.is_file()
            && (!narrowed || holds(root, &p, &t.matching))
        {
            s.lines += lines_on_disk(root, &p);
        }
    }
    {
        // Modules outside the change that use it, each counted once.
        let ids: HashSet<i64> = touched.iter().map(|x| x.0).collect();
        let mut users: HashSet<i64> = HashSet::new();
        let mut q = store
            .conn
            .prepare_cached("SELECT src FROM edges WHERE dst=?1")
            .map_err(st)?;
        for (id, _, _) in &touched {
            let rows = q.query_map([id], |r| r.get::<_, i64>(0)).map_err(st)?;
            for src in rows {
                let src = src.map_err(st)?;
                if !ids.contains(&src) {
                    users.insert(src);
                }
            }
        }
        s.dependents = users.len() as i64;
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
    let code: Vec<&&IndexedFile> = touched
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
    s.lang = task_lang(&t.files).to_string();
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

/// Exact `(kind, lang)` first-try pass rate per tier when the task targets a
/// known language.
fn history_kind_lang(store: &Store, kind: &str, lang: &str) -> Result<Vec<(String, i64, i64)>> {
    if lang.is_empty() {
        return Ok(Vec::new());
    }
    let mut q = store
        .conn
        .prepare_cached(
            "SELECT tier, sum(n), sum(p) FROM (
               SELECT tier, count(*) AS n, sum(first_try) AS p FROM (
                 SELECT tier, first_try,
                        row_number() OVER (PARTITION BY tier ORDER BY id DESC) AS rn
                 FROM outcomes WHERE kind=?1 AND lang=?2)
               WHERE rn <= ?3 GROUP BY tier
               UNION ALL
               SELECT tier, sum(n), sum(first) FROM team WHERE kind=?1 AND lang=?2 GROUP BY tier)
             GROUP BY tier",
        )
        .map_err(st)?;
    let rows = q
        .query_map(ktesio_store::rusqlite::params![kind, lang, WINDOW], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            ))
        })
        .map_err(st)?;
    rows.collect::<std::result::Result<_, _>>().map_err(st)
}

/// Cross-language / tier team prior used on cold-start task kinds (when no
/// tier has `MIN_SAMPLES` for `kind` yet): aggregates across all task kinds
/// for `lang` (when non-empty), or across all kinds and languages when `lang`
/// is empty.
fn team_prior(store: &Store, lang: &str) -> Result<Vec<(String, i64, i64)>> {
    let sql = if lang.is_empty() {
        "SELECT tier, sum(n), sum(p) FROM (
           SELECT tier, count(*) AS n, sum(first_try) AS p FROM outcomes
             WHERE task LIKE 'tsk-%' GROUP BY tier
           UNION ALL
           SELECT tier, sum(n), sum(first) FROM team GROUP BY tier)
         GROUP BY tier"
    } else {
        "SELECT tier, sum(n), sum(p) FROM (
           SELECT tier, count(*) AS n, sum(first_try) AS p FROM outcomes
             WHERE task LIKE 'tsk-%' AND lang=?1 GROUP BY tier
           UNION ALL
           SELECT tier, sum(n), sum(first) FROM team WHERE lang=?1 GROUP BY tier)
         GROUP BY tier"
    };
    let mut q = store.conn.prepare_cached(sql).map_err(st)?;
    let rows = if lang.is_empty() {
        q.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            ))
        })
        .map_err(st)?
        .collect::<std::result::Result<_, _>>()
        .map_err(st)?
    } else {
        q.query_map([lang], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            ))
        })
        .map_err(st)?
        .collect::<std::result::Result<_, _>>()
        .map_err(st)?
    };
    Ok(rows)
}

/// A docs task (docs or comments only) is large from this many files.
pub const INERT_LARGE: usize = 30;
/// Lines from which the touched files' length alone makes a task medium.
/// Length is the files', not the change's: it never makes a task large.
pub const LONG_LINES: i64 = 3000;
/// Kinds that may change what other modules use, so their users count.
pub const INTERFACE_KINDS: &[&str] = &["refactor", "rename", "migration"];
/// Tags that mark a task's files as an interface others use.
pub const INTERFACE_TAGS: &[&str] = &["public-api", "schema"];

fn n_files(n: usize) -> String {
    if n == 1 {
        "1 file".into()
    } else {
        format!("{n} files")
    }
}

/// Learned floor: below this many samples a tier's record does not count.
pub const MIN_SAMPLES: i64 = 3;
/// First-try pass rate that counts as reliable.
pub const RELIABLE: f64 = 0.8;

pub fn route(cfg: &Config, s: &Signals, store: &Store, kind: &str) -> Result<Route> {
    let _ = cfg;
    let mut why = Vec::new();
    let mut score: i32 = 0;
    // Comments and docs change nothing a dependent, a contract or a test
    // can see: only their size counts, and that by files, not code lines.
    let inert = kind == "docs";
    // Size is how many files the task changes. The plan can't know how much
    // of each it changes, and a file's whole length measures the file, not
    // the change: long files alone make a task medium, never large.
    let (large, medium) = if inert {
        (s.files >= INERT_LARGE, s.files >= 6)
    } else {
        (s.files >= 6, s.files >= 3 || s.lines >= LONG_LINES)
    };
    if large {
        score += 2;
        why.push(match s.lines {
            0 => format!("large: {}", n_files(s.files)),
            n => format!("large: {}, {n} lines", n_files(s.files)),
        });
    } else if medium {
        score += 1;
        why.push(if s.files >= 3 || inert {
            format!("medium: {}", n_files(s.files))
        } else {
            format!("medium: {}, {} lines", n_files(s.files), s.lines)
        });
    }
    if let Some(n) = s.matched.filter(|n| *n > 0 || s.scope == 0) {
        why.push(format!(
            "sized by match: {n} of {} files in scope hold it",
            s.scope
        ));
    } else if s.matched.is_some() {
        why.push(format!(
            "match is in none of the {} files in scope: not sized",
            s.scope
        ));
    } else if s.loose > 0 {
        why.push(format!(
            "{} files in the listed folders are not sized: name the files or give `match`",
            s.loose
        ));
    }
    // Users of the touched files break only when what they use changes: a
    // refactor, rename or migration, or files tagged as an interface.
    let reach = INTERFACE_KINDS.contains(&kind)
        || s.tags.iter().any(|t| INTERFACE_TAGS.contains(&t.as_str()));
    if inert {
        // No blast radius, contract or coverage score.
    } else if !reach {
        if s.dependents >= 4 {
            why.push(format!(
                "{} dependent modules, not scored for a {kind} task",
                s.dependents
            ));
        }
    } else if s.dependents >= 12 {
        score += 2;
        why.push(format!(
            "wide blast radius: {} dependent modules",
            s.dependents
        ));
    } else if s.dependents >= 4 {
        score += 1;
        why.push(format!("{} dependent modules", s.dependents));
    }
    if s.contracts > 0 && !inert {
        score += 1;
        why.push(format!("touches {} contract(s)", s.contracts));
    }
    if s.coverage < 0.5 && !inert && kind != "test" {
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
    // Outcomes are this checkout's and teammates' shared counts: commits
    // made without them teach the router nothing.
    if s.history == 0 {
        why.push(format!("no {kind} outcomes recorded yet"));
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
    // Outcomes beat heuristics: hierarchical lookup:
    // 1. Exact (kind, lang) when enough samples exist.
    // 2. Cross-language (kind, *) history.
    // 3. Cross-language/tier team prior (*, lang) -> (*, *) to prevent cold-start retries.
    let lang_hist = history_kind_lang(store, kind, &s.lang)?;
    let hist = if lang_hist.iter().any(|h| h.1 >= MIN_SAMPLES) {
        lang_hist
    } else {
        history(store, kind)?
    };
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
    } else if cfg.team.auto_share && !hist.iter().any(|h| h.1 >= MIN_SAMPLES) {
        // Cold-start team prior: check same-language tier rates first, then repo-wide tier rates.
        let (prior, label) = {
            let p_lang = if s.lang.is_empty() {
                Vec::new()
            } else {
                team_prior(store, &s.lang)?
            };
            if p_lang.iter().any(|h| h.1 >= MIN_SAMPLES) {
                (p_lang, s.lang.as_str())
            } else {
                (team_prior(store, "")?, "all")
            }
        };
        let failing_here = prior
            .iter()
            .find(|h| h.0 == tier && h.1 >= MIN_SAMPLES && (h.2 as f64 / h.1 as f64) < 0.5);
        if failing_here.is_some() {
            if let Some(best) = TIERS.iter().copied().skip(rank(&tier) + 1).find(|t| {
                prior
                    .iter()
                    .find(|h| h.0 == *t)
                    .is_some_and(|h| h.1 >= MIN_SAMPLES && h.2 as f64 / h.1 as f64 >= RELIABLE)
            }) {
                why.push(format!(
                    "team prior ({label}): {tier} often fails, {best} passes first try"
                ));
                tier = best.to_string();
                learned = true;
            } else if let Some(up) = tier_up(&tier) {
                why.push(format!("team prior ({label}): {tier} often fails"));
                tier = up.to_string();
                learned = true;
            }
        }
    }
    if rank(&tier) < rank(floor) {
        tier = floor.to_string();
    }
    // Just past a tier boundary, vague or of unknown size, with nothing learned
    // or cached: ask triage.
    let boundary = matches!(score, 1 | 4);
    let vague = (s.words < 5 && s.files == 0) || s.loose > 0;
    // A task of this kind triaged before spares this one the call, but its
    // verdict was for that task: the tier stays this task's own (#267).
    let cached: Option<String> = if learned || !(boundary || vague) {
        None
    } else {
        store
            .conn
            .query_row(
                "SELECT task FROM triaged WHERE kind=?1 ORDER BY at DESC, task LIMIT 1",
                [kind],
                |r| r.get(0),
            )
            .ok()
    };
    if let Some(t) = &cached {
        why.push(kin_line(kind, t));
    }
    let needs_triage = !learned && cached.is_none() && (boundary || vague);
    Ok(Route {
        tier,
        effort: None,
        floor: floor.into(),
        needs_triage,
        why,
        learned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-1f33gv#ac1: plan's sizing reads a file in the repo, and a link
    /// to one there, but not a link to a file elsewhere or to a device.
    #[cfg(unix)]
    #[test]
    fn sizing_reads_only_regular_files_in_the_repo() {
        let dir = std::env::temp_dir().join(format!("ktesio-route-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _rm = Rm(dir.clone());
        let (root, out) = (dir.join("repo"), dir.join("outside"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(root.join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        std::fs::write(out.join("secret.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        let link = |name: &str, to: &Path| std::os::unix::fs::symlink(to, root.join(name)).unwrap();
        link("in.rs", Path::new("a.rs"));
        link("out.rs", &out.join("secret.rs"));
        link("zero.rs", Path::new("/dev/zero"));
        for f in ["a.rs", "in.rs"] {
            assert!(holds(&root, &root.join(f), "fn b"), "{f}");
            assert_eq!(lines_on_disk(&root, &root.join(f)), 2, "{f}");
        }
        for f in ["out.rs", "zero.rs"] {
            assert!(!holds(&root, &root.join(f), "fn b"), "{f}");
            assert_eq!(lines_on_disk(&root, &root.join(f)), 0, "{f}");
        }
        // A named path under a folder linked out of the repo.
        link("docs", &out);
        assert!(!folder_inside(&root, &root.join("docs/secret.rs")));
        assert!(folder_inside(&root, &root.join("a.rs")));
    }

    fn file(s: &Store, id: i64, path: &str, lines: i64) {
        s.conn
            .execute(
                "INSERT INTO files(id, path, hash, size, mtime, lang, lines, doc, tokens)
                 VALUES(?1, ?2, 0, 0, 0, 'rust', ?3, '', x'')",
                ktesio_store::rusqlite::params![id, path, lines],
            )
            .unwrap();
    }

    fn uses(s: &Store, src: i64, dst: i64) {
        s.conn
            .execute(
                "INSERT INTO edges(src, dst, w) VALUES(?1, ?2, 1)",
                [src, dst],
            )
            .unwrap();
    }

    fn task(files: &[&str], matching: &str) -> TaskIn {
        TaskIn {
            goal: "Rewrite the citations in comments to the new form".into(),
            files: files.iter().map(|f| f.to_string()).collect(),
            matching: matching.into(),
            ..Default::default()
        }
    }

    /// int-rjk94g#ac3, int-rjk94g#ac4: a folder is sized by the files that
    /// hold the match text, and their users are counted once, from outside.
    #[test]
    fn size_is_what_the_task_touches() {
        let root = std::env::temp_dir().join(format!("kt-route-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _rm = Rm(root.clone());
        std::fs::create_dir_all(root.join("src/pay")).unwrap();
        let s = Store::memory().unwrap();
        for (id, path, text) in [
            (1, "src/pay/a.rs", "// see int-aaaaaa (HACR-6.7)\n"),
            (2, "src/pay/b.rs", "// see HACR-2.1\n"),
            (3, "src/pay/c.rs", "fn c() {}\n"),
            (4, "src/pay/d.rs", "fn d() {}\n"),
            (5, "src/main.rs", "fn main() {}\n"),
        ] {
            std::fs::write(root.join(path), text).unwrap();
            file(&s, id, path, 400);
        }
        // main uses a and b; b uses a; c uses a.
        for (src, dst) in [(5, 1), (5, 2), (2, 1), (3, 1)] {
            uses(&s, src, dst);
        }
        let none = BTreeSet::new();

        let m = signals(&root, &s, &task(&["src/pay/"], "HACR-"), "docs", &none).unwrap();
        assert_eq!((m.files, m.lines, m.scope), (2, 800, 4), "{m:?}");
        assert_eq!(m.matched, Some(2));
        assert_eq!(m.loose, 0);
        // main and c, not the four edges and not b, which is in the change.
        assert_eq!(m.dependents, 2, "{m:?}");

        // Without match the folder is a scope of unknown size: one file.
        let f = signals(&root, &s, &task(&["src/pay"], ""), "fix", &none).unwrap();
        assert_eq!(
            (f.files, f.lines, f.dependents, f.loose),
            (1, 0, 0, 4),
            "{f:?}"
        );
        let cfg = Config::default();
        let r = route(&cfg, &f, &s, "fix").unwrap();
        assert!(r.needs_triage, "{:?}", r.why);
        assert!(r.why.iter().any(|w| w.contains("not sized")), "{:?}", r.why);

        // Files named exactly are counted as before, new ones as one each.
        let e = signals(
            &root,
            &s,
            &task(&["./src/pay/a.rs", "src/pay/new.rs"], ""),
            "fix",
            &none,
        )
        .unwrap();
        assert_eq!(
            (e.files, e.lines, e.dependents, e.loose),
            (2, 400, 3, 0),
            "{e:?}"
        );

        // A match that hits nothing sizes nothing, and a path given twice
        // counts once.
        let z = signals(
            &root,
            &s,
            &task(&["src/pay", "src/pay/"], "hacr-"),
            "docs",
            &none,
        )
        .unwrap();
        assert_eq!((z.files, z.matched, z.loose), (0, Some(0), 4), "{z:?}");
        let r = route(&cfg, &z, &s, "docs").unwrap();
        assert!(r.needs_triage, "{:?}", r.why);
        assert!(
            r.why.iter().any(|w| w.contains("none of the 4 files")),
            "{:?}",
            r.why
        );
        let d = signals(
            &root,
            &s,
            &task(&["src/pay", "./src/pay/", "x.rs", "x.rs"], ""),
            "fix",
            &none,
        )
        .unwrap();
        assert_eq!(d.files, 2, "{d:?}");
    }

    /// int-4rf5s5#ac1, int-4rf5s5#ac2: users score for the kinds and tags
    /// that may change what they use, and only file count makes a task large.
    #[test]
    fn users_score_for_interface_changes() {
        let cfg = Config::default();
        let s = Store::memory().unwrap();
        let sig = |dependents: i64, tags: &[&str]| Signals {
            files: 1,
            dependents,
            coverage: 1.0,
            history: 1,
            words: 9,
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..Default::default()
        };
        for kind in ["rename", "migration"] {
            let r = route(&cfg, &sig(12, &[]), &s, kind).unwrap();
            assert!(
                r.why.iter().any(|w| w.contains("wide blast radius")),
                "{kind}: {:?}",
                r.why
            );
        }
        let r = route(&cfg, &sig(5, &["schema"]), &s, "feature").unwrap();
        assert!(
            r.why.contains(&"5 dependent modules".to_string()),
            "{:?}",
            r.why
        );
        let r = route(&cfg, &sig(4, &[]), &s, "fix").unwrap();
        assert_eq!(r.tier, "fast", "{:?}", r.why);
        assert!(
            r.why
                .contains(&"4 dependent modules, not scored for a fix task".to_string()),
            "{:?}",
            r.why
        );
        let r = route(&cfg, &sig(3, &[]), &s, "fix").unwrap();
        assert!(
            !r.why.iter().any(|w| w.contains("dependent")),
            "{:?}",
            r.why
        );
        let six = Signals {
            files: 6,
            lines: 40,
            ..sig(0, &[])
        };
        let r = route(&cfg, &six, &s, "fix").unwrap();
        assert!(
            r.why.contains(&"large: 6 files, 40 lines".to_string()),
            "{:?}",
            r.why
        );
        let long = Signals {
            lines: 90_000,
            ..sig(0, &[])
        };
        let r = route(&cfg, &long, &s, "fix").unwrap();
        assert!(
            r.why.contains(&"medium: 1 file, 90000 lines".to_string()),
            "{:?}",
            r.why
        );
    }

    /// int-rjk94g#ac4: comments and docs can't break a dependent, a
    /// contract or a test, so only their size counts.
    #[test]
    fn docs_changes_score_no_blast_radius() {
        let cfg = Config::default();
        let s = Store::memory().unwrap();
        let sig = Signals {
            files: 113,
            lines: 60_000,
            dependents: 800,
            contracts: 2,
            coverage: 0.0,
            matched: Some(113),
            scope: 574,
            words: 9,
            ..Default::default()
        };
        let code = route(&cfg, &sig, &s, "refactor").unwrap();
        assert_eq!(code.tier, "deep", "{:?}", code.why);
        let docs = route(&cfg, &sig, &s, "docs").unwrap();
        assert_eq!(docs.tier, "balanced", "{:?}", docs.why);
        assert!(
            !docs
                .why
                .iter()
                .any(|w| w.contains("dependent") || w.contains("contract") || w.contains("thin")),
            "{:?}",
            docs.why
        );
        assert!(
            docs.why
                .contains(&"sized by match: 113 of 574 files in scope hold it".to_string()),
            "{:?}",
            docs.why
        );
        // A handful of docs files is small work.
        let few = Signals {
            files: 8,
            coverage: 1.0,
            words: 9,
            ..Default::default()
        };
        assert_eq!(route(&cfg, &few, &s, "docs").unwrap().tier, "fast");
    }
}
