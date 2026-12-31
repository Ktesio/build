//! `plan`: turn a slice's tasks and open calls into a run plan.
//!
//! The planner (a model) only describes tasks and the calls it would make.
//! Rust decides everything else at zero token cost: each task's tier, the
//! host's model and effort for it, inline or subagent, parallel group; and
//! for each call whether to ask, probe or assume, with a leash.

mod coverage;
mod guard;
mod route;
pub mod team;
mod vet;

pub use route::task_lang;

use std::collections::{BTreeSet, HashMap};

use ktesio_model::{Config, Error, Kind, Record, RecordArgs, Repo, Result, path_matches, valid_id};
use ktesio_store::Store;
use ktesio_store::rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// `ktesio_model::record`, and for a decision that supersedes decisions,
/// what was built on them (dec-cz1jfa): the commits on HEAD since each was
/// written that touch its paths, and this checkout's unfinished tasks whose
/// files fall under them, by the rule `plan` uses to attach a decision to a
/// task. Read-only. The one entry for the CLI and the MCP `record` tool.
pub fn record(repo: &Repo, a: RecordArgs) -> Result<ktesio_model::RecordOut> {
    let superseded = (a.kind == Kind::Decision).then(|| a.supersedes.clone());
    let mut out = a.submit(repo)?;
    if let Some(ids) = superseded.filter(|i| !i.is_empty() && !out.existing) {
        let mut built = ktesio_model::built_on(repo, &ids)?;
        if built.iter().any(|b| !b.paths.is_empty()) {
            let (tasks, note) = match unfinished_tasks(&repo.root) {
                Ok(t) => (t, None),
                Err(e) => (Vec::new(), Some(e)),
            };
            for b in &mut built {
                let mut hit: Vec<String> = tasks
                    .iter()
                    .filter(|(_, files)| {
                        files.iter().any(|f| {
                            let f = f.trim_start_matches("./");
                            b.paths.iter().any(|p| path_matches(p, f))
                        })
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                b.tasks_more = hit.len().saturating_sub(ktesio_model::MAX_TASKS);
                hit.truncate(ktesio_model::MAX_TASKS);
                b.tasks = hit;
                if !b.paths.is_empty()
                    && let Some(n) = &note
                {
                    b.note = Some(match b.note.take() {
                        Some(g) => format!("{g}; {n}"),
                        None => n.clone(),
                    });
                }
            }
        }
        out.built_on = built;
    }
    Ok(out)
}

pub use guard::{CallScore, Cost, Policy, score_call};
pub use route::{Route, Signals, TIERS, rank, route, signals, tier_up};

/// The plan input rules that JSON errors most often break.
pub const PLAN_SHAPE: &str = "depends lists earlier tasks by 0-based index or by id; direction is true or false; intent is a record id or empty; pass slice to re-plan a slice (tasks keep their ids), amend to change only the tasks given, and close to drop its unfinished tasks; match is literal text the files to change hold";

/// A task of the plan, by 0-based position or by id: the `id` the input
/// gave it, or the `tsk-` id an earlier plan of the slice returned.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum TaskRef {
    Idx(usize),
    Id(String),
}

impl Default for TaskRef {
    fn default() -> Self {
        TaskRef::Idx(0)
    }
}

impl From<usize> for TaskRef {
    fn from(i: usize) -> Self {
        TaskRef::Idx(i)
    }
}

/// Suggested maximum per topic. All unresolved topics reach the same card.
pub const MAX_ASKS: usize = 3;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TaskIn {
    /// A name for `depends` to use. On a re-plan, the `tsk-` id of the
    /// task this one continues; with `amend`, the task to change.
    #[serde(default)]
    pub id: String,
    /// Required, except for a task `amend` only changes.
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub files: Vec<String>,
    /// A command or test that proves this task done (run first by verify).
    #[serde(default)]
    pub check: String,
    /// Earlier tasks this one needs first.
    #[serde(default)]
    pub depends: Vec<TaskRef>,
    /// Short task kind (feature, fix, test, refactor, docs, rename, ...).
    #[serde(default)]
    pub kind: String,
    /// Acceptance check ids of the intent this task must satisfy, e.g. ac1.
    #[serde(default)]
    pub acs: Vec<String>,
    /// Literal text the files to change contain. With it, `files` may be
    /// folders: the task is sized by the files under them that hold it.
    #[serde(default, rename = "match")]
    pub matching: String,
    /// Ask for risk triage even without matching files or decisions.
    #[serde(default)]
    pub risk: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CallIn {
    #[serde(default)]
    pub risk: bool,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub why_now: String,
    pub text: String,
    /// How sure the planner is of its answer, 0..1.
    #[serde(default)]
    pub confidence: f64,
    /// Tasks that build on this call; empty means all.
    #[serde(default)]
    pub depends: Vec<TaskRef>,
    /// Product scope or user-facing behaviour.
    #[serde(default, deserialize_with = "direction")]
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

/// A call's `direction`: true or false only. A planner that sends a word
/// (`"ux"`) is told what the field is, wherever the JSON came from.
fn direction<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<bool, D::Error> {
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::Bool(b) => Ok(b),
        v => {
            // An object or a long string is shown in short.
            let mut v = v.to_string();
            if v.len() > 40 {
                let mut e = 40;
                while !v.is_char_boundary(e) {
                    e -= 1;
                }
                v.truncate(e);
                v.push_str("...");
            }
            Err(serde::de::Error::custom(format!(
                "a call's direction is true (it changes scope or user-facing behaviour) or false, not {v}"
            )))
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TriageIn {
    #[serde(default)]
    pub calls: Vec<CallIn>,
    pub task: TaskRef,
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
    /// Re-plan an existing slice (triage verdicts, answered questions, a
    /// changed task). A task that is still in the plan keeps its id; a done
    /// one stays done.
    #[serde(default)]
    pub slice: String,
    /// With `slice`: `tasks` holds only changes. A task with the `id` of
    /// one in the slice replaces that task's fields it sets; one without
    /// is added at the end. Every other task stays as it is.
    #[serde(default)]
    pub amend: bool,
    /// With `slice` and nothing else: drop the slice's unfinished tasks,
    /// keep the done ones and close it.
    #[serde(default)]
    pub close: bool,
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
    /// Set when the task is not waiting to run: `done`, `failed`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub status: String,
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
    /// Checks that look broken; fix them with `amend` before running. Also
    /// each teammate learned file plan skipped (`team file … skipped: …`),
    /// to fix or delete, and lines about the slice.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warn: Vec<String>,
    /// Unfinished tasks this call removed: left out of a re-plan, or
    /// dropped by `close`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<String>,
    /// `closed` after `close`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// The plan's intent, moved to another status by a `[[status]]` move
    /// (`planned` on a new slice, `slice-closed` on `close`): written to
    /// the tree, carried by the slice's next task commit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<ktesio_model::Move>,
    /// The slice's intent, carried to the id a status move gave it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slice_intent: Option<SliceIntent>,
    /// After `close`: the slice's commits on HEAD (those with its
    /// `Ktesio-Slice:` trailer), newest first. Nothing is reverted by
    /// listing them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<ktesio_model::SliceCommit>,
    /// The commits `ktb plan --close --revert` undid, newest first (the CLI
    /// fills it).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reverted: Vec<String>,
}

/// A slice's intent carried over to a new id: a status move (a `--state`
/// restatement or a ktb move) supersedes the intent with one that says the
/// same but for its status, and the slice follows (#265).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SliceIntent {
    pub from: String,
    pub to: String,
}

impl SliceIntent {
    /// One line for a terminal.
    pub fn human(&self) -> String {
        format!(
            "  intent {} is now {} (a status move); the slice follows it\n",
            self.from, self.to
        )
    }
    /// `a` then `b`: from the first, to the last.
    pub fn then(a: Option<SliceIntent>, b: Option<SliceIntent>) -> Option<SliceIntent> {
        match (a, b) {
            (Some(a), Some(b)) => Some(SliceIntent {
                from: a.from,
                to: b.to,
            }),
            (a, b) => a.or(b),
        }
    }
}

/// Point `slice` at `to` while it still names `from`.
fn set_slice_intent(
    store: &Store,
    slice: &str,
    from: &str,
    to: &str,
) -> Result<Option<SliceIntent>> {
    if slice.is_empty() || from.is_empty() || from == to {
        return Ok(None);
    }
    let n = store
        .conn
        .execute(
            "UPDATE slices SET intent=?3 WHERE id=?1 AND intent=?2",
            params![slice, from, to],
        )
        .map_err(st)?;
    Ok((n > 0).then(|| SliceIntent {
        from: from.to_string(),
        to: to.to_string(),
    }))
}

/// Carry `slice` from `intent` to the intent a status move made of it,
/// among `records` ([`ktesio_model::status_head`]). A rewrite with another
/// body is not followed: the slice's checks were the old body's.
pub fn carry_slice(
    store: &Store,
    records: &[Record],
    slice: &str,
    intent: &str,
) -> Result<Option<SliceIntent>> {
    let head = ktesio_model::status_head(records, intent);
    set_slice_intent(store, slice, intent, head)
}

/// Carry `slice` from `intent` along the `moved` just written.
pub fn follow_moves(
    store: &Store,
    slice: &str,
    intent: &str,
    moved: &[ktesio_model::Move],
) -> Result<Option<SliceIntent>> {
    let mut at = intent;
    for _ in 0..moved.len() {
        match moved.iter().find(|m| m.from_id == at) {
            Some(m) => at = &m.id,
            None => break,
        }
    }
    set_slice_intent(store, slice, intent, at)
}

/// Write the move `event` causes for the live intent of `intent`, if its
/// status has one. `at` names the slice; `warn` gets a move not made.
fn slice_moves(
    repo: &Repo,
    intent: &str,
    event: &'static str,
    at: &str,
    warn: &mut Vec<String>,
) -> Result<Vec<ktesio_model::Move>> {
    let statuses = ktesio_model::Statuses::try_load(&repo.root)?;
    if intent.is_empty() || !ktesio_model::any_moves(&statuses) {
        return Ok(Vec::new());
    }
    let (records, _) = repo.load(&Kind::ALL)?;
    let live = ktesio_model::live_intent(&records, intent).to_string();
    let only = [event];
    let seen = ktesio_model::Seen {
        local: vec![(live, event)],
        only: Some(&only),
        ..Default::default()
    };
    let due = ktesio_model::due(&statuses, &records, &seen);
    let out = ktesio_model::write_moves(repo, &due, at)?;
    warn.extend(ktesio_model::keep_moves(repo, &out.kept, None));
    Ok(out.moved)
}

/// Tags `[guard.risk]` in ktesio.toml gives a set of files.
pub fn risk_tags(cfg: &Config, files: &[String]) -> BTreeSet<String> {
    let mut t = BTreeSet::new();
    for (tag, pats) in &cfg.guard.risk {
        if files
            .iter()
            .any(|f| pats.iter().any(|p| path_matches(p, f)))
        {
            t.insert(tag.clone());
        }
    }
    t
}

/// Tags a set of files carries: from `[guard.risk]` and from active records
/// whose paths cover them.
pub fn tags_for(
    cfg: &Config,
    recs: &[(Vec<String>, Vec<String>)],
    files: &[String],
) -> BTreeSet<String> {
    let mut t = risk_tags(cfg, files);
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
pub fn run_for(host: Option<&str>, tier: &str, matching_profile: bool) -> (String, String) {
    match host {
        Some("claude") => ("subagent".into(), format!("ktb-{tier}")),
        Some("codex") if matching_profile && TIERS.contains(&tier) => {
            ("exec".into(), format!("codex exec --profile ktb-{tier}"))
        }
        _ => ("inline".into(), String::new()),
    }
}

/// Parallel groups: dependency levels, the walking-skeleton task alone in
/// group 0, and no two tasks touching the same file in one group.
fn groups(tasks: &[TaskIn], deps: &[Vec<usize>]) -> Vec<u32> {
    let n = tasks.len();
    let mut g = vec![0u32; n];
    for i in 0..n {
        let mut lvl = if i == 0 { 0 } else { 1 };
        for &d in &deps[i] {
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

/// Plan's refusal of an intent no record has. Free text (a goal written
/// where the id goes) gets the command that records it, ready to paste:
/// quoted for a POSIX shell, stdin closed so it never waits on an open pipe.
fn unknown_intent(intent: &str) -> String {
    // One line: a goal over several lines must not print as several.
    let title = intent.split_whitespace().collect::<Vec<_>>().join(" ");
    // A record kind's prefix and a dash: a mistyped or missing id, not a
    // goal ("integrate" is a goal).
    let id_like = !title.contains(' ')
        && Kind::from_id(&title).is_some()
        && title.as_bytes().get(3) == Some(&b'-');
    if id_like || title.is_empty() {
        return format!(
            "unknown intent {title}: pass an intent record id (record one first: `ktb record intent`), or leave intent empty"
        );
    }
    let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    // `record` refuses a title over 120 bytes: a longer goal goes in the
    // body, under a title cut from it.
    let cmd = if title.len() > 120 {
        format!(
            "printf '%s\\n' {} | ktb record intent --title {}",
            quote(&title),
            quote(&clip_title(&title))
        )
    } else {
        format!("ktb record intent --title {} < /dev/null", quote(&title))
    };
    format!(
        "unknown intent {title}: intent is a record id, not a goal. Record it first, then plan with the id it prints:\n  {cmd}\n(over MCP: the record tool, kind intent), or leave intent empty"
    )
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn st(e: ktesio_store::rusqlite::Error) -> Error {
    Error::env(ktesio_store::sql_error("state", &e))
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
    if a.close {
        let _publication = publication_lock(store)?;
        return close(repo, store, &a);
    }
    let mut a = a;
    if a.tasks.is_empty() && a.calls.is_empty() {
        if a.slice.is_empty() {
            return Err(Error::usage("plan needs tasks or calls"));
        }
        // The slice alone (triage verdicts, or after a card is answered):
        // re-plan its tasks as they stand.
        a.amend = true;
    }
    if a.amend && a.slice.is_empty() {
        return Err(Error::usage("amend needs the slice whose tasks change"));
    }
    a.intent = a.intent.trim().to_string();
    let named = a.intent.clone();
    if a.intent.is_empty() && !a.slice.is_empty() {
        // A re-plan is about the slice's own intent.
        a.intent = store
            .conn
            .query_row("SELECT intent FROM slices WHERE id=?1", [&a.slice], |r| {
                r.get(0)
            })
            .optional()
            .map_err(st)?
            .unwrap_or_default();
    }
    if !a.intent.is_empty() && (!valid_id(&a.intent) || repo.get(&a.intent)?.is_none()) {
        return Err(Error::usage(unknown_intent(&a.intent)));
    }
    // A status move gave the intent a new id with the same text: the plan
    // and the open slices for it follow (#265). The slice re-planned is
    // carried from the id it holds; the others, so that a plan of the same
    // tasks without `slice` still finds its slice.
    let mut carried = None;
    let mut followed_open: Vec<(String, String)> = Vec::new();
    if !a.intent.is_empty() {
        let (intents, _) = repo.load(&[Kind::Intent])?;
        if !a.slice.is_empty() {
            let held: String = store
                .conn
                .query_row("SELECT intent FROM slices WHERE id=?1", [&a.slice], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(st)?
                .unwrap_or_default();
            if !held.is_empty() {
                // The slice keeps its intent on a re-plan, so another one
                // named here would be silently ignored: a slice stranded by
                // a rewrite is closed, and the live intent planned anew.
                if let Some(live) = ktesio_model::stranded(&intents, &held)
                    && !named.is_empty()
                    && ktesio_model::status_head(&intents, &named)
                        != ktesio_model::status_head(&intents, &held)
                {
                    return Err(Error::usage(format!(
                        "slice {} is for {held} (rewritten as {live}); close it with `ktb plan --close {}` and plan {live}",
                        a.slice, a.slice
                    )));
                }
                carried = carry_slice(store, &intents, &a.slice, &held)?;
            }
        }
        a.intent = ktesio_model::status_head(&intents, &a.intent).to_string();
        for old in ktesio_model::status_aliases(&intents, &a.intent)
            .iter()
            .skip(1)
        {
            let mut q = store
                .conn
                .prepare("SELECT id FROM slices WHERE intent=?1 AND status='open'")
                .map_err(st)?;
            let ids: Vec<String> = q
                .query_map([old], |r| r.get(0))
                .map_err(st)?
                .collect::<std::result::Result<_, _>>()
                .map_err(st)?;
            for id in ids {
                if set_slice_intent(store, &id, old, &a.intent)?.is_some() {
                    followed_open.push((id, old.clone()));
                }
            }
        }
    }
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
    if carried.is_none()
        && let Some((_, old)) = followed_open.iter().find(|(id, _)| *id == slice)
    {
        carried = Some(SliceIntent {
            from: old.clone(),
            to: a.intent.clone(),
        });
    }
    // A re-plan continues the slice's tasks: each keeps its id and state.
    let old = if replan {
        old_tasks(store, &slice)?
    } else {
        Vec::new()
    };
    let (tasks, keep) = merge(&slice, &old, std::mem::take(&mut a.tasks), a.amend)?;
    a.tasks = tasks;
    // A risk flag belongs to the task. Re-sending just the goal or an
    // amendment must not silently lower its floor.
    for (task, prior) in a.tasks.iter_mut().zip(&keep) {
        if let Some(k) = prior {
            task.risk |= old[*k].risk;
        }
    }
    let deps = resolve(&a.tasks, &keep, &old)?;
    // A broken check is cheaper to catch now than at verify. One that a
    // re-plan leaves as it was has been vetted, and a done task is history.
    let (mut refused, mut warn) = (Vec::new(), Vec::new());
    for (i, t) in a.tasks.iter().enumerate() {
        let vetted = keep[i].is_some_and(|k| old[k].status == "done" || old[k].check == t.check);
        if t.check.trim().is_empty() || vetted {
            continue;
        }
        let v = vet::vet(&repo.root, &cfg.verify.env, &t.check);
        refused.extend(v.refuse.map(|r| format!("task {i}: check {r}")));
        warn.extend(v.warn.into_iter().map(|w| format!("task {i}: check {w}")));
    }
    if !refused.is_empty() {
        return Err(Error::usage(refused.join("\n")));
    }
    let at = |r: &TaskRef, what: &str| -> Result<usize> {
        position(&a.tasks, &keep, &old, r, a.tasks.len())
            .ok_or_else(|| Error::usage(format!("{what}: {} is not a task of this plan", show(r))))
    };
    // Bind nested calls before scoring, including a verdict on a slice-only replan.
    for verdict in &a.triage {
        for mut call in verdict.calls.clone() {
            if call.depends.is_empty() {
                call.depends.push(verdict.task.clone());
            }
            a.calls.push(call);
        }
    }
    let previous = batch(store, &slice)?;
    for mut c in previous.open.iter().chain(&previous.answered).cloned() {
        let all = c.depends.is_empty();
        c.depends.retain(|r| at(r, "pending").is_ok());
        if all || !c.depends.is_empty() {
            a.calls.push(c);
        }
    }
    let mut unique: Vec<CallIn> = Vec::new();
    for c in std::mem::take(&mut a.calls) {
        if let Some(old) = unique
            .iter_mut()
            .find(|x| x.text.trim() == c.text.trim() && x.subject.trim() == c.subject.trim())
        {
            if old.depends.is_empty() || c.depends.is_empty() {
                old.depends.clear();
            } else {
                for d in c.depends {
                    if !old.depends.contains(&d) {
                        old.depends.push(d);
                    }
                }
            }
            old.risk |= c.risk;
            old.direction |= c.direction;
            for tag in c.tags {
                if !old.tags.contains(&tag) {
                    old.tags.push(tag);
                }
            }
            old.confidence = old.confidence.min(c.confidence);
        } else {
            unique.push(c);
        }
    }
    a.calls = unique;
    let call_deps: Vec<Vec<usize>> = a
        .calls
        .iter()
        .enumerate()
        .map(|(i, c)| {
            c.depends
                .iter()
                .map(|r| at(r, &format!("call {i}")))
                .collect()
        })
        .collect::<Result<_>>()?;
    // The card shows the options as given, so a recommendation that is not
    // one of them would be a second, unmatched answer. Every call is checked:
    // an assumed call records its recommend too.
    for (i, c) in a.calls.iter_mut().enumerate() {
        c.options = clean_options(&c.options);
        c.recommend = c.recommend.trim().to_string();
        if !c.recommend.is_empty() && !c.options.is_empty() && !c.options.contains(&c.recommend) {
            return Err(Error::usage(format!(
                "call {i} ({}): recommend {:?} must be one of its options ({}); put the recommended answer among them, word for word",
                c.text.trim(),
                c.recommend,
                c.options
                    .iter()
                    .map(|o| format!("{o:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
    }
    let triage_at: Vec<usize> = a
        .triage
        .iter()
        .map(|t| at(&t.task, "triage"))
        .collect::<Result<_>>()?;
    // Teammates' shared outcomes inform routing (a few small files). A
    // file that can't be trusted is left out and named, never fatal.
    warn.extend(team::load(&repo.root, store)?.skipped);
    let (records, _) = repo.load(&Kind::ALL)?;
    if !a.intent.is_empty() && !a.tasks.is_empty() {
        // A goal is built part by part, so commits and checks name the
        // part. Its own checks are planned once its parts are done.
        if let Some(part) = ktesio_model::goal_with_slices(
            &repo.root,
            &records,
            &a.intent,
            &[],
            &progress_slices(store)?,
        )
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
    if !a.intent.is_empty() {
        let known = records
            .iter()
            .find(|r| r.meta.id == a.intent)
            .map(|r| ktesio_model::acs_of(&r.body))
            .unwrap_or_default();
        let live = ktesio_model::live_intent(&records, &a.intent);
        for (i, t) in a.tasks.iter_mut().enumerate() {
            let mut bare: Vec<String> = Vec::with_capacity(t.acs.len());
            for ac in &t.acs {
                // Kept bare, another intent's id would claim this one's
                // check. The id before `acN` is the intent it belongs to.
                if let Some(other) = ac
                    .rsplit('#')
                    .nth(1)
                    .map(str::trim)
                    .filter(|o| !o.is_empty() && ktesio_model::live_intent(&records, o) != live)
                {
                    let now = ktesio_model::live_intent(&records, other);
                    let intent = records
                        .iter()
                        .any(|r| r.meta.id == now && r.meta.kind == Kind::Intent);
                    return Err(Error::usage(if intent {
                        format!(
                            "task {i}: {ac} names {now}, not {}: plan it under {now}, or if that work is already done, `ktb record intent --supersedes {now} --state done`",
                            a.intent
                        )
                    } else {
                        format!(
                            "task {i}: {ac} names {other}, which is not an intent in this repo: cite {}'s checks as acN",
                            a.intent
                        )
                    }));
                }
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

    // Empty before the first commit and with no git repo.
    let base = if ktesio_model::in_git(&repo.root) {
        ktesio_model::resolve_head(&repo.root)?.unwrap_or_default()
    } else {
        String::new()
    };
    let tiers = host
        .and_then(|h| cfg.tiers.get(h))
        .or_else(|| cfg.tiers.values().next())
        .cloned();

    // --- Calls: cost of being wrong, then ask / probe / assume.
    let mut calls = Vec::new();
    let mut asks: Vec<(usize, &CallIn, CallScore)> = Vec::new();
    let mut task_asms: HashMap<usize, Vec<String>> = HashMap::new();
    let ledger = Vec::new();
    let settled_by: Vec<&Record> = records
        .iter()
        .filter(|r| {
            matches!(r.meta.kind, Kind::Decision | Kind::Contract)
                && !gone.contains(r.meta.id.as_str())
                && !r.meta.tags.iter().any(|t| t == "unattended")
        })
        .collect();
    for (ci, c) in a.calls.iter().enumerate() {
        let gated: Vec<usize> = if c.depends.is_empty() {
            (0..a.tasks.len()).collect()
        } else {
            call_deps[ci].clone()
        };
        let files: Vec<String> = gated
            .iter()
            .filter_map(|i| a.tasks.get(*i))
            .flat_map(|t| t.files.clone())
            .collect();
        let mut tags: BTreeSet<String> = tags_for(cfg, &rec_tags, &files);
        tags.extend(c.tags.iter().cloned());
        let mut sc = score_call(cfg, c, gated.len(), &tags);
        let answer = if !c.subject.trim().is_empty() || c.direction || c.risk {
            let key = if c.subject.trim().is_empty() {
                subject_of(&c.text)
            } else {
                c.subject.trim().to_owned()
            };
            settled_by.iter().copied().find(|d| {
                !key.is_empty()
                    && d.meta.subject == key
                    && (d.meta.paths.is_empty()
                        || files
                            .iter()
                            .any(|f| d.meta.paths.iter().any(|p| path_matches(p, f))))
            })
        } else {
            settled(&settled_by, &c.text, &files)
        };
        if let Some(d) = answer {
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
            // This reason says the fan-out too: once is enough.
            sc.why.retain(|w| !w.ends_with(" tasks build on it"));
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
                    // Not shared ledgers every slice appends to: a new line
                    // there says nothing about this call (#227).
                    paths: dedup(
                        files
                            .iter()
                            .filter(|f| !cfg.check.is_shared(f))
                            .cloned()
                            .collect(),
                    ),
                    tags: tags.iter().cloned().collect(),
                    confidence: Some(c.confidence.clamp(0.0, 1.0)),
                    leash: Some(leash),
                    ..Default::default()
                },
            )?;
            // Only a draft this planner created can follow a file amendment.
            // Reusing a matching owner-authored title gives no such authority.
            if !r.existing {
                let text = std::fs::read_to_string(repo.root.join(&r.path))?;
                store.set_meta(&format!("assumption-draft:{}", r.id), &text)?;
            }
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
    // Keep every unresolved choice in the same batch, ordered by topic and impact.
    asks.sort_by_key(|(i, c, sc)| {
        (
            std::cmp::Reverse(sc.must),
            c.tags.first().cloned(),
            std::cmp::Reverse(sc.weight),
            *i,
        )
    });
    let card_items: Vec<_> = asks.iter().map(|(_, c, sc)| (*c, sc.clone())).collect();
    let mut card = render_card(&slice, &card_items, &[]);
    let answered = calls.iter().filter(|c| c.policy == Policy::Settled).count();
    if !card.is_empty() {
        let header = format!(
            "{} total · {answered} answered · {} remaining\n",
            asks.len() + answered,
            asks.len()
        );
        card.insert_str(card.find('\n').map_or(0, |i| i + 1), &header);
    }

    // --- Tasks: route, then how each tier runs on this host.
    let grp = groups(&a.tasks, &deps);
    let triage: HashMap<usize, &TriageIn> = triage_at.iter().copied().zip(&a.triage).collect();
    // Signals read the index, the working tree and past outcomes, none of
    // which this plan writes: they are worked out before the transaction,
    // from one read of the indexed files, so it holds only routing
    // arithmetic and inserts. `route` reads the verdicts the plan stores
    // as it goes, so it stays inside.
    let files = if a.tasks.is_empty() {
        Vec::new()
    } else {
        route::indexed_files(store)?
    };
    let mut sized = Vec::with_capacity(a.tasks.len());
    for (i, t) in a.tasks.iter().enumerate() {
        let tags = tags_for(cfg, &rec_tags, &t.files);
        // A done task is not routed again.
        if let Some(k) = keep[i].filter(|k| old[*k].status == "done") {
            sized.push((tags, Err(k)));
            continue;
        }
        let kind = if !t.kind.is_empty() {
            t.kind.clone()
        } else if let Some(tr) = triage.get(&i).filter(|tr| !tr.kind.is_empty()) {
            tr.kind.clone()
        } else {
            kind_of(&t.goal)
        };
        // A docs or chore task gets its floor from `[guard.risk]` alone: tags
        // of records that only share a path with it describe other work.
        // Only a kind the plan or triage gave; one guessed from a word in
        // the goal keeps the floor.
        let given = !t.kind.is_empty() || triage.get(&i).is_some_and(|tr| !tr.kind.is_empty());
        let floor_tags = if given && matches!(kind.as_str(), "docs" | "chore") {
            risk_tags(cfg, &t.files)
        } else {
            tags.clone()
        };
        let sig = route::signals_in(&repo.root, store, &files, t, &kind, &floor_tags)?;
        sized.push((tags, Ok((kind, floor_tags, sig))));
    }
    drop(files);
    let mut tasks = Vec::new();
    let _publication = if replan {
        publication_lock(store)?
    } else {
        None
    };
    let tx = store.conn.unchecked_transaction().map_err(st)?;
    // Untracked files already here are not this slice's work: verify leaves
    // them out of its commits unless a task names them.
    let untracked = if replan {
        String::new()
    } else {
        json(&ktesio_model::untracked(&repo.root)?)
    };
    tx.execute(
        "INSERT INTO slices(id, intent, at, base, status, planning_tokens, untracked) VALUES(?1, ?2, ?3, ?4, 'open', ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET planning_tokens = planning_tokens + excluded.planning_tokens",
        params![slice, a.intent, now(), base, a.tokens.unwrap_or(0) as i64, untracked],
    )
    .map_err(st)?;
    // Sizing runs before the write transaction. A concurrent re-plan can
    // have changed the risk flag, scope or retry tier while we were sizing.
    if replan && old_tasks(store, &slice)? != old {
        return Err(Error::usage(
            "the slice changed while planning; retry plan with its current tasks",
        ));
    }
    // A re-plan can reset attempts, drop a task or replace its calls.
    // Retire used drafts before losing those links, even on a full re-plan.
    for task in &old {
        if task.attempts > 0 || task.status == "done" {
            for id in &task.asms {
                tx.execute(
                    "DELETE FROM meta WHERE k=?1",
                    [format!("assumption-draft:{id}")],
                )
                .map_err(st)?;
            }
        }
    }
    // A newer slice for the same intent replaces the stopped-slice note so
    // `status` does not keep pointing at the superseded slice.
    if !a.intent.is_empty()
        && let Ok(note) = tx.query_row("SELECT v FROM meta WHERE k=?1", [STOPPED], |r| {
            r.get::<_, String>(0)
        })
        && let Some((stopped_id, _)) = note.split_once(' ')
        && let Ok(stopped_intent) =
            tx.query_row("SELECT intent FROM slices WHERE id=?1", [stopped_id], |r| {
                r.get::<_, String>(0)
            })
        && !stopped_intent.is_empty()
    {
        let follow = |id: &str| -> String {
            let mut cur = id;
            let mut seen = BTreeSet::new();
            while seen.insert(cur) {
                let next = records.iter().find(|r| {
                    r.meta.kind == Kind::Intent && r.meta.supersedes.iter().any(|s| s == cur)
                });
                match next {
                    Some(n) => cur = &n.meta.id,
                    None => break,
                }
            }
            cur.to_string()
        };
        if stopped_id == slice
            || stopped_intent == a.intent
            || follow(&stopped_intent) == follow(&a.intent)
        {
            tx.execute("DELETE FROM meta WHERE k=?1", [STOPPED])
                .map_err(st)?;
        }
    }
    // Before any task is routed: a kept task whose goal, files or check
    // changed is not the one that was triaged, so its verdict goes; and
    // verdicts given now for tasks that already have ids go in, so every
    // task of their kind sees them whatever its position. A new task's
    // verdict goes in with its row, for the tasks after it.
    for (i, t) in a.tasks.iter().enumerate() {
        if let Some(o) = keep[i].map(|k| &old[k]) {
            if o.status != "done" && !same_task(o, t) {
                tx.execute("DELETE FROM triaged WHERE task=?1", [&o.id])
                    .map_err(st)?;
            }
        }
    }
    for (tr, at) in a.triage.iter().zip(&triage_at) {
        let t = &a.tasks[*at];
        let Some(o) = keep[*at].map(|k| &old[k]) else {
            continue;
        };
        let kind = if !t.kind.is_empty() {
            t.kind.clone()
        } else if !tr.kind.is_empty() {
            tr.kind.clone()
        } else {
            kind_of(&t.goal)
        };
        if TIERS.contains(&tr.tier.as_str()) && o.status != "done" {
            tx.execute(
                "INSERT INTO triaged(task, kind, tier, effort, at) VALUES(?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(task) DO UPDATE SET kind=excluded.kind, tier=excluded.tier,
                   effort=excluded.effort, at=excluded.at",
                params![o.id, kind, tr.tier, tr.effort, now()],
            )
            .map_err(st)?;
        }
    }
    // Tasks the new plan no longer has: a done one is history and stays,
    // moved past the plan's positions; any other is replaced by the plan.
    let mut past = a.tasks.len() as i64;
    let mut dropped = Vec::new();
    for (k, o) in old.iter().enumerate() {
        if keep.contains(&Some(k)) {
            continue;
        }
        if o.status == "done" {
            tx.execute(
                "UPDATE tasks SET idx=?2, depends='[]' WHERE id=?1",
                params![o.id, past],
            )
            .map_err(st)?;
            past += 1;
        } else {
            tx.execute("DELETE FROM tasks WHERE id=?1", [&o.id])
                .map_err(st)?;
            tx.execute("DELETE FROM triaged WHERE task=?1", [&o.id])
                .map_err(st)?;
            dropped.push(o.id.clone());
        }
    }
    for ((i, t), (tags, routing)) in a.tasks.iter().enumerate().zip(sized) {
        let was = keep[i].map(|k| &old[k]);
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
        let tier_of =
            |tier: &str, effort: Option<String>| match tiers.as_ref().and_then(|ts| ts.get(tier)) {
                Some(tt) => (
                    tt.model.clone(),
                    effort.unwrap_or_else(|| tt.effort.clone()),
                ),
                None => ("default".into(), effort.unwrap_or_else(|| "medium".into())),
            };
        // A done task is settled: only its place in the plan can move.
        let (kind, floor_tags, sig) = match routing {
            Ok(sized) => sized,
            Err(k) => {
                let o = &old[k];
                tx.execute(
                    "UPDATE tasks SET idx=?2, grp=?3, depends=?4 WHERE id=?1",
                    params![o.id, i as i64, grp[i] as i64, json(&deps[i])],
                )
                .map_err(st)?;
                let (model, effort) = tier_of(&o.tier, task_effort(&tx, &o.id, &o.tier)?);
                tasks.push(TaskOut {
                    decisions,
                    id: o.id.clone(),
                    goal: o.goal.clone(),
                    kind: o.kind.clone(),
                    tier: o.tier.clone(),
                    model,
                    effort,
                    run: String::new(),
                    with: String::new(),
                    group: grp[i],
                    status: o.status.clone(),
                    needs_triage: false,
                    assumptions: o.asms.clone(),
                    tags: tags.into_iter().collect(),
                    why: vec![
                        if o.goal != t.goal || o.files != t.files || o.check != t.check {
                            "done: kept as verified, the changes given were not applied; add a task for them"
                        } else {
                            "done: kept as verified"
                        }
                        .into(),
                    ],
                });
                continue;
            }
        };
        let mut r = route(cfg, &sig, store, &kind)?;
        if t.risk {
            r.needs_triage = true;
            r.why.retain(|w| !w.starts_with(route::NOT_TRIAGED));
            r.why
                .push("explicit risk: task-specific triage and at least balanced".into());
            if rank(&r.floor) < rank("balanced") {
                r.floor = "balanced".into();
            }
            // A review can raise learned routing or an escalation, never lower it.
            if r.learned && rank(&r.tier) > rank(&r.floor) {
                r.floor.clone_from(&r.tier);
            }
            if let Some(o) = was
                && o.attempts > 0
                && o.goal == t.goal
                && o.files == t.files
                && o.check == t.check
                && rank(&o.tier) > rank(&r.floor)
            {
                r.floor.clone_from(&o.tier);
            }
            if rank(&r.tier) < rank(&r.floor) {
                r.tier = r.floor.clone();
                r.effort = None;
            }
        }
        let left: Vec<&str> = tags
            .iter()
            .filter(|x| route::FLOOR_TAGS.contains(&x.as_str()) && !floor_tags.contains(*x))
            .map(String::as_str)
            .collect();
        if !left.is_empty() {
            r.why.push(format!(
                "record tags {} leave a {kind} task's floor alone",
                left.join(",")
            ));
        }
        // A verdict is for the task it was given for: this call's, else
        // one an earlier plan stored for this task as it still stands.
        let fresh = triage
            .get(&i)
            .filter(|tr| TIERS.contains(&tr.tier.as_str()))
            .map(|tr| (tr.tier.clone(), tr.effort.clone()));
        // Not over what outcomes taught the kind, nor over a tier the task
        // escalated to after the verdict.
        let mut stored = match (&fresh, was) {
            (None, Some(o)) if same_task(o, t) && (t.risk || !r.learned) => tx
                .query_row(
                    "SELECT tier, effort FROM triaged WHERE task=?1",
                    [&o.id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()
                .map_err(st)?
                .filter(|(tier, _)| {
                    TIERS.contains(&tier.as_str()) && (t.risk || o.attempts == 0 || o.tier == *tier)
                }),
            _ => None,
        };
        // Retain explicit review evidence, but let learning take over effort.
        if r.learned
            && let Some((_, effort)) = &mut stored
        {
            effort.clear();
        }
        let verdict = fresh.is_some();
        if let Some((tier, effort)) = fresh.as_ref().or(stored.as_ref()) {
            // Triage may raise a floor but never drop below a risk floor;
            // its effort goes with its tier.
            if route::rank(tier) >= route::rank(&r.floor) {
                r.tier = tier.clone();
                if !effort.is_empty() {
                    r.effort = Some(effort.clone());
                }
            }
            r.needs_triage = false;
            r.why.retain(|w| !w.starts_with(route::NOT_TRIAGED));
            r.why.push(
                if verdict {
                    "triage verdict"
                } else {
                    "triage verdict given for this task before"
                }
                .into(),
            );
        }
        if r.learned
            && !verdict
            && let Some(o) = was
        {
            // Keep the triage history for this kind, but don't let run
            // reuse a discarded effort when learning picks the same tier.
            tx.execute(
                "UPDATE triaged SET effort='' WHERE task=?1 AND effort!=''",
                [&o.id],
            )
            .map_err(st)?;
        }
        let planned_asms = task_asms.remove(&i).unwrap_or_default();
        let (id, status, attempts, asms) = match was {
            None => (
                ktesio_model::new_id("tsk"),
                "planned".to_string(),
                0,
                planned_asms,
            ),
            Some(o) => {
                let changed = o.goal != t.goal || o.files != t.files || o.check != t.check;
                // A changed, stopped or skipped task starts over; a failed
                // one goes on where its attempts and escalation left it.
                let fresh = changed || matches!(o.status.as_str(), "stopped" | "skipped");
                if !changed && !verdict && o.attempts > 0 && rank(&o.tier) >= rank(&r.floor) {
                    r.tier = o.tier.clone();
                }
                (
                    o.id.clone(),
                    if fresh {
                        "planned".into()
                    } else {
                        o.status.clone()
                    },
                    if fresh { 0 } else { o.attempts },
                    // Replaying questions alone must not release an existing leash.
                    if a.calls.is_empty() || (!changed && planned_asms.is_empty()) {
                        o.asms.clone()
                    } else {
                        planned_asms
                    },
                )
            }
        };
        let (model, effort) = tier_of(&r.tier, r.effort.clone());
        tx.execute(
            "INSERT INTO tasks(id, slice, idx, goal, files, chk, depends, kind, tier, asms, acs, grp, status, attempts, mat, risk)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET idx=excluded.idx, goal=excluded.goal, files=excluded.files,
               chk=excluded.chk, depends=excluded.depends, kind=excluded.kind, tier=excluded.tier,
               asms=excluded.asms, acs=excluded.acs, grp=excluded.grp, status=excluded.status,
               attempts=excluded.attempts, mat=excluded.mat, risk=excluded.risk",
            params![
                id,
                slice,
                i as i64,
                t.goal,
                json(&t.files),
                t.check,
                json(&deps[i]),
                kind,
                r.tier,
                json(&asms),
                json(&t.acs),
                grp[i] as i64,
                status,
                attempts,
                t.matching,
                t.risk
            ],
        )
        .map_err(st)?;
        if fresh.is_none() && stored.is_some() {
            // The verdict stays with its task, under the kind it has now.
            tx.execute(
                "UPDATE triaged SET kind=?2 WHERE task=?1",
                params![id, kind],
            )
            .map_err(st)?;
        }
        if let Some((tier, effort)) = &fresh {
            tx.execute(
                "INSERT INTO triaged(task, kind, tier, effort, at) VALUES(?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(task) DO UPDATE SET kind=excluded.kind, tier=excluded.tier,
                   effort=excluded.effort, at=excluded.at",
                params![id, kind, tier, effort, now()],
            )
            .map_err(st)?;
        }
        tasks.push(TaskOut {
            decisions,
            id,
            goal: t.goal.clone(),
            kind,
            tier: r.tier.clone(),
            model,
            effort,
            run: String::new(),
            with: String::new(),
            group: grp[i],
            status: if status == "planned" {
                String::new()
            } else {
                status
            },
            needs_triage: r.needs_triage,
            assumptions: asms,
            tags: tags.into_iter().collect(),
            why: r.why,
        });
    }
    if json(&batch(store, &slice)?) != json(&previous) {
        return Err(Error::usage(
            "the questions changed during planning; re-plan the slice",
        ));
    }
    let mut outstanding = QuestionBatch::default();
    for (i, call) in calls.iter().enumerate() {
        if !matches!(call.policy, Policy::Ask | Policy::Settled) {
            continue;
        }
        let mut item = a.calls[i].clone();
        let mut ids = Vec::new();
        for &idx in &call_deps[i] {
            let id = TaskRef::Id(tasks[idx].id.clone());
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        item.depends = ids;
        if call.policy == Policy::Ask {
            outstanding.open.push(item);
        } else {
            outstanding.answered.push(item);
        }
    }
    tx.execute("DELETE FROM pending_calls WHERE slice=?1", [&slice])
        .map_err(st)?;
    if !outstanding.open.is_empty() {
        tx.execute(
            "INSERT INTO pending_calls(slice,body) VALUES(?1,?2)",
            params![slice, json(&outstanding)],
        )
        .map_err(st)?;
    }
    // A re-plan that adds work opens the slice again; one that leaves
    // nothing to do leaves it finished.
    settle_slice(&tx, &slice, true)?;
    if a.amend {
        let changed: BTreeSet<_> = a
            .tasks
            .iter()
            .zip(&keep)
            .filter_map(|(t, k)| k.map(|k| (t, &old[k])))
            .filter(|(t, o)| t.files != o.files)
            .flat_map(|(_, o)| &o.asms)
            .collect();
        for id in changed {
            let referenced = records.iter().any(|r| {
                r.meta.supersedes.contains(id)
                    || r.meta
                        .links
                        .iter()
                        .any(|link| link.split_once(':').is_some_and(|(_, target)| target == id))
            });
            if referenced {
                warn.push(format!("{id}: review assumption paths before verification. Another record refers to this assumption. Check its successor or supersede it with the corrected paths."));
            } else if let Err(e) = refresh_scope(repo, store, cfg, &slice, id) {
                warn.push(format!("{id}: review assumption paths before verification ({e}); supersede the record with the corrected paths or settle it with a decision"));
            }
        }
    }
    tx.commit().map_err(st)?;
    // Check profiles outside the write transaction, once the effective
    // tier and effort are known for both new and retained tasks.
    let codex = (host == Some("codex")).then(|| ktesio_hosts::Runner::codex(cfg));
    for task in &mut tasks {
        let matches = codex.as_ref().is_some_and(|runner| {
            runner.codex_profile_matches(&task.tier, &task.model, &task.effort)
        });
        (task.run, task.with) = run_for(host, &task.tier, matches);
    }
    // A new slice for an intent is the `planned` event.
    let moved = if replan {
        Vec::new()
    } else {
        // The slice exists: a failed move is a warning, not a failed plan.
        slice_moves(repo, &a.intent, "planned", &slice, &mut warn).unwrap_or_else(|e| {
            warn.push(format!("status move not written: {e}"));
            Vec::new()
        })
    };
    let followed = follow_moves(store, &slice, &a.intent, &moved).unwrap_or_else(|e| {
        warn.push(format!("slice not carried to the moved intent: {e}"));
        None
    });
    Ok(PlanOut {
        slice,
        tasks,
        calls,
        card,
        ledger,
        warn,
        dropped,
        status: String::new(),
        moved,
        slice_intent: SliceIntent::then(carried, followed),
        commits: Vec::new(),
        reverted: Vec::new(),
    })
}

/// Set a slice's status from its tasks: `done` once it has tasks and every
/// one is done. With `reopen`, a slice with work left becomes `open` again,
/// whatever ended it; without, only an open slice changes.
fn settle_slice(
    conn: &ktesio_store::rusqlite::Connection,
    slice: &str,
    reopen: bool,
) -> Result<()> {
    let (all, left): (i64, i64) = conn
        .query_row(
            "SELECT count(*), coalesce(sum(status!='done'), 0) FROM tasks WHERE slice=?1",
            [slice],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(st)?;
    let status = if all > 0 && left == 0 { "done" } else { "open" };
    let sql = if reopen {
        "UPDATE slices SET status=?2 WHERE id=?1"
    } else {
        "UPDATE slices SET status=?2 WHERE id=?1 AND status='open'"
    };
    conn.execute(sql, params![slice, status]).map_err(st)?;
    Ok(())
}

/// After a task of `slice` was verified: the slice stops being open once
/// none of its tasks is left to do.
pub fn task_done(store: &Store, slice: &str) -> Result<()> {
    settle_slice(&store.conn, slice, false)
}

/// `close`: drop a slice's unfinished tasks and close it. Done tasks are
/// history and stay.
fn close(repo: &Repo, store: &Store, a: &PlanArgs) -> Result<PlanOut> {
    if a.slice.is_empty() {
        return Err(Error::usage("close needs the slice to close"));
    }
    if !a.tasks.is_empty() || !a.calls.is_empty() || !a.triage.is_empty() || a.amend {
        return Err(Error::usage(
            "close takes only the slice: it drops the unfinished tasks and plans nothing",
        ));
    }
    let tx = store.conn.unchecked_transaction().map_err(st)?;
    let known: bool = tx
        .prepare("SELECT 1 FROM slices WHERE id=?1")
        .map_err(st)?
        .exists([&a.slice])
        .map_err(st)?;
    if !known {
        return Err(Error::usage(format!("unknown slice {}", a.slice)));
    }
    let dropped: Vec<String> = tx
        .prepare("SELECT id FROM tasks WHERE slice=?1 AND status!='done' ORDER BY idx, id")
        .map_err(st)?
        .query_map([&a.slice], |r| r.get(0))
        .map_err(st)?
        .collect::<std::result::Result<_, _>>()
        .map_err(st)?;
    tx.execute(
        "DELETE FROM triaged WHERE task IN (SELECT id FROM tasks WHERE slice=?1 AND status!='done')",
        [&a.slice],
    )
    .map_err(st)?;
    // Closing drops the last link to a failed task. A later plan may
    // reuse its assumption by title, but must never regain edit rights.
    tx.execute(
        "DELETE FROM meta WHERE k IN (
            SELECT 'assumption-draft:' || a.value FROM tasks t JOIN json_each(t.asms) a
            WHERE t.slice=?1 AND t.attempts>0 AND t.status!='done')",
        [&a.slice],
    )
    .map_err(st)?;
    tx.execute(
        "DELETE FROM tasks WHERE slice=?1 AND status!='done'",
        [&a.slice],
    )
    .map_err(st)?;
    // Closing a closed slice is not a second close.
    let was: String = tx
        .query_row("SELECT status FROM slices WHERE id=?1", [&a.slice], |r| {
            r.get(0)
        })
        .map_err(st)?;
    tx.execute("UPDATE slices SET status='closed' WHERE id=?1", [&a.slice])
        .map_err(st)?;
    let intent: String = tx
        .query_row("SELECT intent FROM slices WHERE id=?1", [&a.slice], |r| {
            r.get(0)
        })
        .map_err(st)?;
    tx.commit().map_err(st)?;
    let mut warn = Vec::new();
    // The slice follows its intent through a status move first (#265).
    // Best effort: the close already stands.
    let carried = if intent.is_empty() || was == "closed" {
        None
    } else {
        repo.load(&[Kind::Intent])
            .and_then(|(intents, _)| carry_slice(store, &intents, &a.slice, &intent))
            .unwrap_or_else(|e| {
                warn.push(format!("slice not carried to the moved intent: {e}"));
                None
            })
    };
    let intent = carried.as_ref().map_or(intent, |c| c.to.clone());
    // A slice stranded by a rewrite with another body never built the live
    // intent, so closing it moves nothing (dec-vyps42, dec-1tvwj2). If the
    // records cannot be read, nothing is moved either.
    let moved = if was == "closed" {
        Vec::new()
    } else {
        match repo.load(&Kind::ALL) {
            Ok((records, _)) => match ktesio_model::stranded(&records, &intent) {
                Some(live) => {
                    warn.push(format!(
                        "slice {} was stranded by the rewrite of {intent} as {live}: no slice-closed move",
                        a.slice
                    ));
                    Vec::new()
                }
                None => slice_moves(repo, &intent, "slice-closed", &a.slice, &mut warn)
                    .unwrap_or_else(|e| {
                        warn.push(format!("status move not written: {e}"));
                        Vec::new()
                    }),
            },
            Err(e) => {
                warn.push(format!("status move not written: {e}"));
                Vec::new()
            }
        }
    };
    let followed = follow_moves(store, &a.slice, &intent, &moved).unwrap_or_else(|e| {
        warn.push(format!("slice not carried to the moved intent: {e}"));
        None
    });
    let slice_intent = SliceIntent::then(carried, followed);
    let commits = ktesio_model::slice_commits(&repo.root, &a.slice).unwrap_or_else(|e| {
        warn.push(format!("the slice's commits could not be listed: {e}"));
        Vec::new()
    });
    Ok(PlanOut {
        slice: a.slice.clone(),
        tasks: Vec::new(),
        calls: Vec::new(),
        card: String::new(),
        ledger: Vec::new(),
        warn,
        dropped,
        status: "closed".into(),
        moved,
        slice_intent,
        commits,
        reverted: Vec::new(),
    })
}

/// A newly flagged task needs its own verdict even if the scope has not changed.
fn same_task(o: &Old, t: &TaskIn) -> bool {
    o.goal == t.goal && o.files == t.files && o.check == t.check && o.risk == t.risk
}

/// The caller holds the publication lock and the plan transaction. Read the
/// final task rows so a shared assumption keeps every dependent's scope.
fn refresh_scope(repo: &Repo, store: &Store, cfg: &Config, slice: &str, id: &str) -> Result<()> {
    let mut paths = Vec::new();
    let mut used = false;
    let mut q = store
        .conn
        .prepare(
            "SELECT t.slice, t.files, t.status, t.attempts,
                EXISTS(SELECT 1 FROM outcomes o WHERE o.task=t.id AND o.slice=t.slice)
         FROM tasks t JOIN json_each(t.asms) a WHERE a.value=?1",
        )
        .map_err(st)?;
    let mut rows = q.query([id]).map_err(st)?;
    while let Some(row) = rows.next().map_err(st)? {
        let owner: String = row.get(0).map_err(st)?;
        let files: String = row.get(1).map_err(st)?;
        let status: String = row.get(2).map_err(st)?;
        let attempts: i64 = row.get(3).map_err(st)?;
        // Changing a task can reset its counter. Its outcomes still count.
        let attempted: bool = row.get(4).map_err(st)?;
        used |= owner != slice || status == "done" || attempts > 0 || attempted;
        paths.extend(
            serde_json::from_str::<Vec<String>>(&files)
                .map_err(|_| Error::usage("cannot read task files"))?,
        );
    }
    drop(rows);
    drop(q);
    if paths.is_empty() {
        return Err(Error::usage("no remaining files for this assumption"));
    }
    paths.retain(|p| !cfg.check.is_shared(p));
    let paths = dedup(paths);
    let Some(mut r) = repo.get(id)? else {
        return Err(Error::usage("missing record"));
    };
    if r.meta.paths == paths {
        return Ok(());
    }
    let key = format!("assumption-draft:{id}");
    let file = repo.root.join(&r.path);
    if used
        || r.meta.kind != Kind::Assumption
        || !r.newer.is_empty()
        || !file.symlink_metadata()?.is_file()
        || !ktesio_model::in_git(&repo.root)
        || ktesio_model::git(
            &repo.root,
            &["ls-files", "--others", "--exclude-standard", "--", &r.path],
        )?
        .trim()
            != r.path
        || !ktesio_model::git(
            &repo.root,
            &["log", "--all", "-1", "--format=%H", "--", &r.path],
        )?
        .trim()
        .is_empty()
    {
        return Err(Error::usage("record is shared, used, staged or published"));
    }
    let draft = store
        .meta(&key)?
        .ok_or_else(|| Error::usage("unknown draft origin"))?;
    if std::fs::read_to_string(&file)? != draft || ktesio_model::render(&r.meta, &r.body) != draft {
        return Err(Error::usage("record was edited"));
    }
    r.meta.paths = paths;
    ktesio_model::validate(&r.meta, &r.body)?;
    let updated = ktesio_model::render(&r.meta, &r.body);
    ktesio_model::write_in_repo(&repo.root, &r.path, updated.as_bytes())?;
    store.set_meta(&key, &updated)?;
    Ok(())
}

/// A task as an earlier plan of the slice left it.
#[derive(PartialEq)]
struct Old {
    id: String,
    idx: i64,
    goal: String,
    files: Vec<String>,
    check: String,
    depends: Vec<i64>,
    kind: String,
    tier: String,
    asms: Vec<String>,
    acs: Vec<String>,
    attempts: i64,
    status: String,
    matching: String,
    risk: bool,
}

fn old_tasks(store: &Store, slice: &str) -> Result<Vec<Old>> {
    let mut q = store
        .conn
        .prepare(
            "SELECT id, idx, goal, files, chk, depends, kind, tier, asms, acs, attempts, status, mat, risk
             FROM tasks WHERE slice=?1 ORDER BY idx, id",
        )
        .map_err(st)?;
    let v = |s: String| serde_json::from_str::<Vec<String>>(&s).unwrap_or_default();
    q.query_map([slice], |r| {
        Ok(Old {
            id: r.get(0)?,
            idx: r.get(1)?,
            goal: r.get(2)?,
            files: v(r.get(3)?),
            check: r.get(4)?,
            depends: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
            kind: r.get(6)?,
            tier: r.get(7)?,
            asms: v(r.get(8)?),
            acs: v(r.get(9)?),
            attempts: r.get(10)?,
            status: r.get(11)?,
            matching: r.get(12)?,
            risk: r.get(13)?,
        })
    })
    .map_err(st)?
    .collect::<std::result::Result<_, _>>()
    .map_err(st)
}

/// The plan's tasks, and for each the old task it continues, if any.
/// A plan replaces the slice's tasks: one continues an old task when it
/// carries its `id` or, failing that, has its goal. With `amend` the plan
/// is the old tasks, changed by the ones given and with new ones added.
fn merge(
    slice: &str,
    old: &[Old],
    given: Vec<TaskIn>,
    amend: bool,
) -> Result<(Vec<TaskIn>, Vec<Option<usize>>)> {
    let named = |id: &str| old.iter().position(|o| !id.is_empty() && o.id == id);
    for (i, t) in given.iter().enumerate() {
        if !t.id.is_empty() && given[..i].iter().any(|x| x.id == t.id) {
            return Err(Error::usage(format!(
                "task {i}: id {:?} is already another task's",
                t.id
            )));
        }
    }
    if !amend {
        let mut keep: Vec<Option<usize>> = vec![None; given.len()];
        for (i, t) in given.iter().enumerate() {
            keep[i] = named(&t.id).filter(|k| !keep.contains(&Some(*k)));
        }
        // By goal next, a done task first: a slice planned by an older
        // build can hold a finished task and a planned copy of it.
        for done in [true, false] {
            for (i, t) in given.iter().enumerate() {
                if keep[i].is_none() {
                    keep[i] = (0..old.len()).find(|k| {
                        (old[*k].status == "done") == done
                            && old[*k].goal.trim() == t.goal.trim()
                            && !keep.contains(&Some(*k))
                    });
                }
            }
        }
        return Ok((given, keep));
    }
    if old.is_empty() {
        return Err(Error::usage(format!("slice {slice} has no tasks to amend")));
    }
    let mut tasks: Vec<TaskIn> = old
        .iter()
        .enumerate()
        .map(|(i, o)| TaskIn {
            id: o.id.clone(),
            goal: o.goal.clone(),
            files: o.files.clone(),
            check: o.check.clone(),
            depends: o
                .depends
                .iter()
                .filter_map(|d| old[..i].iter().position(|x| x.idx == *d))
                .map(TaskRef::Idx)
                .collect(),
            kind: o.kind.clone(),
            acs: o.acs.clone(),
            matching: o.matching.clone(),
            risk: o.risk,
        })
        .collect();
    let mut keep: Vec<Option<usize>> = (0..old.len()).map(Some).collect();
    for p in given {
        let Some(k) = named(&p.id) else {
            if p.id.starts_with("tsk-") {
                return Err(Error::usage(format!(
                    "{} is not a task of slice {slice}",
                    p.id
                )));
            }
            tasks.push(p);
            keep.push(None);
            continue;
        };
        if old[k].status == "done" {
            return Err(Error::usage(format!(
                "{} is done and can't be amended; add a task for the change",
                p.id
            )));
        }
        let t = &mut tasks[k];
        if !p.goal.trim().is_empty() {
            t.goal = p.goal;
        }
        if !p.files.is_empty() {
            t.files = p.files;
        }
        if !p.check.is_empty() {
            t.check = p.check;
        }
        if !p.depends.is_empty() {
            t.depends = p.depends;
        }
        if !p.kind.is_empty() {
            t.kind = p.kind;
        }
        if !p.acs.is_empty() {
            t.acs = p.acs;
        }
        t.risk |= p.risk;
        if !p.matching.is_empty() {
            t.matching = p.matching;
        }
    }
    Ok((tasks, keep))
}

fn show(r: &TaskRef) -> String {
    match r {
        TaskRef::Idx(i) => i.to_string(),
        TaskRef::Id(s) => format!("the id {s:?}"),
    }
}

/// Where `r` points among the first `before` tasks: a position, the `id`
/// a task was given, or the id of the old task it continues.
fn position(
    tasks: &[TaskIn],
    keep: &[Option<usize>],
    old: &[Old],
    r: &TaskRef,
    before: usize,
) -> Option<usize> {
    match r {
        TaskRef::Idx(i) => (*i < before).then_some(*i),
        TaskRef::Id(s) => {
            (0..before).find(|j| tasks[*j].id == *s || keep[*j].is_some_and(|k| old[k].id == *s))
        }
    }
}

/// Each task's `depends` as positions of earlier tasks.
fn resolve(tasks: &[TaskIn], keep: &[Option<usize>], old: &[Old]) -> Result<Vec<Vec<usize>>> {
    let mut deps = Vec::with_capacity(tasks.len());
    for (i, t) in tasks.iter().enumerate() {
        if t.goal.trim().is_empty() {
            return Err(Error::usage(format!("task {i}: goal is empty")));
        }
        let mut d = Vec::with_capacity(t.depends.len());
        for r in &t.depends {
            let Some(j) = position(tasks, keep, old, r, i) else {
                return Err(Error::usage(format!(
                    "task {i}: depends on {}, which is not an earlier task",
                    show(r)
                )));
            };
            if !d.contains(&j) {
                d.push(j);
            }
        }
        deps.push(d);
    }
    Ok(deps)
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
    let words = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 3 && !ktesio_store::STOP.contains(&w.as_str()))
        .take(6)
        .collect::<Vec<_>>()
        .join("-");
    if words.is_empty() {
        // Keep the key portable for non-Latin questions and short labels.
        let key = text.trim().bytes().fold(0xcbf29ce484222325u64, |n, b| {
            (n ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        format!("choice-{key:016x}")
    } else {
        words
    }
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

/// Options trimmed, with empty or whitespace-only ones dropped.
fn clean_options(o: &[String]) -> Vec<String> {
    o.iter()
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

/// The one question card, rendered by Rust so the model never formats it.
/// `later` lists the questions left off it, as (record id, text).
pub fn render_card(
    slice: &str,
    items: &[(&CallIn, CallScore)],
    later: &[(String, String)],
) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut s = format!(
        "Before I build ({slice}), {} question{}:\n",
        items.len(),
        if items.len() == 1 { "" } else { "s" }
    );
    for (n, (c, sc)) in items.iter().enumerate() {
        let topic = c.tags.first().map_or("Plan", String::as_str);
        s.push_str(&format!(
            "[{topic}] {} of {} · {} left after this\n",
            n + 1,
            items.len(),
            items.len() - n - 1
        ));
        if !c.context.trim().is_empty() {
            s.push_str(&format!("   {}\n", c.context));
        } else {
            s.push_str(&format!("   This choice blocks work on {slice}.\n"));
        }
        s.push_str(&format!("{}. {}\n", n + 1, c.text.trim()));
        // With options, `plan` has checked the recommendation is one of them.
        // The recommended answer is listed first as a), the rest in order.
        let rec_t = c.recommend.trim();
        let mut opts = clean_options(&c.options);
        if opts.is_empty() && !rec_t.is_empty() {
            opts.push(rec_t.to_string());
        }
        if let Some(at) = opts.iter().position(|o| o == rec_t) {
            let r = opts.remove(at);
            opts.insert(0, r);
        }
        for (k, o) in opts.iter().enumerate() {
            let letter = (b'a' + k as u8) as char;
            let rec = if !rec_t.is_empty() && o == rec_t {
                " (recommended)"
            } else {
                ""
            };
            s.push_str(&format!("   {letter}) {o}{rec}\n"));
        }
        if rec_t.is_empty() {
            s.push_str("   Recommended: keep the current scope and pause affected work until you decide.\n");
        }
        if !c.why_now.is_empty() {
            s.push_str(&format!("   Why now: {}\n", c.why_now));
        } else {
            s.push_str("   The next dependent task needs this answer.\n");
        }
        let mut why: Vec<&str> = Vec::with_capacity(sc.why.len());
        for w in &sc.why {
            if !why.contains(&w.as_str()) {
                why.push(w);
            }
        }
        if !why.is_empty() {
            s.push_str(&format!("   why it matters: {}\n", why.join("; ")));
        }
    }
    if items.iter().all(|(c, _)| !c.recommend.trim().is_empty()) {
        s.push_str("Reply with letters (\"1a 2b\"), or \"ok\" for every recommended answer.\n");
    } else {
        s.push_str("Reply by number. Unanswered questions stay open.\n");
    }
    if !later.is_empty() {
        s.push_str("Not asked now, kept as open questions:\n");
        for (id, text) in later {
            s.push_str(&format!("   {id} {text}\n"));
        }
    }
    s
}

/// A stored effort belongs to its verdict's tier. An escalation must
/// use the new tier's defaults instead.
pub fn task_effort(
    conn: &ktesio_store::rusqlite::Connection,
    id: &str,
    tier: &str,
) -> Result<Option<String>> {
    conn.query_row(
        "SELECT effort FROM triaged WHERE task=?1 AND tier=?2 AND effort!=''",
        params![id, tier],
        |r| r.get(0),
    )
    .optional()
    .map_err(st)
}

fn verify_path(cache: &std::path::Path, task: &str) -> Option<std::path::PathBuf> {
    (task.len() == 10
        && task.starts_with("tsk-")
        && task[4..].bytes().all(|c| c.is_ascii_alphanumeric()))
    .then(|| cache.join(format!("verify-{task}.lock")))
}

/// Mark a planned verification for status readers. An interrupted verify
/// releases the OS lock without leaving a stale running state in SQLite.
pub fn verifying(store: &Store, task: &str) -> Result<Option<ktesio_model::FileLock>> {
    let Some(path) = store
        .path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .and_then(|p| verify_path(p, task))
    else {
        return Ok(None);
    };
    ktesio_model::lock_file(&path, std::time::Duration::from_millis(100))
        .map_err(|e| Error::env(format!("locking verify for {task}: {e}")))?
        .map(Some)
        .ok_or_else(|| Error::usage(format!("{task} is already being verified")))
}

/// Serialize publishing a revised plan with the short Git commit and
/// outcome phase of verify. Never hold a SQLite write lock across Git.
pub fn publication_lock(store: &Store) -> Result<Option<ktesio_model::FileLock>> {
    let Some(cache) = store.path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(None);
    };
    let lock = ktesio_model::lock_file(
        &cache.join("plan-write.lock"),
        std::time::Duration::from_secs(2),
    )
    .map_err(|e| Error::env(format!("locking the plan for update: {e}")))?
    .ok_or_else(|| {
        Error::usage("the plan is being updated or committed, retry after it finishes")
    })?;
    Ok(Some(lock))
}

/// A planned task, as verify needs it.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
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
    #[serde(skip)]
    pub risk: bool,
    #[serde(skip)]
    pub verdict: Option<(String, String)>,
}

// Retain the settled calls until the batch closes. On a partial reply the
// next session can still show the full counts and recheck superseded answers.
#[derive(Default, Deserialize, Serialize)]
struct QuestionBatch {
    open: Vec<CallIn>,
    answered: Vec<CallIn>,
}

pub fn pending(store: &Store, slice: &str) -> Result<Vec<CallIn>> {
    Ok(batch(store, slice)?.open)
}

fn batch(store: &Store, slice: &str) -> Result<QuestionBatch> {
    let raw: Option<String> = store
        .conn
        .query_row(
            "SELECT body FROM pending_calls WHERE slice=?1",
            [slice],
            |r| r.get(0),
        )
        .optional()
        .map_err(st)?;
    raw.map(|v| serde_json::from_str(&v))
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(|e| Error::env(format!("cannot read questions for {slice}: {e}")))
}

pub fn check_questions(store: &Store, task: &Task) -> Result<()> {
    let calls = pending(store, &task.slice)?;
    if calls.is_empty() {
        return Ok(());
    }
    // A worker can be addressed directly, bypassing normal group order.
    let mut query = store
        .conn
        .prepare_cached(
            "WITH RECURSIVE needed(id,depends) AS (
           SELECT id,depends FROM tasks WHERE id=?1
           UNION
           SELECT t.id,t.depends FROM needed n,json_each(n.depends) d
           JOIN tasks t ON t.slice=?2 AND t.idx=d.value
         ) SELECT id FROM needed",
        )
        .map_err(st)?;
    let needed = query
        .query_map(params![task.id, task.slice], |r| r.get::<_, String>(0))
        .map_err(st)?
        .collect::<std::result::Result<BTreeSet<_>, _>>()
        .map_err(st)?;
    for call in calls {
        if call.depends.is_empty()
            || call
                .depends
                .iter()
                .any(|d| matches!(d,TaskRef::Id(id) if needed.contains(id)))
        {
            return Err(Error::usage(format!(
                "{} needs an answer before work: {}. Ask the user, record the decision and re-plan {}",
                task.id, call.text, task.slice
            )));
        }
    }
    Ok(())
}

pub fn task(store: &Store, id: &str) -> Result<Option<Task>> {
    load_task(store, id, false)
}

/// Load the task and its review status in the same snapshot. Context and
/// previews stay available before the caller submits the verdict.
pub fn runnable_task(store: &Store, id: &str) -> Result<Option<Task>> {
    load_task(store, id, true)
}

fn load_task(store: &Store, id: &str, execute: bool) -> Result<Option<Task>> {
    let row = store
        .conn
        .query_row(
            "SELECT t.id, t.slice, t.goal, t.files, t.chk, t.kind, t.tier, t.asms, t.acs, t.attempts, t.status, s.intent,
             t.risk, v.tier, v.effort
             FROM tasks t JOIN slices s ON s.id=t.slice LEFT JOIN triaged v ON v.task=t.id WHERE t.id=?1",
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
                    risk: r.get(12)?,
                    verdict: r.get::<_,Option<String>>(13)?.zip(r.get(14)?),
                })
            },
        )
        .optional()
        .map_err(st)?;
    let Some(task) = row else {
        return Ok(None);
    };
    if execute {
        check_questions(store, &task)?;
    }
    if execute && task.risk && task.verdict.is_none() && task.status != "done" {
        return Err(Error::usage(format!(
            "{} needs triage before run or verify: submit a verdict for this task with plan on slice {}",
            task.id, task.slice
        )));
    }
    Ok(Some(task))
}

/// The open slices with a task left to do, newest first, for `status`: it
/// resumes the newest with planned tasks, and names a stranded one whose
/// tasks are all stopped or failed (dec-1tvwj2).
/// A copy of a task that an older build's re-plan left at the task's own
/// position is not work: beside a done one, or beside one tried more often.
pub fn open_slices(store: &Store) -> Result<Vec<ktesio_model::OpenSlice>> {
    slices_conn(&store.conn, "s.status='open'", [], store.path.parent()).map_err(st)
}

// Include stopped slices for evidence, even when too old for the resume hint.
const UNFINISHED: &str = "s.status IN ('open','stopped')";

/// Plans whose citations must reach HEAD to complete their intent.
pub fn progress_slices(store: &Store) -> Result<Vec<ktesio_model::OpenSlice>> {
    slices_conn(&store.conn, UNFINISHED, [], store.path.parent()).map_err(st)
}

/// The slices `which` picks that have a task left to do, newest first.
fn slices_conn(
    conn: &ktesio_store::rusqlite::Connection,
    which: &str,
    args: impl ktesio_store::rusqlite::Params,
    cache: Option<&std::path::Path>,
) -> ktesio_store::rusqlite::Result<Vec<ktesio_model::OpenSlice>> {
    let mut q = conn.prepare(&format!(
        "SELECT s.id, s.intent,
                sum(t.status='planned'), sum(t.status='stopped'),
                sum(t.status='done'), sum(t.status!='done'),
                sum(t.status='failed'),
                (SELECT substr(v, length(s.id) + 2) FROM meta
                 WHERE k='{REFUSED}' AND substr(v, 1, length(s.id) + 1)=s.id||' '),
                group_concat(CASE WHEN t.status!='done' THEN t.id END), s.status='stopped',
                group_concat(CASE WHEN t.status='stopped' THEN t.id END)
         FROM slices s JOIN tasks t ON t.slice=s.id
         WHERE {which} AND NOT EXISTS (
             SELECT 1 FROM tasks d
             WHERE d.slice=t.slice AND d.idx=t.idx AND d.id!=t.id
               AND trim(d.goal)=trim(t.goal) AND t.status!='done'
               AND (d.status='done' OR d.attempts>t.attempts))
         GROUP BY s.id HAVING sum(t.status!='done') > 0
         ORDER BY s.at DESC"
    ))?;
    // A read-only status call can still see the previous version's store.
    let has_calls = conn.table_exists(None, "pending_calls")?;
    q.query_map(args, |r| {
        Ok(ktesio_model::OpenSlice {
            id: r.get(0)?,
            intent: r.get(1)?,
            planned: r.get::<_, i64>(2)? as u32,
            stopped: r.get::<_, i64>(3)? as u32,
            done: r.get::<_, i64>(4)? as u32,
            unfinished: r.get::<_, i64>(5)? as u32,
            failed: r.get::<_, i64>(6)? as u32,
            refused: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
            paused: r.get(9)?,
            stopped_tasks: r
                .get::<_, Option<String>>(10)?
                .unwrap_or_default()
                .split(',')
                .filter(|id| id.starts_with("tsk-") && ktesio_model::well_formed(id))
                .map(String::from)
                .collect(),
            questions: if has_calls {
                let body: Option<String> = conn
                    .query_row(
                        "SELECT body FROM pending_calls WHERE slice=?1",
                        [r.get::<_, String>(0)?],
                        |row| row.get(0),
                    )
                    .optional()?;
                body.map(|v| serde_json::from_str::<QuestionBatch>(&v))
                    .transpose()
                    .map_err(|_| ktesio_store::rusqlite::Error::InvalidQuery)?
                    .unwrap_or_default()
                    .open
                    .into_iter()
                    .map(|c| c.text)
                    .collect()
            } else {
                Vec::new()
            },
            verifying: r
                .get::<_, String>(8)?
                .split(',')
                .filter(|id| {
                    cache
                        .and_then(|p| verify_path(p, id))
                        .is_some_and(|p| ktesio_model::lock_held(&p))
                })
                .map(str::to_owned)
                .collect(),
            ..Default::default()
        })
    })?
    .collect()
}

/// The `meta` row naming the slice a run stopped last and when:
/// `<slice> <unix seconds>`.
const STOPPED: &str = "stopped_slice";

/// The `meta` row saying why the host refused to start on a slice:
/// `<slice> <why>`.
const REFUSED: &str = "refused_slice";

/// Note that the host's CLI refused ktb's flags on `slice`, so that `status`
/// does not say to run it as it is.
pub fn note_refused(store: &Store, slice: &str, why: &str) -> Result<()> {
    Ok(store.set_meta(REFUSED, &format!("{slice} {why}"))?)
}

/// Forget [`note_refused`]: a run starts, which finds out anew.
pub fn clear_refused(store: &Store) -> Result<()> {
    store
        .conn
        .execute("DELETE FROM meta WHERE k=?1", [REFUSED])
        .map_err(st)?;
    Ok(())
}

/// How long `status` names a stopped slice.
const STOPPED_S: i64 = 7 * 24 * 3600;

/// Note that a run stopped `slice` now, for [`stopped_slice`].
pub fn note_stopped(store: &Store, slice: &str) -> Result<()> {
    Ok(store.set_meta(STOPPED, &format!("{slice} {}", now()))?)
}

/// The slice a run stopped last, for `status`: while it is still stopped,
/// has a task left to do, and for a week. Two lookups by key.
pub fn stopped_slice(store: &Store) -> Option<ktesio_model::OpenSlice> {
    stopped_slice_conn(&store.conn)
}

fn stopped_slice_conn(
    conn: &ktesio_store::rusqlite::Connection,
) -> Option<ktesio_model::OpenSlice> {
    let note: String = conn
        .query_row("SELECT v FROM meta WHERE k=?1", [STOPPED], |r| r.get(0))
        .ok()?;
    let (slice, at) = note.split_once(' ')?;
    if now() - at.parse::<i64>().ok()? > STOPPED_S {
        return None;
    }
    let s = slices_conn(conn, "s.id=?1 AND s.status='stopped'", [slice], None)
        .ok()?
        .pop()?;
    if !s.intent.is_empty() {
        let newer: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM slices n
                 JOIN slices o ON o.id=?1
                 WHERE n.intent=?2 AND n.id!=?1
                   AND (n.at > o.at OR (n.at = o.at AND n.status != 'stopped')))",
                params![s.id, s.intent],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if newer {
            return None;
        }
    }
    Some(s)
}

/// The OS lock a goal run holds from before its row is written until its
/// row says how it ended, beside its pids file in the cache folder. A
/// `running` row whose lock is free belongs to a run that died
/// (dec-mf02m6).
pub fn goal_lock(cache: &std::path::Path, run: &str) -> std::path::PathBuf {
    cache.join(format!("{run}.lock"))
}

/// Whether the goal run `run` may still have a live owner: its lock is
/// held, or it has no lock file (a run from a build before the lock,
/// whose owner can't be told dead from alive).
pub fn goal_alive(cache: &std::path::Path, run: &str) -> bool {
    let lock = goal_lock(cache, run);
    std::fs::symlink_metadata(&lock).is_err() || ktesio_model::lock_held(&lock)
}

/// The newest running goal run's open cap question, for `status`.
pub fn cap_ask(store: &Store) -> Option<ktesio_model::CapAsk> {
    // An in-memory store has no cache folder, so no run to check.
    let cache = store.path.parent().filter(|p| !p.as_os_str().is_empty())?;
    cap_ask_conn(&store.conn, cache)
}

fn cap_ask_conn(
    conn: &ktesio_store::rusqlite::Connection,
    cache: &std::path::Path,
) -> Option<ktesio_model::CapAsk> {
    // A cache from an older build has no ask columns: no question. A run
    // that died asks nothing; the next goal run marks it error.
    let mut q = conn
        .prepare(
            "SELECT id, ask_part, ask, ask_at FROM goal_runs
             WHERE status='running' AND ask IN ('asking','paused') ORDER BY at DESC",
        )
        .ok()?;
    let mut rows = q
        .query_map([], |r| {
            Ok(ktesio_model::CapAsk {
                run: r.get(0)?,
                part: r.get(1)?,
                state: r.get(2)?,
                at: r.get(3)?,
                wait_s: 0,
            })
        })
        .ok()?;
    rows.find_map(|r| r.ok().filter(|a| goal_alive(cache, &a.run)))
}

/// The unfinished tasks of this checkout's run state, each with its files,
/// read without writing or migrating the cache. A missing cache has none; one
/// that exists and cannot be read is an error that says so.
fn unfinished_tasks(
    root: &std::path::Path,
) -> std::result::Result<Vec<(String, Vec<String>)>, String> {
    let Some(conn) = ktesio_store::open_read_only(root) else {
        return Ok(Vec::new());
    };
    let bad =
        |e: ktesio_store::rusqlite::Error| ktesio_store::sql_error("run state unreadable", &e);
    let conn = conn.map_err(bad)?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
    let mut q = conn
        .prepare("SELECT id, files FROM tasks WHERE status!='done' ORDER BY slice, idx")
        .map_err(bad)?;
    let rows = q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(bad)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(bad)?;
    Ok(rows
        .into_iter()
        .map(|(id, files)| (id, serde_json::from_str(&files).unwrap_or_default()))
        .collect())
}

/// [`open_slices`], [`cap_ask`] and [`stopped_slice`] from an already-open
/// store, reporting an unreadable run state in the last tuple slot instead
/// of failing.
pub fn local_in(
    store: &Store,
) -> (
    Vec<ktesio_model::OpenSlice>,
    Option<ktesio_model::CapAsk>,
    Option<ktesio_model::OpenSlice>,
    Option<String>,
) {
    match slices_conn(&store.conn, UNFINISHED, [], store.path.parent()) {
        Ok(slices) => (slices, cap_ask(store), stopped_slice(store), None),
        Err(e) => (
            Vec::new(),
            None,
            None,
            Some(ktesio_store::sql_error("run state unreadable", &e)),
        ),
    }
}

/// [`open_slices`], [`cap_ask`] and [`stopped_slice`] without creating run
/// state: nothing when this clone has never planned anything, so `status`
/// stays a few file reads. Last, why the run state could not be read: "no
/// open slice" would be a guess then.
pub fn local_at(
    root: &std::path::Path,
) -> (
    Vec<ktesio_model::OpenSlice>,
    Option<ktesio_model::CapAsk>,
    Option<ktesio_model::OpenSlice>,
    Option<String>,
) {
    // Read only: no migration, nothing written by a status.
    let Some(conn) = ktesio_store::open_read_only(root) else {
        return (Vec::new(), None, None, None);
    };
    let read = || {
        let bad = |e| ktesio_store::sql_error("run state unreadable", &e);
        let conn = conn.map_err(bad)?;
        // Another ktb is making the cache: no run state yet.
        let made = conn
            .prepare("SELECT 1 FROM sqlite_schema WHERE name='tasks'")
            .and_then(|mut q| q.exists([]))
            .map_err(bad)?;
        if !made {
            return Ok((Vec::new(), None, None));
        }
        let slices =
            slices_conn(&conn, UNFINISHED, [], Some(&root.join(".ktesio/cache"))).map_err(bad)?;
        Ok((
            slices,
            cap_ask_conn(&conn, &root.join(".ktesio/cache")),
            stopped_slice_conn(&conn),
        ))
    };
    match read() {
        Ok((slices, ask, stopped)) => (slices, ask, stopped, None),
        Err::<_, String>(e) => (Vec::new(), None, None, Some(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(goal: &str, files: &[&str], depends: &[usize]) -> TaskIn {
        TaskIn {
            goal: goal.into(),
            files: files.iter().map(|s| s.to_string()).collect(),
            depends: depends.iter().map(|d| TaskRef::Idx(*d)).collect(),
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
        let deps = resolve(&ts, &[None; 4], &[]).unwrap();
        assert_eq!(groups(&ts, &deps), vec![0, 1, 2, 2]);
    }

    /// A temp repo (`.ktesio/` only), removed on drop.
    struct TmpRepo(std::path::PathBuf);

    impl Drop for TmpRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-ax39nt#ac6: plan works out every task's signals, from one read
    /// of the indexed files, before its write transaction opens; a re-plan
    /// does not size a done task again.
    #[test]
    fn signals_are_read_before_the_write_transaction() {
        use route::probe;
        let dir = TmpRepo(
            std::env::temp_dir().join(format!("ktesio-guard-plan-tx-{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&dir.0);
        std::fs::create_dir_all(dir.0.join(".ktesio")).unwrap();
        let repo = Repo::new(dir.0.clone());
        let store = Store::memory().unwrap();
        for (id, p) in [(1, "src/a.rs"), (2, "src/b.rs"), (3, "src/c.rs")] {
            store
                .conn
                .execute(
                    "INSERT INTO files(id, path, hash, size, mtime, lang, lines, doc, tokens) VALUES(?1, ?2, 0, 0, 0, 'rust', 40, '', x'')",
                    params![id, p],
                )
                .unwrap();
        }
        let tasks = vec![
            t("Fix the parser on empty input", &["src/a.rs"], &[]),
            t("Fix the lexer on tabs", &["src/b.rs"], &[]),
            t("Fix the printer on long lines", &["src/c.rs"], &[]),
        ];
        let reset = || {
            for c in [&probe::IN_TX, &probe::CALLS, &probe::SCANS] {
                c.with(|n| n.set(0));
            }
        };
        let read = |c: &'static std::thread::LocalKey<std::cell::Cell<usize>>| c.with(|n| n.get());
        let args = |slice: &str| PlanArgs {
            tasks: tasks.clone(),
            slice: slice.into(),
            ..Default::default()
        };
        reset();
        let out = plan(&repo, &Config::default(), &store, None, args("")).unwrap();
        assert_eq!(out.tasks.len(), 3);
        assert_eq!(
            (
                read(&probe::CALLS),
                read(&probe::IN_TX),
                read(&probe::SCANS)
            ),
            (3, 0, 1)
        );
        store
            .conn
            .execute(
                "UPDATE tasks SET status='done' WHERE id=?1",
                [&out.tasks[0].id],
            )
            .unwrap();
        reset();
        let again = plan(&repo, &Config::default(), &store, None, args(&out.slice)).unwrap();
        assert_eq!(again.tasks[0].status, "done");
        assert_eq!(
            (
                read(&probe::CALLS),
                read(&probe::IN_TX),
                read(&probe::SCANS)
            ),
            (2, 0, 1)
        );
    }

    #[test]
    fn kinds() {
        assert_eq!(kind_of("Add tests for export"), "test");
        assert_eq!(kind_of("Fix the crash on empty input"), "fix");
        assert_eq!(kind_of("Export rows as CSV"), "feature");
        assert_eq!(kind_of("Rename Foo to Bar"), "rename");
    }
}
