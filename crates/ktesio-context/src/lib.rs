//! Context packs: the one slice of the project graph a task needs, built in
//! milliseconds instead of an agent reading whole documents.
//!
//! 1. Seeds: the task's intent (or planned task), the files and symbols it
//!    names.
//! 2. Graph walk: records whose paths cover the seeds, linked records, and
//!    the modules that use or are used by the seeds. The budget limits depth.
//! 3. Hybrid search (FTS5 + vectors, fused by reciprocal rank) for anything
//!    the walk missed.
//! 4. Cut to the tier's token budget, signatures over bodies, summaries
//!    over full records.
//! 5. Stable content first (repo-wide rules and decisions), task content
//!    last, so the host's prompt cache reuses the prefix across tasks.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use ktesio_embed::{Model, Vector};
use ktesio_guard::Task;
use ktesio_model::{
    Config, Error, Kind, Repo, Result, ac_bare, ac_id, est_tokens, path_matches, valid_id,
};
use ktesio_store::rusqlite::params;
use ktesio_store::{Store, fts_query};
use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::xxh3_64;

#[cfg(test)]
mod trace;

const RECORD_VECTORS: &str = "SELECT rid, eh FROM recs WHERE active=1 AND eh IS NOT NULL";
const RECORD_BAND: f32 = 0.12;
const VECTOR_MIN: f32 = 0.25;
const RRF_K: f64 = 60.0;
/// bm25 weights of `rec_fts`'s columns: a word in a record's title, id or
/// subject counts eight times one in its body. A title names what the record
/// is about; a body also names everything it touches.
const REC_BM25: &str = "bm25(rec_fts, 8.0, 1.0)";
/// Question words: a record search drops them, since every question has one
/// and a title holding "how" says nothing about the topic.
const QUESTION: &[&str] = &["how", "what", "why", "who", "which", "where", "does"];
const MAX_SEED_FILES: usize = 24;
/// Symbol lines listed per file before the rest are only named.
const FILE_SYMS: usize = 40;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PackArgs {
    /// A record id (usually an intent), a planned task id (`tsk-`) or free
    /// task text.
    #[serde(default)]
    pub task: String,
    /// Files (paths, prefixes or globs) the task touches.
    #[serde(default)]
    pub files: Vec<String>,
    /// Records the task names.
    #[serde(default)]
    pub ids: Vec<String>,
    /// fast | balanced | deep (default balanced).
    #[serde(default)]
    pub tier: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PackOut {
    pub pack: String,
    /// Records included, in order.
    pub ids: Vec<String>,
    /// Files included.
    pub files: Vec<String>,
    pub tokens: usize,
    /// Token counts are estimates (bytes / 3.5).
    pub estimated: bool,
    pub budget: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub cached: bool,
    /// Git did not list the files, so this comes from the index as last
    /// synced; with git's words.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub warning: Option<String>,
    /// Why this comes from the index as last synced: the cache can't be
    /// written.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub stale: Option<String>,
    pub ms: u64,
}

fn budget(cfg: &Config, tier: Option<&str>) -> Result<usize> {
    let b = &cfg.budgets;
    Ok(match tier.unwrap_or("balanced") {
        "fast" => b.fast,
        "balanced" => b.balanced,
        "deep" => b.deep,
        t => {
            return Err(Error::usage(format!(
                "tier {t:?}: use fast, balanced or deep"
            )));
        }
    } as usize)
}

#[derive(Clone, Debug)]
struct Rec {
    id: String,
    kind: String,
    title: String,
    body: String,
    paths: Vec<String>,
    links: Vec<String>,
}

fn load_recs(store: &Store) -> Result<Vec<(i64, Rec)>> {
    let mut st = store
        .conn
        .prepare_cached("SELECT rid, id, kind, title, body, paths, links FROM recs WHERE active=1")
        .map_err(st_err)?;
    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                Rec {
                    id: r.get(1)?,
                    kind: r.get(2)?,
                    title: r.get(3)?,
                    body: r.get(4)?,
                    paths: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
                    links: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                },
            ))
        })
        .map_err(st_err)?;
    rows.collect::<std::result::Result<_, _>>().map_err(st_err)
}

fn st_err(e: ktesio_store::rusqlite::Error) -> Error {
    Error::env(ktesio_store::sql_error("index", &e))
}

