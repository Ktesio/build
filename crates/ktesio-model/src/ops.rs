//! The operations behind both the MCP tools and the CLI commands. Each
//! takes plain args and returns a serializable value, so the two surfaces
//! share one implementation and the same JSON.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;

use serde::{Deserialize, Serialize};

use crate::config::{Config, Tiers};
use crate::error::{Error, Result};
use crate::record::{KTESIO_DIR, Kind, Meta, Record, Repo, heads};

pub const TRACKER_CHOICE: &str = ".ktesio/work-items.json";
pub const TRACKER_QUEUE: &str = ".ktesio/cache/work-items.json";

fn work_item_status(root: &std::path::Path) -> Result<Option<serde_json::Value>> {
    let read = |path: &str| -> Result<Option<serde_json::Value>> {
        crate::stays_in_repo(root, path)?;
        match fs::read(root.join(path)) {
            Ok(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|e| Error::env(format!("{path}: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    };
    let Some(choice) = read(TRACKER_CHOICE)? else {
        return Ok(None);
    };
    let queue = read(TRACKER_QUEUE)?.unwrap_or_default();
    let pending = queue["pending"].as_array().map_or(0, Vec::len);
    Ok(Some(
        serde_json::json!({"provider":choice["provider"],"target":choice["target"],"pending":pending,"last_confirmed":queue["last_confirmed"],"next":if choice["provider"]=="none"{"no external tracker"}else if pending>0{"ktb tracker sync"}else{"check the linked item on resume"}}),
    ))
}

pub fn managed(repo: &Repo) -> Result<bool> {
    crate::stays_in_repo(&repo.root, TRACKER_CHOICE)?;
    Ok(repo.root.join(TRACKER_CHOICE).try_exists()?
        || std::env::var_os("KTESIO_CONTROL_DIR").is_some())
}

/// In managed projects only the runner holding the matching single-use
/// action can launch checks. The host must isolate its account and environment.
/// Return true only after consuming an actual operator grant.
pub fn controlled_verify(repo: &Repo, task: &str) -> Result<bool> {
    if !managed(repo)? {
        return Ok(false);
    }
    let denied = || {
        Error::usage(
            "verification needs a controlled runner; use ktb workflow inspect then execute the approved verify action",
        )
    };
    let dir = std::env::var_os("KTESIO_CONTROL_DIR")
        .map(std::path::PathBuf::from)
        .ok_or_else(denied)?
        .canonicalize()?;
    let id = std::env::var("KTESIO_ACTIVE_ACTION").map_err(|_| denied())?;
    if dir.starts_with(repo.root.canonicalize()?)
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || !crate::lock_held(&dir.join("lock"))
    {
        return Err(denied());
    }
    let info: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join(format!("action-{id}.json")))?)
            .map_err(|_| denied())?;
    let r = &info["request"];
    if info["state"] != "pending"
        || r["action"] != "verify"
        || r["snapshot"]["task"]["id"] != task
        || r["snapshot"]["root"] != serde_json::json!(repo.root.canonicalize()?)
        || r["snapshot"]["head"] != crate::resolve_head(&repo.root)?.unwrap_or_default()
    {
        return Err(denied());
    }
    fs::File::create_new(dir.join(format!("verify-{id}.used"))).map_err(|_| denied())?;
    Ok(true)
}

const LINE_MAX: usize = 120;

#[derive(Debug, Serialize)]
pub struct StatusOut {
    /// The project choice and the last confirmed state, never queued evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_items: Option<serde_json::Value>,
    /// The host making the call, when known.
    pub host: Option<String>,
    /// Tier map for `host`, or for every configured host when unknown.
    pub tiers: BTreeMap<String, Tiers>,
    /// Last synced commit.
    pub synced: Option<String>,
    pub open: Open,
    /// Records that fail format checks.
    pub findings: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub invalid: Vec<String>,
    /// The one thing to do next, and the command for it.
    pub next: crate::progress::Next,
    /// What's left, when asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<crate::progress::Left>,
    /// The repo's `[[status]]` statuses with their counts; none without.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statuses: Option<crate::progress::StatusTable>,
    /// Set when the installed skills and agents don't match this ktb: what to run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<String>,
    /// The newest slice committed on this branch and the lenses for its
    /// review, from commit trailers: the same in every checkout of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<crate::branch::BranchSlice>,
    /// The slice a run stopped last in this checkout, with work left, and
    /// how to go on with it or drop it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    /// Why git gave no answer in a git checkout: nothing counts as cited or
    /// built then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git: Option<String>,
    /// Why this checkout's run state could not be read: an open slice may
    /// be missing here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_state: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusArgs {
    /// Also list unfinished intents and tree signals.
    #[serde(default)]
    pub left: bool,
    /// With `left`: leave out the first `skip` unfinished intents (the next page).
    #[serde(default)]
    pub skip: Option<usize>,
    /// Open slices with a task left, newest first, from local run state;
    /// filled by the caller.
    #[serde(skip)]
    pub slices: Vec<crate::progress::OpenSlice>,
    /// A goal run's open cap question; filled by the caller.
    #[serde(skip)]
    pub ask: Option<crate::progress::CapAsk>,
    /// The slice a run stopped last; filled by the caller.
    #[serde(skip)]
    pub stopped: Option<crate::progress::OpenSlice>,
    /// Why the run state, and so `slices`, could not be read; filled by the
    /// caller.
    #[serde(skip)]
    pub run_state: Option<String>,
    /// Stale-install note; filled by the caller.
    #[serde(skip)]
    pub skills: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Open {
    pub assumptions: usize,
    pub questions: usize,
}

fn superseded(records: &[Record]) -> HashSet<&str> {
    records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect()
}

pub fn status(repo: &Repo, cfg: &Config, host: Option<&str>, a: StatusArgs) -> Result<StatusOut> {
    let loaded = repo.load_for_status()?;
    let open = Open {
        assumptions: loaded.open_assumptions,
        questions: loaded.open_questions
            + a.slices.iter().map(|s| s.questions.len()).sum::<usize>(),
    };
    let records = loaded.records;
    let bad = loaded.bad;
    let tiers = match host.and_then(|h| cfg.tiers.get(h).map(|t| (h, t))) {
        Some((h, t)) => BTreeMap::from([(h.to_string(), t.clone())]),
        None => cfg.tiers.clone(),
    };
    let synced = fs::read_to_string(repo.root.join(KTESIO_DIR).join("cache/synced"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    // The branch's slice comes from git, read while progress runs. A repo
    // with no intent has built nothing to review.
    let intents = records.iter().any(|r| r.meta.kind == Kind::Intent);
    let (mut p, review) = std::thread::scope(|s| {
        let review = intents.then(|| s.spawn(|| crate::branch::on_branch(&repo.root)));
        let p = progress(repo, &records, host, cfg, &a, &open, bad.len());
        (p, review.and_then(|h| h.join().ok().flatten()))
    });
    // Git said nothing: no state of the repo to report, and the next call
    // would hang as long.
    if let Some(e) = &p.git
        && e.fault == crate::GitFault::TimedOut
    {
        return Err(e.clone().into());
    }
    if a.run_state.is_some() {
        p.next
            .why
            .push_str("; an open slice may be missing, as the run state could not be read");
    }
    if a.ask.is_none()
        && a.run_state.is_none()
        && let Some(s) = a
            .slices
            .iter()
            .find(|s| !s.questions.is_empty() && !s.stranded)
    {
        p.next.action = "resolve outstanding decisions".into();
        p.next.cmd = format!("printf '%s' '{{\"slice\":\"{}\"}}' | ktb plan --json", s.id);
        p.next.why = format!(
            "{} questions on {}. Ask the user before dependent work.",
            s.questions.len(),
            s.id
        );
    }
    // Status stays usable for diagnosis, even when a link leaves the checkout.
    let work_items = work_item_status(&repo.root)
        .unwrap_or_else(|e| Some(serde_json::json!({"state":"unavailable","next":e.to_string()})));
    if let Some(items) = &work_items
        && p.next.cmd.starts_with("ktb run ")
    {
        if items["pending"].as_u64().unwrap_or_default() > 0 {
            p.next.action = "reconcile queued work before dependent actions".into();
            p.next.cmd = "ktb tracker sync".into();
        } else {
            p.next.action = "inspect the plan in the controlled runner".into();
            p.next.cmd = "ktb tracker status".into();
        }
        p.next.why =
            "Check the destination, then use ktb workflow inspect TASK for the active task.".into();
    }
    Ok(StatusOut {
        work_items,
        run_state: a.run_state,
        host: host.map(str::to_string),
        tiers,
        synced,
        open,
        next: p.next,
        left: p.left,
        statuses: p.table,
        // Installed, but not checked out: the next step brings them back.
        skills: a.skills.filter(|_| !p.hidden),
        review,
        stopped: p.stopped,
        git: p
            .git
            .filter(|_| crate::in_git(&repo.root))
            .map(|e| e.to_string()),
        findings: bad.len(),
        invalid: bad
            .into_iter()
            .take(10)
            .map(|(p, e)| format!("{p}: {e}"))
            .collect(),
    })
}

fn progress(
    repo: &Repo,
    records: &[Record],
    host: Option<&str>,
    cfg: &Config,
    a: &StatusArgs,
    open: &Open,
    findings: usize,
) -> crate::progress::Progress {
    crate::progress::progress(
        &repo.root,
        records,
        crate::progress::ProgressArgs {
            // Skill syntax: the host in use, else the only one configured.
            host: host.or_else(|| {
                (cfg.tiers.len() == 1)
                    .then(|| cfg.tiers.keys().next().map(String::as_str))
                    .flatten()
            }),
            left: a.left,
            skip: a.skip.unwrap_or(0),
            slices: a.slices.clone(),
            stopped: a.stopped.clone(),
            ask: a.ask.clone().map(|c| crate::progress::CapAsk {
                wait_s: cfg.run.cap_wait_s,
                ..c
            }),
            findings,
            questions: open.questions,
            assumptions: open.assumptions,
            index_skip: &cfg.index.skip,
            copilot: host == Some("copilot") || cfg.tiers.contains_key("copilot"),
        },
    )
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecallArgs {
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    pub kind: Option<Kind>,
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub limit: Option<usize>,
    /// Leave out the first `skip` matches: the next page.
    #[serde(default)]
    pub skip: Option<usize>,
    /// Hybrid search over records; resolved to ids by the index before
    /// this function sees the args.
    #[serde(default)]
    pub text: Option<String>,
    /// The ids are a search's best matches, one past the page fetched to
    /// tell whether more exist; set by the caller with `limit`.
    #[serde(skip)]
    pub searched: bool,
    /// Walk the record graph from this id (links both ways).
    #[serde(default)]
    pub from: Option<String>,
    /// Follow only this link type (implements, depends_on, touches, verified_by, supersedes).
    #[serde(default)]
    pub edge: Option<String>,
    /// Hops from `from`; default 2, at most 4.
    #[serde(default)]
    pub depth: Option<u32>,
}

/// Ids reachable from `from` within `depth` hops over record links and
/// supersedes edges, in either direction. Nearest first, `from` included.
/// A link to a superseded record leads to its live head ([`heads`]); the
/// superseded record still leads back to what links it.
fn walk(
    all: &[Record],
    heads: &HashMap<String, String>,
    from: &str,
    edge: Option<&str>,
    depth: u32,
) -> Vec<String> {
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for r in all {
        let a = r.meta.id.as_str();
        let links = r.meta.links.iter().filter_map(|l| l.split_once(':'));
        let sup = r.meta.supersedes.iter().map(|s| ("supersedes", s.as_str()));
        for (rel, b) in links.chain(sup) {
            if edge.is_none_or(|e| e == rel) {
                let to = match heads.get(b) {
                    Some(h) if rel != "supersedes" => {
                        adj.entry(b).or_default().push(a);
                        h.as_str()
                    }
                    _ => b,
                };
                adj.entry(a).or_default().push(to);
                adj.entry(to).or_default().push(a);
            }
        }
    }
    let mut seen: Vec<String> = vec![from.to_string()];
    let mut frontier = vec![from];
    for _ in 0..depth.min(4) {
        let mut next = Vec::new();
        for n in frontier {
            for &m in adj.get(n).map(Vec::as_slice).unwrap_or(&[]) {
                if !seen.iter().any(|s| s == m) {
                    seen.push(m.to_string());
                    next.push(m);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        next.sort_unstable();
        frontier = next;
    }
    seen
}

#[derive(Debug, Serialize)]
pub struct RecallItem {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub path: String,
    /// First body line, cut to 120 bytes (summary form).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// Whole body (full form).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub supersedes: Vec<String>,
    /// Tags (full form), e.g. an imported intent's `status-done`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub superseded: bool,
    /// Links that name a superseded record, each as `rel:old -> head`:
    /// readers (walks, `status`, `pack`) follow them to the live head.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub followed: Vec<String>,
    /// Read-only shared memory provenance (`shared:<label>`), omitted for local records.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provenance: String,
}

#[derive(Debug, Serialize)]
pub struct RecallOut {
    pub records: Vec<RecallItem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// Matching records after this page, left out by `limit` or the reply budget.
    #[serde(skip_serializing_if = "is_zero")]
    pub more: usize,
    /// Matching records in all, when the reply is one page of them.
    #[serde(skip_serializing_if = "is_zero")]
    pub total: usize,
    /// Says the reply is a page: which records of how many, and the `skip`
    /// of the next page.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// Git did not list the files, so a text search read the index as last
    /// synced; with git's words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    /// Why a text search read the index as last synced: the cache can't be
    /// written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale: Option<String>,
}

/// A text search's page size (default 10) and how many matches to fetch
/// for it: the pages before it, the page, and one more to tell whether
/// more exist.
pub fn search_window(limit: Option<usize>, skip: Option<usize>) -> (usize, usize) {
    let page = limit.unwrap_or(10).clamp(1, SEARCH_MAX);
    let fetch = page.saturating_add(skip.unwrap_or(0)).saturating_add(1);
    (page, fetch.min(SEARCH_MAX))
}

/// Matches a text search ranks at most; its pages end there.
const SEARCH_MAX: usize = 1_000;

/// `"21-40 of 45, next skip 40"`, or empty when nothing was left out.
pub fn page_note(skip: usize, shown: usize, total: usize) -> String {
    if skip == 0 && shown >= total {
        return String::new();
    }
    let end = skip + shown;
    let span = if shown == 0 {
        format!("none after {skip}")
    } else {
        format!("{}-{end}", skip + 1)
    };
    if end < total {
        format!("{span} of {total}, next skip {end}")
    } else {
        format!("{span} of {total}, last page")
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn first_line(body: &str) -> Option<String> {
    let l = body.lines().map(str::trim).find(|l| !l.is_empty())?;
    if l.len() <= LINE_MAX {
        return Some(l.to_string());
    }
    let mut end = LINE_MAX - 3;
    while !l.is_char_boundary(end) {
        end -= 1;
    }
    Some(format!("{}...", &l[..end]))
}

fn item(r: Record, full: bool, superseded: bool, heads: &HashMap<String, String>) -> RecallItem {
    let Record {
        meta, body, path, ..
    } = r;
    // A superseded record's links are history: nothing reads them.
    let followed = meta
        .links
        .iter()
        .filter(|_| !superseded)
        .filter_map(|l| {
            let (rel, id) = l.split_once(':')?;
            heads.get(id).map(|h| format!("{rel}:{id} -> {h}"))
        })
        .collect();
    RecallItem {
        followed,
        line: if full { None } else { first_line(&body) },
        body: if full { Some(body) } else { None },
        links: if full { meta.links } else { Vec::new() },
        supersedes: if full { meta.supersedes } else { Vec::new() },
        tags: if full { meta.tags } else { Vec::new() },
        id: meta.id,
        kind: meta.kind,
        title: meta.title,
        path,
        superseded,
        provenance: String::new(),
    }
}

/// Like [`recall`], also consulting read-only `[memory] shared` repositories
/// for `Decision`, `Contract`, and `Lesson` records with explicit
/// `shared:<label>` provenance (int-jqm6yp#ac2). Local repo records always
/// take precedence on identical IDs.
pub fn recall_with_shared(
    repo: &Repo,
    cfg: &Config,
    args: RecallArgs,
    reply_tokens: u32,
) -> Result<RecallOut> {
    if cfg.memory.shared.is_empty() {
        return recall(repo, args, reply_tokens);
    }
    let shared = crate::shared::load_shared(&repo.root, cfg);
    if shared.records.is_empty() {
        return recall(repo, args, reply_tokens);
    }
    let shared_by_id: HashMap<String, (&Record, &str)> = shared
        .records
        .iter()
        .map(|sr| {
            (
                sr.record.meta.id.clone(),
                (&sr.record, sr.provenance.as_str()),
            )
        })
        .collect();

    let kind_filter = args.kind;
    let full = args.full;
    let query = args.text.clone();
    let by_name = !args.ids.is_empty() || args.from.is_some();
    let mut out = if let Some(f) = args.from.clone() {
        // Allow `--from` to start at a shared record ID too.
        match recall(repo, args, reply_tokens) {
            Ok(o) => o,
            Err(_) if shared_by_id.contains_key(&f) => {
                let (r, prov) = shared_by_id[&f];
                let mut it = item(r.clone(), full, false, &HashMap::new());
                it.provenance = prov.to_string();
                return Ok(RecallOut {
                    records: vec![it],
                    missing: Vec::new(),
                    more: 0,
                    total: 0,
                    page: String::new(),
                    warning: None,
                    stale: None,
                });
            }
            Err(e) => return Err(e),
        }
    } else {
        recall(repo, args, reply_tokens)?
    };

    let mut seen: HashSet<String> = out.records.iter().map(|r| r.id.clone()).collect();
    // 1. Resolve any requested IDs not found locally from shared memory.
    if !out.missing.is_empty() {
        let mut still_missing = Vec::new();
        for id in std::mem::take(&mut out.missing) {
            if let Some(&(r, prov)) = shared_by_id.get(&id) {
                let mut it = item(r.clone(), full, false, &HashMap::new());
                it.provenance = prov.to_string();
                seen.insert(it.id.clone());
                out.records.push(it);
            } else {
                still_missing.push(id);
            }
        }
        out.missing = still_missing;
    }
    // 2. Append matching shared records for text search or kind/all listings.
    let extra: Vec<&crate::shared::SharedRecord> = if let Some(q) = query.as_deref() {
        crate::shared::search_shared(&shared.records, q)
    } else if !by_name {
        shared
            .records
            .iter()
            .filter(|sr| kind_filter.is_none_or(|k| sr.record.meta.kind == k))
            .collect()
    } else {
        Vec::new()
    };
    let cap = reply_tokens as usize * 7 / 2;
    let mut used: usize = out
        .records
        .iter()
        .map(|it| serde_json::to_string(it).map(|s| s.len()).unwrap_or(0) + 1)
        .sum::<usize>()
        + 64;
    for sr in extra {
        if !seen.insert(sr.record.meta.id.clone()) {
            continue;
        }
        let mut it = item(sr.record.clone(), full, false, &HashMap::new());
        it.provenance = sr.provenance.clone();
        let len = serde_json::to_string(&it).map(|s| s.len()).unwrap_or(0) + 1;
        if used + len > cap && !out.records.is_empty() {
            out.more += 1;
            continue;
        }
        used += len;
        out.records.push(it);
    }
    Ok(out)
}

/// By ids (any state), or by kind / everything (active records only).
/// The reply is cut to `reply_tokens` (estimated) and reports what it left
/// out; `skip` pages through the rest. Ids asked for by name are all
/// returned unless `limit` or the budget cuts them; a listing stops at 20.
pub fn recall(repo: &Repo, args: RecallArgs, reply_tokens: u32) -> Result<RecallOut> {
    let by_name = !args.ids.is_empty() || args.from.is_some();
    let limit = args
        .limit
        .unwrap_or(if by_name { usize::MAX } else { 20 })
        .max(1);
    let skip = args.skip.unwrap_or(0);
    let (picked, missing, gone, heads) = if args.from.is_none() && !args.ids.is_empty() {
        let r = repo.recall_ids(&args.ids)?;
        (r.records, r.missing, r.superseded, r.heads)
    } else {
        let (all, _bad) = repo.load(&Kind::ALL)?;
        let gone: HashSet<String> = superseded(&all).into_iter().map(str::to_string).collect();
        let heads = heads(&all);
        let mut args_ids = args.ids;
        if let Some(f) = args.from {
            if !all.iter().any(|r| r.meta.id == f) {
                return Err(Error::usage(format!("unknown record {f}")));
            }
            for id in walk(
                &all,
                &heads,
                &f,
                args.edge.as_deref(),
                args.depth.unwrap_or(2),
            ) {
                if !args_ids.contains(&id) {
                    args_ids.push(id);
                }
            }
        }
        let mut missing = Vec::new();
        let picked: Vec<Record> = if args_ids.is_empty() {
            all.into_iter()
                .filter(|r| args.kind.is_none_or(|k| r.meta.kind == k))
                .filter(|r| !gone.contains(&r.meta.id))
                .collect()
        } else {
            let mut by_id: BTreeMap<String, Record> =
                all.into_iter().map(|r| (r.meta.id.clone(), r)).collect();
            let mut v = Vec::new();
            for id in &args_ids {
                match by_id.remove(id) {
                    Some(r) => v.push(r),
                    None => missing.push(id.clone()),
                }
            }
            v
        };
        (picked, missing, gone, heads)
    };
    let cap = reply_tokens as usize * 7 / 2; // bytes, matching est_tokens
    let total = picked.len();
    let mut used = 64;
    let mut records = Vec::new();
    for r in picked.into_iter().skip(skip).take(limit) {
        let sup = gone.contains(&r.meta.id);
        let it = item(r, args.full, sup, &heads);
        let len = serde_json::to_string(&it).map(|s| s.len()).unwrap_or(0) + 1;
        if used + len > cap && !records.is_empty() {
            break;
        }
        used += len;
        records.push(it);
    }
    let shown = records.len();
    let more = total.saturating_sub(skip + shown);
    if args.searched && more > 0 {
        // A search has no fixed total: say only that more matched.
        let end = skip + shown;
        return Ok(RecallOut {
            records,
            missing,
            more: 0,
            total: 0,
            page: format!("{}-{end} of more matches, next skip {end}", skip + 1),
            warning: None,
            stale: None,
        });
    }
    let page = page_note(skip, shown, total);
    Ok(RecallOut {
        records,
        missing,
        more,
        total: if page.is_empty() { 0 } else { total },
        page,
        warning: None,
        stale: None,
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordArgs {
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default)]
    pub supersedes: Vec<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub source: String,
    /// `None` takes it from the superseded records; `Some("")` writes none.
    #[serde(default, rename = "ref")]
    pub tracker: Option<String>,
    #[serde(default)]
    pub check: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub leash: Option<u32>,
    /// With `supersedes`: write only what was given, taking nothing from
    /// the superseded records.
    #[serde(default)]
    pub fresh: bool,
    /// The caller copied `source`, `paths` and `ref` from the one record
    /// it supersedes (a restatement), so there is nothing to carry and
    /// `record` reads no records to find that out: a bulk restatement
    /// parses the kind once, not once per record. Never set from input.
    #[serde(skip)]
    pub copied: bool,
}

#[derive(Debug, Serialize)]
pub struct RecordOut {
    pub id: String,
    pub path: String,
    /// An active record of this kind already had this title: its id is
    /// returned and nothing is written.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub existing: bool,
    /// What a superseding record took from the records it replaces.
    #[serde(skip_serializing_if = "Inherited::is_empty")]
    pub inherited: Inherited,
    /// What was built on each decision this one supersedes. Filled by
    /// `ktesio_guard::record`, which the CLI and MCP call; not by `record`,
    /// so an import that supersedes many records runs no git per record.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub built_on: Vec<crate::impact::BuiltOn>,
}

/// Fields `record` filled from the superseded records, as written.
#[derive(Debug, Default, Serialize)]
pub struct Inherited {
    #[serde(rename = "ref", skip_serializing_if = "String::is_empty")]
    pub tracker: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
}

impl Inherited {
    pub fn is_empty(&self) -> bool {
        self.tracker.is_empty() && self.source.is_empty() && self.paths.is_empty()
    }
}

fn norm_title(t: &str) -> String {
    t.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['.', '!'])
        .to_lowercase()
}

/// What a superseding record takes from the records it replaces, for each
/// field the call left empty: their `paths` merged in order, and their
/// `source` and `ref` when they hold one value between them (the source
/// only while no other live record of the kind has it). Only records
/// of the same kind are read, so a document's source stays on its record
/// and does not move onto, say, the decision that drops it. An empty `ref`
/// given is kept empty. Returns what was taken, for the reply.
fn carry(repo: &Repo, a: &mut RecordArgs) -> Result<Inherited> {
    let mut got = Inherited::default();
    if a.fresh || a.copied || a.supersedes.is_empty() {
        return Ok(got);
    }
    if !a.source.is_empty() && a.tracker.is_some() && !a.paths.is_empty() {
        return Ok(got);
    }
    let (all, _) = repo.load(&[a.kind])?;
    // In the order given, so merged paths do not depend on the ids.
    let old: Vec<&Record> = a
        .supersedes
        .iter()
        .filter_map(|id| all.iter().find(|r| &r.meta.id == id))
        .collect();
    let one = |f: fn(&Record) -> &str| -> String {
        let mut v: Vec<&str> = old.iter().map(|r| f(r)).filter(|s| !s.is_empty()).collect();
        v.sort_unstable();
        v.dedup();
        match v[..] {
            [s] => s.to_string(),
            _ => String::new(),
        }
    };
    if a.source.is_empty() {
        // One live record per source: a second record that supersedes the
        // same one (a split, a retry) does not claim the document too.
        let gone = superseded(&all);
        let src = one(|r| &r.meta.source);
        let loc = |s: &str| s.rsplit_once('#').map_or(s, |x| x.0).to_string();
        let held = all.iter().any(|r| {
            !gone.contains(r.meta.id.as_str())
                && !a.supersedes.contains(&r.meta.id)
                && !r.meta.source.is_empty()
                && loc(&r.meta.source) == loc(&src)
        });
        if !held {
            a.source = src;
            got.source = a.source.clone();
        }
    }
    if a.tracker.is_none() {
        got.tracker = one(|r| &r.meta.tracker);
        a.tracker = Some(got.tracker.clone());
    }
    if a.paths.is_empty() {
        for p in old.iter().flat_map(|r| &r.meta.paths) {
            if !a.paths.contains(p) {
                a.paths.push(p.clone());
            }
        }
        got.paths = a.paths.clone();
    }
    Ok(got)
}

impl RecordArgs {
    /// Author submission through the CLI or MCP. Imported and generated
    /// bodies use record() directly so a batch cannot fail partway here.
    pub fn submit(self, repo: &Repo) -> Result<RecordOut> {
        write_record(repo, self, true)
    }
}

pub fn record(repo: &Repo, a: RecordArgs) -> Result<RecordOut> {
    write_record(repo, a, false)
}

fn write_record(repo: &Repo, mut a: RecordArgs, submitted: bool) -> Result<RecordOut> {
    if !repo.root.join(KTESIO_DIR).is_dir() {
        return Err(Error::env("no .ktesio/ folder; run `ktb init`"));
    }
    // A title that does not fit is refused, never cut: a cut moved its
    // tail into the body, where it read as a broken first line (#273).
    let title = a.title.trim().to_string();
    let max = crate::record::MAX_TITLE;
    if title.contains('\n') {
        return Err(Error::usage(format!(
            "the title must be one line of at most {max} bytes: put the other lines in the body"
        )));
    }
    if title.len() > max {
        return Err(Error::usage(format!(
            "the title is {} bytes, over the {max} allowed: shorten it and put the detail in the body",
            title.len()
        )));
    }
    // A record of the same kind takes what it supersedes further: fields,
    // and a restatement the text. One of another kind (a decision that drops
    // an intent), or a fresh one, takes nothing that could be cut short.
    if !a.fresh {
        let same = |id: &&String| Kind::from_id(id) == Some(a.kind);
        let old: Vec<String> = a.supersedes.iter().filter(same).cloned().collect();
        repo.refuse_rewrite(&old).map_err(|e| match (a.copied, e) {
            (false, Error::Env(m)) => Error::env(format!(
                "{m}, or record it fresh (`--fresh`, MCP `fresh: true`) to take nothing from it"
            )),
            (_, e) => e,
        })?;
    }
    let inherited = carry(repo, &mut a)?;
    let mut body = a.body;
    let meta = Meta {
        id: String::new(),
        kind: a.kind,
        title,
        created: String::new(),
        links: a.links,
        supersedes: a.supersedes,
        paths: a.paths,
        tags: a.tags,
        subject: a.subject.trim().to_string(),
        source: a.source,
        tracker: a.tracker.unwrap_or_default(),
        check: a.check,
        severity: a.severity,
        confidence: a.confidence,
        leash: a.leash,
    };
    // The same record twice (a host that records a choice in two steps)
    // would split recall and leashes between two ids. Imported records are
    // matched by their source instead: two documents may share a title.
    if meta.supersedes.is_empty() && meta.source.is_empty() {
        let (all, _) = repo.load(&[meta.kind])?;
        let gone: std::collections::BTreeSet<&str> = all
            .iter()
            .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
            .collect();
        let want = norm_title(&meta.title);
        if let Some(r) = all
            .iter()
            .find(|r| !gone.contains(r.meta.id.as_str()) && norm_title(&r.meta.title) == want)
        {
            return Ok(RecordOut {
                id: r.meta.id.clone(),
                path: r.path.clone(),
                existing: true,
                inherited: Inherited::default(),
                built_on: Vec::new(),
            });
        }
    }
    // Match record::render's trim, retaining the original line numbers.
    if submitted && !a.copied && body.len() <= crate::record::MAX_BODY {
        if body.contains("\r\n") {
            body = body.replace("\r\n", "\n");
        }
        let leading = &body[..body.len() - body.trim_start().len()];
        let offset = leading.matches('\n').count();
        for (i, line) in body.trim().split('\n').enumerate() {
            let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
            if line.ends_with([' ', '\t', '\r']) || indent.contains(" \t") {
                return Err(Error::usage(format!(
                    "whitespace on body line {} would fail git diff --check: remove trailing spaces, tabs or carriage returns and spaces before indentation tabs, then resubmit the body. Use a backslash for a Markdown line break. Nothing was written",
                    offset + i + 1
                )));
            }
        }
    }
    let r = repo.create(meta, &body)?;
    Ok(RecordOut {
        id: r.meta.id,
        path: r.path,
        existing: false,
        inherited,
        built_on: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp_repo(name: &str) -> Repo {
        let d: PathBuf =
            std::env::temp_dir().join(format!("ktesio-ops-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join(KTESIO_DIR)).unwrap();
        Repo::new(d)
    }

    fn rec(repo: &Repo, kind: Kind, title: &str, sup: Vec<String>) -> RecordOut {
        let (confidence, leash) = if kind == Kind::Assumption {
            (Some(0.8), Some(2))
        } else {
            (None, None)
        };
        record(
            repo,
            RecordArgs {
                kind,
                title: title.into(),
                body: format!("{title} body\nsecond line"),
                links: vec![],
                supersedes: sup,
                confidence,
                leash,
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn same_title_twice_returns_the_first() {
        let repo = tmp_repo("dedup");
        let _rm = Rm(repo.root.clone());
        let a = rec(
            &repo,
            Kind::Decision,
            "Selector `k!=v` matches a Run without k",
            vec![],
        );
        let b = rec(
            &repo,
            Kind::Decision,
            "selector `k!=v`  matches a run without k.",
            vec![],
        );
        assert!(b.existing && b.id == a.id);
        // Superseding with the same title is a new record.
        let c = rec(
            &repo,
            Kind::Decision,
            "Selector `k!=v` matches a Run without k",
            vec![a.id.clone()],
        );
        assert!(!c.existing && c.id != a.id);
        // Another kind is another record.
        assert!(
            !rec(
                &repo,
                Kind::Lesson,
                "Selector `k!=v` matches a Run without k",
                vec![]
            )
            .existing
        );
    }

    #[test]
    fn record_recall_status() {
        let repo = tmp_repo("rrs");
        let _rm = Rm(repo.root.clone());
        let a = rec(&repo, Kind::Assumption, "Export is CSV only", vec![]);
        let q = rec(&repo, Kind::Question, "Which locales?", vec![]);
        let d = rec(
            &repo,
            Kind::Decision,
            "Export is CSV only",
            vec![a.id.clone()],
        );
        assert!(a.path.starts_with(".ktesio/assumptions/asm-"));

        let cfg = Config::default();
        let s = status(&repo, &cfg, None, StatusArgs::default()).unwrap();
        assert_eq!(
            (s.open.assumptions, s.open.questions, s.findings),
            (0, 1, 0)
        );

        let out = recall(
            &repo,
            RecallArgs {
                kind: Some(Kind::Assumption),
                ..Default::default()
            },
            2000,
        )
        .unwrap();
        assert!(out.records.is_empty(), "superseded assumption is hidden");

        let out = recall(
            &repo,
            RecallArgs {
                ids: vec![a.id.clone(), "dec-zzzzzz".into()],
                ..Default::default()
            },
            2000,
        )
        .unwrap();
        assert!(out.records[0].superseded);
        assert_eq!(out.missing, ["dec-zzzzzz"]);

        let out = recall(
            &repo,
            RecallArgs {
                ids: vec![d.id.clone()],
                full: true,
                ..Default::default()
            },
            2000,
        )
        .unwrap();
        assert_eq!(
            out.records[0].body.as_deref(),
            Some("Export is CSV only body\nsecond line")
        );
        assert_eq!(out.records[0].supersedes, std::slice::from_ref(&a.id));

        let out = recall(
            &repo,
            RecallArgs {
                limit: Some(1),
                ..Default::default()
            },
            2000,
        )
        .unwrap();
        assert_eq!((out.records.len(), out.more), (1, 1));
        let _ = q;

        fs::write(repo.root.join(".ktesio/decisions/dec-broken.md"), "nope").unwrap();
        assert_eq!(
            status(&repo, &cfg, None, StatusArgs::default())
                .unwrap()
                .findings,
            1
        );
    }

    #[test]
    fn superseding_carries_source_ref_and_paths() {
        let repo = tmp_repo("carry");
        let _rm = Rm(repo.root.clone());
        let new = |title: &str, a: RecordArgs| {
            record(
                &repo,
                RecordArgs {
                    kind: Kind::Intent,
                    title: title.into(),
                    body: "body".into(),
                    ..a
                },
            )
            .unwrap()
        };
        let meta = |id: &str| {
            let (all, _) = repo.load(&Kind::ALL).unwrap();
            all.into_iter().find(|r| r.meta.id == id).unwrap().meta
        };
        let old = new(
            "Spec",
            RecordArgs {
                source: "docs/spec.md#0badc0de".into(),
                tracker: Some("LIN-1".into()),
                paths: vec!["src/a.rs".into()],
                ..Default::default()
            },
        );
        // int-98a8pj#ac1: nothing given, so all three come from the old record.
        let b = new(
            "Spec, rewritten",
            RecordArgs {
                supersedes: vec![old.id.clone()],
                ..Default::default()
            },
        );
        let m = meta(&b.id);
        assert_eq!(
            (m.source.as_str(), m.tracker.as_str(), &m.paths[..]),
            (
                "docs/spec.md#0badc0de",
                "LIN-1",
                &["src/a.rs".to_string()][..]
            )
        );
        // What the call sets wins, field by field.
        let c = new(
            "Spec, moved",
            RecordArgs {
                supersedes: vec![b.id.clone()],
                paths: vec!["src/b.rs".into()],
                tracker: Some("LIN-2".into()),
                ..Default::default()
            },
        );
        let m = meta(&c.id);
        assert_eq!(
            (m.source.as_str(), m.tracker.as_str(), &m.paths[..]),
            (
                "docs/spec.md#0badc0de",
                "LIN-2",
                &["src/b.rs".to_string()][..]
            )
        );
        // int-98a8pj#ac2: `fresh` writes only what was given.
        let d = new(
            "Spec, from scratch",
            RecordArgs {
                supersedes: vec![c.id.clone()],
                fresh: true,
                ..Default::default()
            },
        );
        let m = meta(&d.id);
        assert!(m.source.is_empty() && m.tracker.is_empty() && m.paths.is_empty());
        // A split: the first part takes the source, the second leaves it,
        // so one live record answers for the document.
        let whole = new(
            "Whole",
            RecordArgs {
                source: "docs/whole.md#00000003".into(),
                tracker: Some("LIN-3".into()),
                ..Default::default()
            },
        );
        let part = |t: &str| {
            new(
                t,
                RecordArgs {
                    supersedes: vec![whole.id.clone()],
                    ..Default::default()
                },
            )
        };
        let (p1, p2) = (part("Part one"), part("Part two"));
        assert_eq!(meta(&p1.id).source, "docs/whole.md#00000003");
        assert!(meta(&p2.id).source.is_empty());
        assert_eq!(meta(&p2.id).tracker, "LIN-3");
        // Two sources between the superseded records: paths merge, the
        // source is left out. Another kind is not read at all.
        let x = new(
            "X",
            RecordArgs {
                source: "docs/x.md#00000001".into(),
                paths: vec!["src/x.rs".into()],
                ..Default::default()
            },
        );
        let y = new(
            "Y",
            RecordArgs {
                source: "docs/y.md#00000002".into(),
                paths: vec!["src/y.rs".into(), "src/x.rs".into()],
                ..Default::default()
            },
        );
        let both = new(
            "X and Y",
            RecordArgs {
                supersedes: vec![x.id.clone(), y.id.clone()],
                ..Default::default()
            },
        );
        let m = meta(&both.id);
        assert!(m.source.is_empty());
        assert_eq!(m.paths, ["src/x.rs", "src/y.rs"]);
        let dropped = record(
            &repo,
            RecordArgs {
                kind: Kind::Decision,
                title: "Dropped: X and Y".into(),
                body: "body".into(),
                supersedes: vec![both.id.clone()],
                ..Default::default()
            },
        )
        .unwrap();
        assert!(meta(&dropped.id).paths.is_empty());
    }

    #[test]
    fn record_rejects_unknown_refs() {
        let repo = tmp_repo("refs");
        let _rm = Rm(repo.root.clone());
        let r = record(
            &repo,
            RecordArgs {
                kind: Kind::Decision,
                title: "x".into(),
                body: String::new(),
                links: vec!["depends_on:int-aaaaaa".into()],
                supersedes: vec![],
                ..Default::default()
            },
        );
        assert!(matches!(r, Err(Error::Usage(m)) if m.contains("unknown record")));
    }

    #[test]
    fn reply_budget_cuts() {
        let repo = tmp_repo("budget");
        let _rm = Rm(repo.root.clone());
        for i in 0..30 {
            rec(
                &repo,
                Kind::Lesson,
                &format!("Lesson number {i} with a fairly long title to fill bytes"),
                vec![],
            );
        }
        let out = recall(
            &repo,
            RecallArgs {
                full: true,
                limit: Some(100),
                ..Default::default()
            },
            200,
        )
        .unwrap();
        let json = serde_json::to_string(&out).unwrap();
        assert!(out.more > 0);
        assert!(
            crate::est_tokens(&json) <= 200,
            "{}",
            crate::est_tokens(&json)
        );
    }
}
