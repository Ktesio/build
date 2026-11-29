//! `plan`: turn a slice's tasks and open calls into a run plan.
//!
//! The planner (a model) only describes tasks and the calls it would make.
//! Rust decides everything else at zero token cost: each task's tier, the
//! host's model and effort for it, inline or subagent, parallel group; and
//! for each call whether to ask, probe or assume, with a leash.

mod guard;
mod route;
pub mod team;

use std::collections::{BTreeSet, HashMap};

use ktesio_model::{Config, Error, Kind, Record, RecordArgs, Repo, Result, path_matches, valid_id};
use ktesio_store::Store;
use ktesio_store::rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub use guard::{CallScore, Cost, Policy, score_call};
pub use route::{Route, Signals, TIERS, rank, route, signals, tier_up};

/// The plan input rules that JSON errors most often break.
pub const PLAN_SHAPE: &str = "depends lists 0-based indexes of earlier tasks; direction is true or false; intent is a record id or empty; pass slice to re-plan an open slice";

/// At most this many questions reach the person per slice.
pub const MAX_ASKS: usize = 3;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TaskIn {
    pub goal: String,
    #[serde(default)]
    pub files: Vec<String>,
    /// A command or test that proves this task done (run first by verify).
    #[serde(default)]
    pub check: String,
    /// Indexes of tasks this one needs first.
    #[serde(default)]
    pub depends: Vec<usize>,
    /// Short task kind (feature, fix, test, refactor, docs, rename, ...).
    #[serde(default)]
    pub kind: String,
    /// Acceptance check ids of the intent this task must satisfy, e.g. ac1.
    #[serde(default)]
    pub acs: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CallIn {
    pub text: String,
    /// How sure the planner is of its answer, 0..1.
    #[serde(default)]
    pub confidence: f64,
    /// Indexes of tasks that build on this call; empty means all.
    #[serde(default)]
    pub depends: Vec<usize>,
    /// Product scope or user-facing behaviour.
    #[serde(default)]
    pub direction: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    /// The answer the planner would pick.
    #[serde(default)]
    pub recommend: String,
    #[serde(default)]
    pub options: Vec<String>,
    /// Subject an answering decision will carry; derived from `text` if empty.
    #[serde(default)]
    pub subject: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TriageIn {
    pub task: usize,
    pub tier: String,
    #[serde(default)]
    pub effort: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlanArgs {
    #[serde(default)]
    pub intent: String,
    #[serde(default)]
    pub tasks: Vec<TaskIn>,
    #[serde(default)]
    pub calls: Vec<CallIn>,
    /// Verdicts from the triage agent for tasks marked needs_triage.
    #[serde(default)]
    pub triage: Vec<TriageIn>,
    /// Tokens spent planning this slice so far, when the host reports them.
    #[serde(default)]
    pub tokens: Option<u64>,
    /// Re-plan an existing slice (triage verdicts, answered questions).
    #[serde(default)]
    pub slice: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TaskOut {
    pub id: String,
    pub goal: String,
    pub kind: String,
    pub tier: String,
    pub model: String,
    pub effort: String,
    /// `subagent` (Claude Code agent), `exec` (headless host command) or `inline`.
    pub run: String,
    /// Agent name or command to run the task with.
    pub with: String,
    pub group: u32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_triage: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub assumptions: Vec<String>,
    /// Active decisions and contracts covering the task's files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub why: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CallOut {
    pub text: String,
    pub policy: Policy,
    pub cost: Cost,
    /// Tasks that may build on it before its branch pauses (assumptions).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leash: Option<u32>,
    /// The assumption or question record written for it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// For an ask: record the answer as a decision with this `subject`, and
    /// the next `plan` on the slice counts the call settled.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub subject: String,
    pub why: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlanOut {
    pub slice: String,
    pub tasks: Vec<TaskOut>,
    pub calls: Vec<CallOut>,
    /// The one question card to show before building, if anything is `ask`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub card: String,
    /// Questions moved to the ledger (not load-bearing now).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ledger: Vec<String>,
}

/// Tags a set of files carries: from `[guard.risk]` and from active records
/// whose paths cover them.
pub fn tags_for(
    cfg: &Config,
    recs: &[(Vec<String>, Vec<String>)],
    files: &[String],
) -> BTreeSet<String> {
    let mut t = BTreeSet::new();
    for (tag, pats) in &cfg.guard.risk {
        if files
            .iter()
            .any(|f| pats.iter().any(|p| path_matches(p, f)))
        {
            t.insert(tag.clone());
        }
    }
    for (paths, tags) in recs {
        if !tags.is_empty()
            && files
                .iter()
                .any(|f| paths.iter().any(|p| path_matches(p, f)))
        {
            t.extend(tags.iter().cloned());
        }
    }
    t
}

/// A short task kind from the goal text when the planner gave none.
pub fn kind_of(goal: &str) -> String {
    let g = goal.to_ascii_lowercase();
    let has = |ws: &[&str]| {
        ws.iter()
            .any(|w| g.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w))
    };
    let k = if has(&["test", "tests", "spec", "coverage"]) {
        "test"
    } else if has(&["rename", "move"]) {
        "rename"
    } else if has(&["refactor", "extract", "split", "simplify", "cleanup"]) {
        "refactor"
    } else if has(&["fix", "bug", "broken", "crash", "regression"]) {
        "fix"
    } else if has(&["doc", "docs", "readme", "comment", "comments", "changelog"]) {
        "docs"
    } else if has(&["migrate", "migration", "schema"]) {
        "migration"
    } else if has(&["config", "ci", "build", "bump", "upgrade", "dependency"]) {
        "chore"
    } else {
        "feature"
    };
    k.into()
}

/// How a tier lands on a host.
pub fn run_for(host: Option<&str>, tier: &str, codex_profiles: bool) -> (String, String) {
    match host {
        Some("claude") => ("subagent".into(), format!("ktb-{tier}")),
        Some("codex") if codex_profiles => {
            ("exec".into(), format!("codex exec --profile ktb-{tier}"))
        }
        _ => ("inline".into(), String::new()),
    }
}

/// Parallel groups: dependency levels, the walking-skeleton task alone in
/// group 0, and no two tasks touching the same file in one group.
fn groups(tasks: &[TaskIn]) -> Vec<u32> {
    let n = tasks.len();
    let mut g = vec![0u32; n];
    for i in 0..n {
        let mut lvl = if i == 0 { 0 } else { 1 };
        for &d in &tasks[i].depends {
            if d < i {
                lvl = lvl.max(g[d] + 1);
            }
        }
        loop {
            let clash = (0..i)
                .any(|j| g[j] == lvl && tasks[j].files.iter().any(|f| tasks[i].files.contains(f)));
            if !clash {
                break;
            }
            lvl += 1;
        }
        g[i] = lvl;
    }
    g
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn st(e: ktesio_store::rusqlite::Error) -> Error {
    Error::env(format!("state: {e}"))
}

/// Plan a slice. Writes the slice and its tasks to the run state, an
/// assumption record per assumed call and a question record per ledgered one.
pub fn plan(
    repo: &Repo,
    cfg: &Config,
    store: &Store,
    host: Option<&str>,
    a: PlanArgs,
) -> Result<PlanOut> {
    if a.tasks.is_empty() && a.calls.is_empty() {
        return Err(Error::usage("plan needs tasks or calls"));
    }
    for (i, t) in a.tasks.iter().enumerate() {
        if t.goal.trim().is_empty() {
            return Err(Error::usage(format!("task {i}: goal is empty")));
        }
        if let Some(d) = t.depends.iter().find(|d| **d >= i) {
            return Err(Error::usage(format!(
                "task {i}: depends on {d}, which is not an earlier task"
            )));
        }
    }
    if !a.intent.is_empty() && (!valid_id(&a.intent) || repo.get(&a.intent)?.is_none()) {
        return Err(Error::usage(format!(
            "unknown intent {}: pass an intent record id (record one first: `ktb record intent`), or leave intent empty",
            a.intent
        )));
    }
    // Teammates' shared outcomes inform routing (a few small files).
    team::load(&repo.root, store)?;
    let (records, _) = repo.load(&Kind::ALL)?;
    if !a.intent.is_empty() && !a.tasks.is_empty() {
        // A goal is built part by part, so commits and checks name the
        // part. Its own checks are planned once its parts are done.
        if let Some(part) = ktesio_model::goal_view(&repo.root, &records, &a.intent)
            .and_then(|v| v.next)
            .filter(|p| p.id != a.intent)
        {
            return Err(Error::usage(format!(
                "{} is a goal; plan its next unfinished part instead: intent {} ({}), or run `ktb run --intent {}`",
                a.intent, part.id, part.title, a.intent
            )));
        }
    }
    // Acceptance ids are stored bare (`ac1`): verify and the prompt add
    // the intent. Each must be one of the intent's own checks.
    let mut a = a;
    if !a.intent.is_empty() {
        let known = records
            .iter()
            .find(|r| r.meta.id == a.intent)
            .map(|r| ktesio_model::acs_of(&r.body))
            .unwrap_or_default();
        for (i, t) in a.tasks.iter_mut().enumerate() {
            let mut bare: Vec<String> = Vec::with_capacity(t.acs.len());
            for ac in &t.acs {
                let b = ktesio_model::ac_bare(ac);
                if !known.iter().any(|k| k == b) {
                    return Err(Error::usage(format!(
                        "task {i}: {ac} is not an acceptance check of {} (it has: {})",
                        a.intent,
                        if known.is_empty() {
                            "none".to_string()
                        } else {
                            known.join(", ")
                        }
                    )));
                }
                if !bare.iter().any(|x| x == b) {
                    bare.push(b.to_string());
                }
            }
            t.acs = bare;
        }
    }
    let gone: BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let rec_tags: Vec<(Vec<String>, Vec<String>)> = records
        .iter()
        .filter(|r| !gone.contains(r.meta.id.as_str()))
        .map(|r| (r.meta.paths.clone(), r.meta.tags.clone()))
        .collect();

    // Planning the same tasks again without `slice` (after answering a card,
    // say) re-plans that open slice instead of copying its tasks.
    let reuse = if a.slice.is_empty() {
        same_plan(store, &a.intent, &a.tasks)?
    } else {
        None
    };
    let replan = !a.slice.is_empty() || reuse.is_some();
    let slice = match (&reuse, a.slice.is_empty()) {
        (Some(s), _) => s.clone(),
        (None, true) => ktesio_model::new_id("slc"),
        (None, false) => a.slice.clone(),
    };
    let base = ktesio_model::git(&repo.root, &["rev-parse", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let tiers = host
        .and_then(|h| cfg.tiers.get(h))
        .or_else(|| cfg.tiers.values().next())
        .cloned();
    let codex_profiles = host == Some("codex")
        && std::env::var_os("HOME")
            .map(|h| {
                std::path::Path::new(&h)
                    .join(".codex/ktb-balanced.config.toml")
                    .is_file()
            })
            .unwrap_or(false);

    // --- Calls: cost of being wrong, then ask / probe / assume.
    let mut calls = Vec::new();
    let mut asks: Vec<(usize, &CallIn, CallScore)> = Vec::new();
    let mut task_asms: HashMap<usize, Vec<String>> = HashMap::new();
    let mut ledger = Vec::new();
    let settled_by: Vec<&Record> = records
        .iter()
        .filter(|r| {
            matches!(r.meta.kind, Kind::Decision | Kind::Contract)
                && !gone.contains(r.meta.id.as_str())
        })
        .collect();
    for (ci, c) in a.calls.iter().enumerate() {
        let gated: Vec<usize> = if c.depends.is_empty() {
            (0..a.tasks.len()).collect()
        } else {
            c.depends.clone()
        };
        let files: Vec<String> = gated
            .iter()
            .filter_map(|i| a.tasks.get(*i))
            .flat_map(|t| t.files.clone())
            .collect();
        let mut tags: BTreeSet<String> = tags_for(cfg, &rec_tags, &files);
        tags.extend(c.tags.iter().cloned());
        let mut sc = score_call(cfg, c, gated.len(), &tags);
        if let Some(d) = settled(&settled_by, &c.text, &files) {
            sc.policy = Policy::Settled;
            sc.why
                .push(format!("settled by {} ({})", d.meta.id, d.meta.title));
            calls.push(CallOut {
                text: c.text.clone(),
                policy: sc.policy,
                cost: sc.cost,
                leash: None,
                id: d.meta.id.clone(),
                subject: String::new(),
                why: sc.why,
            });
            continue;
        }
        let mut out = CallOut {
            text: c.text.clone(),
            policy: sc.policy,
            cost: sc.cost,
            leash: None,
            id: String::new(),
            subject: String::new(),
            why: sc.why.clone(),
        };
        // An assumption this slice alone would use up is certain to pause
        // the run; asking now, with the other questions, is cheaper.
        if sc.policy == Policy::Assume && sc.cost == Cost::Costly && gated.len() as u32 > sc.leash {
            sc.policy = Policy::Ask;
            out.policy = Policy::Ask;
            sc.why.push(format!(
                "{} tasks build on it, more than its leash of {}",
                gated.len(),
                sc.leash
            ));
            out.why = sc.why.clone();
        }
        if sc.policy == Policy::Assume {
            let leash = sc.leash;
            let body = if c.recommend.is_empty() {
                c.text.clone()
            } else {
                format!("{}\n\nAssumed: {}", c.text, c.recommend)
            };
            let r = ktesio_model::record(
                repo,
                RecordArgs {
                    kind: Kind::Assumption,
                    title: clip_title(if c.recommend.is_empty() {
                        &c.text
                    } else {
                        &c.recommend
                    }),
                    body,
                    links: link_intent(&a.intent),
                    paths: dedup(files.clone()),
                    tags: tags.iter().cloned().collect(),
                    confidence: Some(c.confidence.clamp(0.0, 1.0)),
                    leash: Some(leash),
                    ..Default::default()
                },
            )?;
            for i in &gated {
                task_asms.entry(*i).or_default().push(r.id.clone());
            }
            out.leash = Some(leash);
            out.id = r.id;
        }
        if sc.policy == Policy::Ask {
            out.subject = if c.subject.trim().is_empty() {
                subject_of(&c.text)
            } else {
                c.subject.trim().to_string()
            };
            asks.push((ci, c, sc));
        }
        calls.push(out);
    }
    // Only the costliest asks reach the card; the rest wait in the ledger.
    asks.sort_by(|x, y| y.2.weight.cmp(&x.2.weight).then(x.0.cmp(&y.0)));
    let mut card_items = Vec::new();
    for (n, (ci, c, sc)) in asks.iter().enumerate() {
        if n < MAX_ASKS {
            card_items.push((*c, sc.clone()));
        } else {
            let r = ktesio_model::record(
                repo,
                RecordArgs {
                    kind: Kind::Question,
                    title: clip_title(&c.text),
                    body: format!("{}\n\nRecommended: {}", c.text, c.recommend),
                    links: link_intent(&a.intent),
                    tags: c.tags.clone(),
                    ..Default::default()
                },
            )?;
            calls[*ci].id = r.id.clone();
            ledger.push(r.id);
        }
    }
    let card = render_card(&slice, &card_items);

    // --- Tasks: route, then how each tier runs on this host.
    let grp = groups(&a.tasks);
    let triage: HashMap<usize, &TriageIn> = a.triage.iter().map(|t| (t.task, t)).collect();
    let mut tasks = Vec::new();
    let tx = store.conn.unchecked_transaction().map_err(st)?;
    if replan {
        tx.execute(
            "DELETE FROM tasks WHERE slice=?1 AND status='planned'",
            [&slice],
        )
        .map_err(st)?;
    }
    // Untracked files already here are not this slice's work: verify leaves
    // them out of its commits unless a task names them.
    let untracked = if replan {
        String::new()
    } else {
        json(&ktesio_model::untracked(&repo.root))
    };
    tx.execute(
        "INSERT INTO slices(id, intent, at, base, status, planning_tokens, untracked) VALUES(?1, ?2, ?3, ?4, 'open', ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET planning_tokens = planning_tokens + excluded.planning_tokens",
        params![slice, a.intent, now(), base, a.tokens.unwrap_or(0) as i64, untracked],
    )
    .map_err(st)?;
    for tr in &a.triage {
        if let Some(t) = a.tasks.get(tr.task) {
            let kind = if !tr.kind.is_empty() {
                tr.kind.clone()
            } else if !t.kind.is_empty() {
                t.kind.clone()
            } else {
                kind_of(&t.goal)
            };
            if TIERS.contains(&tr.tier.as_str()) {
                tx.execute(
                    "INSERT INTO triage(kind, tier, effort, at) VALUES(?1, ?2, ?3, ?4)
                     ON CONFLICT(kind) DO UPDATE SET tier=excluded.tier, effort=excluded.effort, at=excluded.at",
                    params![kind, tr.tier, tr.effort, now()],
                )
                .map_err(st)?;
            }
        }
    }
    for (i, t) in a.tasks.iter().enumerate() {
        let kind = if !t.kind.is_empty() {
            t.kind.clone()
        } else if let Some(tr) = triage.get(&i).filter(|tr| !tr.kind.is_empty()) {
            tr.kind.clone()
        } else {
            kind_of(&t.goal)
        };
        let tags = tags_for(cfg, &rec_tags, &t.files);
        let sig = signals(store, t, &kind, &tags)?;
        let mut r = route(cfg, &sig, store, &kind)?;
        if let Some(tr) = triage.get(&i) {
            if TIERS.contains(&tr.tier.as_str()) {
                // Triage may raise a floor but never drop below a risk floor.
                if route::rank(&tr.tier) >= route::rank(&r.floor) {
                    r.tier = tr.tier.clone();
                }
                if !tr.effort.is_empty() {
                    r.effort = Some(tr.effort.clone());
                }
                r.needs_triage = false;
                r.why.push("triage verdict".into());
            }
        }
        let (model, effort) = match tiers.as_ref().and_then(|ts| ts.get(&r.tier)) {
            Some(tt) => (
                tt.model.clone(),
                r.effort.clone().unwrap_or_else(|| tt.effort.clone()),
            ),
            None => (
                "default".into(),
                r.effort.clone().unwrap_or_else(|| "medium".into()),
            ),
        };
        let (run, with) = run_for(host, &r.tier, codex_profiles);
        let id = ktesio_model::new_id("tsk");
        let asms = task_asms.remove(&i).unwrap_or_default();
        tx.execute(
            "INSERT INTO tasks(id, slice, idx, goal, files, chk, depends, kind, tier, asms, acs, grp, status)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'planned')",
            params![
                id,
                slice,
                i as i64,
                t.goal,
                json(&t.files),
                t.check,
                json(&t.depends),
                kind,
                r.tier,
                json(&asms),
                json(&t.acs),
                grp[i] as i64
            ],
        )
        .map_err(st)?;
        let decisions: Vec<String> = settled_by
            .iter()
            .filter(|d| {
                t.files.iter().any(|f| {
                    d.meta
                        .paths
                        .iter()
                        .any(|p| path_matches(p, f.trim_start_matches("./")))
                })
            })
            .map(|d| d.meta.id.clone())
            .collect();
        tasks.push(TaskOut {
            decisions,
            id,
            goal: t.goal.clone(),
            kind,
            tier: r.tier.clone(),
            model,
            effort,
            run,
            with,
            group: grp[i],
            needs_triage: r.needs_triage,
            assumptions: asms,
            tags: tags.into_iter().collect(),
            why: r.why,
        });
    }
    tx.commit().map_err(st)?;
    Ok(PlanOut {
        slice,
        tasks,
        calls,
        card,
        ledger,
    })
}

/// The newest open slice of `intent` whose tasks are all still planned and
/// have exactly these goals, in order.
fn same_plan(store: &Store, intent: &str, tasks: &[TaskIn]) -> Result<Option<String>> {
    let mut q = store
        .conn
        .prepare("SELECT id FROM slices WHERE intent=?1 AND status='open' ORDER BY at DESC LIMIT 5")
        .map_err(st)?;
    let ids: Vec<String> = q
        .query_map([intent], |r| r.get(0))
        .map_err(st)?
        .collect::<std::result::Result<_, _>>()
        .map_err(st)?;
    let want: Vec<&str> = tasks.iter().map(|t| t.goal.trim()).collect();
    for id in ids {
        let mut q = store
            .conn
            .prepare("SELECT goal, status FROM tasks WHERE slice=?1 ORDER BY idx")
            .map_err(st)?;
        let have: Vec<(String, String)> = q
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(st)?
            .collect::<std::result::Result<_, _>>()
            .map_err(st)?;
        if !have.is_empty()
            && have.iter().all(|(_, s)| s == "planned")
            && have.iter().map(|(g, _)| g.trim()).eq(want.iter().copied())
        {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// A subject for a call: its first content words, in order. `settled` then
/// finds every one of them in the call's text.
fn subject_of(text: &str) -> String {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 3 && !ktesio_store::STOP.contains(&w.as_str()))
        .take(6)
        .collect::<Vec<_>>()
        .join("-")
}

fn words(s: &str) -> BTreeSet<String> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 3 && !ktesio_store::STOP.contains(&w.as_str()))
        .map(|w| {
            if w.len() > 4 && w.ends_with('s') && !w.ends_with("ss") {
                w[..w.len() - 1].to_string()
            } else {
                w
            }
        })
        .collect()
}

/// An active decision that already answers a call: its subject is named in
/// the call, or it covers the call's files (or all files) and shares most of
/// the call's words.
fn settled<'a>(decs: &[&'a Record], text: &str, files: &[String]) -> Option<&'a Record> {
    let cw = words(text);
    if cw.is_empty() {
        return None;
    }
    let mut best: Option<(usize, &Record)> = None;
    for d in decs {
        let sw = words(&d.meta.subject.replace(['-', '_'], " "));
        if !sw.is_empty() && sw.iter().all(|w| cw.contains(w)) {
            return Some(d);
        }
        let covers = d.meta.paths.is_empty()
            || files
                .iter()
                .any(|f| d.meta.paths.iter().any(|p| path_matches(p, f)));
        if !covers {
            continue;
        }
        let dw = words(&format!("{} {}", d.meta.title, d.meta.subject));
        let n = cw.intersection(&dw).count();
        if n >= 2 && n * 2 >= cw.len() && best.is_none_or(|b| n > b.0) {
            best = Some((n, d));
        }
    }
    best.map(|b| b.1)
}

fn json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "[]".into())
}

fn dedup(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v.dedup();
    v.retain(|p| !p.is_empty() && !p.starts_with('/') && !p.contains(".."));
    v
}

fn link_intent(intent: &str) -> Vec<String> {
    if intent.is_empty() {
        vec![]
    } else {
        vec![format!("depends_on:{intent}")]
    }
}

fn clip_title(s: &str) -> String {
    let l = s.lines().next().unwrap_or("").trim();
    if l.len() <= 110 {
        return l.to_string();
    }
    let mut e = 107;
    while !l.is_char_boundary(e) {
        e -= 1;
    }
    format!("{}...", &l[..e])
}

/// The one question card, rendered by Rust so the model never formats it.
pub fn render_card(slice: &str, items: &[(&CallIn, CallScore)]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut s = format!(
        "Before I build ({slice}), {} question{}:\n",
        items.len(),
        if items.len() == 1 { "" } else { "s" }
    );
    for (n, (c, sc)) in items.iter().enumerate() {
        s.push_str(&format!("{}. {}\n", n + 1, c.text.trim()));
        let mut opts: Vec<String> = c.options.clone();
        if !c.recommend.is_empty() && !opts.iter().any(|o| o == &c.recommend) {
            opts.insert(0, c.recommend.clone());
        }
        for (k, o) in opts.iter().enumerate() {
            let letter = (b'a' + k as u8) as char;
            let rec = if *o == c.recommend {
                " (recommended)"
            } else {
                ""
            };
            s.push_str(&format!("   {letter}) {o}{rec}\n"));
        }
        if !sc.why.is_empty() {
            s.push_str(&format!("   why it matters: {}\n", sc.why.join("; ")));
        }
    }
    s.push_str("Reply with letters (\"1a 2b\"), or \"ok\" for every recommended answer.\n");
    s
}

/// A planned task, as verify needs it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Task {
    pub id: String,
    pub slice: String,
    pub goal: String,
    pub files: Vec<String>,
    pub check: String,
    pub kind: String,
    pub tier: String,
    pub asms: Vec<String>,
    pub acs: Vec<String>,
    pub attempts: u32,
    pub status: String,
    pub intent: String,
}

pub fn task(store: &Store, id: &str) -> Result<Option<Task>> {
    store
        .conn
        .query_row(
            "SELECT t.id, t.slice, t.goal, t.files, t.chk, t.kind, t.tier, t.asms, t.acs, t.attempts, t.status, s.intent
             FROM tasks t JOIN slices s ON s.id=t.slice WHERE t.id=?1",
            [id],
            |r| {
                let v = |s: String| serde_json::from_str::<Vec<String>>(&s).unwrap_or_default();
                Ok(Task {
                    id: r.get(0)?,
                    slice: r.get(1)?,
                    goal: r.get(2)?,
                    files: v(r.get(3)?),
                    check: r.get(4)?,
                    kind: r.get(5)?,
                    tier: r.get(6)?,
                    asms: v(r.get(7)?),
                    acs: v(r.get(8)?),
                    attempts: r.get::<_, i64>(9)? as u32,
                    status: r.get(10)?,
                    intent: r.get(11)?,
                })
            },
        )
        .optional()
        .map_err(st)
}

/// The newest open slice that still has planned tasks, for `status`.
pub fn open_slice(store: &Store) -> Result<Option<ktesio_model::OpenSlice>> {
    open_slice_conn(&store.conn)
}

fn open_slice_conn(
    conn: &ktesio_store::rusqlite::Connection,
) -> Result<Option<ktesio_model::OpenSlice>> {
    conn.query_row(
        "SELECT s.id, s.intent,
                    sum(t.status='planned'), sum(t.status='stopped')
             FROM slices s JOIN tasks t ON t.slice=s.id
             WHERE s.status='open'
             GROUP BY s.id HAVING sum(t.status='planned') > 0
             ORDER BY s.at DESC LIMIT 1",
        [],
        |r| {
            Ok(ktesio_model::OpenSlice {
                id: r.get(0)?,
                intent: r.get(1)?,
                planned: r.get::<_, i64>(2)? as u32,
                stopped: r.get::<_, i64>(3)? as u32,
            })
        },
    )
    .optional()
    .map_err(st)
}

/// The newest running goal run's open cap question, for `status`.
pub fn cap_ask(store: &Store) -> Option<ktesio_model::CapAsk> {
    cap_ask_conn(&store.conn)
}

fn cap_ask_conn(conn: &ktesio_store::rusqlite::Connection) -> Option<ktesio_model::CapAsk> {
    // A cache from an older build has no ask columns: no question.
    conn.query_row(
        "SELECT id, ask_part, ask, ask_at FROM goal_runs
         WHERE status='running' AND ask IN ('asking','paused') ORDER BY at DESC LIMIT 1",
        [],
        |r| {
            Ok(ktesio_model::CapAsk {
                run: r.get(0)?,
                part: r.get(1)?,
                state: r.get(2)?,
                at: r.get(3)?,
                wait_s: 0,
            })
        },
    )
    .ok()
}

/// [`open_slice`] and [`cap_ask`] without creating run state: `None` when
/// this clone has never planned anything, so `status` stays a few file reads.
pub fn local_at(
    root: &std::path::Path,
) -> (
    Option<ktesio_model::OpenSlice>,
    Option<ktesio_model::CapAsk>,
) {
    use ktesio_store::rusqlite::{Connection, OpenFlags};
    let db = root.join(".ktesio/cache").join(ktesio_store::DB_FILE);
    if !db.is_file() {
        return (None, None);
    }
    // Read only: no migration, no WAL files, nothing written by a status.
    let Ok(conn) = Connection::open_with_flags(
        &db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return (None, None);
    };
    (open_slice_conn(&conn).ok().flatten(), cap_ask_conn(&conn))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(goal: &str, files: &[&str], depends: &[usize]) -> TaskIn {
        TaskIn {
            goal: goal.into(),
            files: files.iter().map(|s| s.to_string()).collect(),
            depends: depends.to_vec(),
            ..Default::default()
        }
    }

    #[test]
    fn groups_respect_skeleton_deps_and_files() {
        let ts = vec![
            t("skeleton", &["a.rs"], &[]),
            t("x", &["b.rs"], &[]),
            t("y", &["b.rs"], &[]),
            t("z", &["c.rs"], &[1]),
        ];
        assert_eq!(groups(&ts), vec![0, 1, 2, 2]);
    }

    #[test]
    fn kinds() {
        assert_eq!(kind_of("Add tests for export"), "test");
        assert_eq!(kind_of("Fix the crash on empty input"), "fix");
        assert_eq!(kind_of("Export rows as CSV"), "feature");
        assert_eq!(kind_of("Rename Foo to Bar"), "rename");
    }
}