/// Reciprocal-rank fusion of ranked id lists.
fn rrf(lists: &[Vec<i64>]) -> Vec<(i64, f64)> {
    let mut s: HashMap<i64, f64> = HashMap::new();
    for l in lists {
        for (i, id) in l.iter().enumerate() {
            *s.entry(*id).or_default() += 1.0 / (RRF_K + i as f64 + 1.0);
        }
    }
    let mut v: Vec<(i64, f64)> = s.into_iter().collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

fn fts(store: &Store, table: &str, q: &str, k: usize) -> Result<Vec<i64>> {
    let sql =
        format!("SELECT rowid FROM {table} WHERE {table} MATCH ?1 ORDER BY bm25({table}) LIMIT ?2");
    let mut st = store.conn.prepare_cached(&sql).map_err(st_err)?;
    let rows = st
        .query_map(params![q, k as i64], |r| r.get(0))
        .map_err(st_err)?;
    rows.collect::<std::result::Result<_, _>>().map_err(st_err)
}

/// Text hits over all records, best first, with whether each is active. A
/// superseded record keeps its place in the text ranking, so the order of
/// the others stays what it was, but it is never an answer. Ranking only
/// live records here gained nothing in bench-recall (dec-10nevf).
fn fts_records(store: &Store, q: &str, k: usize) -> Result<Vec<(i64, bool)>> {
    let sql = format!(
        "SELECT rec_fts.rowid, recs.active FROM rec_fts JOIN recs ON recs.rid = rec_fts.rowid
         WHERE rec_fts MATCH ?1 ORDER BY {REC_BM25} LIMIT ?2"
    );
    let mut st = store.conn.prepare_cached(&sql).map_err(st_err)?;
    let rows = st
        .query_map(params![q, k as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(st_err)?;
    rows.collect::<std::result::Result<_, _>>().map_err(st_err)
}

// Vectors scored on this thread, for the test that holds the count.
#[cfg(test)]
thread_local! {
    static SCORED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Deterministic ranking order: higher score first, then smaller id first.
fn cmp_hit(a: &(f32, i64), b: &(f32, i64)) -> std::cmp::Ordering {
    b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1))
}

struct TopK {
    k: usize,
    band: f32,
    best: Vec<(f32, i64)>,
}

impl TopK {
    fn new(k: usize, band: f32) -> Self {
        Self {
            k,
            band,
            best: Vec::with_capacity(k + 1),
        }
    }

    /// Push `ids` (in ascending id order) sharing score `s`.
    fn push(&mut self, s: f32, ids: &[i64]) {
        if self.k == 0 || !s.is_finite() || s <= VECTOR_MIN {
            return;
        }
        for &id in ids {
            let cand = (s, id);
            if self.best.len() < self.k || cmp_hit(&cand, &self.best[self.best.len() - 1]).is_lt() {
                let pos = self.best.partition_point(|cur| cmp_hit(cur, &cand).is_lt());
                self.best.insert(pos, cand);
                self.best.truncate(self.k);
            } else {
                // `ids` are sorted ascending, so no later id at score `s` can beat `best[k-1]`.
                break;
            }
        }
    }

    fn finish(self) -> Vec<i64> {
        let top = self.best.first().map_or(0.0, |b| b.0);
        self.best
            .into_iter()
            .filter(|(s, _)| *s > VECTOR_MIN && *s >= top - self.band)
            .map(|(_, id)| id)
            .collect()
    }
}

/// Brute-force cosine over quantized vectors in one sequential pass over `emb`.
/// `sql` selects `(id, eh)` in ascending `id` order for items with a vector.
/// Each unique referenced `emb` vector is scored once, with deterministic
/// `(score DESC, id ASC)` tie order. Hits more than `band` below the best one
/// are dropped, so a query that matches one record well does not drag in every
/// other one.
fn vsearch(store: &Store, sql: &str, q: &[u8], k: usize, band: f32) -> Result<Vec<i64>> {
    let mut wanted: HashMap<i64, Vec<i64>> = HashMap::new();
    {
        let mut st = store.conn.prepare_cached(sql).map_err(st_err)?;
        let mut rows = st.query([]).map_err(st_err)?;
        while let Some(r) = rows.next().map_err(st_err)? {
            let id: i64 = r.get(0).map_err(st_err)?;
            let eh: i64 = r.get(1).map_err(st_err)?;
            wanted.entry(eh).or_default().push(id);
        }
    }
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    for ids in wanted.values_mut() {
        if ids.len() > 1 {
            ids.sort_unstable();
        }
    }
    let mut top = TopK::new(k, band);
    if let Some(slab) = store.open_vector_slab() {
        if wanted.len().saturating_mul(8) < slab.len() {
            let mut hashes: Vec<i64> = wanted.keys().copied().collect();
            hashes.sort_unstable();
            for h in hashes {
                let Some(ids) = wanted.get(&h) else {
                    continue;
                };
                if let Some(v) = slab.get(h) {
                    let s = Vector::dot(q, v);
                    #[cfg(test)]
                    SCORED.set(SCORED.get() + 1);
                    top.push(s, ids);
                }
            }
        } else {
            for (h, v) in slab.iter() {
                let Some(ids) = wanted.get(&h) else {
                    continue;
                };
                let s = Vector::dot(q, v);
                #[cfg(test)]
                SCORED.set(SCORED.get() + 1);
                top.push(s, ids);
            }
        }
        return Ok(top.finish());
    }
    let emb_count: usize = store
        .conn
        .query_row("SELECT count(*) FROM emb", [], |r| r.get::<_, i64>(0))
        .map_err(st_err)? as usize;
    if wanted.len().saturating_mul(8) < emb_count {
        let mut hashes: Vec<i64> = wanted.keys().copied().collect();
        hashes.sort_unstable();
        let mut st = store
            .conn
            .prepare_cached("SELECT v FROM emb WHERE h = ?1")
            .map_err(st_err)?;
        for h in hashes {
            let Some(ids) = wanted.get(&h) else {
                continue;
            };
            let mut rows = st.query([h]).map_err(st_err)?;
            if let Some(r) = rows.next().map_err(st_err)? {
                let v = r.get_ref(0).map_err(st_err)?.as_blob().unwrap_or(&[]);
                let s = Vector::dot(q, v);
                #[cfg(test)]
                SCORED.set(SCORED.get() + 1);
                top.push(s, ids);
            }
        }
    } else {
        let mut st = store
            .conn
            .prepare_cached("SELECT h, v FROM emb")
            .map_err(st_err)?;
        let mut rows = st.query([]).map_err(st_err)?;
        while let Some(r) = rows.next().map_err(st_err)? {
            let h: i64 = r.get(0).map_err(st_err)?;
            let Some(ids) = wanted.get(&h) else {
                continue;
            };
            let v = r.get_ref(1).map_err(st_err)?.as_blob().unwrap_or(&[]);
            let s = Vector::dot(q, v);
            #[cfg(test)]
            SCORED.set(SCORED.get() + 1);
            top.push(s, ids);
        }
    }
    Ok(top.finish())
}

/// Score both symbols and module summaries in a single sequential pass over
/// `emb`, scoring each unique referenced vector once.
fn vsearch_code(
    store: &Store,
    q: &[u8],
    sym_k: usize,
    sym_band: f32,
    file_k: usize,
    file_band: f32,
) -> Result<(Vec<i64>, Vec<i64>)> {
    let mut wanted: HashMap<i64, (Vec<i64>, Vec<i64>)> = HashMap::new();
    {
        let mut st = store
            .conn
            .prepare_cached("SELECT id, eh FROM syms WHERE eh IS NOT NULL")
            .map_err(st_err)?;
        let mut rows = st.query([]).map_err(st_err)?;
        while let Some(r) = rows.next().map_err(st_err)? {
            let id: i64 = r.get(0).map_err(st_err)?;
            let eh: i64 = r.get(1).map_err(st_err)?;
            wanted.entry(eh).or_default().0.push(id);
        }
    }
    {
        let mut st = store
            .conn
            .prepare_cached("SELECT id, eh FROM files WHERE eh IS NOT NULL")
            .map_err(st_err)?;
        let mut rows = st.query([]).map_err(st_err)?;
        while let Some(r) = rows.next().map_err(st_err)? {
            let id: i64 = r.get(0).map_err(st_err)?;
            let eh: i64 = r.get(1).map_err(st_err)?;
            wanted.entry(eh).or_default().1.push(id);
        }
    }
    if wanted.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    for (sids, fids) in wanted.values_mut() {
        if sids.len() > 1 {
            sids.sort_unstable();
        }
        if fids.len() > 1 {
            fids.sort_unstable();
        }
    }
    let mut sym_top = TopK::new(sym_k, sym_band);
    let mut file_top = TopK::new(file_k, file_band);
    if let Some(slab) = store.open_vector_slab() {
        for (h, v) in slab.iter() {
            let Some((sids, fids)) = wanted.get(&h) else {
                continue;
            };
            let s = Vector::dot(q, v);
            #[cfg(test)]
            SCORED.set(SCORED.get() + 1);
            if !sids.is_empty() {
                sym_top.push(s, sids);
            }
            if !fids.is_empty() {
                file_top.push(s, fids);
            }
        }
        return Ok((sym_top.finish(), file_top.finish()));
    }
    let mut st = store
        .conn
        .prepare_cached("SELECT h, v FROM emb")
        .map_err(st_err)?;
    let mut rows = st.query([]).map_err(st_err)?;
    while let Some(r) = rows.next().map_err(st_err)? {
        let h: i64 = r.get(0).map_err(st_err)?;
        let Some((sids, fids)) = wanted.get(&h) else {
            continue;
        };
        let v = r.get_ref(1).map_err(st_err)?.as_blob().unwrap_or(&[]);
        let s = Vector::dot(q, v);
        #[cfg(test)]
        SCORED.set(SCORED.get() + 1);
        if !sids.is_empty() {
            sym_top.push(s, sids);
        }
        if !fids.is_empty() {
            file_top.push(s, fids);
        }
    }
    Ok((sym_top.finish(), file_top.finish()))
}

/// Hits each of a record search's lists holds when they are fused. Fixed,
/// so a record's place never depends on the page asked for: a short page
/// is the top of the default one and the pages of one search never
/// overlap. 22 is what the default page of 10 fetched before.
const REC_DEPTH: usize = 22;
/// List depth for the matches past the fixed-depth ranking: two per match
/// a search may page to, since superseded hits hold list places too.
const REC_TAIL_DEPTH: usize = 2_000;

/// Resolve a near tie for first place with links from the other hits.
/// Count distinct active sources and ignore self-links. Never change which
/// records are in the first five, the tail order, or text-only results.
fn corroborate(store: &Store, hits: &mut [(i64, f64)]) -> Result<()> {
    let [first, second, ..] = hits else {
        return Ok(());
    };
    if first.1 > second.1 * 1.01 {
        return Ok(());
    }
    let mut statement = store
        .conn
        .prepare_cached("SELECT id, links FROM recs WHERE rid=?1 AND active=1")
        .map_err(st_err)?;
    let mut candidates = Vec::new();
    let mut votes: HashMap<String, usize> = HashMap::new();
    for &(rid, _) in hits.iter() {
        let (source, links): (String, String) = statement
            .query_row([rid], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(st_err)?;
        if candidates.len() < 2 {
            candidates.push(source.clone());
        }
        let links: Vec<String> = serde_json::from_str(&links).unwrap_or_default();
        let mut seen = HashSet::new();
        for link in &links {
            if let Some((_, target)) = link.split_once(':')
                && target != source
                && seen.insert(target)
            {
                *votes.entry(target.to_owned()).or_default() += 1;
            }
        }
    }
    let supported = |id: &str| votes.get(id).copied().unwrap_or_default() >= 2;
    if supported(&candidates[1]) && !supported(&candidates[0]) {
        hits.swap(0, 1);
    }
    Ok(())
}

/// Hybrid search over records: the `k` best rids. The lists are fused at
/// [`REC_DEPTH`]; when a page needs more matches than that gives and a
/// list was cut there, the rest follow in the order of a fusion at
/// [`REC_TAIL_DEPTH`], after the fixed-depth ones.
pub fn search_records(
    store: &Store,
    model: Option<&Model>,
    text: &str,
    k: usize,
) -> Result<Vec<i64>> {
    let q = fts_query(&without_questions(text), 16);
    // The vector query reads the words through the text query's filter: a
    // question or stop word pulls the mean of the query's tokens away from
    // what it asks about.
    let words = content_words(text);
    let qtext = if words.is_empty() { text } else { &words };
    let qv = model
        .and_then(|m| m.embed(qtext))
        .map(|v| Vector::quantize(&v));
    let fuse = |depth: usize| -> Result<(Vec<i64>, bool)> {
        let mut lists: Vec<Vec<i64>> = Vec::new();
        let mut past = HashSet::new();
        if let Some(q) = &q {
            let hits = fts_records(store, q, depth)?;
            past.extend(hits.iter().filter(|h| !h.1).map(|h| h.0));
            lists.push(hits.into_iter().map(|h| h.0).collect());
        }
        if let Some(qv) = &qv {
            lists.push(vsearch(store, RECORD_VECTORS, qv, depth, RECORD_BAND)?);
        }
        let cut = lists.iter().any(|l| l.len() >= depth);
        let mut hits = rrf(&lists);
        hits.retain(|(id, _)| !past.contains(id));
        if depth == REC_DEPTH && lists.len() == 2 && lists.iter().all(|l| !l.is_empty()) {
            corroborate(store, &mut hits)?;
        }
        let ids = hits.into_iter().map(|(id, _)| id).collect();
        Ok((ids, cut))
    };
    let (mut out, cut) = fuse(REC_DEPTH)?;
    if out.len() < k && cut {
        let seen: HashSet<i64> = out.iter().copied().collect();
        let (tail, _) = fuse(REC_TAIL_DEPTH)?;
        out.extend(tail.into_iter().filter(|id| !seen.contains(id)));
    }
    out.truncate(k);
    Ok(out)
}

/// The words of `text` a record search ranks on: no question or stop
/// words, none shorter than two characters.
fn content_words(text: &str) -> String {
    without_questions(text)
        .split(' ')
        .filter(|w| w.len() >= 2 && !ktesio_store::STOP.contains(&w.to_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` without its question words, for a record search.
fn without_questions(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !QUESTION.contains(&w.to_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ids of active records matching `text`, best first.
pub fn recall_text(
    store: &Store,
    model: Option<&Model>,
    text: &str,
    k: usize,
) -> Result<Vec<String>> {
    let rids = search_records(store, model, text, k)?;
    let mut st = store
        .conn
        .prepare_cached("SELECT id FROM recs WHERE rid=?1")
        .map_err(st_err)?;
    let mut out = Vec::new();
    for rid in rids {
        if let Ok(id) = st.query_row([rid], |r| r.get::<_, String>(0)) {
            out.push(id);
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
struct FileRow {
    id: i64,
    path: String,
    lang: String,
    lines: i64,
    doc: String,
}

fn file_by_id(store: &Store, id: i64) -> Result<Option<FileRow>> {
    let mut st = store
        .conn
        .prepare_cached("SELECT id, path, lang, lines, doc FROM files WHERE id=?1")
        .map_err(st_err)?;
    let r = st.query_row([id], |r| {
        Ok(FileRow {
            id: r.get(0)?,
            path: r.get(1)?,
            lang: r.get(2)?,
            lines: r.get(3)?,
            doc: r.get(4)?,
        })
    });
    match r {
        Ok(f) => Ok(Some(f)),
        Err(ktesio_store::rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(st_err(e)),
    }
}

/// Words in task text that look like code: identifiers with case or
/// underscores, qualified names, or file names.
fn code_terms(text: &str) -> (Vec<String>, Vec<String>) {
    let mut names = Vec::new();
    let mut files = Vec::new();
    for w in text.split(|c: char| c.is_whitespace() || "()[]{},;`'\"<>".contains(c)) {
        let w = w.trim_matches(|c: char| c == '.' || c == ':' || c == '!' || c == '?');
        if w.len() < 3 {
            continue;
        }
        let has_ext = w.rsplit_once('.').is_some_and(|(a, e)| {
            !a.is_empty()
                && (1..=5).contains(&e.len())
                && e.chars().all(|c| c.is_ascii_alphanumeric())
                && !e.chars().next().unwrap().is_uppercase()
        });
        if w.contains('/') || (has_ext && !w.contains("::")) {
            files.push(w.trim_start_matches("./").to_string());
            continue;
        }
        let codey = w.contains('_')
            || w.contains("::")
            || (w.chars().any(|c| c.is_uppercase())
                && w.chars().skip(1).any(|c| c.is_lowercase())
                && w.chars().skip(1).any(|c| c.is_uppercase()))
            || (w.chars().next().is_some_and(|c| c.is_uppercase())
                && w.chars().all(|c| c.is_alphanumeric())
                && w.len() > 3);
        if codey
            && w.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == ':' || c == '.')
        {
            names.push(w.to_string());
        }
    }
    names.truncate(12);
    files.truncate(12);
    (names, files)
}

struct Section {
    /// Lower sorts earlier in the output.
    order: (u8, u32),
    /// Lower is kept first when the budget is tight.
    prio: u32,
    full: String,
    short: String,
    /// Reserve this form before spending any bytes on optional details.
    minimum: Option<String>,
    id: Option<String>,
    file: Option<String>,
}

impl Section {
    fn task(full: String, short: String, id: Option<String>) -> Self {
        // Adding an ellipsis can make a short first line longer than the original.
        let minimum = if full.len() < short.len() {
            &full
        } else {
            &short
        };
        Self {
            order: (10, 0),
            prio: 0,
            minimum: Some(minimum.clone()),
            full,
            short,
            id,
            file: None,
        }
    }

    fn heading(&self) -> &'static str {
        match self.order.0 {
            0 => "\n## Controls\n",
            1 => "\n## Lessons\n",
            2 => "\n## Repo decisions\n",
            10 => "\n## Task\n",
            11 => "\n## Related records\n",
            20 => "\n## Code in scope\n",
            21 => "\n## Neighbouring modules\n",
            22 => "\n## Search hits\n",
            _ => unreachable!(),
        }
    }
}

fn first_line(s: &str, max: usize) -> String {
    let l = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if l.len() <= max {
        return l.to_string();
    }
    let mut e = max;
    while !l.is_char_boundary(e) {
        e -= 1;
    }
    format!("{}...", &l[..e])
}

fn rec_full(r: &Rec) -> String {
    let mut s = format!("### {} {} ({})\n", r.id, r.title, r.kind);
    if !r.paths.is_empty() {
        s.push_str(&format!("paths: {}\n", r.paths.join(", ")));
    }
    if !r.body.is_empty() {
        s.push_str(r.body.trim());
        s.push('\n');
    }
    s
}

fn rec_short(r: &Rec) -> String {
    let l = first_line(&r.body, 100);
    if l.is_empty() {
        format!("- {} {}\n", r.id, r.title)
    } else {
        format!("- {} {}: {l}\n", r.id, r.title)
    }
}

/// Build a context pack. Syncs the index first (a no-op stat pass when
/// nothing changed) and serves repeated packs from the cache. A cache that
/// can't be written is an error: the caller, `ktb run`, needs it next.
pub fn pack(repo: &Repo, cfg: &Config, store: &mut Store, args: PackArgs) -> Result<PackOut> {
    let (t0, mut models) = (Instant::now(), ktesio_index::Models::default());
    let quick = ktesio_index::Fetch::Quick;
    let warning = ktesio_index::sync_with(repo, cfg, store, false, &mut models, quick)?.usable()?;
    let said = ktesio_index::Said {
        stale: None,
        warning,
    };
    packed(repo, cfg, store, args, &mut models, said, t0)
}

/// [`pack`] for a person or an agent, with the embedding model kept in
/// `models` between calls: from a cache that can't be written too.
pub fn pack_with(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    args: PackArgs,
    models: &mut ktesio_index::Models,
) -> Result<PackOut> {
    let t0 = Instant::now();
    let said = ktesio_index::sync_to_read(repo, cfg, store, models)?;
    packed(repo, cfg, store, args, models, said, t0)
}

fn packed(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    args: PackArgs,
    models: &mut ktesio_index::Models,
    said: ktesio_index::Said,
    t0: Instant,
) -> Result<PackOut> {
    let budget = budget(cfg, args.tier.as_deref())?;
    let task = planned(repo, store, args.task.trim(), &said)?;
    let generation = store.generation()?;
    let shared = ktesio_model::load_shared(&repo.root, cfg);
    let key = pack_key(
        ktesio_model::VERSION,
        generation,
        &args,
        budget,
        &task,
        shared.fingerprint,
    );
    if let Some(hit) = store.cached_pack(key)? {
        if let Ok(mut out) = serde_json::from_str::<PackOut>(&hit) {
            out.cached = true;
            (out.warning, out.stale) = (said.warning, said.stale);
            out.ms = t0.elapsed().as_millis() as u64;
            return Ok(out);
        }
    }
    let model = models.get(store, cfg);
    let mut out = build(
        store,
        model,
        &args,
        task.as_ref(),
        &shared.records,
        budget,
        t0,
    )?;
    // Only a speed-up: a pack that could not be kept (another ktb holding
    // the write lock past the busy wait) is still the answer.
    let _ = store.put_pack(key, &serde_json::to_string(&out).unwrap_or_default());
    (out.warning, out.stale) = (said.warning, said.stale);
    Ok(out)
}

/// What a cached pack is kept under. A task's plan lives in run state,
/// which no sync sees change, so the task itself is part of it: an amended
/// task gets a new pack. So is the version: another `ktb` may rank or
/// render the same pack otherwise. The format prefix also retires packs
/// cached by builds of this version with older budget or scope rules.
fn pack_key(
    version: &str,
    generation: u64,
    args: &PackArgs,
    budget: usize,
    task: &Option<Task>,
    shared_fp: u64,
) -> i64 {
    let shared_part = if shared_fp == 0 {
        String::new()
    } else {
        format!("\0shared:{shared_fp:016x}")
    };
    xxh3_64(
        format!(
            "pack-v5\0{version}\0{generation}\0{}\0{budget}\0{}{shared_part}",
            serde_json::to_string(args).unwrap_or_default(),
            serde_json::to_string(task).unwrap_or_default()
        )
        .as_bytes(),
    ) as i64
}

/// The intent a task pack or headless prompt can cite. A status move keeps
/// the checks, but a rewrite can change the meaning of the same check id.
pub fn task_intent(repo: &Repo, task: &Task) -> Result<String> {
    let (records, _) = repo.load(&Kind::ALL)?;
    if let Some(live) = ktesio_model::stranded(&records, &task.intent) {
        return Err(Error::usage(format!(
            "task {} is stranded. Slice {} was planned for {}, rewritten as {live}. Close it with `ktb plan --close {}` and plan {live}",
            task.id, task.slice, task.intent, task.slice
        )));
    }
    Ok(ktesio_model::status_head(&records, &task.intent).to_owned())
}

/// The planned task `text` names (`tsk-` and six characters, as verify
/// reads it), following only status moves. Not a task id: None.
fn planned(
    repo: &Repo,
    store: &Store,
    text: &str,
    said: &ktesio_index::Said,
) -> Result<Option<Task>> {
    if !(text.len() == 10 && text.starts_with("tsk-")) {
        return Ok(None);
    }
    let Some(mut t) = ktesio_guard::task(store, text)? else {
        return Err(Error::usage(format!(
            "unknown task {text}: pack takes a task id from `plan`, a record id or task text"
        )));
    };
    if !t.intent.is_empty() {
        let live: Option<bool> = store
            .conn
            .query_row("SELECT active FROM recs WHERE id=?1", [&t.intent], |r| {
                r.get(0)
            })
            .ok();
        if live == Some(false) {
            t.intent = task_intent(repo, &t)?;
        } else if said.stale.is_some() || said.warning.is_some() {
            // A skipped sync can leave the old intent active and its pack
            // cached. Check for a rewrite, but keep the indexed checks if
            // a status move hasn't reached the index yet.
            task_intent(repo, &t)?;
        }
    }
    Ok(Some(t))
}

/// The Task section for a planned task: what it is, where, how it is
/// checked, and the text of the intent's acceptance checks it covers.
fn task_text(t: &Task, intent: Option<&Rec>) -> String {
    let mut s = format!("### {} (task, {}, {}): {}\n", t.id, t.kind, t.tier, t.goal);
    if let Some(r) = intent {
        s.push_str(&format!("intent: {} {}\n", r.id, r.title));
    } else if !t.intent.is_empty() {
        s.push_str(&format!("intent: {}\n", t.intent));
    }
    if !t.files.is_empty() {
        s.push_str(&format!("files: {}\n", t.files.join(", ")));
    }
    if !t.check.is_empty() {
        s.push_str(&format!("done when this passes: `{}`\n", t.check));
    }
    if !t.acs.is_empty() {
        s.push_str("acceptance checks (cite each id in a test):\n");
        for ac in &t.acs {
            let bare = ac_bare(ac);
            let line = intent.and_then(|r| r.body.lines().find(|l| ac_id(l) == Some(bare)));
            match line {
                Some(l) => {
                    let l = l.trim().trim_start_matches(['-', '*', ' ']);
                    let said = l.split_once(':').map_or("", |(_, x)| x.trim());
                    s.push_str(&format!("- {}#{bare}: {said}\n", t.intent));
                }
                None => s.push_str(&format!("- {}#{bare}\n", t.intent)),
            }
        }
    }
    s
}

// An exact path in several relevant records can supply a related module
// whose symbols use different words. One vote per record. Break ties by
// record rank, then by path order within that record.
fn supported_files<'a>(
    records: impl Iterator<Item = &'a Rec>,
    files: &[(i64, String)],
) -> Vec<i64> {
    let mut votes = HashMap::new();
    let mut order = 0;
    for (rank, r) in records.enumerate() {
        for p in &r.paths {
            let path = p.trim_start_matches("./");
            if path.contains('*') {
                continue;
            }
            let (n, _, last) = votes.entry(path).or_insert((0usize, order, None));
            if *last != Some(rank) {
                *n += 1;
                *last = Some(rank);
            }
            order += 1;
        }
    }
    if !votes.values().any(|(n, _, _)| *n >= 2) {
        return Vec::new();
    }
    let mut ranked: Vec<_> = files
        .iter()
        .filter_map(|(id, p)| {
            let &(n, first, _) = votes.get(p.as_str())?;
            (n >= 2).then_some((std::cmp::Reverse(n), first, *id))
        })
        .collect();
    ranked.sort_unstable();
    ranked.into_iter().take(3).map(|(_, _, id)| id).collect()
}

fn build(
    store: &Store,
    model: Option<&Model>,
    args: &PackArgs,
    planned: Option<&Task>,
    shared: &[ktesio_model::SharedRecord],
    budget: usize,
    t0: Instant,
) -> Result<PackOut> {
    let recs = load_recs(store)?;
    let by_id: HashMap<&str, &Rec> = recs.iter().map(|(_, r)| (r.id.as_str(), r)).collect();
    let by_rid: HashMap<i64, &Rec> = recs.iter().map(|(rid, r)| (*rid, r)).collect();

    // --- The task.
    let mut text = args.task.trim().to_string();
    let mut ids: Vec<String> = args.ids.clone();
    let mut file_pats: Vec<String> = args.files.clone();
    let mut task_rec = None;
    if let Some(t) = planned {
        // A planned task: its goal is the search text, its files the scope
        // (the intent's paths when it names none), and its intent, the
        // records that intent links to and its assumptions are named.
        text = t.goal.clone();
        let intent = by_id.get(t.intent.as_str());
        if t.files.is_empty() {
            file_pats.extend(intent.iter().flat_map(|r| r.paths.iter().cloned()));
        }
        file_pats.extend(t.files.iter().cloned());
        if let Some(r) = intent {
            ids.push(r.id.clone());
            ids.extend(
                r.links
                    .iter()
                    .filter_map(|l| l.split_once(':').map(|(_, id)| id.to_string())),
            );
        }
        ids.extend(t.asms.iter().cloned());
    } else if valid_id(&text) {
        match by_id.get(text.as_str()) {
            Some(r) => {
                task_rec = Some((*r).clone());
                file_pats.extend(r.paths.iter().cloned());
                ids.extend(
                    r.links
                        .iter()
                        .filter_map(|l| l.split_once(':').map(|(_, id)| id.to_string())),
                );
                text = format!("{} {}", r.title, r.body);
            }
            None => return Err(Error::usage(format!("unknown record {text}"))),
        }
    }

    // --- Seed files.
    let (all_files, non_code): (Vec<(i64, String)>, HashSet<i64>) = {
        let mut st = store
            .conn
            .prepare_cached("SELECT id, path, lang FROM files")
            .map_err(st_err)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(st_err)?;
        let mut files = Vec::new();
        let mut nc = HashSet::new();
        for row in rows {
            let (id, path, lang) = row.map_err(st_err)?;
            if matches!(lang.as_str(), "markdown" | "yaml" | "toml") {
                nc.insert(id);
            }
            files.push((id, path));
        }
        (files, nc)
    };
    let (names, file_words) = code_terms(&text);
    let mut seed: Vec<i64> = Vec::new();
    let add_seed = |id: i64, seed: &mut Vec<i64>| {
        if !seed.contains(&id) && seed.len() < MAX_SEED_FILES {
            seed.push(id);
        }
    };
    for pat in &file_pats {
        let pat = pat.trim_start_matches("./");
        for (id, p) in &all_files {
            if path_matches(pat, p) {
                add_seed(*id, &mut seed);
            }
        }
    }
    for w in &file_words {
        for (id, p) in &all_files {
            if p == w || p.ends_with(&format!("/{w}")) {
                add_seed(*id, &mut seed);
            }
        }
    }
    let mut named_syms: Vec<i64> = Vec::new();
    {
        let mut st = store
            .conn
            .prepare_cached(
                "SELECT id, file FROM syms WHERE name=?1 ORDER BY exported DESC LIMIT 4",
            )
            .map_err(st_err)?;
        for n in &names {
            let rows: Vec<(i64, i64)> = st
                .query_map([n], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(st_err)?
                .collect::<std::result::Result<_, _>>()
                .map_err(st_err)?;
            for (sid, fid) in rows {
                named_syms.push(sid);
                add_seed(fid, &mut seed);
            }
        }
    }

    // --- Hybrid search over code: symbols and module summaries.
    let qvec = model
        .and_then(|m| m.embed(&text))
        .map(|v| Vector::quantize(&v));
    let mut sym_hits: Vec<i64> = Vec::new();
    let mut file_hits: Vec<i64> = Vec::new();
    if !text.is_empty() {
        let mut lists = Vec::new();
        if let Some(q) = fts_query(&text, 24) {
            lists.push(fts(store, "sym_fts", &q, 40)?);
        }
        if let Some(qv) = &qvec {
            let (sh, fh) = vsearch_code(store, qv, 40, 0.25, 8, 0.2)?;
            lists.push(sh);
            file_hits = fh;
        }
        sym_hits = rrf(&lists).into_iter().take(30).map(|(id, _)| id).collect();
    }
    // Files of the strongest hits join the seeds when the task named none.
    let mut hit_files: Vec<i64> = Vec::new();
    {
        let mut st = store
            .conn
            .prepare_cached("SELECT file FROM syms WHERE id=?1")
            .map_err(st_err)?;
        for sid in &sym_hits {
            if let Ok(f) = st.query_row([sid], |r| r.get::<_, i64>(0)) {
                if !hit_files.contains(&f) {
                    hit_files.push(f);
                }
            }
        }
    }
    for f in &file_hits {
        if !hit_files.contains(f) {
            hit_files.push(*f);
        }
    }
    // Keep code files ahead of indexed docs/configs on unscoped task queries so
    // markdown/yaml/toml headings never crowd out source files in context packs.
    if seed.is_empty() && hit_files.iter().any(|id| !non_code.contains(id)) {
        let mut code = Vec::with_capacity(hit_files.len());
        let mut docs = Vec::new();
        for id in hit_files {
            if non_code.contains(&id) {
                docs.push(id);
            } else {
                code.push(id);
            }
        }
        code.extend(docs);
        hit_files = code;
    }
    let record_hits = if text.is_empty() {
        Vec::new()
    } else {
        search_records(store, model, &text, 8)?
    };
    let primary: Vec<i64> = if !seed.is_empty() {
        seed.clone()
    } else if file_pats.is_empty() && planned.is_none() && task_rec.is_none() && ids.is_empty() {
        let related = supported_files(
            record_hits.iter().filter_map(|id| by_rid.get(id).copied()),
            &all_files,
        );
        let limit = if related.is_empty() { 4 } else { 5 };
        let mut files = Vec::new();
        for &id in hit_files.iter().take(2).chain(&related).chain(&hit_files) {
            if !files.contains(&id) {
                files.push(id);
                if files.len() == limit {
                    break;
                }
            }
        }
        files
    } else {
        hit_files.iter().take(4).copied().collect()
    };

    // --- Graph walk over module edges: who uses the seeds, what they use.
    let mut neighbours: Vec<(i64, i64, bool)> = Vec::new(); // (file, weight, is_dependent)
    {
        let mut users = store
            .conn
            .prepare_cached("SELECT src, w FROM edges WHERE dst=?1 ORDER BY w DESC LIMIT 6")
            .map_err(st_err)?;
        let mut uses = store
            .conn
            .prepare_cached("SELECT dst, w FROM edges WHERE src=?1 ORDER BY w DESC LIMIT 6")
            .map_err(st_err)?;
        for f in &primary {
            for (stmt, dep) in [(&mut users, true), (&mut uses, false)] {
                let rows: Vec<(i64, i64)> = stmt
                    .query_map([f], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(st_err)?
                    .collect::<std::result::Result<_, _>>()
                    .map_err(st_err)?;
                for (g, w) in rows {
                    if !primary.contains(&g) && !neighbours.iter().any(|n| n.0 == g) {
                        neighbours.push((g, w, dep));
                    }
                }
            }
        }
        neighbours.sort_by_key(|n| std::cmp::Reverse(n.1));
    }

    // --- Records: named, linked, path-covered, searched.
    let mut picked: Vec<(String, u32)> = Vec::new(); // (id, prio)
    let pick = |id: &str, prio: u32, picked: &mut Vec<(String, u32)>| {
        if by_id.contains_key(id) && !picked.iter().any(|(x, _)| x == id) {
            picked.push((id.to_string(), prio));
        }
    };
    for id in &ids {
        pick(id, 10, &mut picked);
    }
    // One hop along links from named records.
    for id in ids.clone() {
        if let Some(r) = by_id.get(id.as_str()) {
            for l in &r.links {
                if let Some((_, to)) = l.split_once(':') {
                    pick(to, 30, &mut picked);
                }
            }
        }
    }
    let seed_paths: Vec<String> = primary
        .iter()
        .filter_map(|f| {
            all_files
                .iter()
                .find(|(id, _)| id == f)
                .map(|(_, p)| p.clone())
        })
        .collect();
    // A promoted file must not hide a control covering an earlier code hit.
    let original_scope: Vec<_> = if seed.is_empty() {
        hit_files
            .iter()
            .take(4)
            .filter(|f| !primary.contains(f))
            .filter_map(|f| all_files.iter().find(|(id, _)| id == f).map(|(_, p)| p))
            .collect()
    } else {
        Vec::new()
    };
    let is_task = |r: &Rec| task_rec.as_ref().is_some_and(|t| t.id == r.id);
    let covers_scope = |r: &Rec| {
        r.paths.iter().any(|pat| {
            seed_paths.iter().any(|p| path_matches(pat, p))
                || (r.kind == "control" && original_scope.iter().any(|p| path_matches(pat, p)))
                // A task or --file can name a file before it has an index row.
                // Match concrete paths directly. Globs still expand via seeds.
                || (r.kind == "control" && file_pats.iter().any(|p| {
                    !p.contains('*') && path_matches(pat, p.trim_start_matches("./"))
                }))
        })
    };
    for (_, r) in &recs {
        if !is_task(r) && covers_scope(r) {
            pick(&r.id, 20, &mut picked);
        }
    }
    for (i, rid) in record_hits.iter().enumerate() {
        if let Some(r) = by_rid.get(rid) {
            if is_task(r) {
                continue;
            }
            pick(&r.id, 40 + i as u32, &mut picked);
        }
    }

    // --- Sections.
    let mut secs: Vec<Section> = Vec::new();
    let control_line = |r: &Rec| format!("- {} {}\n", r.id, r.title);
    // Stable prefix: repo-wide rules (controls, lessons, decisions with no paths).
    for (_, r) in &recs {
        let global = r.paths.is_empty();
        let (rank, prio) = match r.kind.as_str() {
            "control" if global && !is_task(r) => (0u8, 1u32),
            "lesson" if global && !is_task(r) => (1, 5),
            "decision" if global => (2, 50),
            _ => continue,
        };
        // Repo-wide decisions are listed as one line each; full bodies only
        // when the task picked them.
        let short = rec_short(r);
        let full = if r.kind == "decision" {
            short.clone()
        } else {
            rec_full(r)
        };
        secs.push(Section {
            order: (rank, 0),
            prio,
            full,
            short,
            minimum: (r.kind == "control").then(|| control_line(r)),
            id: Some(r.id.clone()),
            file: None,
        });
    }
    // Task.
    if let Some(t) = planned {
        secs.push(Section::task(
            task_text(t, by_id.get(t.intent.as_str()).copied()),
            format!("- {} {}\n", t.id, first_line(&t.goal, 300)),
            None,
        ));
    } else if let Some(t) = &task_rec {
        secs.push(Section::task(rec_full(t), rec_short(t), Some(t.id.clone())));
    } else if !text.is_empty() {
        secs.push(Section::task(
            format!("{}\n", text.trim()),
            format!("{}\n", first_line(&text, 300)),
            None,
        ));
    }
    for (i, (id, prio)) in picked.iter().enumerate() {
        let r = by_id[id.as_str()];
        // Only a global decision pairs a prefix summary with a full body.
        if is_task(r) || (r.paths.is_empty() && matches!(r.kind.as_str(), "control" | "lesson")) {
            continue;
        }
        secs.push(Section {
            order: (11, i as u32),
            prio: *prio,
            full: rec_full(r),
            short: rec_short(r),
            minimum: (r.kind == "control" && covers_scope(r)).then(|| control_line(r)),
            id: Some(r.id.clone()),
            file: None,
        });
    }
    // Read-only shared organizational memory (`[memory] shared = [...]`) with
    // explicit `[shared:<label>]` provenance labels.
    if !shared.is_empty() {
        let mut shared_added: HashSet<String> = HashSet::new();
        let mut add_shared = |sr: &ktesio_model::SharedRecord, prio: u32, idx: u32| {
            let id = sr.record.meta.id.as_str();
            if by_id.contains_key(id) || !shared_added.insert(id.to_string()) {
                return;
            }
            let kind = sr.record.meta.kind.as_str();
            let title = &sr.record.meta.title;
            let prov = &sr.provenance;
            let short = format!(
                "- {id} [{prov}] {title}: {}\n",
                first_line(&sr.record.body, 100)
            );
            let full = format!(
                "### {id} {title} ({kind}, {prov})\n{}\n",
                sr.record.body.trim()
            );
            secs.push(Section {
                order: (11, (picked.len() as u32) + idx),
                prio,
                full,
                short,
                minimum: None,
                id: Some(id.to_string()),
                file: None,
            });
        };
        let mut idx = 0u32;
        // 1. Explicitly requested shared IDs.
        for req_id in &ids {
            if let Some(sr) = shared.iter().find(|s| s.record.meta.id == *req_id) {
                add_shared(sr, 25, idx);
                idx += 1;
            }
        }
        // 2. Shared repo-wide decisions/contracts/lessons or query hits.
        let mut hits = ktesio_model::search_shared(shared, &text);
        if hits.is_empty() {
            hits = shared.iter().take(6).collect();
        }
        for sr in hits.into_iter().take(6) {
            add_shared(sr, 45, idx);
            idx += 1;
        }
    }
    // Code.
    let mut sym_stmt = store
        .conn
        .prepare_cached(
            "SELECT id, name, kind, sig, line, exported, doc FROM syms WHERE file=?1 ORDER BY line",
        )
        .map_err(st_err)?;
    let hit_set: HashSet<i64> = sym_hits.iter().chain(&named_syms).copied().collect();
    let code_file = |f: &FileRow,
                     role: &str,
                     only_hits: bool,
                     sym_stmt: &mut ktesio_store::rusqlite::CachedStatement|
     -> Result<(String, String)> {
        let rows: Vec<(i64, String, String, String, i64, bool, String)> = sym_stmt
            .query_map([f.id], |r| {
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
            .map_err(st_err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(st_err)?;
        let head = if f.doc.is_empty() {
            format!("### {} ({}, {} lines){role}\n", f.path, f.lang, f.lines)
        } else {
            format!(
                "### {} ({}, {} lines){role}: {}\n",
                f.path, f.lang, f.lines, f.doc
            )
        };
        let mut full = head.clone();
        let mut short = head;
        let mut private = Vec::new();
        // Huge modules: keep hits and documented items, name the rest.
        let listed: Vec<bool> = rows.iter().map(|r| r.5 || hit_set.contains(&r.0)).collect();
        let n_listed = listed.iter().filter(|x| **x).count();
        let keep: HashSet<i64> = if n_listed > FILE_SYMS {
            let mut v: Vec<(u8, usize, i64)> = rows
                .iter()
                .enumerate()
                .filter(|(i, _)| listed[*i])
                .map(|(i, r)| {
                    (
                        if hit_set.contains(&r.0) {
                            0
                        } else if r.6.is_empty() {
                            2
                        } else {
                            1
                        },
                        i,
                        r.0,
                    )
                })
                .collect();
            v.sort();
            v.into_iter().take(FILE_SYMS).map(|x| x.2).collect()
        } else {
            rows.iter().map(|r| r.0).collect()
        };
        let mut more = Vec::new();
        for (sid, name, _kind, sig, line, exported, doc) in &rows {
            let hit = hit_set.contains(sid);
            if !exported && !hit {
                if !only_hits {
                    private.push(name.as_str());
                }
                continue;
            }
            if only_hits && !hit {
                continue;
            }
            if !keep.contains(sid) {
                more.push(name.as_str());
                continue;
            }
            let d = if doc.is_empty() {
                String::new()
            } else {
                format!("  // {doc}")
            };
            let l = format!("L{line} {sig}{d}\n");
            if hit || short.lines().count() < 6 {
                short.push_str(&format!("L{line} {sig}\n"));
            }
            full.push_str(&l);
        }
        if !more.is_empty() {
            let mut m = format!("+{} more: {}", more.len(), more.join(", "));
            if m.len() > 300 {
                let mut e = 300;
                while !m.is_char_boundary(e) {
                    e -= 1;
                }
                m.truncate(e);
                m.push_str("...");
            }
            full.push_str(&m);
            full.push('\n');
        }
        if !private.is_empty() {
            let mut p = private.join(", ");
            if p.len() > 300 {
                let mut e = 300;
                while !p.is_char_boundary(e) {
                    e -= 1;
                }
                p.truncate(e);
                p.push_str("...");
            }
            full.push_str(&format!("private: {p}\n"));
        }
        Ok((full, short))
    };
    let mut order = 0u32;
    let mut done_files: HashSet<i64> = HashSet::new();
    for (i, f) in primary.iter().enumerate() {
        if let Some(fr) = file_by_id(store, *f)? {
            let (full, short) = code_file(&fr, "", false, &mut sym_stmt)?;
            secs.push(Section {
                order: (20, order),
                prio: 15 + i as u32,
                minimum: None,
                full,
                short,
                id: None,
                file: Some(fr.path.clone()),
            });
            order += 1;
            done_files.insert(*f);
        }
    }
    for (i, (g, w, dep)) in neighbours.iter().take(10).enumerate() {
        if let Some(fr) = file_by_id(store, *g)? {
            let role = if *dep {
                format!(" uses the above ({w} names)")
            } else {
                format!(" used by the above ({w} names)")
            };
            let (full, short) = code_file(&fr, &role, false, &mut sym_stmt)?;
            secs.push(Section {
                order: (21, order),
                prio: 60 + i as u32,
                minimum: None,
                full,
                short,
                id: None,
                file: Some(fr.path.clone()),
            });
            order += 1;
            done_files.insert(*g);
        }
    }
    for (i, f) in hit_files
        .iter()
        .filter(|f| !done_files.contains(f))
        .take(8)
        .enumerate()
    {
        if let Some(fr) = file_by_id(store, *f)? {
            let (full, short) = code_file(&fr, " search hit", true, &mut sym_stmt)?;
            secs.push(Section {
                order: (22, order),
                prio: 70 + i as u32,
                minimum: None,
                full,
                short,
                id: None,
                file: Some(fr.path.clone()),
            });
            order += 1;
        }
    }

    render(&secs, budget, t0)
}

fn render(secs: &[Section], budget: usize, t0: Instant) -> Result<PackOut> {
    // Match est_tokens on the complete Markdown. Rounding each part separately
    // can reject an exact fit. Each heading includes both of its newlines.
    let header = "# Ktesio Build context pack\n";
    let tokens = |bytes: usize| (bytes * 2).div_ceil(7);
    let mut used = header.len();
    let mut headings = [false; 23]; // indexed by output rank
    for s in secs {
        if let Some(min) = &s.minimum {
            let present = &mut headings[s.order.0 as usize];
            if !*present {
                used += s.heading().len();
                *present = true;
            }
            used += min.len();
        }
    }
    if tokens(used) > budget {
        return Err(Error::usage(format!(
            "pack budget of {budget} tokens is too small. The header, task and applicable controls \
             need at least {} tokens. Increase the tier budget in [budgets] in ktesio.toml",
            tokens(used)
        )));
    }

    // Upgrade reserved items and add optional ones in the same priority order.
    let mut priority: Vec<_> = secs.iter().collect();
    priority.sort_by_key(|s| (s.prio, s.order));
    let mut chosen = Vec::new();
    for s in priority {
        let present = &mut headings[s.order.0 as usize];
        let heading = if *present { 0 } else { s.heading().len() };
        let base = used + heading - s.minimum.as_ref().map_or(0, String::len);
        // Neighbours and search hits get full detail only in the first half.
        let soft = s.prio >= 60 && tokens(used) > budget / 2;
        let body = if !soft && tokens(base + s.full.len()) <= budget {
            &s.full
        } else if tokens(base + s.short.len()) <= budget {
            &s.short
        } else if let Some(min) = &s.minimum {
            min
        } else {
            continue;
        };
        *present = true;
        used = base + body.len();
        chosen.push((s, body));
    }
    chosen.sort_by_key(|(s, _)| s.order);
    let mut out = String::with_capacity(used);
    out.push_str(header);
    let mut last_rank = u8::MAX;
    let mut out_ids = Vec::new();
    let mut out_files = Vec::new();
    for (s, body) in chosen {
        let rank = s.order.0;
        if rank != last_rank {
            out.push_str(s.heading());
            last_rank = rank;
        }
        out.push_str(body);
        if let Some(id) = &s.id {
            if !out_ids.contains(id) {
                out_ids.push(id.clone());
            }
        }
        if let Some(f) = &s.file {
            out_files.push(f.clone());
        }
    }
    debug_assert_eq!(used, out.len());
    let tokens = est_tokens(&out);
    debug_assert!(tokens <= budget);
    Ok(PackOut {
        pack: out,
        ids: out_ids,
        files: out_files,
        tokens,
        estimated: true,
        budget,
        cached: false,
        warning: None,
        stale: None,
        ms: t0.elapsed().as_millis() as u64,
    })
}

/// Counts for `status`: the index summary, cheap.
pub fn index_summary(store: &Store) -> Result<BTreeMap<&'static str, u64>> {
    let (f, s, e, v) = store.counts()?;
    Ok(BTreeMap::from([
        ("files", f),
        ("symbols", s),
        ("edges", e),
        ("vectors", v),
    ]))
}

#[cfg(test)]
#[path = "../tests/tiny_model/mod.rs"]
mod tiny_model;

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder removed when the test ends, failing or not.
    struct Tmp(std::path::PathBuf);

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Vectors scored in a repo of `files` files with one exported symbol
    /// each and `records` records, all with a vector: by a pack for task
    /// text, a record search for ten matches and one for a hundred.
    fn scored(files: usize, records: usize) -> [usize; 3] {
        let t =
            Tmp(std::env::temp_dir().join(format!("ktesio-scored-{files}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&t.0);
        let put = |rel: &str, text: String| {
            let p = t.0.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let model = t.0.join(".models/a");
        tiny_model::tiny_model(&model);
        put(
            "ktesio.toml",
            format!("[index]\nmodel = {:?}\n", model.display().to_string()),
        );
        for i in 0..files {
            put(
                &format!("src/f{i}.rs"),
                format!("//! Config {i}.\n\npub fn parse_{i}() {{}}\n"),
            );
        }
        for i in 0..records {
            put(
                &format!(".ktesio/decisions/dec-{i:06}.md"),
                format!(
                    "+++\nid = \"dec-{i:06}\"\nkind = \"decision\"\ntitle = \"Config {i}\"\n\
                     created = \"2026-12-01\"\n+++\n\nParse the config once.\n"
                ),
            );
        }
        let (repo, cfg) = (Repo::new(&t.0), Config::load(&t.0).unwrap());
        let mut store = Store::open(&t.0).unwrap();
        let count = |f: &mut dyn FnMut()| {
            SCORED.set(0);
            f();
            SCORED.get()
        };
        let pack = count(&mut || {
            let args = PackArgs {
                task: "parse config files".into(),
                ..PackArgs::default()
            };
            pack(&repo, &cfg, &mut store, args).unwrap();
        });
        let m = ktesio_index::model(&store, &cfg, ktesio_index::Fetch::No).unwrap();
        let recall = |k: usize| {
            count(&mut || {
                recall_text(&store, Some(&m), "parse config", k).unwrap();
            })
        };
        [pack, recall(10), recall(100)]
    }

    /// int-asf52b#ac7: how many vectors a search scores, at two repo sizes:
    /// a pack every symbol, module and record once, a record search every
    /// record once, and once more for a page past the fixed depth. A count
    /// over its cap is a regression; one under it lowers the cap here.
    #[test]
    fn vectors_scored_per_search() {
        assert_eq!(
            [scored(10, 30), scored(40, 120)],
            [[50, 30, 60], [200, 120, 240]],
            "lower a cap that is too high; raise none without a measured reason"
        );
    }

    /// int-755psf#ac10: a pack one `ktb` version cached is not another's.
    #[test]
    fn a_pack_is_kept_under_the_version_that_made_it() {
        let args = PackArgs {
            task: "change a".into(),
            ..Default::default()
        };
        let key = |v: &str| pack_key(v, 7, &args, 1000, &None, 0);
        assert_eq!(key("0.0.35"), key("0.0.35"));
        assert_ne!(key("0.0.35"), key("0.0.36"));
    }

    #[test]
    fn terms() {
        let (n, f) = code_terms(
            "Make parseConfig return Config::load errors in src/config.rs and lib.rs, see HttpClient",
        );
        assert_eq!(n, ["Make", "parseConfig", "Config::load", "HttpClient"]);
        assert_eq!(f, ["src/config.rs", "lib.rs"]);
    }

    /// int-mga244#ac1
    #[test]
    fn the_vector_query_reads_content_words() {
        assert_eq!(
            content_words("How are coding agents launched without a human in the loop?"),
            "coding agents launched without human loop"
        );
        assert_eq!(content_words("what is it"), "");
        // Case, one-letter words and words joined by symbols.
        assert_eq!(
            content_words("Why IS the ktesio-store a DB?"),
            "ktesio store DB"
        );
    }

    #[test]
    fn record_search_drops_question_words() {
        assert_eq!(
            without_questions("How does the cache work? Why, WHO knows"),
            "the cache work knows"
        );
    }

    #[test]
    fn fuses() {
        let r = rrf(&[vec![1, 2, 3], vec![3, 1]]);
        assert_eq!(r[0].0, 1);
        assert_eq!(r[1].0, 3);
    }

    /// int-fx8wvh#ac2, int-fx8wvh#ac4: mmap'd vector slab produces identical
    /// top-k results and scored counts as SQLite `emb` for both selective
    /// (`vsearch`) and full-sweep (`vsearch_code`) queries.
    #[test]
    fn vsearch_slab_matches_sqlite_exactly() {
        let dir = std::env::temp_dir().join(format!("ktesio-ctx-slab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        struct Rm(std::path::PathBuf);
        impl Drop for Rm {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _rm = Rm(dir.clone());
        let store = Store::open(&dir).unwrap();
        let q = Vector::quantize(&[1.0, 0.0, 0.0, 0.0]);
        let v_hi = Vector::quantize(&[1.0, 0.0, 0.0, 0.0]);
        let v_mid = Vector::quantize(&[0.8, 0.6, 0.0, 0.0]);
        let v_lo = Vector::quantize(&[0.0, 1.0, 0.0, 0.0]);
        for (h, v) in [(10i64, &v_hi), (20, &v_mid), (30, &v_lo)] {
            store
                .conn
                .execute("INSERT INTO emb(h, v) VALUES (?1, ?2)", (h, v.as_slice()))
                .unwrap();
        }
        for i in 1..=20i64 {
            store
                .conn
                .execute(
                    "INSERT INTO emb(h, v) VALUES (?1, ?2)",
                    (100 + i, v_lo.as_slice()),
                )
                .unwrap();
        }
        store
            .conn
            .execute(
                "INSERT INTO files(id, path, hash, size, mtime, lang, lines, doc, tokens, eh) \
                 VALUES (1,'a.rs',1,1,1,'rust',1,'',X'',10), (2,'b.rs',2,1,1,'rust',1,'',X'',20)",
                [],
            )
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO syms(id, file, name, kind, sig, line, exported, doc, eh) \
                 VALUES (1,1,'f1','fn','fn f1()',1,1,'',20), (2,2,'f2','fn','fn f2()',1,1,'',10)",
                [],
            )
            .unwrap();

        // Baseline: without slab (SQLite `emb`).
        assert!(store.open_vector_slab().is_none());
        let sql_sel = vsearch(
            &store,
            "SELECT id, eh FROM files WHERE eh IS NOT NULL",
            &q,
            5,
            0.0,
        )
        .unwrap();
        let sql_code = vsearch_code(&store, &q, 5, 0.0, 5, 0.0).unwrap();

        // With slab: exact same results.
        assert!(store.sync_vector_slab());
        assert!(store.open_vector_slab().is_some());
        let slab_sel = vsearch(
            &store,
            "SELECT id, eh FROM files WHERE eh IS NOT NULL",
            &q,
            5,
            0.0,
        )
        .unwrap();
        let slab_code = vsearch_code(&store, &q, 5, 0.0, 5, 0.0).unwrap();
        assert_eq!(slab_sel, sql_sel);
        assert_eq!(slab_code, sql_code);
    }

    /// int-gc2p19#ac5: vector search scores each unique `emb` row at most once
    /// in a single sequential pass and keeps deterministic `(score DESC, id ASC)`
    /// tie order regardless of `emb.h` ordering.
    #[test]
    fn vsearch_scores_shared_vectors_once_and_preserves_tie_order() {
        let store = Store::memory().unwrap();
        let q = Vector::quantize(&[1.0, 0.0, 0.0, 0.0]);
        let v_hi = Vector::quantize(&[1.0, 0.0, 0.0, 0.0]);
        let v_mid = Vector::quantize(&[0.9, 0.1, 0.0, 0.0]);
        // Deliberately pick emb hashes in reverse order of item ids so a
        // sequential scan over `emb` visits larger ids before smaller ids.
        let h_a: i64 = 100; // visited later in `emb`
        let h_b: i64 = 10; // visited earlier in `emb`
        let h_c: i64 = 50; // mid score
        store
            .conn
            .execute("INSERT INTO emb(h, v) VALUES(?1, ?2)", params![h_a, v_hi])
            .unwrap();
        store
            .conn
            .execute("INSERT INTO emb(h, v) VALUES(?1, ?2)", params![h_b, v_hi])
            .unwrap();
        store
            .conn
            .execute("INSERT INTO emb(h, v) VALUES(?1, ?2)", params![h_c, v_mid])
            .unwrap();
        // Also an orphan vector that must never be scored.
        store
            .conn
            .execute("INSERT INTO emb(h, v) VALUES(?1, ?2)", params![1_i64, v_hi])
            .unwrap();

        // Insert 6 active recs:
        // rid 1, 3, 5 share h_a (v_hi); rid 2, 4 share h_b (same v_hi -> exact tie with 1,3,5!);
        // rid 6 has h_c (v_mid).
        for (rid, eh) in [
            (1_i64, h_a),
            (2, h_b),
            (3, h_a),
            (4, h_b),
            (5, h_a),
            (6, h_c),
        ] {
            store
                .conn
                .execute(
                    "INSERT INTO recs(rid, id, kind, title, body, paths, tags, links, active, hash, eh) \
                     VALUES(?1, ?2, 'decision', 't', 'b', '[]', '[]', '[]', 1, ?1, ?3)",
                    params![rid, format!("dec-{rid:06}"), eh],
                )
                .unwrap();
        }

        SCORED.set(0);
        let top3 = vsearch(
            &store,
            "SELECT rid, eh FROM recs WHERE active=1 AND eh IS NOT NULL",
            &q,
            3,
            0.2,
        )
        .unwrap();
        assert_eq!(top3, vec![1, 2, 3], "exact ties must break by ascending id");
        assert_eq!(
            SCORED.get(),
            3,
            "each unique referenced emb vector must be scored once (3 unique, not 6 rows)"
        );

        // Full depth: all 6 rows returned in exact `(score DESC, id ASC)` order.
        SCORED.set(0);
        let top6 = vsearch(
            &store,
            "SELECT rid, eh FROM recs WHERE active=1 AND eh IS NOT NULL",
            &q,
            6,
            0.2,
        )
        .unwrap();
        assert_eq!(top6, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(SCORED.get(), 3);

        // vsearch_code scores shared vectors across syms and files once in one pass.
        store
            .conn
            .execute(
                "INSERT INTO files(id, path, hash, size, mtime, lang, lines, doc, tokens, eh) \
                 VALUES(10, 'src/a.rs', 1, 1, 1, 'rust', 1, '', X'', ?1), \
                       (20, 'src/b.rs', 2, 1, 1, 'rust', 1, '', X'', ?2)",
                params![h_a, h_b],
            )
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO syms(id, file, name, kind, sig, line, exported, doc, eh) \
                 VALUES(1, 10, 'a', 'fn', 'fn a()', 1, 1, '', ?1), \
                       (2, 20, 'b', 'fn', 'fn b()', 1, 1, '', ?2), \
                       (3, 10, 'c', 'fn', 'fn c()', 2, 1, '', ?1)",
                params![h_a, h_b],
            )
            .unwrap();
        SCORED.set(0);
        let (sh, fh) = vsearch_code(&store, &q, 3, 0.2, 2, 0.2).unwrap();
        assert_eq!(sh, vec![1, 2, 3]);
        assert_eq!(fh, vec![10, 20]);
        assert_eq!(
            SCORED.get(),
            2,
            "syms and files sharing h_a and h_b must be scored only once per unique hash"
        );

        // When `emb` is much larger than `wanted` (wanted.len() * 8 < emb_count),
        // `vsearch` uses sorted PK lookups and returns the exact same ranking.
        for extra in 1_000_i64..1_040 {
            store
                .conn
                .execute(
                    "INSERT INTO emb(h, v) VALUES(?1, ?2)",
                    params![extra, v_mid],
                )
                .unwrap();
        }
        SCORED.set(0);
        let pk_top6 = vsearch(
            &store,
            "SELECT rid, eh FROM recs WHERE active=1 AND eh IS NOT NULL",
            &q,
            6,
            0.2,
        )
        .unwrap();
        assert_eq!(pk_top6, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(SCORED.get(), 3);
    }

    #[test]
    fn vsearch_ignores_nan_and_inf_corrupt_blobs() {
        let store = Store::memory().unwrap();
        let q = Vector::quantize(&[1.0, 0.0, 0.0, 0.0]);
        let v_good = Vector::quantize(&[1.0, 0.0, 0.0, 0.0]);
        let mut v_nan = Vec::with_capacity(8);
        v_nan.extend_from_slice(&f32::NAN.to_le_bytes());
        v_nan.extend_from_slice(&[127, 0, 0, 0]);
        let mut v_inf = Vec::with_capacity(8);
        v_inf.extend_from_slice(&f32::INFINITY.to_le_bytes());
        v_inf.extend_from_slice(&[127, 0, 0, 0]);

        for (h, v) in [(1_i64, v_nan), (2, v_inf), (3, v_good)] {
            store
                .conn
                .execute("INSERT INTO emb(h, v) VALUES(?1, ?2)", params![h, v])
                .unwrap();
            store
                .conn
                .execute(
                    "INSERT INTO recs(rid, id, kind, title, body, paths, tags, links, active, hash, eh) \
                     VALUES(?1, ?2, 'decision', 't', 'b', '[]', '[]', '[]', 1, ?1, ?1)",
                    params![h, format!("dec-{h:06}")],
                )
                .unwrap();
        }

        let hits = vsearch(
            &store,
            "SELECT rid, eh FROM recs WHERE active=1 AND eh IS NOT NULL",
            &q,
            5,
            0.2,
        )
        .unwrap();
        assert_eq!(
            hits,
            vec![3],
            "corrupt NaN/+Inf blobs must not poison TopK::best[0]"
        );
    }
}
