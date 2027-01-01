//! Done means verified. `verify` runs the project's own checks, the task's
//! check, acceptance-check links, controls and per-path rules; on a pass it
//! commits the task with its ids as trailers and stores the outcome.
//! `check` finds drift between records and code. `digest` renders the one
//! screen a person reads. `accept` / `reject` settle assumptions, and a
//! reject lists exactly the commits built on it.

mod attempt;
pub use attempt::{acknowledge, verification_history, verification_status};
mod bounded;
mod check;
mod citations;
mod confirm;
mod digest;
mod digest_text;
mod log;
mod markdown;
mod quiet;
mod revert;
mod rules;
mod run;
mod stopped;

use std::collections::BTreeSet;
use std::time::Instant;

use ktesio_guard::{Task, tier_up};
use ktesio_model::{Config, Error, GitFault, Kind, Repo, Result, Trackers, git, path_matches};
use ktesio_store::Store;
use ktesio_store::rusqlite::params;
use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::xxh3_64;

pub use check::{CheckArgs, CheckOut, Finding, check};
pub use citations::{CitationEdit, FixCitationsOut, FixedFile, fix_citations};
pub use confirm::{
    ConfirmOut, DecisionReview, DecisionTitle, ReviewGroup, confirm, confirm_reviewed,
    review_decisions,
};
pub use digest::{DigestArgs, DigestOut, SettleOut, accept, digest, reject, rollback_list};
pub use markdown::{check_markdown, digest_markdown};
pub use revert::revert_slice;
pub use run::{Ran, detect_commands, run_cmd};

/// Never committed by verify, even in a repo without a .gitignore for them.
/// The bare names match a link by that name, which a folder rule doesn't.
const JUNK: &[&str] = &[
    ":(exclude,glob)**/__pycache__",
    ":(exclude,glob)**/__pycache__/**",
    ":(exclude,glob)**/*.pyc",
    ":(exclude,glob)**/.pytest_cache",
    ":(exclude,glob)**/.pytest_cache/**",
    ":(exclude,glob)**/node_modules",
    ":(exclude,glob)**/node_modules/**",
    ":(exclude,glob)**/.DS_Store",
];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyArgs {
    /// A planned task id, or free text for unplanned work.
    pub task: String,
    /// Commit the task on a pass (one commit per task, ids as trailers).
    #[serde(default)]
    pub commit: bool,
    /// With `commit`: commit tracked and staged changes only, and leave
    /// every untracked file alone.
    #[serde(default)]
    pub tracked: bool,
    /// With `commit`: the commit message, its first line the subject. The
    /// Ktesio trailers are still added. Empty writes the usual message.
    #[serde(default)]
    pub message: String,
    /// Tokens the task used, when the host reports them; 0 when no model
    /// ran for it. Left out, a passing chore that changed only records
    /// counts 0 and anything else the tier's estimate.
    #[serde(default)]
    pub tokens: Option<u64>,
    /// Cost in US dollars, when the host reports it.
    #[serde(default)]
    pub usd: Option<f64>,
    /// Seconds each check may run in this verify only, over
    /// [`TIMEOUT_ENV`] and `[verify] timeout_s`. Never written anywhere.
    #[serde(default)]
    pub timeout: Option<u64>,
    /// Headless runs only: how long the host attempt took.
    #[serde(skip)]
    pub ms: Option<u64>,
    /// Headless runs only: the model that actually ran.
    #[serde(skip)]
    pub model: Option<String>,
    /// Headless runs only: the attempt timed out or stopped changing files.
    /// A same-tier retry would likely loop again, so it escalates.
    #[serde(skip)]
    pub stuck: bool,
    /// Internal: skip the post-commit index sync (used by ephemeral parallel
    /// worktree runs, where the main checkout syncs once after merging).
    #[serde(skip)]
    pub skip_sync: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CopyTrigger {
    pub path: String,
    pub reason: CopyReason,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyReason {
    FileExtension,
    CatalogPath,
    JsxText,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Review {
    pub lenses: Vec<&'static str>,
    /// Only paths and reasons. A path match does not prove a change to copy.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub copy_triggers: Vec<CopyTrigger>,
    /// `task`: review this task before its commit (risk tags);
    /// `slice`: review with the slice diff before the PR.
    pub when: &'static str,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct VerifyOut {
    pub pass: bool,
    /// Commands run, with their result: (command, ok, ms, cached).
    pub ran: Vec<Ran>,
    /// First blocking command, excluding accepted control warnings.
    #[serde(skip)]
    failed_command: Option<usize>,
    /// The failure: a failed command's failure lines (at most 40) and,
    /// when lines were left out, the path of its full log.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub failure: String,
    /// Things a person or reviewer should look at; not failures.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<String>,
    /// Changes in the tree that are not this task's, so its commit leaves
    /// them out: files it does not name, records its slice did not write,
    /// untracked files from before the slice, untracked tool droppings
    /// (a `node_modules` link git doesn't ignore, to be ignored, not added).
    /// `git add` one of the others to include it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sha: String,
    /// The commit landed, then updating the cache after it failed (the
    /// index or the run state). The pass and `sha` stand.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub index_error: String,
    pub outcome: i64,
    pub review: Review,
    /// What to do next: `done`, `retry` (same tier, failure in context),
    /// `escalate` (one tier up), `stop` (only this branch stops), or
    /// `pause` (an assumption must be settled first, or a stopped rebase,
    /// cherry-pick or the like finished, and nothing was run;
    /// or the checks passed and the commit is held over tracked changes it
    /// would leave out).
    pub next: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Intents moved to another status by what this verify saw (a
    /// `[[status]]` move): in its commit, or in the tree when it stopped.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<ktesio_model::Move>,
    /// The slice's intent, carried to the id a status move gave it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slice_intent: Option<ktesio_guard::SliceIntent>,
    pub ms: u64,
}

/// The moves the commit about to be made causes (its trailers and the
/// tree against HEAD, and the slice closing when this is its last task),
/// written and staged so that commit carries them; with the moves `plan`
/// left in the tree for this task's intent.
///
/// Each move is pushed to `out.moved` as it lands, so the caller can remove
/// the files when a later step fails. `kept` gets the ones an intent a newer
/// ktb wrote does not take. In a partial clone that can't fetch what the
/// events are read from, the commit is made without the moves they cause, or
/// may have caused first, and `out.flags` says so. `changed` is the tree's changes the verify
/// started from, with whether HEAD names a commit. Returns the paths it
/// staged.
fn commit_moves(
    repo: &Repo,
    store: &Store,
    t: &Task,
    msg: &str,
    (changed, born): (&[String], bool),
    out: &mut VerifyOut,
    kept: &mut Vec<ktesio_model::PendingMove>,
) -> Result<Vec<String>> {
    let statuses = ktesio_model::Statuses::try_load(&repo.root)?;
    if !ktesio_model::any_moves(&statuses) {
        return Ok(Vec::new());
    }
    let root = &repo.root;
    let (records, _) = repo.load(&Kind::ALL)?;
    let mut local = Vec::new();
    if !t.slice.is_empty() && !t.intent.is_empty() {
        // A slice this checkout didn't plan has no tasks here: whether it
        // is closing is not known, so it isn't (#272).
        let (known, open): (i64, i64) = store
            .conn
            .query_row(
                "SELECT count(*), count(*) FILTER (WHERE status!='done' AND id!=?2)
                 FROM tasks WHERE slice=?1",
                params![t.slice, t.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(st)?;
        // A slice stranded by a rewrite never built the live intent, so
        // its closing moves nothing (dec-vyps42, dec-1tvwj2).
        if known > 0 && open == 0 && ktesio_model::stranded(&records, &t.intent).is_none() {
            let live = ktesio_model::live_intent(&records, &t.intent).to_string();
            local.push((live, "slice-closed"));
        }
    }
    // Before the first commit git has no HEAD to read: nothing is there.
    let facts = |view| match ktesio_model::try_facts(root, &records, view) {
        Err(_) if !born => Ok(ktesio_model::facts(root, &records, view)),
        f => f,
    };
    let seen = facts(ktesio_model::View::Rev("HEAD"))
        .and_then(|before| Ok((before, facts(ktesio_model::View::Staged { msg })?)));
    let mut unread = None;
    let (before, after) = match seen {
        Ok(seen) => seen,
        Err(e)
            if matches!(e.fault, GitFault::Other | GitFault::TimedOut)
                && ktesio_model::partial_clone(root) =>
        {
            unread = Some(e.line);
            Default::default()
        }
        Err(e) => return Err(e.into()),
    };
    let mut seen = ktesio_model::Seen {
        before,
        after,
        local,
        unread: unread.is_some(),
        ..Default::default()
    };
    let due = ktesio_model::due(&statuses, &records, &seen);
    if let Some(why) = unread {
        let other = if due.is_empty() { "" } else { "other " };
        // The slice closing, where the status lists another event first.
        seen.unread = false;
        let held: Vec<String> = ktesio_model::due(&statuses, &records, &seen)
            .iter()
            .filter(|h| !due.iter().any(|d| d.rec.meta.id == h.rec.meta.id))
            .map(|h| format!("{} ({} -> {} on {})", h.rec.meta.id, h.from, h.to, h.event))
            .collect();
        let held = if held.is_empty() {
            String::new()
        } else {
            format!(
                ". Not moved either, as an event its status lists first may have happened: {}; if that sync does not move it, do it with `ktb record intent --supersedes ID --state STATUS`",
                held.join(", ")
            )
        };
        out.flags.push(format!(
            "no {other}status move was made for this commit: it takes files this partial clone lacks, and git could not fetch them ({why}). `ktb sync` reads the commit again once the remote answers{held}"
        ));
    }
    let mut wrote = ktesio_model::MovesWritten::default();
    let done = ktesio_model::write_moves_into(repo, &due, "", &mut wrote);
    out.moved.append(&mut wrote.moved);
    kept.append(&mut wrote.kept);
    done?;
    // Stage what this wrote, and the moves still in the tree on this
    // task's intent (plan's), down its chain.
    let mut paths: Vec<String> = out.moved.iter().map(|m| m.path.clone()).collect();
    if !t.intent.is_empty() && ktesio_model::stranded(&records, &t.intent).is_none() {
        let (records, _) = repo.load(&Kind::ALL)?;
        let loose: BTreeSet<&String> = changed
            .iter()
            .filter(|p| p.starts_with(".ktesio/intents/"))
            .collect();
        let mut at = ktesio_model::live_intent(&records, &t.intent).to_string();
        for _ in 0..16 {
            let Some(r) = records.iter().find(|r| r.meta.id == at) else {
                break;
            };
            if !loose.contains(&r.path) || ktesio_model::moved_of(r).is_none() {
                break;
            }
            paths.push(r.path.clone());
            match r.meta.supersedes.first() {
                Some(s) => at = s.clone(),
                None => break,
            }
        }
    }
    paths.sort();
    paths.dedup();
    if !paths.is_empty() {
        let spec: String = paths.iter().map(|p| format!(":(literal){p}\0")).collect();
        git_paths(repo, &["add", "-A"], &spec)?;
    }
    Ok(paths)
}

/// The move a task that stopped with its retries spent causes
/// (`task-stopped`), written to the tree.
fn stopped_moves(repo: &Repo, intent: &str) -> Result<ktesio_model::MovesWritten> {
    let statuses = ktesio_model::Statuses::try_load(&repo.root)?;
    if !ktesio_model::any_moves(&statuses) {
        return Ok(Default::default());
    }
    let (records, _) = repo.load(&Kind::ALL)?;
    // A task of a slice stranded by a rewrite stopping says nothing about
    // the live intent, which the slice never built.
    if ktesio_model::stranded(&records, intent).is_some() {
        return Ok(Default::default());
    }
    let live = ktesio_model::live_intent(&records, intent).to_string();
    let seen = ktesio_model::Seen {
        local: vec![(live, "task-stopped")],
        only: Some(&["task-stopped"]),
        ..Default::default()
    };
    ktesio_model::write_moves(repo, &ktesio_model::due(&statuses, &records, &seen), "")
}

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn st(e: ktesio_store::rusqlite::Error) -> Error {
    Error::env(ktesio_store::sql_error("state", &e))
}

/// The working tree's changes, from one `git status`.
#[derive(Debug, Default)]
pub struct Changes {
    /// Paths changed against HEAD, staged or not, plus untracked ones;
    /// never the cache or junk. Sorted.
    pub files: Vec<String>,
    /// Where a renamed file was: git lists its new path alone.
    pub moved_from: Vec<String>,
    /// Untracked, unignored paths, each file on its own, unfiltered.
    pub untracked: Vec<String>,
    /// Paths a merge of any kind left unresolved in the index.
    pub unmerged: Vec<String>,
    /// Paths whose deletion is staged, the file gone or kept and ignored.
    pub removed: Vec<String>,
    /// New paths marked with `git add -N`: tracked, with nothing staged.
    pub noted: Vec<String>,
    /// Staged paths with no file on disk that git does not call deleted:
    /// outside what a sparse checkout holds.
    pub sparse: Vec<String>,
    /// All unfiltered paths reported by `git status` (including rename origins),
    /// so `sync_with_dirty` stats every modified, staged, deleted, renamed or
    /// untracked path while skipping clean tracked entries.
    pub dirty: std::collections::HashSet<String>,
    /// The repo is in a git checkout. Not in one, there is no change to see.
    pub git: bool,
}

/// The working tree's changes against HEAD, staged or not, and its
/// untracked files, from one `git status --porcelain -z`. Unlike `git
/// diff`, status writes back the index entries it refreshes, so a fresh
/// clone's racily clean entries are hashed once, not on every call
/// (dec-rnygjk). Before the first commit everything staged counts. A git
/// that can't answer is an error, never "no changes".
pub fn changes(repo: &Repo) -> Result<Changes> {
    if !ktesio_model::in_git(&repo.root) {
        return Ok(Changes::default());
    }
    let out = git(
        &repo.root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )?;
    let mut c = Changes {
        git: true,
        ..Default::default()
    };
    // `XY path\0`; a rename or copy adds `orig\0` after the new path.
    let mut it = out.split('\0').peekable();
    while let Some(e) = it.next() {
        let (Some(xy), Some(path)) = (e.get(..2), e.get(3..)) else {
            continue;
        };
        let from = it.next_if(|_| xy.contains(['R', 'C']));
        if let Some(f) = from {
            c.moved_from.push(f.to_string());
        }
        if path.is_empty() {
            continue;
        }
        // A rename no `git add` staged (its new name is only noted, with
        // `git add -N`): the old name's deletion is a change of its own.
        if let Some(from) = from {
            c.dirty.insert(from.to_string());
            if xy.ends_with('R') {
                c.files.push(from.to_string());
            }
        }
        c.dirty.insert(path.to_string());
        if xy == "??" {
            c.untracked.push(path.to_string());
        }
        if matches!(xy, "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU") {
            c.unmerged.push(path.to_string());
        }
        if xy == "D " {
            c.removed.push(path.to_string());
        }
        if matches!(xy, " A" | " R" | " C") {
            c.noted.push(path.to_string());
        }
        if matches!(xy, "M " | "A " | "T " | "R " | "C ")
            && std::fs::symlink_metadata(repo.root.join(path)).is_err()
        {
            c.sparse.push(path.to_string());
        }
        c.files.push(path.to_string());
    }
    c.removed.retain(|p| !c.untracked.contains(p));
    c.files
        .retain(|p| !p.starts_with(".ktesio/cache/") && !is_junk(p));
    c.files.sort();
    c.files.dedup();
    Ok(c)
}

/// Files changed in the working tree relative to HEAD, plus untracked ones.
pub fn changed_files(repo: &Repo) -> Result<Vec<String>> {
    Ok(changes(repo)?.files)
}

/// Untracked files that are not this task's work, so they stay out of its
/// commit and never count as its change: with `tracked`, all of them; for
/// a planned task, the ones that were here when its slice was planned and
/// that the task doesn't name. Free-text verify has neither, and nothing
/// to tell them from the change's new files, so its commit stops and asks.
fn strays(store: &Store, t: &Task, a: &VerifyArgs, untracked: &[String]) -> Result<Vec<String>> {
    let untracked: Vec<String> = untracked
        .iter()
        .filter(|p| !p.starts_with(".ktesio/") && !is_junk(p))
        .cloned()
        .collect();
    if untracked.is_empty() || a.tracked {
        return Ok(untracked);
    }
    let base: String = if t.slice.is_empty() {
        String::new()
    } else {
        store
            .conn
            .query_row(
                "SELECT untracked FROM slices WHERE id=?1",
                [&t.slice],
                |r| r.get(0),
            )
            .unwrap_or_default()
    };
    if base.is_empty() {
        // A slice planned by an older build commits as it always did.
        if !a.commit || !t.slice.is_empty() {
            return Ok(Vec::new());
        }
        let names: Vec<&str> = untracked.iter().take(8).map(String::as_str).collect();
        let more = untracked.len() - names.len();
        return Err(Error::usage(format!(
            "verify --commit: {} untracked file(s) and no plan to say whose they are: {}{}. `git add` the ones this change needs, then verify again with `--tracked` (`tracked: true`): it commits tracked and staged changes and leaves other untracked files alone",
            untracked.len(),
            names.join(", "),
            if more > 0 {
                format!(" (+{more} more)")
            } else {
                String::new()
            }
        )));
    }
    let base: BTreeSet<String> = serde_json::from_str(&base).unwrap_or_default();
    Ok(untracked
        .into_iter()
        .filter(|p| base.contains(p) && !t.files.iter().any(|f| path_matches(f, p)))
        .collect())
}

/// The changes in `files` that are not this planned task's work, however
/// new: paths its `files` do not cover (on a done task, its slice's tasks'
/// `files`) and that are not staged, or are staged but named by a task
/// running beside it (its own staging, #266), and records its slice did
/// not write.
/// A record is the slice's when it names the slice's intent, a task or an
/// assumption of it (its id, a link or a supersede), or one of its `paths`
/// is in scope. `None`: free text, or a task that names no files (or `.`),
/// keeps every change.
fn not_named(
    repo: &Repo,
    store: &Store,
    t: &Task,
    records: &mut Option<Vec<ktesio_model::Record>>,
    files: &[String],
) -> Result<Option<Vec<String>>> {
    if t.id.is_empty() || files.is_empty() {
        return Ok(None);
    }
    let list = |s: String| serde_json::from_str::<Vec<String>>(&s).unwrap_or_default();
    let mut scope = t.files.clone();
    let mut ids: BTreeSet<String> = [&t.intent, &t.slice, &t.id]
        .into_iter()
        .chain(&t.asms)
        .filter(|s| !s.is_empty())
        .cloned()
        .collect();
    let mut q = store
        .conn
        .prepare_cached("SELECT id, files, asms, status FROM tasks WHERE slice=?1")
        .map_err(st)?;
    let rows = q
        .query_map([&t.slice], |r| {
            Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(st)?;
    for row in rows {
        let (id, named, asms, status): (String, String, String, String) = row.map_err(st)?;
        ids.insert(id);
        ids.extend(list(asms));
        if t.status == "done" && status == "done" {
            // A follow-up (a slice review's fixes) may touch any finished
            // task's files; a task still running owns its own.
            scope.extend(list(named));
        }
    }
    let scope: Vec<&str> = scope
        .iter()
        .map(|p| p.trim().trim_start_matches("./").trim_end_matches('/'))
        .filter(|p| !p.is_empty())
        .collect();
    if scope.is_empty() || scope.iter().any(|s| *s == "." || *s == "**") {
        return Ok(None);
    }
    let staged = names(repo, &["diff", "--cached", "--name-only", "-z"])?;
    // A path a task running beside this one names is that task's, staged
    // or not: staging is how its own verify, or its agent, takes it.
    let mut beside = if staged.is_empty() {
        Vec::new()
    } else {
        beside(store, t)?
    };
    // `.` or `**` names no file in particular.
    beside.retain(|p| p != "." && p != "**");
    let claimed = |f: &String| staged.contains(f) && !beside.iter().any(|o| path_matches(o, f));
    // Only a record path the scope covers: a folder or `**` would claim
    // another session's records.
    let about = |p: &str| {
        let p = p.trim().trim_start_matches("./");
        !p.is_empty() && !p.contains('*') && scope.iter().any(|s| path_matches(s, p))
    };
    let out: Vec<&String> = files
        .iter()
        .filter(|f| !scope.iter().any(|s| path_matches(s, f)) && !claimed(f))
        .collect();
    // Records are read only when one is in question.
    if records.is_none() && out.iter().any(|f| f.starts_with(".ktesio/")) {
        *records = Some(repo.load(&Kind::ALL)?.0);
    }
    let records = records.as_deref().unwrap_or_default();
    // A record written before a status move links the id the intent had.
    if !t.intent.is_empty() && !records.is_empty() {
        ids.extend(ktesio_model::status_aliases(records, &t.intent));
    }
    let slices = |r: &ktesio_model::Record| {
        std::iter::once(r.meta.id.as_str())
            .chain(
                r.meta
                    .links
                    .iter()
                    .map(|l| l.split_once(':').map_or(l.as_str(), |x| x.1.trim())),
            )
            .chain(r.meta.supersedes.iter().map(String::as_str))
            .any(|i| ids.contains(i))
            || r.meta.paths.iter().any(|p| about(p))
    };
    Ok(Some(
        out.into_iter()
            .filter(|f| {
                !(f.starts_with(".ktesio/") && records.iter().any(|r| r.path == **f && slices(r)))
            })
            .cloned()
            .collect(),
    ))
}

/// What the commit would leave out that holds it, as (`ran_with`,
/// `citing`): tracked changes, and files new since the slice that the
/// commit's own code names, which the checks ran with; and changes that
/// cite the task's checks, the proof its commit claims. Never records,
/// nor the files of a task that runs beside this one (its parallel group,
/// not done), which commits its own. Read only when some are left.
fn held_back(
    repo: &Repo,
    store: &Store,
    t: &Task,
    h: Held,
) -> Result<(BTreeSet<String>, BTreeSet<String>)> {
    let others = beside(store, t)?;
    let untracked: BTreeSet<&str> = h.untracked.iter().map(String::as_str).collect();
    let code: Vec<&String> = h
        .unnamed
        .iter()
        .filter(|f| !f.starts_with(".ktesio/") && !is_junk(f))
        .filter(|f| !others.iter().any(|o| path_matches(o, f)))
        .collect();
    let (mut ran_with, mut citing) = (BTreeSet::new(), BTreeSet::new());
    if code.is_empty() {
        return Ok((ran_with, citing));
    }
    if h.checked {
        // The unnamed files are changes against HEAD: those not untracked
        // are tracked changes.
        ran_with.extend(
            code.iter()
                .filter(|f| !untracked.contains(f.as_str()))
                .map(|f| f.to_string()),
        );
        // A file new since the slice that the commit's own code names as
        // a path or module (an import) is what they ran with (#290).
        let mut new: Vec<(&String, &str)> = code
            .iter()
            .filter(|f| untracked.contains(f.as_str()) && !unscanned(f))
            .filter_map(|f| name_of(f).map(|n| (*f, n)))
            .collect();
        if !new.is_empty() {
            let mine: Vec<&String> = h
                .committed
                .iter()
                .filter(|f| !f.starts_with(".ktesio/") && !unscanned(f))
                .collect();
            each_added(repo, h.born, &mine, &untracked, |_, text| {
                new.retain(|(f, n)| {
                    let named = names_file(text, n);
                    if named {
                        ran_with.insert(f.to_string());
                    }
                    !named
                });
            })?;
        }
    }
    if !t.intent.is_empty() && !t.acs.is_empty() {
        let ids = ktesio_model::status_aliases(h.records, &t.intent);
        let needles: Vec<String> = ids
            .iter()
            .flat_map(|id| {
                t.acs
                    .iter()
                    .map(move |ac| format!("{id}#{}", ktesio_model::ac_bare(ac)))
            })
            .collect();
        let scan: Vec<&String> = code
            .into_iter()
            .filter(|f| !unscanned(f))
            .filter(|f| ktesio_model::View::citation_path(f))
            .collect();
        each_added(repo, h.born, &scan, &untracked, |f, text| {
            if needles.iter().any(|n| cites(text, n)) {
                citing.insert(f.to_string());
            }
        })?;
    }
    Ok((ran_with, citing))
}

/// What [`held_back`] weighs a planned commit's left-out changes against.
struct Held<'a> {
    unnamed: &'a [String],
    untracked: &'a [String],
    /// The paths the commit would take.
    committed: &'a [String],
    records: &'a [ktesio_model::Record],
    /// Checks ran on code the commit holds, so a tracked change or a new
    /// file it names may be what they passed on.
    checked: bool,
    /// HEAD names a commit.
    born: bool,
}

/// Prose, images, logs and build output: neither an import nor a test.
fn unscanned(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    let ext = name.rsplit_once('.').map_or("", |x| x.1);
    matches!(
        ext,
        "md" | "markdown"
            | "txt"
            | "rst"
            | "adoc"
            | "org"
            | "log"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "ico"
            | "pdf"
            | "map"
    ) || p
        .split('/')
        .rev()
        .skip(1)
        .any(|d| matches!(d, "dist" | "build" | "out" | "target" | "coverage"))
}

/// The word a file goes by where code uses it: its name less the last
/// extension, or its folder's name for a folder's entry file. Under four
/// characters it names nothing in particular.
fn name_of(path: &str) -> Option<&str> {
    let mut parts = path.rsplit('/');
    let file = parts.next()?;
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let stem = if matches!(stem, "index" | "mod" | "lib" | "main" | "__init__") {
        parts.next()?
    } else {
        stem
    };
    (stem.chars().count() >= 4).then_some(stem)
}

/// `text` names `w` as a path or module: a whole word (no letter, digit,
/// `_` or `-` after it) right after `/`, a quote, `::`, or `mod`,
/// `import`, `from`, `use` or `require` and a space.
fn names_file(text: &str, w: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    !w.is_empty()
        && text.match_indices(w).any(|(i, _)| {
            let before = &text[..i];
            !text[i + w.len()..].chars().next().is_some_and(word)
                && (before.ends_with(['/', '\'', '"', '`'])
                    || before.ends_with("::")
                    || ["mod ", "import ", "from ", "use ", "require "]
                        .iter()
                        .any(|k| before.ends_with(k)))
        })
}

/// `text` cites `id#acN` as `status` counts a citation: no digit after it.
fn cites(text: &str, needle: &str) -> bool {
    !needle.is_empty()
        && text.match_indices(needle).any(|(i, _)| {
            !text
                .as_bytes()
                .get(i + needle.len())
                .is_some_and(u8::is_ascii_digit)
        })
}

/// `git grep -H -z` writes path NUL text LF. A path can itself contain a
/// newline or a check id. Only the text can cite a check.
fn citation_lines(mut text: &str) -> impl Iterator<Item = (&str, &str)> {
    std::iter::from_fn(move || {
        let (path, rest) = text.split_once('\0')?;
        let (line, tail) = rest.split_once('\n').unwrap_or((rest, ""));
        text = tail;
        Some((path, line))
    })
    .filter(|(path, _)| ktesio_model::View::citation_path(path))
}

/// Outside the proposed commit, rely on unchanged evidence only. A check
/// can create, modify or even stage a file after our initial status scan.
fn omitted_citations<'a>(
    repo: &Repo,
    text: &'a str,
    files: &[String],
) -> Result<BTreeSet<&'a str>> {
    let mut outside: BTreeSet<_> = citation_lines(text)
        .map(|(path, _)| path)
        .filter(|path| files.binary_search_by(|p| p.as_str().cmp(path)).is_err())
        .collect();
    if !outside.is_empty() {
        let dirty = changes(repo)?.dirty;
        outside.retain(|p| dirty.contains(*p));
    }
    Ok(outside)
}

/// Checks with no citation, and files to hold when a check's only citations
/// are omitted changes. Each check has one needle per intent alias.
fn uncited(
    text: &str,
    needles: &[Vec<String>],
    omitted: &BTreeSet<&str>,
) -> (Vec<String>, BTreeSet<String>) {
    let mut missing = Vec::new();
    let mut held = BTreeSet::new();
    'checks: for ns in needles {
        let mut paths = BTreeSet::new();
        for (path, line) in citation_lines(text) {
            if ns.iter().any(|n| cites(line, n)) {
                if !omitted.contains(path) {
                    continue 'checks;
                }
                paths.insert(path);
            }
        }
        if paths.is_empty() {
            missing.extend(ns.first().cloned());
        } else {
            held.extend(paths.into_iter().map(str::to_owned));
        }
    }
    (missing, held)
}

/// Calls `f` with each path's added text, one at a time: an untracked
/// file's text (up to 200 files of 1 MiB, none with a NUL byte), a
/// tracked file's lines added against HEAD, when there is one (`born`).
fn each_added(
    repo: &Repo,
    born: bool,
    paths: &[&String],
    untracked: &BTreeSet<&str>,
    mut f: impl FnMut(&str, &str),
) -> Result<()> {
    let (new, old): (Vec<&String>, Vec<&String>) =
        paths.iter().partition(|p| untracked.contains(p.as_str()));
    for p in new.into_iter().take(200) {
        let path = repo.root.join(p);
        if !std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 1 << 20) {
            continue;
        }
        if let Ok(b) = std::fs::read(&path) {
            if !b.contains(&0) {
                f(p, &String::from_utf8_lossy(&b));
            }
        }
    }
    if old.is_empty() || !born {
        return Ok(());
    }
    // Header paths come back as git writes them: `b/<path>`, a tab after
    // one with a space, or C-quoted. Prefixes are set, since a config's
    // `diff.noprefix` or `diff.mnemonicPrefix` would change them.
    let mut by_header: std::collections::HashMap<String, &String> = Default::default();
    for p in &old {
        by_header.insert(format!("b/{p}"), p);
        by_header.insert(format!("\"b/{}\"", c_quote(p)), p);
    }
    let specs: Vec<String> = old.iter().map(|p| format!(":(literal){p}")).collect();
    let mut args = vec![
        "--no-literal-pathspecs",
        "-c",
        "core.quotePath=false",
        "diff",
        "-U0",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "HEAD",
        "--",
    ];
    // Past the system's argument limit git would not start: the whole diff
    // then, of which only the paths asked for are read below.
    if specs.iter().map(|s| s.len() + 1).sum::<usize>() < 16 << 10 {
        args.extend(specs.iter().map(String::as_str));
    }
    let diff = git(&repo.root, &args)?;
    let (mut cur, mut header, mut text) = (None::<&String>, false, String::new());
    for l in diff.lines() {
        if l.starts_with("diff --git ") {
            if let Some(c) = cur.take() {
                f(c, &text);
            }
            (header, text) = (true, String::new());
        } else if header && l.starts_with("@@") {
            header = false;
        } else if header {
            if let Some(h) = l.strip_prefix("+++ ") {
                cur = by_header.get(h.trim_end_matches('\t')).copied();
            }
        } else if let (Some(_), Some(added)) = (cur, l.strip_prefix('+')) {
            text.push_str(added);
            text.push('\n');
        }
    }
    if let Some(c) = cur {
        f(c, &text);
    }
    Ok(())
}

/// A path as git C-quotes it with `core.quotePath=false`.
fn c_quote(p: &str) -> String {
    let mut s = String::new();
    for c in p.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\t' => s.push_str("\\t"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\x07' => s.push_str("\\a"),
            '\x08' => s.push_str("\\b"),
            '\x0b' => s.push_str("\\v"),
            '\x0c' => s.push_str("\\f"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                s.push_str(&format!("\\{:03o}", c as u32))
            }
            c => s.push(c),
        }
    }
    s
}

/// The `files` of the tasks that run beside `t` (its parallel group) and
/// are not done: each commits its own.
fn beside(store: &Store, t: &Task) -> Result<Vec<String>> {
    let mut q = store
        .conn
        .prepare_cached(
            "SELECT files FROM tasks WHERE slice=?1 AND id<>?2
               AND grp=(SELECT grp FROM tasks WHERE id=?2)
               AND status NOT IN ('done', 'skipped', 'stopped')",
        )
        .map_err(st)?;
    let others = q
        .query_map([&t.slice, &t.id], |r| r.get::<_, String>(0))
        .map_err(st)?
        .filter_map(|r| r.ok())
        .flat_map(|s| serde_json::from_str::<Vec<String>>(&s).unwrap_or_default())
        .map(|p| {
            p.trim()
                .trim_start_matches("./")
                .trim_end_matches('/')
                .to_string()
        })
        .filter(|p| !p.is_empty())
        .collect();
    Ok(others)
}

/// The flag for changes left out because they are not the task's.
fn unnamed_flag(unnamed: &[String], committed: bool) -> String {
    let names: Vec<&str> = unnamed.iter().take(5).map(String::as_str).collect();
    let more = unnamed.len() - names.len();
    format!(
        "{} change(s) not the task's (outside its files, or records its slice did not write), left out{}: {}{}; `git add` the ones that are its work and verify again",
        unnamed.len(),
        if committed { " of the commit" } else { "" },
        names.join(", "),
        if more > 0 {
            format!(" (+{more} more)")
        } else {
            String::new()
        }
    )
}

/// The staged paths split into the task's (`own`, a path under its
/// `scope`, the `moved` paths, and the old name of a rename it holds) and
/// the rest, when there is any rest: `None` when everything staged is the
/// task's, so the commit takes the index as it is. An error when one of the
/// task's is `removed` with its file kept in the tree: `git commit --only`
/// reads the tree, so it would keep that path.
fn split_staged(
    repo: &Repo,
    own: &[String],
    removed: &[String],
    scope: &[String],
    moved: &[String],
) -> Result<Option<(Vec<String>, Vec<String>)>> {
    // `R<score>\0old\0new\0`, `C<score>\0from\0to\0` or `<X>\0path\0`.
    let listed = names(repo, &["diff", "--cached", "--name-status", "-M", "-z"])?;
    let mut staged = Vec::new();
    let mut renamed: Vec<(String, String)> = Vec::new();
    let mut it = listed.into_iter();
    while let (Some(st), Some(p)) = (it.next(), it.next()) {
        if st.starts_with(['R', 'C']) {
            let Some(to) = it.next() else { break };
            if st.starts_with('R') {
                renamed.push((p.clone(), to.clone()));
                staged.push(p);
            }
            staged.push(to);
        } else {
            staged.push(p);
        }
    }
    let scope: Vec<&str> = scope
        .iter()
        .map(|p| p.trim().trim_start_matches("./").trim_end_matches('/'))
        .filter(|p| !p.is_empty())
        .collect();
    let ours = |p: &String| {
        own.contains(p) || moved.contains(p) || scope.iter().any(|s| path_matches(s, p))
    };
    let (mine, theirs): (Vec<String>, Vec<String>) = staged
        .iter()
        .cloned()
        .partition(|p| ours(p) || renamed.iter().any(|(old, new)| old == p && ours(new)));
    if theirs.is_empty() {
        Ok(None)
    } else if mine.is_empty() {
        Err(Error::env(format!(
            "git commit: nothing of the task's is staged, only other changes: {}",
            theirs.join(", ")
        )))
    } else if let Some(p) = mine
        .iter()
        .find(|p| removed.contains(p) && std::fs::symlink_metadata(repo.root.join(p)).is_ok())
    {
        Err(Error::env(format!(
            "git commit: {p} is no longer tracked but still in the tree, and git can't commit that apart from what others staged: {}. Verify again once those are committed or unstaged",
            theirs.join(", ")
        )))
    } else {
        Ok(Some((mine, theirs)))
    }
}

/// A file under the git dir holding `msg`, for `git commit -F`: named by
/// this process, so two verifies in one checkout never share one.
fn msg_file(repo: &Repo, msg: &str) -> Result<std::path::PathBuf> {
    let name = format!("KTESIO_COMMIT_MSG_{}", std::process::id());
    let p = if let Some(dirs) = ktesio_model::git_dirs(&repo.root) {
        dirs.git_dir.join(&name)
    } else {
        let p = git(&repo.root, &["rev-parse", "--git-path", &name])?;
        repo.root.join(p.trim_end_matches(['\r', '\n']))
    };
    std::fs::write(&p, msg).map_err(|e| Error::env(format!("{}: {e}", p.display())))?;
    Ok(p)
}

/// The flag for changes staged that are not the task's, left staged.
fn staged_flag(theirs: &[String]) -> String {
    let names: Vec<&str> = theirs.iter().take(5).map(String::as_str).collect();
    let more = theirs.len() - names.len();
    format!(
        "{} change(s) staged while the checks ran, not the task's: left staged and out of the commit: {}{}",
        theirs.len(),
        names.join(", "),
        if more > 0 {
            format!(" (+{more} more)")
        } else {
            String::new()
        }
    )
}

/// Build and tool droppings that never count as a change (see [`JUNK`]).
fn is_junk(p: &str) -> bool {
    junk_root(p).is_some()
}

/// The part of `p` that makes it a dropping: the path down to its
/// `node_modules` (a folder, or a link to another checkout's), or the file.
fn junk_root(p: &str) -> Option<&str> {
    let mut end = 0;
    for c in p.split('/') {
        end += c.len();
        if matches!(
            c,
            "__pycache__" | ".pytest_cache" | "node_modules" | ".DS_Store"
        ) {
            return Some(&p[..end]);
        }
        end += 1;
    }
    p.ends_with(".pyc").then_some(p)
}

/// Untracked droppings git doesn't ignore, each folder or link named once,
/// so the reply says what [`JUNK`] keeps out of the commit.
fn junk_of(untracked: &[String]) -> Vec<String> {
    untracked
        .iter()
        .filter(|p| !p.starts_with(".ktesio/"))
        .filter_map(|p| junk_root(p))
        .collect::<BTreeSet<&str>>()
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The check cache key: HEAD, the raw diff against it and the bytes of
/// each changed file (a link's target). A raw diff with external diff tools
/// and textconv off never runs a repo's `diff.external` and costs no patch
/// text on a large change (dec-41qs1f). Each entry keeps its modes, status
/// and path; its blob ids go, since staging a file turns its zeros into an
/// id: the key follows the content, staged or not, as the patch did. None
/// when what changed can't be read as a file, so its checks run uncached: no
/// access, a name that isn't UTF-8, or a folder, which is a submodule or a
/// nested repo whose own changes this repo's git doesn't list. A linked
/// worktree of this repo kept inside it is another checkout, no part of the
/// tree under test, and is passed over. None too when git can't give the
/// diff.
/// `head` is None before the first commit: every file is in `files` then.
fn tree_key(repo: &Repo, head: Option<&str>, files: &[String]) -> Option<u64> {
    let raw = match head {
        None => String::new(),
        Some(_) => git(
            &repo.root,
            &[
                "-c",
                "core.quotePath=false",
                "diff",
                "--raw",
                "-z",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                // One whose changes a config hides can still break a check.
                "--ignore-submodules=none",
                "HEAD",
            ],
        )
        .ok()?,
    };
    let mut s = head.unwrap_or_default().to_string();
    let mut paths: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let mut gone: BTreeSet<&str> = BTreeSet::new();
    // `:<mode> <mode> <id> <id> <status>\0<path>\0` per entry.
    let mut it = raw.split('\0');
    while let (Some(meta), Some(path)) = (it.next(), it.next()) {
        let f: Vec<&str> = meta.split(' ').collect();
        if let [m1, m2, _, _, st] = f[..] {
            s.push_str(&format!("\0{m1} {m2} {st}\0{path}"));
            paths.insert(path);
            if m2 == "000000" {
                gone.insert(path);
            }
        }
    }
    for f in paths {
        let p = repo.root.join(f);
        let b = match std::fs::read_link(&p) {
            Ok(t) => Ok(t.to_string_lossy().into_owned().into_bytes()),
            Err(_) => std::fs::read(&p),
        };
        match b {
            Ok(b) => s.push_str(&format!("\0{f}\0{:016x}", xxh3_64(&b))),
            // The entry says it was deleted: nothing to read, or a folder
            // in its place, whose files are listed on their own.
            Err(_)
                if gone.contains(f) && (p.is_dir() || std::fs::symlink_metadata(&p).is_err()) => {}
            // Git status lists an untracked one as a folder, with its `/`.
            Err(_) if f.ends_with('/') && ktesio_model::linked_worktree(&repo.root, &p) => {}
            Err(_) => return None,
        }
    }
    Some(xxh3_64(s.as_bytes()))
}

/// Whether a change to `path` can change what any `[verify]` command does,
/// whatever paths the command names: a file at the top of the repo that is
/// no document (`ktesio.toml`, a manifest, a toolchain pin), the tool
/// settings in `.cargo/` and `.config/`, and a lockfile anywhere.
fn reaches_all(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let Some((top, _)) = path.split_once('/') else {
        return !is_words(path);
    };
    matches!(top, ".cargo" | ".config")
        || matches!(
            name,
            "go.sum" | "go.work.sum" | "Package.resolved" | "npm-shrinkwrap.json"
        )
        || name.contains("-lock.")
        || name.contains(".lock")
}

// Only the final cache key is persisted. Keep environment values out
// of receipts, command lines, errors and logs. A longer outer timeout
// alone must not invalidate a passing command.
fn environment_key(tree: u64, settings: &ktesio_model::Verify, epoch: &str) -> u64 {
    let mut vars: std::collections::BTreeMap<_, _> = std::env::vars_os().collect();
    for (name, value) in &settings.env {
        vars.insert(name.into(), value.into());
    }
    let mut key = tree.to_le_bytes().to_vec();
    for (name, value) in vars {
        for item in [name, value] {
            key.extend_from_slice(item.as_encoded_bytes());
            key.push(0);
        }
    }
    key.extend_from_slice(ktesio_model::VERSION.as_bytes());
    key.push(0);
    key.extend_from_slice(epoch.as_bytes());
    xxh3_64(&key)
}

/// The cache key of check `cmd` on the tree `base` keys; None when the
/// tree can't be keyed.
fn check_key(base: Option<u64>, cmd: &str) -> Option<i64> {
    base.map(|b| xxh3_64(format!("{b}\0{cmd}").as_bytes()) as i64)
}

/// Whether a check passed before on this tree.
fn cache_has(store: &Store, key: Option<i64>) -> Result<bool> {
    let Some(key) = key else { return Ok(false) };
    store
        .conn
        .prepare_cached("SELECT 1 FROM verify_cache WHERE key=?1")
        .map_err(st)?
        .exists([key])
        .map_err(st)
}

/// Remember a check that passed on this tree.
fn cache_put(store: &Store, key: Option<i64>) -> Result<()> {
    let Some(key) = key else { return Ok(()) };
    store
        .conn
        .execute(
            "INSERT OR REPLACE INTO verify_cache(key, at) VALUES(?1, ?2)",
            params![key, now()],
        )
        .map(|_| ())
        .map_err(st)
}

/// Why this task must wait: an assumption it builds on has used its leash
/// and is neither accepted nor rejected yet.
pub fn leash_block(
    store: &Store,
    records: &[ktesio_model::Record],
    t: &Task,
) -> Result<Option<String>> {
    let gone: BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    for asm in &t.asms {
        if gone.contains(asm.as_str()) {
            continue; // accepted or rejected
        }
        let Some(r) = records.iter().find(|r| r.meta.id == *asm) else {
            continue;
        };
        let leash = r.meta.leash.unwrap_or(1) as i64;
        let used: i64 = store
            .conn
            .query_row(
                "SELECT count(*) FROM asm_uses WHERE asm=?1 AND task != ?2",
                params![asm, t.id],
                |x| x.get(0),
            )
            .map_err(st)?;
        if used >= leash {
            return Ok(Some(format!(
                "paused: assumption {asm} ({}) has used its leash of {leash}; accept or reject it (`ktb digest`)",
                r.meta.title
            )));
        }
    }
    Ok(None)
}

/// A record or a prose document: no code runs from it (`.mdx` runs JSX).
fn is_words(f: &str) -> bool {
    f.starts_with(".ktesio/")
        || [".md", ".markdown", ".rst", ".adoc"]
            .iter()
            .any(|e| f.to_ascii_lowercase().ends_with(e))
}

/// Path heuristics remain sufficient even when we cannot inspect the content.
fn copy_rule(f: &str) -> Option<CopyReason> {
    if f.contains("locales/") || f.contains("i18n/") {
        return Some(CopyReason::CatalogPath);
    }
    [
        ".tsx", ".jsx", ".vue", ".svelte", ".css", ".scss", ".html", ".swift", ".kt", ".dart",
        ".strings", ".po",
    ]
    .iter()
    .any(|e| f.ends_with(e))
    .then_some(CopyReason::FileExtension)
}

/// Review lenses picked from the diff and the task's tags. UI files in
/// `quiet` (comment-only changes) do not raise the `ux` and `copy` lenses.
pub fn lenses(files: &[String], tags: &BTreeSet<String>, quiet: &BTreeSet<String>) -> Review {
    let mut l = vec!["correctness", "adversarial"];
    let risky = tags.iter().any(|t| {
        matches!(
            t.as_str(),
            "security" | "auth" | "money" | "payment" | "migration" | "public-api" | "schema"
        )
    });
    let deps = files.iter().any(|f| {
        let n = f.rsplit('/').next().unwrap_or(f);
        matches!(
            n,
            "Cargo.toml"
                | "package.json"
                | "go.mod"
                | "pyproject.toml"
                | "build.gradle"
                | "pom.xml"
        ) || n.starts_with("requirements")
            || n.ends_with(".csproj")
    });
    let sensitive = files.iter().any(|f| {
        let x = f.to_ascii_lowercase();
        [
            "auth",
            "login",
            "token",
            "crypto",
            "secret",
            "password",
            "session",
            "permission",
        ]
        .iter()
        .any(|w| x.contains(w))
    });
    if risky || deps || sensitive {
        l.push("security");
    }
    let copy_triggers: Vec<_> = files
        .iter()
        .filter(|f| !quiet.contains(*f))
        .filter_map(|path| {
            Some(CopyTrigger {
                reason: copy_rule(path)?,
                path: path.clone(),
            })
        })
        .collect();
    if !copy_triggers.is_empty() {
        l.push("ux");
        l.push("copy");
    }
    if tags.contains("hot") {
        l.push("performance");
    }
    l.push("consistency");
    Review {
        lenses: l,
        copy_triggers,
        when: if risky { "task" } else { "slice" },
    }
}

/// Conventional-commit prefix when the repo's history uses them.
fn conventional(log: &str) -> bool {
    let subjects: Vec<&str> = log.lines().filter(|l| !l.is_empty()).collect();
    if subjects.len() < 5 {
        return false;
    }
    let conv = subjects
        .iter()
        .filter(|s| {
            let head = s.split(':').next().unwrap_or("");
            s.contains(": ")
                && head.len() <= 20
                && head
                    .trim_end_matches('!')
                    .split('(')
                    .next()
                    .is_some_and(|t| t.chars().all(|c| c.is_ascii_lowercase()))
        })
        .count();
    conv * 10 >= subjects.len() * 6
}

/// A commit subject's room, in bytes.
const SUBJECT: usize = 72;

/// Words a phrase cannot end on: what they lead into was cut.
const LEADS: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "nor", "not", "of", "to", "for", "from", "in", "on",
    "at", "by", "with", "without", "as", "into", "onto", "than", "that", "which", "when", "while",
    "so", "if", "via", "per", "its", "their", "is", "are", "be",
];

/// Of those, the ones that take an object.
const PREPOSITIONS: &[&str] = &[
    "of", "to", "for", "from", "in", "on", "at", "by", "with", "without", "as", "into", "onto",
    "than", "via", "per",
];

/// Where the last clause of `s` starts: after a colon, a semicolon, a
/// sentence, a dash or before a bracket. What stands before is a phrase.
fn clause_break(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    (1..s.len())
        .rev()
        .filter(|i| s.is_char_boundary(*i))
        .find(|&i| {
            let rest = &s[i..];
            if rest.starts_with(": ") || rest.starts_with("; ") {
                return true;
            }
            if [" (", " - ", " \u{2013} ", " \u{2014} "]
                .iter()
                .any(|p| rest.starts_with(p))
            {
                return true;
            }
            // A sentence end, not `e.g. ` or `v1. `.
            rest.starts_with(". ") && {
                let word = s[..i].rsplit(' ').next().unwrap_or("");
                word.len() > 3 && !word.contains('.') && b[i - 1].is_ascii_alphabetic()
            }
        })
}

fn tidy(s: &str) -> &str {
    s.trim_end_matches([',', ';', ':', '-', '\u{2013}', '\u{2014}', '(', ' '])
}

/// `s` without the words at its end that only lead into what was cut.
fn drop_leads(mut s: &str, floor: usize) -> &str {
    while let Some((rest, last)) = s.rsplit_once(' ') {
        if rest.len() < floor || !LEADS.contains(&last.to_ascii_lowercase().as_str()) {
            break;
        }
        s = tidy(rest);
    }
    s
}

/// Where `s` opens a code span, a bracket or a quote that it does not
/// close: the first such opening. Inside a code span nothing else counts.
fn unclosed(s: &str) -> Option<usize> {
    let mut code = None;
    let mut quote = None;
    let mut open: Vec<(char, usize)> = Vec::new();
    for (i, c) in s.char_indices() {
        if code.is_some() {
            if c == '`' {
                code = None;
            }
            continue;
        }
        match c {
            '`' => code = Some(i),
            '"' => quote = if quote.is_some() { None } else { Some(i) },
            '(' | '[' | '{' | '\u{201c}' => open.push((c, i)),
            ')' | ']' | '}' | '\u{201d}' => {
                let pair = match c {
                    ')' => '(',
                    ']' => '[',
                    '}' => '{',
                    _ => '\u{201c}',
                };
                if open.last().is_some_and(|(o, _)| *o == pair) {
                    open.pop();
                }
            }
            _ => {}
        }
    }
    [code, quote, open.first().map(|o| o.1)]
        .into_iter()
        .flatten()
        .min()
}

/// `s` cut to `max` bytes for a commit subject: at its last clause break
/// when it has one, else at a word, and never ending on a word that only
/// leads into what was cut, nor inside a code span, a bracket or a double
/// quote it opened. The commit body carries what is left out.
fn subject_cut_to(s: &str, max: usize) -> std::borrow::Cow<'_, str> {
    let cut = word_cut(s, max);
    if cut.len() == s.len() {
        return cut.into();
    }
    let Some(i) = unclosed(cut) else {
        return cut.into();
    };
    // Before what it opened, when that still says enough. A quote and a
    // bracket can interleave, so cut again until nothing is left open.
    let mut before = drop_leads(tidy(&s[..i]), max / 4);
    while let Some(j) = unclosed(before) {
        before = drop_leads(tidy(&before[..j]), max / 4);
    }
    if before.len() >= max / 4 {
        return before.into();
    }
    // Else the words stay and the marks that open nothing go.
    let mut out = cut.to_string();
    while let Some(i) = unclosed(&out) {
        out.remove(i);
    }
    tidy(&out).to_string().into()
}

/// [`subject_cut_to`] before its look at code spans and brackets.
fn word_cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut e = max;
    while !s.is_char_boundary(e) {
        e -= 1;
    }
    // Whole words only. One word that takes most of the room is cut as is.
    let head = if s[e..].starts_with(' ') {
        &s[..e]
    } else {
        match s[..e].rfind(' ') {
            Some(i) if i > max / 2 => &s[..i],
            _ => return &s[..e],
        }
    };
    // A subject shorter than this says too little to stop at.
    let floor = max / 4;
    // The cut fell on a break: the head is whole as it is.
    if head.ends_with([':', ';'])
        || [" (", " - ", " \u{2013} ", " \u{2014} "]
            .iter()
            .any(|p| s[head.len()..].starts_with(p))
    {
        return tidy(head);
    }
    if let Some(i) = clause_break(head).filter(|i| *i >= floor) {
        return tidy(&head[..i]);
    }
    let whole = tidy(head);
    let out = drop_leads(whole, floor);
    if out.len() < whole.len() {
        return out;
    }
    // `... for ktb` with `0.0.4` cut off: an object that lost its end goes,
    // with the preposition that leads into it.
    match out
        .rsplit_once(' ')
        .and_then(|(rest, _)| rest.rsplit_once(' '))
    {
        Some((before, prep))
            if before.len() >= max / 2
                && PREPOSITIONS.contains(&prep.to_ascii_lowercase().as_str()) =>
        {
            drop_leads(tidy(before), floor)
        }
        _ => out,
    }
}

/// A docs or chore task with acceptance checks meets them by its commit
/// (a changelog entry, a version bump): no test can sensibly cite them.
fn claims_checks(t: &Task) -> bool {
    matches!(t.kind.as_str(), "docs" | "chore") && !t.intent.is_empty() && !t.acs.is_empty()
}

/// The files a commit changed, named for its subject: `a.rs`, `a.rs and
/// b.rs`, or nothing when more changed, since one name of many says little
/// of the rest. Records are named only when nothing else changed.
fn what_changed(files: &[String]) -> String {
    changed_names(files).join(" and ")
}

/// The names [`what_changed`] joins: none, one or two.
fn changed_names(files: &[String]) -> Vec<String> {
    let code: Vec<&String> = files
        .iter()
        .filter(|f| !f.starts_with(".ktesio/"))
        .collect();
    let all: Vec<&String> = if code.is_empty() {
        files.iter().collect()
    } else {
        code
    };
    let name = |f: &String| f.rsplit('/').next().unwrap_or(f).to_string();
    match all.as_slice() {
        [a] => vec![name(a)],
        [a, b] if name(a).len() + name(b).len() <= 28 => vec![name(a), name(b)],
        _ => Vec::new(),
    }
}

/// The message verify writes for a task's commit, before `--message`. A
/// follow-up that changed only records is named by their titles instead
/// of the task's work again.
fn task_message(
    repo: &Repo,
    cfg: &Config,
    t: &Task,
    intent_ref: &str,
    changed: &[String],
    records_only: bool,
    follow_up: bool,
) -> String {
    if records_only && follow_up {
        records_message(repo, cfg, t, intent_ref, changed)
    } else {
        commit_message(repo, cfg, t, intent_ref, changed, follow_up)
    }
}

/// The records among `changed`, as (kind, id, title) sorted by kind and
/// title, and the paths that are no record.
fn records_in(repo: &Repo, changed: &[String]) -> (Vec<(Kind, String, String)>, Vec<String>) {
    let mut recs: Vec<(Kind, String, String)> = Vec::new();
    let mut other = Vec::new();
    // One line of plain words: a title is a TOML string and may hold a
    // line break, which must not open a paragraph of the message.
    let line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    for f in changed {
        let path = repo.root.join(f);
        let file = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        match file
            .then(|| std::fs::read_to_string(&path).ok())
            .flatten()
            .and_then(|s| ktesio_model::parse(&s).ok())
        {
            Some((m, _)) => {
                let id = line(&m.id);
                let title = line(&m.title);
                let title = if title.is_empty() { id.clone() } else { title };
                recs.push((m.kind, id, title));
            }
            None => other.push(f.clone()),
        }
    }
    recs.sort_by(|a, b| (a.0.as_str(), &a.2, &a.1).cmp(&(b.0.as_str(), &b.2, &b.1)));
    (recs, other)
}

/// The one intent every record in `changed` is about, for a free-text
/// commit of records alone: an intent is about itself, any other record
/// about the intents its links and supersedes name, each taken at its live
/// version. Empty when a file is no record, a record names no intent or
/// another one, or the intent is new in this change (recording it builds
/// nothing). An intent with no checks counts as built by a commit naming
/// it, so one is never named here either.
fn records_intent(
    repo: &Repo,
    records: &[ktesio_model::Record],
    changed: &[String],
) -> Result<String> {
    let mut one: Option<&str> = None;
    for f in changed {
        let Some(r) = records.iter().find(|r| r.path == *f) else {
            return Ok(String::new());
        };
        let named: BTreeSet<&str> = if r.meta.kind == Kind::Intent {
            [r.meta.id.as_str()].into()
        } else {
            r.meta
                .links
                .iter()
                .map(|l| l.split_once(':').map_or(l.as_str(), |x| x.1.trim()))
                .chain(r.meta.supersedes.iter().map(String::as_str))
                .filter(|i| i.starts_with("int-"))
                .map(|i| ktesio_model::live_intent(records, i))
                .collect()
        };
        let [id] = named.into_iter().collect::<Vec<_>>()[..] else {
            return Ok(String::new());
        };
        let id = ktesio_model::live_intent(records, id);
        if one.is_some_and(|o| o != id) {
            return Ok(String::new());
        }
        one = Some(id);
    }
    let Some(id) = one else {
        return Ok(String::new());
    };
    let Some(live) = records.iter().find(|r| r.meta.id == id) else {
        return Ok(String::new());
    };
    if ktesio_model::acs_of(&live.body).is_empty() {
        return Ok(String::new());
    }
    // Its chain, down what each version supersedes: one must be in HEAD.
    let committed = names(
        repo,
        &[
            "ls-tree",
            "-r",
            "-z",
            "--name-only",
            "HEAD",
            "--",
            ".ktesio/intents",
        ],
    )?;
    let mut at = vec![live];
    // A bound, not a visited set: a chain is short, a cycle is no chain.
    for _ in 0..64 {
        let Some(r) = at.pop() else { break };
        if committed.contains(&r.path) {
            return Ok(id.to_string());
        }
        at.extend(
            records
                .iter()
                .filter(|o| r.meta.supersedes.contains(&o.meta.id) && o.meta.kind == Kind::Intent),
        );
    }
    Ok(String::new())
}

/// `a decision`, `2 decisions` or `3 records`.
fn records_label(recs: &[(Kind, String, String)]) -> String {
    match recs {
        [(k, ..)] => {
            let k = k.as_str();
            let a = if k.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            format!("{a} {k}")
        }
        [(k, ..), rest @ ..] if rest.iter().all(|r| r.0 == *k) => {
            format!("{} {}s", recs.len(), k.as_str())
        }
        _ => format!("{} records", recs.len()),
    }
}

/// The message for a follow-up that changed only records: `Record a
/// decision: <title>`, or `docs(records): <title>` where the log uses
/// Conventional Commits, titles joined by `; `. The body lists each record
/// by id and whole title. Files under `.ktesio/` that are no record are
/// named instead. It claims none of the task's checks.
fn records_message(
    repo: &Repo,
    cfg: &Config,
    t: &Task,
    intent_ref: &str,
    changed: &[String],
) -> String {
    let (recs, other) = records_in(repo, changed);
    // Best effort: it only picks the words.
    let log = git(&repo.root, &["log", "-50", "--format=%s"]).unwrap_or_default();
    let conv = conventional(&log);
    let titles: Vec<&str> = recs.iter().map(|r| r.2.as_str()).collect();
    let (lead, about) = if titles.is_empty() {
        let what = what_changed(&other);
        let what = if what.is_empty() {
            format!("{} files", other.len())
        } else {
            what
        };
        (String::new(), format!("Update {what}"))
    } else {
        (
            format!("Record {}: ", records_label(&recs)),
            titles.join("; "),
        )
    };
    let (prefix, lead, about) = if conv {
        let lower = |s: &str| {
            let mut c = s.chars();
            c.next()
                .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        };
        ("docs(records): ", String::new(), lower(&about))
    } else {
        ("", lead, about)
    };
    let room = SUBJECT.saturating_sub(prefix.len() + lead.len()).max(24);
    let subject = format!("{prefix}{lead}{}", subject_cut_to(&about, room));
    let mut body = String::new();
    for (_, id, title) in &recs {
        body.push_str(&format!("- {id}: {title}\n"));
    }
    for f in &other {
        body.push_str(&format!("- {f}\n"));
    }
    let claims = Task {
        acs: Vec::new(),
        ..t.clone()
    };
    format!(
        "{subject}\n\n{body}\n{}",
        trailers(cfg, &claims, intent_ref)
    )
}

/// The message for a task's commit. `changed` is what the commit holds;
/// `follow_up` marks a commit on a task that is already done.
fn commit_message(
    repo: &Repo,
    cfg: &Config,
    t: &Task,
    intent_ref: &str,
    changed: &[String],
    follow_up: bool,
) -> String {
    let goal = t.goal.lines().next().unwrap_or("").trim();
    // One `git log` for the style and for repeated subjects, best effort.
    let log = git(&repo.root, &["log", "-50", "--format=%s"]).unwrap_or_default();
    let recent = |s: &str| log.lines().take(20).any(|l| l == s);
    let prefix = if conventional(&log) {
        let p = match t.kind.as_str() {
            "fix" => "fix",
            "test" => "test",
            "docs" => "docs",
            "refactor" | "rename" => "refactor",
            "chore" | "migration" => "chore",
            _ => "feat",
        };
        format!("{p}: ")
    } else {
        String::new()
    };
    // After a type the description starts in lower case.
    let lower = |s: &str| {
        let mut c = s.chars();
        c.next()
            .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    };
    let room = SUBJECT.saturating_sub(prefix.len());
    // Records that go in with a follow-up's other files are counted in its
    // subject and listed in its body, so it does not read as a file fix
    // alone (#260).
    let recs = if follow_up && changed.iter().any(|f| !f.starts_with(".ktesio/")) {
        let own: Vec<String> = changed
            .iter()
            .filter(|f| f.starts_with(".ktesio/"))
            .cloned()
            .collect();
        records_in(repo, &own).0
    } else {
        Vec::new()
    };
    let (subject, whole) = if follow_up {
        // Not the task's work again: say it is a fix, and to what.
        // `a.md, b.rs and a decision`, not `a.md and b.rs and a decision`.
        let what = changed_names(changed).join(if recs.is_empty() { " and " } else { ", " });
        let about = if prefix.is_empty() {
            goal.to_string()
        } else {
            lower(goal)
        };
        let mut n = 1;
        loop {
            let lead_in = |what: &str| {
                let mut lead = String::from(if prefix == "fix: " {
                    "Follow-up"
                } else {
                    "Follow-up fix"
                });
                if n > 1 {
                    lead.push_str(&format!(" {n}"));
                }
                if !what.is_empty() {
                    lead.push_str(&format!(" in {what}"));
                }
                if !recs.is_empty() {
                    lead.push_str(&format!(" and {}", records_label(&recs)));
                }
                lead.push_str(": ");
                if prefix.is_empty() {
                    lead
                } else {
                    lower(&lead)
                }
            };
            let mut lead = lead_in(&what);
            // Names and a count that would push the subject past its
            // length, the goal cut to its least, go: the count stays.
            if !recs.is_empty() && lead.len() + about.len().min(24) > room {
                lead = lead_in("");
            }
            let cut = subject_cut_to(&about, room.saturating_sub(lead.len()).max(24));
            let subject = format!("{prefix}{lead}{cut}");
            // A second fix to the same files is numbered.
            if !recent(&subject) || n == 9 {
                break (subject, cut.len() == about.len());
            }
            n += 1;
        }
    } else {
        let about = if prefix.is_empty() {
            goal.to_string()
        } else {
            lower(goal)
        };
        let cut = subject_cut_to(&about, room);
        let subject = format!("{prefix}{cut}");
        if recent(&subject) {
            // A subject that a recent commit already has names what differs.
            let what = t
                .files
                .first()
                .map(|f| f.rsplit('/').next().unwrap_or(f).to_string())
                .unwrap_or_else(|| t.id.clone());
            let cut = subject_cut_to(&about, room.saturating_sub(what.len() + 3).max(24));
            (format!("{prefix}{cut} ({what})"), cut.len() == about.len())
        } else {
            (subject, cut.len() == about.len())
        }
    };
    // What the subject left out of the goal is kept: the goal opens the body.
    // A follow-up's goal is the task's, not this commit's, and says so.
    let full = t.goal.trim();
    let body = if follow_up {
        let mut b = format!(
            "Follow-up to {}, which was done before this commit. The task's goal:\n\n{full}\n\n",
            t.id
        );
        if !recs.is_empty() {
            b.push_str("Records in this commit:\n");
            for (_, id, title) in &recs {
                b.push_str(&format!("- {id}: {title}\n"));
            }
            b.push('\n');
        }
        b
    } else if whole && full.lines().count() <= 1 {
        String::new()
    } else {
        format!("{full}\n\n")
    };
    format!("{subject}\n\n{body}{}", trailers(cfg, t, intent_ref))
}

/// The trailers of a task's commit: its task, slice and intent ids, the
/// checks a docs or chore task claims, its assumptions and the tracker ref.
/// An id free text lacks is left out, never written empty (#270).
fn trailers(cfg: &Config, t: &Task, intent_ref: &str) -> String {
    let mut m = String::new();
    if !t.id.is_empty() {
        m.push_str(&format!("Ktesio-Task: {}\n", t.id));
    }
    if !t.slice.is_empty() {
        m.push_str(&format!("Ktesio-Slice: {}\n", t.slice));
    }
    if !t.intent.is_empty() {
        m.push_str(&format!("Ktesio-Intent: {}\n", t.intent));
    }
    if claims_checks(t) {
        let ids: Vec<String> = t
            .acs
            .iter()
            .map(|a| format!("{}#{}", t.intent, ktesio_model::ac_bare(a)))
            .collect();
        m.push_str(&format!("Ktesio-Checks: {}\n", ids.join(", ")));
    }
    for a in &t.asms {
        m.push_str(&format!("Ktesio-Assumption: {a}\n"));
    }
    if cfg.trackers.trailers && !intent_ref.is_empty() {
        let f = if cfg.trackers.trailer.is_empty() {
            "Refs {ref}"
        } else {
            cfg.trackers.trailer.as_str()
        };
        m.push_str(&f.replace("{ref}", intent_ref));
        m.push('\n');
    }
    m
}

/// `Ktesio-Review:` naming the lenses this commit's diff raised, so any
/// checkout of the branch knows its slice's review (`ktb status` `review`).
/// None outside a slice: no review is planned there and nothing reads it,
/// so it would only read as a review that ran (#270).
fn review_trailer(r: &Review, t: &Task) -> String {
    if r.lenses.is_empty() || t.slice.is_empty() {
        String::new()
    } else {
        format!("Ktesio-Review: {}\n", r.lenses.join(", "))
    }
}

/// The commit message when the caller gave one: their subject and body,
/// then the trailers verify would have written. When the message already
/// ends in a trailer block (`Co-Authored-By:`, say), verify's trailers
/// join it after the caller's, since git reads only the last paragraph as
/// trailers.
fn with_message(message: &str, generated: String) -> String {
    let message = message.trim();
    if message.is_empty() {
        return generated;
    }
    // Every message verify writes ends its text in a blank line, then its
    // trailers. Free text may have none: the message then ends in that
    // blank line, and its last paragraph is the goal's, whatever it says
    // (#270).
    if generated.ends_with("\n\n") {
        return format!("{message}\n");
    }
    let trailers = generated
        .trim_end()
        .rsplit_once("\n\n")
        .map_or("", |(_, t)| t);
    let own = Trackers::ends_in_trailers(message);
    format!("{message}{}{trailers}\n", if own { "\n" } else { "\n\n" })
}

/// `why` for the task's own check.
const TASK_CHECK: &str = "the task's check";

/// Cached passes count too. Ignore literal shell placeholders without
/// trying to judge what an arbitrary script tests.
fn passed_check(r: &Ran) -> bool {
    r.ok && r.cmd.lines().any(|line| {
        let line = line.trim();
        !line.starts_with('#') && !matches!(line, "" | ":" | "true" | "exit 0")
    })
}

/// Keep the human-readable flag short. Structured triggers retain complete paths.
fn briefly(items: &[impl AsRef<str>]) -> String {
    const SHOWN: usize = 5;
    const LONG: usize = 60;
    let names: Vec<String> = items
        .iter()
        .take(SHOWN)
        .map(AsRef::as_ref)
        .map(|c| match c.char_indices().nth(LONG) {
            Some((i, _)) => format!("`{}…`", c[..i].trim_end()),
            None => format!("`{c}`"),
        })
        .collect();
    let more = items.len().saturating_sub(SHOWN);
    let more = if more > 0 {
        format!(" (+{more} more)")
    } else {
        String::new()
    };
    names.join(", ") + &more
}

/// Why verify ran `cmd` for task `t`. Controls and coverage say so
/// themselves. `chosen` is what it took from `[verify] commands` for this
/// change: one that its paths left out ran for a rule.
fn why_ran(cmd: &str, t: &Task, cfg: &Config, chosen: &[String]) -> String {
    if cmd == t.check.trim() {
        return TASK_CHECK.into();
    }
    if chosen.iter().any(|c| c == cmd) {
        return "[verify] commands".into();
    }
    for rule in &cfg.verify.rules {
        if let Some((lvl, _)) = rule.levels.iter().find(|(_, c)| *c == cmd) {
            return format!("[[verify.rules]] {} requires {lvl}", rule.path);
        }
    }
    if cmd.starts_with("cargo test --quiet -p ") {
        return "found in the repo's build files, for the crates the change touches and their dependents".into();
    }
    "found in the repo's build files".into()
}

/// Mark the check that just failed with what its output says: the tests
/// that failed, and whether the machine rather than the code failed.
fn apply_failure(r: &mut Ran, text: &str) {
    r.infra = run::infra(text).is_some();
    r.failed = run::failing_tests(text);
}

fn read_failure(ran: &mut [Ran], text: &str) {
    if let Some(r) = ran.last_mut() {
        apply_failure(r, text);
    }
}

/// Expand `touched` paths through the code index's reverse dependency edges
/// (`edges(src, dst)` where `src` uses symbols from `dst`): editing `dst`
/// transitively reaches dependent `src`. Returns `Ok(None)` when the index
/// is missing, empty, stale (`meta.synced != head`), or missing a changed
/// indexable code file, so the caller falls back to running all graph lanes.
fn graph_expand(
    store: &Store,
    head: Option<&str>,
    touched: &[&str],
) -> Result<Option<Vec<String>>> {
    use std::collections::{HashMap, HashSet, VecDeque};
    let Some(head) = head.filter(|h| !h.is_empty()) else {
        return Ok(None);
    };
    let synced: Option<String> = store
        .conn
        .query_row("SELECT v FROM meta WHERE k='synced'", [], |r| r.get(0))
        .ok();
    if synced.as_deref() != Some(head) {
        return Ok(None);
    }
    let has_files: bool = store
        .conn
        .query_row("SELECT EXISTS(SELECT 1 FROM files)", [], |r| r.get(0))
        .map_err(st)?;
    if !has_files {
        return Ok(None);
    }
    let mut path_to_id: HashMap<String, i64> = HashMap::new();
    let mut id_to_path: HashMap<i64, String> = HashMap::new();
    {
        let mut stmt = store
            .conn
            .prepare("SELECT id, path FROM files")
            .map_err(st)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(st)?;
        for row in rows {
            let (id, path) = row.map_err(st)?;
            id_to_path.insert(id, path.clone());
            path_to_id.insert(path, id);
        }
    }
    let mut queue = VecDeque::new();
    let mut visited = HashSet::new();
    for &p in touched {
        if let Some(&id) = path_to_id.get(p) {
            if visited.insert(id) {
                queue.push_back(id);
            }
        } else if ktesio_index::lang::Lang::for_path(p).is_some() {
            // Newly added indexable code file not yet in the committed graph:
            // fall back conservatively to running all graph-enabled lanes.
            return Ok(None);
        }
    }
    let mut edge_stmt = store
        .conn
        .prepare("SELECT src FROM edges WHERE dst = ?1")
        .map_err(st)?;
    while let Some(cur) = queue.pop_front() {
        let deps = edge_stmt
            .query_map([cur], |r| r.get::<_, i64>(0))
            .map_err(st)?;
        for dep in deps {
            let src = dep.map_err(st)?;
            if visited.insert(src) {
                queue.push_back(src);
            }
        }
    }
    let mut expanded: Vec<String> = touched.iter().map(|s| (*s).to_string()).collect();
    for id in visited {
        if let Some(p) = id_to_path.remove(&id)
            && !expanded.iter().any(|x| x == &p)
        {
            expanded.push(p);
        }
    }
    Ok(Some(expanded))
}

/// Stage the task's change: every tracked change but tool droppings and
/// what it leaves out, and its new files, or for a planned task only its
/// own paths ([`Staging`]). A file the checks made is in neither.
/// `wrote` turns true once a git call of it may have written the index: a
/// `git add` that refuses one path has staged the others. One that only
/// waited for another git's lock has written nothing. A `sparse` path is
/// staged as it should be: an older git would take `git rm --cached` of it
/// for its deletion.
fn stage(repo: &Repo, how: &Staging, sparse: &[String], wrote: &mut bool) -> Result<()> {
    let spec =
        |ps: &[&String]| -> String { ps.iter().map(|p| format!(":(literal){p}\0")).collect() };
    let calls: [(&[&str], String); 2] = match how {
        Staging::Except { new, .. } => {
            // The checks may have removed one (a lock file), and git refuses
            // a path that matches nothing. `add -u` took one staged since.
            // A folder in its place holds files they made; a name with a
            // slash is a repo inside this one.
            let there = |p: &&String| {
                std::fs::symlink_metadata(repo.root.join(p))
                    .is_ok_and(|m| !m.is_dir() || p.ends_with('/'))
            };
            let new: Vec<&String> = new.iter().filter(there).collect();
            [
                (&["add", "-u"], staged_spec(how, &[])),
                (&["add", "-A"], spec(&new)),
            ]
        }
        Staging::Only { own, removed } => {
            // A path gone from the tree is a deletion: `git add` refuses one
            // already staged, `git rm --cached` takes both. One whose
            // deletion is staged needs neither, and an ignored file may
            // still be there.
            let (here, gone): (Vec<&String>, Vec<&String>) = own
                .iter()
                .filter(|p| !removed.contains(p) && !sparse.contains(p))
                .partition(|p| std::fs::symlink_metadata(repo.root.join(p)).is_ok());
            [
                (&["add", "-A"], spec(&here)),
                (&["rm", "-q", "--cached", "--ignore-unmatch"], spec(&gone)),
            ]
        }
    };
    for (args, spec) in calls.iter().filter(|(_, s)| !s.is_empty()) {
        let ran = git_paths(repo, args, spec);
        // `git add -u` fails on an index that holds nothing here, as before
        // the first commit: there is no tracked change to stage then. Asked
        // only once it failed, and not by its words, which git translates.
        if ran.is_err()
            && args.contains(&"-u")
            && git(&repo.root, &["ls-files", "-z", "--", "."]).is_ok_and(|o| o.is_empty())
        {
            continue;
        }
        *wrote |= !matches!(&ran, Err(e) if e.msg().contains(HELD));
        ran?;
    }
    Ok(())
}

/// The NUL-separated pathspecs an attempt stages: what [`stage`] takes
/// for `how`, and the `moved` paths. A failed commit restores just these.
fn staged_spec(how: &Staging, moved: &[String]) -> String {
    let mut spec = String::new();
    match how {
        Staging::Only { own, .. } => {
            for p in own {
                spec.push_str(&format!(":(literal){p}\0"));
            }
        }
        Staging::Except { left, .. } => {
            spec.push_str(".\0");
            for j in JUNK {
                spec.push_str(j);
                spec.push('\0');
            }
            for p in left {
                spec.push_str(&format!(":(exclude,literal){p}\0"));
            }
        }
    }
    for p in moved {
        spec.push_str(&format!(":(literal){p}\0"));
    }
    spec
}

/// What a commit takes: every change but some paths, or only some.
enum Staging {
    Except {
        left: Vec<String>,
        /// The untracked files among the changes it takes.
        new: Vec<String>,
    },
    /// A planned task's own paths: a file another session writes while the
    /// checks run is not among them.
    Only {
        own: Vec<String>,
        /// Those whose deletion was staged when verify started.
        removed: Vec<String>,
    },
}

/// Run git with NUL-separated pathspecs on stdin: no argument-length limit.
fn git_paths(repo: &Repo, args: &[&str], spec: &str) -> Result<()> {
    let mut all = args.to_vec();
    all.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
    git_checked(repo, &all, spec, LOCK_WAIT).map(|_| ())
}

/// How long an index write waits out another git's `index.lock`.
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
/// A commit waits longer: a sibling's commit hooks hold the lock a while.
const COMMIT_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Run a git that writes the index, `input` on stdin; stdout on success,
/// an error naming the command and git's words otherwise.
fn git_checked(
    repo: &Repo,
    args: &[&str],
    input: &str,
    wait: std::time::Duration,
) -> Result<String> {
    checked(args, git_waiting(repo, args, input, wait)?)
}

/// `out`'s stdout when git succeeded, else an error naming the command
/// and git's words.
fn checked(args: &[&str], out: std::process::Output) -> Result<String> {
    if !out.status.success() {
        return Err(Error::env(
            format!(
                "git {} failed: {} {}",
                ktesio_model::git_cmd(args),
                String::from_utf8_lossy(&out.stderr).trim(),
                String::from_utf8_lossy(&out.stdout).trim()
            )
            .trim_end()
            .to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Run a git that writes the index, `input` on stdin, and return how it
/// ended. While another git holds `index.lock` (a sibling verify's commit
/// and its hooks), it tries again, backing off from 20 ms, for up to
/// `wait`: verifies take no lock of their own (dec-sra1ef). Err only when
/// git can't start or the lock outlasts `wait`, naming the lock.
fn git_waiting(
    repo: &Repo,
    args: &[&str],
    input: &str,
    wait: std::time::Duration,
) -> Result<std::process::Output> {
    match git_waiting_for(repo, args, input, wait, None)? {
        bounded::Ended::Done(out) => Ok(out),
        bounded::Ended::Stopped { .. } => unreachable!("no time limit"),
    }
}

/// How a task's `git commit` ended.
enum Commit {
    /// It was made; with a flag when a `post-commit` hook was stopped.
    Made(Option<String>),
    /// Nothing landed: the index is put back.
    Failed(Error),
    /// Stopped, and HEAD could not be read after: the index is left alone.
    Unsure(Error),
}

/// A task's `git commit`, waiting out another git's `index.lock` as
/// [`git_waiting`] does, each try stopped after `limit`
/// (`[verify] commit_timeout_s`).
fn git_commit(repo: &Repo, args: &[&str], input: &str, limit: std::time::Duration) -> Commit {
    let s = limit.as_secs();
    match git_waiting_for(repo, args, input, COMMIT_LOCK_WAIT, Some(limit)) {
        Err(e) => Commit::Failed(e),
        Ok(bounded::Ended::Done(out)) => match checked(args, out) {
            Ok(_) => Commit::Made(None),
            Err(e) => Commit::Failed(e),
        },
        Ok(bounded::Ended::Stopped {
            landed: Some(true),
            hooks,
        }) => Commit::Made(Some(if hooks {
            format!(
                "committed, but a post-commit hook was still running after {s} s (`[verify] commit_timeout_s`) and was stopped"
            )
        } else {
            format!(
                "committed, but git was still running a post-commit hook after {s} s (`[verify] commit_timeout_s`): git was stopped, the hook may still be running"
            )
        })),
        Ok(bounded::Ended::Stopped {
            landed: Some(false),
            ..
        }) => Commit::Failed(Error::env(bounded::stopped(limit))),
        Ok(bounded::Ended::Stopped { landed: None, .. }) => {
            Commit::Unsure(Error::env(bounded::unsure(limit)))
        }
    }
}

/// [`git_waiting`], each try run for up to `limit` when one is given.
fn git_waiting_for(
    repo: &Repo,
    args: &[&str],
    input: &str,
    wait: std::time::Duration,
    limit: Option<std::time::Duration>,
) -> Result<bounded::Ended> {
    // Staging, restoring the index and commit --only take our own
    // :(literal) and :(exclude) pathspecs on stdin.
    let with_magic;
    let git_args = if args.contains(&"--pathspec-from-file=-")
        && std::env::var_os("GIT_LITERAL_PATHSPECS").is_some()
    {
        with_magic = [&["--no-literal-pathspecs"][..], args].concat();
        &with_magic[..]
    } else {
        args
    };
    let t0 = Instant::now();
    let mut pause = std::time::Duration::from_millis(20);
    loop {
        let out = match limit {
            Some(l) => bounded::run(&repo.root, git_args, input, l),
            None => piped(repo, git_args, input).map(bounded::Ended::Done),
        }
        .map_err(|e| Error::env(format!("git {}: {e}", args[0])))?;
        let out = match out {
            bounded::Ended::Done(out) => out,
            stopped => return Ok(stopped),
        };
        let err = String::from_utf8_lossy(&out.stderr);
        let lock = lock_named(&err);
        // git's words follow the user's locale: a named lock that is on
        // disk counts as held too.
        let held = !out.status.success()
            && err.contains("index.lock")
            && (err.contains("File exists") || lock.is_some_and(|l| repo.root.join(l).exists()));
        if !held {
            return Ok(bounded::Ended::Done(out));
        }
        if t0.elapsed() + pause <= wait {
            std::thread::sleep(pause);
            pause = (pause * 2).min(std::time::Duration::from_millis(320));
            continue;
        }
        return Err(Error::env(format!(
            "git {} failed: {} {HELD} {}s. Another git holds it, \
             perhaps a sibling's commit hook; if none is running, remove the file",
            args[0],
            lock.unwrap_or(".git/index.lock"),
            t0.elapsed().as_secs_f32().round()
        )));
    }
}

/// Run git in the repo with `input` on stdin and its output piped back. A
/// git that fails before it has read `input` closes the pipe: its own exit
/// and words are the answer then, not the broken pipe.
fn piped(repo: &Repo, args: &[&str], input: &str) -> std::io::Result<std::process::Output> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(&repo.root)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut ch| {
            use std::io::Write;
            let sent = ch.stdin.take().expect("piped").write_all(input.as_bytes());
            let out = ch.wait_with_output()?;
            // Success without all of `input` is no success.
            if out.status.success() {
                sent?;
            }
            Ok(out)
        })
}

/// What a git error that outlasted another git's `index.lock` says.
const HELD: &str = "stayed held for";

/// The `index.lock` path a git error names, between whatever quotes the
/// locale uses.
fn lock_named(err: &str) -> Option<&str> {
    let end = err.find("index.lock")? + "index.lock".len();
    let head = &err[..end];
    let start = head
        .rfind([
            '\'', '"', '`', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{201e}', '\u{ab}',
            '\u{bb}',
        ])
        .map(|i| i + head[i..].chars().next().map_or(1, char::len_utf8))
        .unwrap_or(0);
    Some(head[start..].trim()).filter(|l| !l.is_empty())
}

/// Put the paths `spec` names (what the attempt staged, [`staged_spec`])
/// back to `tree` after a failed commit. The rest of the index is left as
/// it is: what a sibling staged meanwhile stays staged, and git keeps its
/// cached file stats, so nothing is hashed again (a whole `read-tree`
/// dropped both). A restore that fails too is added to `e`, never
/// dropped. After a lock that outlasted its wait the restore tries once:
/// a sibling's commit may land meanwhile, and resetting the index to the
/// old tree then would stage its reversal.
/// A tree holds no `git add -N` mark, so those in `noted` are made again.
fn restore_index(repo: &Repo, tree: Option<&str>, spec: &str, noted: &[String], e: Error) -> Error {
    let Some(tree) = tree else { return e };
    let wait = if e.msg().contains(HELD) {
        std::time::Duration::ZERO
    } else {
        LOCK_WAIT
    };
    let args = [
        "reset",
        "-q",
        tree.trim(),
        "--pathspec-from-file=-",
        "--pathspec-file-nul",
    ];
    let mut done = git_checked(repo, &args, spec, wait).map(drop);
    let noted: String = noted
        .iter()
        .filter(|p| std::fs::symlink_metadata(repo.root.join(p)).is_ok())
        .map(|p| format!(":(literal){p}\0"))
        .collect();
    if done.is_ok() && !noted.is_empty() {
        done = git_paths(repo, &["add", "-N"], &noted);
    }
    match done {
        Ok(()) => e,
        Err(r) => Error::env(format!("{e}; the index was not restored: {r}")),
    }
}

/// Estimated tokens for a task when the host reports none.
pub fn estimate_tokens(tier: &str) -> u64 {
    match tier {
        "fast" => 8_000,
        "deep" => 60_000,
        _ => 25_000,
    }
}

/// NUL-separated `git` output as a list of names.
fn names(repo: &Repo, args: &[&str]) -> Result<Vec<String>> {
    Ok(git(&repo.root, args)?
        .split('\0')
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

/// Paths of a merge in progress that are not resolved yet. `git add` or
/// `git rm` settles any path. Short of that, only a text file both sides
/// have counts as resolved, once its conflict markers are gone: for a
/// binary file, or one a side deleted, the tree cannot say which was chosen.
fn unresolved(repo: &Repo) -> Result<Vec<String>> {
    // `<mode> <object> <stage>\t<path>`; stage 2 is ours, 3 is theirs.
    let mut sides: std::collections::BTreeMap<String, u8> = Default::default();
    for e in names(repo, &["ls-files", "-u", "-z"])? {
        if let Some((meta, path)) = e.split_once('\t') {
            let stage = meta.rsplit(' ').next().and_then(|n| n.parse::<u8>().ok());
            *sides.entry(path.to_string()).or_default() |= 1 << stage.unwrap_or(0).min(7);
        }
    }
    Ok(sides
        .into_iter()
        .filter(|(p, s)| {
            let text = std::fs::read(repo.root.join(p))
                .ok()
                .and_then(|b| String::from_utf8(b).ok());
            match text {
                Some(t) if s & 0b1100 == 0b1100 => {
                    t.lines().any(|l| l.starts_with("<<<<<<< "))
                        && t.lines().any(|l| l.starts_with(">>>>>>> "))
                }
                _ => true,
            }
        })
        .map(|(p, _)| p)
        .collect())
}

/// Seconds each check may run, for one process (a busy machine, the MCP
/// server's environment), over `[verify] timeout_s`.
pub const TIMEOUT_ENV: &str = "KTESIO_VERIFY_TIMEOUT_S";

/// [`TIMEOUT_ENV`]'s seconds, if set. A value that is not seconds above 0
/// is refused: `ktb run` asks before it starts a host, so no attempt is
/// spent before the refusal.
pub fn env_timeout() -> Result<Option<u64>> {
    match std::env::var(TIMEOUT_ENV) {
        Ok(s) if !s.trim().is_empty() => s
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| *n > 0)
            .map(Some)
            .ok_or_else(|| Error::usage(format!("{TIMEOUT_ENV} takes seconds above 0, not {s:?}"))),
        _ => Ok(None),
    }
}

/// `[verify]` for this verify: its check timeout is `timeout` (the
/// `--timeout` flag), else [`TIMEOUT_ENV`], else `[verify] timeout_s`.
fn this_run(cfg: &ktesio_model::Verify, timeout: Option<u64>) -> Result<ktesio_model::Verify> {
    let env = env_timeout()?;
    if timeout == Some(0) {
        return Err(Error::usage("--timeout takes seconds above 0"));
    }
    let mut v = cfg.clone();
    if let Some(s) = timeout.or(env) {
        v.timeout_s = s;
    }
    Ok(v)
}

/// What a failure says first when its check was stopped at the timeout
/// rather than failed by its own output.
fn timed_out(r: &Ran, secs: u64) -> String {
    format!(
        "timed out: `{}` was stopped after {} s, before it finished: it did not fail on its own output, though it still counts as an attempt. On a busy machine verify again with `--timeout SECONDS` (command line) or {TIMEOUT_ENV} in ktb's environment (an MCP server needs a restart); `[verify] timeout_s` sets the repo's default.",
        r.cmd,
        secs.max(1)
    )
}

/// Why no planned task can be committed in this checkout now: a git
/// operation stopped half way, a merge in progress or unmerged paths. It
/// holds up every task alike, so `ktb run` asks before it pays for a host,
/// and again when a task paused: `when` says whose its changes are. An error
/// when git answers for another checkout, or not at all.
pub fn unfinished(repo: &Repo, when: When) -> Result<Option<String>> {
    ktesio_model::own_checkout(&repo.root)?;
    let c = changes(repo)?;
    if !c.git {
        return Ok(None);
    }
    let op = stopped::operation(&repo.root)?;
    let to = match when {
        When::Paused => stopped::To::Task,
        When::First(_) | When::Again => stopped::To::Run,
    };
    let is = |o| op.as_ref().is_some_and(|s| s.op == o);
    if is(stopped::Op::Merge) {
        return Ok(Some(format!(
            "a merge is in progress: {}",
            stopped::MERGE_FIRST
        )));
    }
    let why = stopped::refusal(op.as_ref(), &c.unmerged, true, to);
    // A revert ready to commit would go into the next commit made, the
    // task's. What else a person staged can't be told from its work.
    if let (None, true, When::First(files)) = (&why, is(stopped::Op::Revert), when) {
        let scope: Vec<&str> = files
            .iter()
            .map(|p| p.trim().trim_start_matches("./").trim_end_matches('/'))
            .filter(|p| !p.is_empty())
            .collect();
        let mut theirs = names(repo, &["diff", "--cached", "--name-only", "-z"])?;
        theirs.retain(|f| !scope.iter().any(|s| *s == "." || path_matches(s, f)));
        if !theirs.is_empty() {
            return Ok(Some(stopped::not_its_revert(&theirs)));
        }
    }
    Ok(why)
}

/// When `ktb run` asks whether something is [`unfinished`].
#[derive(Clone, Copy, Debug)]
pub enum When<'a> {
    /// Before the first agent of a task that names these files: what is
    /// there is a person's, or an earlier task's.
    First(&'a [String]),
    /// Before another agent of it, whose own changes are in the tree.
    Again,
    /// After it paused: its agent left it.
    Paused,
}

pub fn verify(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    host: Option<&str>,
    a: VerifyArgs,
) -> Result<VerifyOut> {
    verify_attempt(repo, cfg, store, host, a, None)
}

/// Include the internal risk and effort fields omitted from Task's public JSON.
pub fn task_scope(task: Option<&Task>) -> Result<Option<u64>> {
    ktesio_model::outcome::scope(task.map(|t| (t, t.risk, &t.verdict)).as_ref())
}

/// The task and focus selected immediately before the worker started.
#[derive(Clone, Copy)]
pub struct Dispatch<'a> {
    pub task: &'a Task,
    pub parent: Option<&'a str>,
}

/// For a runner, bind verification to the exact task sent to the worker.
pub fn verify_attempt(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    host: Option<&str>,
    a: VerifyArgs,
    dispatched: Option<Dispatch<'_>>,
) -> Result<VerifyOut> {
    let mut receipt = None;
    let mut result = run_attempt(repo, cfg, store, host, a, dispatched, &mut receipt);
    if let Some(r) = receipt
        && let Err(e) = r.finish(&result)
        && let Ok(out) = &mut result
    {
        out.flags.push(format!(
            "Could not save final verification receipt or outcome observation: {e}. Inspect Git before retrying."
        ));
    }
    result
}

fn run_attempt<'a>(
    repo: &'a Repo,
    cfg: &Config,
    store: &mut Store,
    host: Option<&str>,
    mut a: VerifyArgs,
    dispatched: Option<Dispatch<'_>>,
    receipt: &mut Option<attempt::Receipt<'a>>,
) -> Result<VerifyOut> {
    let t0 = Instant::now();
    let controlled = ktesio_model::controlled_verify(repo, &a.task)?;
    // Before anything runs, so a bad value is refused with nothing done.
    let mut settings = this_run(&cfg.verify, a.timeout)?;
    // The operator grant has been checked. Mask its one-time ID in both
    // subprocesses and the effective environment used to key their passes.
    if std::env::var_os("KTESIO_ACTIVE_ACTION").is_some() {
        settings
            .env
            .insert("KTESIO_ACTIVE_ACTION".into(), String::new());
    }
    ktesio_model::own_checkout(&repo.root)?;
    // First of all that git is asked: one that can't say what changed ends
    // verify here, before a task is looked up or an attempt counted.
    let Changes {
        files: all,
        moved_from,
        untracked,
        unmerged,
        removed,
        noted,
        sparse,
        dirty: _,
        git: in_git,
    } = changes(repo)?;
    let is_id = a.task.len() == 10 && a.task.starts_with("tsk-");
    let mut planned = if is_id {
        ktesio_guard::runnable_task(store, &a.task)?
    } else {
        None
    };
    if let Some(sent) = dispatched.map(|d| d.task)
        && planned.as_ref() != Some(sent)
    {
        return Err(Error::usage(format!(
            "{} changed while the worker was running: inspect the worktree and retry with the current plan",
            sent.id
        )));
    }
    let _verifying = if planned.as_ref().is_some_and(|t| t.status != "done") {
        ktesio_guard::verifying(store, &a.task)?
    } else {
        None
    };
    // A task this checkout never planned, that this branch's commits name
    // (`status` gives it under `review` in every worktree): its fixes go in
    // as follow-ups, scoped to the files its slice's commits changed. This
    // checkout's run state is all that is written; the planning
    // worktree's is never read or touched (#272).
    let mut elsewhere = false;
    if is_id && planned.is_none() {
        if let Some(b) = ktesio_model::branch_task(&repo.root, &a.task)? {
            let kind = match b.kind.as_str() {
                "fix" | "test" | "docs" | "refactor" | "chore" => b.kind.clone(),
                "feat" => "feature".into(),
                _ => ktesio_guard::kind_of(&b.goal),
            };
            planned = Some(Task {
                id: b.id,
                slice: b.slice,
                goal: b.goal,
                files: b.files,
                kind,
                tier: "balanced".into(),
                asms: b.asms,
                status: "done".into(),
                intent: b.intent,
                ..Default::default()
            });
            elsewhere = true;
        }
    }
    if is_id && planned.is_none() {
        return Err(Error::usage(format!(
            "unknown task {}: neither this checkout's plan nor this branch's commits name it",
            a.task
        )));
    }
    let mut t = planned.clone().unwrap_or_else(|| Task {
        id: String::new(),
        goal: a.task.clone(),
        kind: ktesio_guard::kind_of(&a.task),
        tier: "balanced".into(),
        status: "adhoc".into(),
        ..Default::default()
    });
    // A status move gave the slice's intent a new id with the same text:
    // the slice, the task's trailers and the checks it cites follow (#265).
    let mut carried = None;
    if planned.is_some() && !t.slice.is_empty() && !t.intent.is_empty() {
        let (intents, _) = repo.load(&[Kind::Intent])?;
        carried = ktesio_guard::carry_slice(store, &intents, &t.slice, &t.intent)?;
        if let Some(c) = &carried {
            t.intent = c.to.clone();
        }
    }
    let t = t;
    let mut out = VerifyOut {
        next: "done".into(),
        slice_intent: carried,
        ..Default::default()
    };
    // A merge in progress is concluded here as a merge and as nobody's
    // work: checked like any change, then committed under the message git
    // prepared, with no trailers and no attempt counted.
    let op = if in_git {
        stopped::operation(&repo.root)?
    } else {
        None
    };
    let merging = op.as_ref().is_some_and(|s| s.op == stopped::Op::Merge);
    if merging {
        if planned.is_some() && t.status != "done" {
            return Err(Error::usage(format!(
                "a merge is in progress and {} is not done: {}",
                t.id,
                stopped::MERGE_FIRST
            )));
        }
        // The merge holds what git staged plus the tracked files resolved
        // or fixed since; untracked files are never part of it.
        a.tracked = true;
    }
    if !a.message.trim().is_empty() && !a.commit {
        return Err(Error::usage(
            "a message is for the commit: pass `--commit` (`commit: true`) with it",
        ));
    }
    // Another operation's commit is that operation's: a verify commit inside
    // a stopped rebase would take it over, markers and all. Like a spent
    // leash this is a pause: nothing runs and no attempt is counted.
    let to = if planned.is_some() {
        stopped::To::Task
    } else {
        stopped::To::Free
    };
    if let Some(why) = stopped::refusal(op.as_ref(), &unmerged, a.commit, to) {
        out.failure = why;
        out.next = "pause".into();
        out.ms = t0.elapsed().as_millis() as u64;
        return Ok(out);
    }
    // None before the first commit, and with no git repo.
    let head = if in_git {
        ktesio_model::git_find(&repo.root, &["rev-parse", "--verify", "-q", "HEAD"])?
            .map(|h| h.trim().to_string())
    } else {
        None
    };
    // Everything in the tree feeds the cache key; the task's change is
    // that minus the untracked files that are not its own.
    let junk = junk_of(&untracked);
    let stray = strays(store, &t, &a, &untracked)?;
    // A planned task's commit holds only its own work: in a checkout that
    // other tasks or sessions share, the rest is theirs.
    let mut loaded = None;
    let scoped = if merging {
        None
    } else {
        let mine: Vec<String> = all.iter().filter(|f| !stray.contains(f)).cloned().collect();
        not_named(repo, store, &t, &mut loaded, &mine)?
    };
    let unnamed = scoped.clone().unwrap_or_default();
    out.left_out = stray.iter().chain(&unnamed).chain(&junk).cloned().collect();
    out.left_out.sort();
    let files: Vec<String> = all
        .iter()
        .filter(|f| !out.left_out.contains(f))
        .cloned()
        .collect();
    *receipt = Some(attempt::Receipt::start(
        repo,
        &a.task,
        a.commit,
        head.as_deref(),
        &files,
        attempt::Launch {
            planned: planned.as_ref().filter(|_| !elsewhere),
            dispatched,
            controlled,
        },
    )?);
    let noted: Vec<String> = noted
        .into_iter()
        .filter(|p| files.binary_search(p).is_ok())
        .collect();
    // The untracked files from before the slice, flagged on their own.
    let before = stray;
    let stray = match scoped {
        Some(_) => Staging::Only {
            own: files.clone(),
            removed,
        },
        None => Staging::Except {
            left: out.left_out.clone(),
            new: untracked
                .iter()
                .filter(|p| files.binary_search(p).is_ok())
                .cloned()
                .collect(),
        },
    };
    // Records alone (a decision, a lesson, a settled assumption) change no
    // code: nothing of the repo's needs to run before they are committed.
    let records_only = !files.is_empty() && files.iter().all(|f| f.starts_with(".ktesio/"));
    // A done task verified again with nothing new to check (a host that
    // calls verify after `ktb run` did): no second outcome, no attempt.
    // Records written since are committed when asked.
    if t.status == "done" && !merging && (files.is_empty() || (records_only && !a.commit)) {
        out.pass = true;
        if a.commit && !unnamed.is_empty() {
            // Not "committed": a host must not read this as its fix landed.
            out.flags
                .push("already verified; nothing of this task's to commit".into());
        } else {
            out.flags.push("already verified and committed".into());
        }
        if !unnamed.is_empty() {
            out.flags.push(unnamed_flag(&unnamed, false));
        }
        out.sha = head.unwrap_or_default();
        out.ms = t0.elapsed().as_millis() as u64;
        return Ok(out);
    }
    // New changes on a done task are follow-up fixes (a slice review, say):
    // checked and committed like any attempt, but not counted as one, so
    // they never skew the task's first-try record.
    let follow_up = t.status == "done" || merging;
    let records = match loaded {
        Some(r) => r,
        None => repo.load(&Kind::ALL)?.0,
    };
    // Free text that changes one intent's records alone names it in its
    // commit, and in the message offered for a hand commit (#270).
    let t = match planned {
        None if records_only && !merging && head.is_some() => Task {
            intent: records_intent(repo, &records, &files)?,
            ..t
        },
        _ => t,
    };
    let gone: BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let active: Vec<&ktesio_model::Record> = records
        .iter()
        .filter(|r| !gone.contains(r.meta.id.as_str()))
        .collect();
    let rec_tags: Vec<(Vec<String>, Vec<String>)> = active
        .iter()
        .map(|r| (r.meta.paths.clone(), r.meta.tags.clone()))
        .collect();
    // A planned task with nothing to commit whose own commit is on HEAD:
    // the commit landed and its run state was lost (a crash between the
    // two). Its state is written now from that commit, with nothing run
    // and no attempt counted, instead of failing it as missing work. A
    // check task with nothing of its own changed has its checks as work.
    let check_only_now = t.kind == "check" && unnamed.is_empty();
    if planned.is_some()
        && t.status != "done"
        && !merging
        && files.is_empty()
        && !check_only_now
        && head.is_some()
    {
        if let Some(sha) = ktesio_model::task_commit(&repo.root, &t.id)? {
            // This invocation made no commit. Only report recovery after
            // the task snapshot and the entire repair transaction succeed.
            if let Some(row) = in_one(store, |s| heal(s, &t, &sha))? {
                out.outcome = row;
            }
            out.pass = true;
            out.sha = sha;
            // The reply that would have asked for a task review was lost
            // with the state: a risky task still gets its review.
            let tags = ktesio_guard::tags_for(cfg, &rec_tags, &t.files);
            out.review = lenses(&t.files, &tags, &BTreeSet::new());
            out.flags.push(format!(
                "healed: commit {} carries this task's trailer, so it is done; its run state was lost and is written now, with no attempt counted",
                &out.sha[..out.sha.len().min(12)]
            ));
            if !unnamed.is_empty() {
                out.flags.push(unnamed_flag(&unnamed, false));
            }
            out.ms = t0.elapsed().as_millis() as u64;
            return Ok(out);
        }
    }
    // What there is to review. In a merge that is what differs from both
    // sides (resolved conflicts, fixes), not all the other branch brought.
    let own: Vec<String> = if merging {
        let theirs = names(repo, &["diff", "--name-only", "-z", "MERGE_HEAD"])?;
        files
            .iter()
            .filter(|f| theirs.contains(f))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let seen: &[String] = if merging { &own } else { &files };
    let mut tags = ktesio_guard::tags_for(cfg, &rec_tags, seen);
    // A task read from the branch names its whole slice's files: its
    // lenses come from the change alone. So does a follow-up of docs and
    // records alone, as a docs task over those files is, not the risk of
    // the code its task planned, which that task's review covered (#268).
    let words_only = follow_up && !seen.is_empty() && seen.iter().all(|f| is_words(f));
    if !merging && !elsewhere && !words_only {
        tags.extend(ktesio_guard::tags_for(cfg, &rec_tags, &t.files));
    }
    if !(merging && seen.is_empty()) {
        let changes = quiet::inspect(repo, seen);
        out.review = lenses(seen, &tags, &changes.quiet);
        for trigger in &mut out.review.copy_triggers {
            if changes.jsx_text.contains(&trigger.path) {
                trigger.reason = CopyReason::JsxText;
            }
        }
    }

    // Leash: a spent assumption pauses this branch until it is settled.
    // A pause is not an attempt: nothing runs and no outcome is stored.
    if let Some(why) = leash_block(store, &records, &t)? {
        out.pass = false;
        out.failure = why;
        out.next = "pause".into();
        out.ms = t0.elapsed().as_millis() as u64;
        return Ok(out);
    }
    let mut failure = String::new();
    // Why no attempt can make a failed check pass (a missing tool, say).
    let mut hopeless: Option<String> = None;
    // The check stopped at the timeout, when that is what failed.
    let mut stopped: Option<String> = None;
    // A task that cut the managed rules block out of AGENTS.md fails here,
    // before any command runs.
    if head.is_some() {
        if let Some(why) = rules::lost_block(repo, &files)? {
            failure = why;
        }
    }
    if merging {
        let left = unresolved(repo)?;
        if !left.is_empty() {
            failure = format!(
                "unresolved merge conflicts in {}: remove the conflict markers, or `git add` / `git rm` a path to settle it as it is, then verify again",
                left.join(", ")
            );
        }
    }

    // A task the plan gave kind `check` only proves something (every lane
    // after a merge): with nothing of its own changed, its checks are its
    // work, the repo's tests run in full, and it is done with no commit.
    let check_only =
        planned.is_some() && t.kind == "check" && files.is_empty() && unnamed.is_empty();

    // With no git repo there is nothing to tell two trees apart by.
    let full = settings.full || std::env::var_os("KTESIO_RECHECK_ALL").is_some_and(|v| v == "1");
    if full {
        // External inputs may have changed without changing any tree key.
        // Clear all variants before launch, even if the run is interrupted.
        // A concurrent check can finish after this deletion. Its key
        // belongs to the old generation, so even a late write stays stale.
        in_one(store, |s| {
            s.conn
                .execute(
                    "INSERT OR REPLACE INTO meta(k,v) VALUES('verify_epoch',hex(randomblob(16)))",
                    [],
                )
                .map_err(st)?;
            s.conn.execute("DELETE FROM verify_cache", []).map_err(st)?;
            Ok(())
        })?;
    }
    let key_base = if in_git && !full {
        let epoch = store
            .meta("verify_epoch")
            .map_err(|e| Error::env(e.to_string()))?
            .unwrap_or_default();
        tree_key(repo, head.as_deref(), &all).map(|key| environment_key(key, &settings, &epoch))
    } else {
        None
    };
    // A `[verify]` command with paths runs for a change under them, in the
    // whole tree as the cache key is: checks see every change, not only
    // this task's. All run when that says nothing or can't be trusted: no
    // key (no git, a submodule, a file verify can't read), or paths git
    // gives from a folder above this one.
    let touched: Vec<&str> = all.iter().chain(&moved_from).map(String::as_str).collect();
    let every = files.is_empty()
        || key_base.is_none()
        || !repo.root.join(".git").exists()
        || touched.iter().any(|f| reaches_all(f));
    // Commands: the task's own check first, then the repo's.
    let mut cmds: Vec<String> = Vec::new();
    if !t.check.trim().is_empty() && !(records_only && follow_up) {
        cmds.push(t.check.trim().to_string());
    }
    let repo_cmds: Vec<String> = if records_only {
        Vec::new()
    } else if !cfg.verify.commands.is_empty() {
        let uses_graph = !every
            && cfg
                .verify
                .commands
                .iter()
                .any(|l| !l.paths.is_empty() && (l.graph || cfg.verify.graph));
        let graph_paths = if uses_graph {
            graph_expand(store, head.as_deref(), &touched)?
        } else {
            None
        };
        let graph_refs: Option<Vec<&str>> = graph_paths
            .as_ref()
            .map(|v| v.iter().map(String::as_str).collect());
        cfg.verify
            .commands
            .iter()
            .filter(|l| {
                if l.paths.is_empty() || every {
                    return true;
                }
                if l.graph || cfg.verify.graph {
                    match &graph_refs {
                        Some(g) => l.covers(g),
                        None => true,
                    }
                } else {
                    l.covers(&touched)
                }
            })
            .map(|l| l.run.clone())
            .collect()
    } else if !cfg.verify.detect {
        Vec::new()
    } else {
        // A detected workspace-wide cargo test runs only for the crates the
        // change touches and their dependents; for a check task, for all.
        let mut v = detect_commands(&repo.root);
        if let Some(i) = v
            .iter()
            .position(|c| c == "cargo test --quiet")
            .filter(|_| !check_only && !full)
        {
            match run::cargo_scope(&repo.root, &files) {
                run::CargoScope::Full => {}
                run::CargoScope::Skip => {
                    v.remove(i);
                }
                run::CargoScope::Packages(ps) => {
                    v[i] = format!(
                        "cargo test --quiet{}",
                        ps.iter().map(|p| format!(" -p {p}")).collect::<String>()
                    );
                }
            }
        }
        v
    };
    for c in &repo_cmds {
        if !cmds.contains(c) {
            cmds.push(c.clone());
        }
    }
    let chosen = if cfg.verify.commands.is_empty() {
        Vec::new()
    } else {
        repo_cmds
    };
    // Per-path rules: required levels.
    for rule in &cfg.verify.rules {
        if !files
            .iter()
            .chain(&t.files)
            .any(|f| path_matches(&rule.path, f))
        {
            continue;
        }
        for lvl in &rule.require {
            match rule.levels.get(lvl) {
                Some(c) if !cmds.contains(c) => cmds.push(c.clone()),
                Some(_) => {}
                None => {
                    if failure.is_empty() {
                        failure = format!(
                            "{}: level {lvl:?} is required but has no command in [verify.rules] levels",
                            rule.path
                        );
                    }
                }
            }
        }
    }
    // What the paths left out, unless the task or a rule asks for it.
    let mut idle: Vec<&str> = Vec::new();
    for l in cfg.verify.commands.iter().filter(|_| !records_only) {
        if !cmds.contains(&l.run) && !idle.contains(&l.run.as_str()) {
            idle.push(&l.run);
        }
    }
    let require_refs = cfg.verify.require_ac_tests
        && !claims_checks(&t)
        && !t.intent.is_empty()
        && !t.acs.is_empty();
    let check_refs = |flags: &mut Vec<String>| -> Result<(String, BTreeSet<String>)> {
        // A test written before a status move cites the id the intent had.
        let ids = ktesio_model::status_aliases(&records, &t.intent);
        let needles: Vec<Vec<String>> = t
            .acs
            .iter()
            .map(|ac| {
                let bare = ktesio_model::ac_bare(ac);
                ids.iter().map(|id| format!("{id}#{bare}")).collect()
            })
            .collect();
        // One grep for every check. `-F` also matches `#ac1` inside
        // `#ac10`, so the lines it prints are read again with `cites`.
        // `--no-color`: a colour code after the match hides the digit.
        let mut args = vec![
            "--no-literal-pathspecs",
            "grep",
            "-H",
            "-z",
            "-I",
            "-F",
            "--no-color",
            "--untracked",
        ];
        // A long status history multiplies aliases by criteria. Keep
        // patterns off the command line, especially on Windows.
        args.extend(["-f", "-"]);
        let mut patterns = String::new();
        for n in needles.iter().flatten() {
            patterns.push_str(n);
            patterns.push('\n');
        }
        let excludes: Vec<_> = ktesio_model::View::CITATION_EXCLUDES
            .iter()
            .map(|s| format!(":(exclude){s}"))
            .collect();
        args.extend(["--", "."]);
        args.extend(excludes.iter().map(String::as_str));
        let lines = if in_git {
            ktesio_model::git_find_stdin(&repo.root, &args, patterns.as_bytes())?
                .unwrap_or_default()
        } else {
            String::new()
        };
        let omitted = if a.commit && !merging && !check_only {
            omitted_citations(repo, &lines, &files)?
        } else {
            BTreeSet::new()
        };
        let (missing, held) = uncited(&lines, &needles, &omitted);
        let mut message = String::new();
        if !missing.is_empty() {
            message = format!(
                "acceptance checks with no test referencing them: {} (put the id in the test name or a comment)",
                missing.join(", ")
            );
            let paths: Vec<_> = files
                .iter()
                .filter(|p| {
                    ktesio_model::View::citation_path(p)
                        && repo
                            .root
                            .join(p)
                            .symlink_metadata()
                            .is_ok_and(|m| m.is_file())
                })
                .map(|p| p.escape_debug().to_string())
                .collect();
            if !paths.is_empty() {
                flags.push(format!(
                    "searched the working tree including {}",
                    briefly(&paths)
                ));
            }
        }
        Ok((message, held))
    };
    let log_name = if t.id.is_empty() { "verify" } else { &t.id };
    if failure.is_empty() {
        if cmds.is_empty() && idle.is_empty() && cfg.verify.detect && !records_only {
            out.flags.push(
                "no test, type or lint command found; set [verify] commands in ktesio.toml".into(),
            );
        }
        // A task check may generate its own evidence. Keep it ahead of
        // repository commands even when those commands run in parallel.
        let first = usize::from(require_refs && cmds.first().is_some_and(|c| c == t.check.trim()));
        let (assigned, rest) = cmds.split_at(first);
        for (preflight, cmds) in [(false, assigned), (require_refs, rest)] {
            if cmds.is_empty() {
                continue;
            }
            if preflight {
                let (missing, _) = check_refs(&mut out.flags)?;
                if !missing.is_empty() {
                    failure = missing;
                    break;
                }
            }
            if settings.parallel && cmds.len() > 1 {
                type CmdSlot = Option<(Ran, Option<String>, Option<i64>)>;
                let mut results: Vec<CmdSlot> = (0..cmds.len()).map(|_| None).collect();
                let mut to_run: Vec<(usize, &str)> = Vec::new();
                let mut keys: Vec<Option<i64>> = Vec::with_capacity(cmds.len());
                for (i, c) in cmds.iter().enumerate() {
                    let key = check_key(key_base, c);
                    keys.push(key);
                    if cache_has(store, key)? {
                        results[i] = Some((
                            Ran {
                                cmd: c.clone(),
                                ok: true,
                                ms: 0,
                                cached: true,
                                ..Default::default()
                            },
                            None,
                            None,
                        ));
                    } else {
                        to_run.push((i, c.as_str()));
                    }
                }
                for (idx, ran, text) in run::run_cmds_parallel(&repo.root, &to_run, &settings)? {
                    results[idx] = Some((ran, Some(text), keys[idx]));
                }
                for (i, slot) in results.into_iter().enumerate() {
                    let (mut ran, text, key) = slot.expect("every command produced a result");
                    let c = &cmds[i];
                    if ran.ok {
                        if let Some(k) = key {
                            cache_put(store, Some(k))?;
                        }
                        out.ran.push(ran);
                    } else {
                        let text = text.unwrap_or_default();
                        apply_failure(&mut ran, &text);
                        if failure.is_empty() {
                            if ran.timeout {
                                stopped = Some(timed_out(&ran, settings.timeout_s));
                            }
                            failure = log::report(&repo.root, log_name, c, &text);
                            hopeless = run::cannot_pass(c, &text);
                        }
                        out.ran.push(ran);
                    }
                }
            } else {
                for c in cmds {
                    let key = check_key(key_base, c);
                    if cache_has(store, key)? {
                        out.ran.push(Ran {
                            cmd: c.clone(),
                            ok: true,
                            ms: 0,
                            cached: true,
                            ..Default::default()
                        });
                        continue;
                    }
                    let (ran, text) = run_cmd(&repo.root, c, &settings)?;
                    let ok = ran.ok;
                    if ran.timeout {
                        stopped = Some(timed_out(&ran, settings.timeout_s));
                    }
                    out.ran.push(ran);
                    if ok {
                        cache_put(store, key)?;
                    } else {
                        failure = log::report(&repo.root, log_name, c, &text);
                        hopeless = run::cannot_pass(c, &text);
                        read_failure(&mut out.ran, &text);
                        break;
                    }
                }
            }

            if !failure.is_empty() {
                break;
            }
        }
    }
    // Coverage floors.
    if failure.is_empty() {
        for rule in &cfg.verify.rules {
            let (Some(floor), false) = (rule.coverage, rule.coverage_cmd.is_empty()) else {
                continue;
            };
            if !files
                .iter()
                .chain(&t.files)
                .any(|f| path_matches(&rule.path, f))
            {
                continue;
            }
            let (mut ran, text) = run::coverage_cmd(&repo.root, &rule.coverage_cmd, &settings)?;
            ran.why = format!("[[verify.rules]] coverage floor for {}", rule.path);
            if ran.timeout {
                stopped = Some(timed_out(&ran, settings.timeout_s));
                out.ran.push(ran);
                failure = format!("{}: coverage command timed out", rule.path);
                break;
            }
            let ok = ran.ok;
            out.ran.push(ran);
            if !ok {
                hopeless = run::cannot_pass(&rule.coverage_cmd, &text);
                read_failure(&mut out.ran, &text);
                failure = format!(
                    "{}: coverage command failed\n{}",
                    rule.path,
                    log::report(&repo.root, log_name, &rule.coverage_cmd, &text)
                );
                break;
            }
            // Pick the last measurement before parsing: a malformed total
            // must not fall back to a passing percentage for one file.
            let Some(number) = text
                .split_whitespace()
                .rev()
                .find_map(|w| w.strip_suffix('%'))
            else {
                failure = format!("{}: coverage command printed no percentage", rule.path);
                break;
            };
            let pct = number
                .parse::<f64>()
                .ok()
                .filter(|p| (0.0..=100.0).contains(p));
            match pct {
                Some(p) if p >= floor => {}
                Some(p) => {
                    failure = format!(
                        "{}: coverage {p:?}% is under the {floor:?}% floor",
                        rule.path
                    );
                    break;
                }
                None => {
                    failure = format!(
                        "{}: coverage command printed an invalid percentage (expected 0% to 100%)",
                        rule.path
                    );
                    break;
                }
            }
        }
    }
    // Controls in scope. A warn control that fails is reported, and named
    // in the commit's `Ktesio-Warn` trailers: an accepted failure (a test
    // red until a deploy step) is recorded, never passed in silence.
    let mut warned: Vec<String> = Vec::new();
    if failure.is_empty() {
        for c in active
            .iter()
            .filter(|r| r.meta.kind == Kind::Control && !r.meta.check.is_empty())
        {
            let applies = c.meta.paths.is_empty()
                || files
                    .iter()
                    .chain(&t.files)
                    .any(|f| c.meta.paths.iter().any(|p| path_matches(p, f)));
            if !applies {
                continue;
            }
            // What this ktb does not know may say when or how the check
            // runs. It runs as if that were not there, since a control left
            // out in silence guards nothing, and the reply says so.
            let newer = (!c.newer.is_empty()).then(|| {
                format!(
                    "control {} holds what this ktb ({}) does not know: {}. Its check ran without it, so a newer ktb may judge it otherwise: run `ktb update`",
                    c.meta.id,
                    ktesio_model::VERSION,
                    c.unknown()
                )
            });
            out.flags.extend(newer.clone());
            // Said here: the same command may be a `[verify]` one as well,
            // and a failing control is never one to commit around.
            let why = format!("control {}", c.meta.id);
            let key = check_key(key_base, &c.meta.check);
            if cache_has(store, key)? {
                out.ran.push(Ran {
                    cmd: c.meta.check.clone(),
                    ok: true,
                    ms: 0,
                    cached: true,
                    why,
                    ..Default::default()
                });
                continue;
            }
            let (mut ran, text) = run_cmd(&repo.root, &c.meta.check, &settings)?;
            ran.why = why;
            let (ok, timeout) = (ran.ok, ran.timeout);
            out.ran.push(ran);
            if ok {
                cache_put(store, key)?;
            } else if c.meta.severity == "warn" {
                warned.push(c.meta.id.clone());
                out.flags.push(format!(
                    "control {} ({}) {} (warn)",
                    c.meta.id,
                    c.meta.title,
                    if timeout { "timed out" } else { "failed" }
                ));
            } else {
                if timeout {
                    stopped = out.ran.last().map(|r| timed_out(r, settings.timeout_s));
                }
                hopeless = run::cannot_pass(&c.meta.check, &text);
                read_failure(&mut out.ran, &text);
                failure = format!(
                    "control {} ({}) failed\n{}{}",
                    c.meta.id,
                    c.meta.title,
                    newer.map_or(String::new(), |n| n + "\n"),
                    log::report(&repo.root, log_name, &c.meta.check, &text)
                );
                break;
            }
        }
    }
    // A passing command or control can still change the candidate.
    let mut omitted_tests = BTreeSet::new();
    if failure.is_empty() && require_refs {
        (failure, omitted_tests) = check_refs(&mut out.flags)?;
    }
    for r in out.ran.iter_mut().filter(|r| r.why.is_empty()) {
        r.why = why_ran(&r.cmd, &t, cfg, &chosen);
    }
    // A control may have run one of them since.
    idle.retain(|c| !out.ran.iter().any(|r| r.cmd == *c));
    if !idle.is_empty() {
        out.flags.push(format!(
            "not run, as no change is under their paths in [verify] commands: {}",
            briefly(&idle)
        ));
    }
    // Flags: contracts and copy touched.
    for r in active.iter().filter(|r| r.meta.kind == Kind::Contract) {
        if seen
            .iter()
            .any(|f| r.meta.paths.iter().any(|p| path_matches(p, f)))
        {
            out.flags.push(format!(
                "contract {} ({}) covers changed code: check its consumers",
                r.meta.id, r.meta.title
            ));
        }
    }
    if !out.review.copy_triggers.is_empty() {
        let reasons: Vec<_> = out
            .review
            .copy_triggers
            .iter()
            .map(|t| {
                let reason = match t.reason {
                    CopyReason::FileExtension => "file extension",
                    CopyReason::CatalogPath => "catalog path",
                    CopyReason::JsxText => "JSX text changed",
                };
                format!("{reason} ({})", t.path.escape_debug())
            })
            .collect();
        out.flags.push(format!(
            "check copy against the intent for {}",
            briefly(&reasons)
        ));
    }

    // A failed warning is allowed alongside a pass, but cannot prove the
    // task on its own. Keep any blocking failure and its retry policy.
    if check_only && failure.is_empty() && !out.ran.iter().any(passed_check) {
        failure = "The check task changed nothing and no applicable check passed.".into();
        hopeless = Some(format!(
            "use `ktb plan` with `amend: true` on slice {} to give {} a check, or set `[verify] commands` in ktesio.toml",
            t.slice, t.id
        ));
    }

    // A planned task that changed nothing did not do its work. Records are
    // its work only when they are the files it names.
    let records_task = !t.files.is_empty() && t.files.iter().all(|f| f.starts_with(".ktesio/"));
    if failure.is_empty()
        && planned.is_some()
        && !follow_up
        && !check_only
        && (files.is_empty() || (records_only && !records_task))
    {
        failure = if unnamed.is_empty() {
            "no changes in the working tree: the task's work is missing".into()
        } else {
            format!(
                "no changes to the task's files: the work is missing, or is in files it does not name. {}",
                unnamed_flag(&unnamed, false)
            )
        };
    }
    // The checks ran on the whole tree. A tracked change the commit would
    // leave out, or a new file its lines name, may be what they passed on,
    // so that commit could fail them on its own; a change citing the task's
    // checks is the proof its commit claims. Hold it until a person or
    // agent says whose it is. Like a leash pause, a hold is no attempt, so
    // `ktb run` never escalates or stashes over another session's edit. A
    // commit of records alone, or one no check ran for, risks only the
    // citations.
    if failure.is_empty()
        && a.commit
        && !merging
        && !check_only
        && (!unnamed.is_empty() || !omitted_tests.is_empty())
    {
        let h = Held {
            unnamed: &unnamed,
            untracked: &untracked,
            committed: &files,
            records: &records,
            checked: !records_only && !out.ran.is_empty(),
            born: head.is_some(),
        };
        let (ran_with, mut citing) = held_back(repo, store, &t, h)?;
        if !omitted_tests.is_empty() {
            // Files written during the checks were absent from the initial status.
            out.left_out.extend(omitted_tests.iter().cloned());
            out.left_out.sort();
            out.left_out.dedup();
            citing.extend(omitted_tests);
        }
        let held: Vec<&String> = ran_with.union(&citing).collect();
        if !held.is_empty() {
            let names: Vec<&str> = held.iter().take(8).map(|s| s.as_str()).collect();
            let more = held.len() - names.len();
            let intent_ref = repo
                .get(&t.intent)
                .ok()
                .flatten()
                .map(|r| r.meta.tracker)
                .unwrap_or_default();
            let msg = with_message(
                &a.message,
                task_message(repo, cfg, &t, &intent_ref, &files, records_only, follow_up),
            );
            let why = match (ran_with.is_empty(), citing.is_empty()) {
                (false, true) => "the checks passed with them, so it may fail them on its own",
                (true, _) => {
                    "they cite its checks, so it would claim checks without the tests behind them"
                }
                (false, false) => {
                    "the checks passed with them and some cite its checks, so it may not hold up on its own"
                }
            };
            let hand = if citing.is_empty() {
                "when the commit holds up without them"
            } else {
                "when it holds up without them and they are not the tests behind its checks"
            };
            out.pass = false;
            out.next = "pause".into();
            out.failure = format!(
                "commit held: it would leave out {} change(s) outside the task's files, and {why}: {}{}. `git add` the ones that are this task's work and verify again; a check that passed with the same command is not run again. If they are another session's, wait for it to commit them{}",
                held.len(),
                names.join(", "),
                if more > 0 {
                    format!(" (+{more} more)")
                } else {
                    String::new()
                },
                if ktesio_model::managed(repo)? {
                    ".".to_owned()
                } else {
                    format!(
                        "; or, {hand}, commit by hand: stage the task's changes (not `left_out`) and run `git commit -F -` with this message on stdin:\n\n{}",
                        msg.trim_end()
                    )
                }
            );
            out.ms = t0.elapsed().as_millis() as u64;
            return Ok(out);
        }
    }
    if let (Some(why), false) = (&stopped, failure.is_empty()) {
        failure = format!("{why}\n{failure}");
    }
    out.pass = failure.is_empty();
    // What failed, in one line, for the learn step.
    let note = log::learn_note(&repo.root, &failure);
    // A failure no attempt can fix stops now instead of retrying.
    out.failure = match &hopeless {
        Some(why) => {
            out.next = "stop".into();
            format!("stopped: {why}.\n{failure}")
        }
        None => failure,
    };
    let mut repo_hint = None;
    if !out.pass {
        out.failed_command = out.ran.iter().position(|r| {
            !r.ok
                && !r
                    .why
                    .strip_prefix("control ")
                    .is_some_and(|id| warned.iter().any(|w| w == id))
        });
    }
    if let Some(r) = out.failed_command.map(|i| &out.ran[i]) {
        if !r.failed.is_empty() {
            out.failure
                .push_str(&format!("\nfailing tests: {}", r.failed.join(", ")));
        }
        // A repo-wide check that failed after the task's own check passed
        // may have failed on the machine or on tests the change never
        // touched. Verify still holds the commit; say how to make it.
        // Only a repo command, a rule's level or the like: never the task's
        // own check, a control or a coverage floor.
        let own_passed = out.ran.iter().any(|x| x.why == TASK_CHECK && x.ok);
        if a.commit
            && !ktesio_model::managed(repo)?
            && (own_passed || r.infra)
            && r.why != TASK_CHECK
            && !r.why.starts_with("control ")
            && !r.why.starts_with("[[verify.rules]] coverage")
        {
            let how = if merging {
                "run `git commit --no-edit --cleanup=strip`".to_string()
            } else {
                let intent_ref = repo
                    .get(&t.intent)
                    .ok()
                    .flatten()
                    .map(|r| r.meta.tracker)
                    .unwrap_or_default();
                let msg = with_message(
                    &a.message,
                    task_message(repo, cfg, &t, &intent_ref, &files, records_only, follow_up)
                        + &review_trailer(&out.review, &t),
                );
                format!(
                    "stage the task's changes (not `left_out`) and run `git commit -F -` with this message on stdin:\n\n{}",
                    msg.trim_end()
                )
            };
            repo_hint = Some(format!(
                "\nChecks that passed are cached: verifying again runs only `{}` and the checks after it. As a last resort, when it failed on the machine or on tests this change does not touch, commit the work yourself: {how}",
                r.cmd
            ));
        }
    }

    // An MCP client that cancelled this verify after its last check (all
    // cached, none to run, or the last one passed) gets no commit and no
    // outcome, as if a check had been stopped. Only the commit itself,
    // once started, runs to its end.
    if ktesio_model::signal::cancelled() {
        return Err(Error::env(format!("{}: cancelled", a.task)));
    }

    // A check may have run for minutes while another caller amended the
    // task. Freeze replanning only across Git publication, then compare
    // again within the outcome transaction (including checks without Git).
    let local = !t.id.is_empty() && !follow_up;
    let _publication = if local && out.pass && a.commit && !files.is_empty() {
        ktesio_guard::publication_lock(store)?
    } else {
        None
    };
    if local {
        still_current(store, &t)?;
    }

    // Outcome, attempts and next step.
    let attempts = t.attempts + 1;
    // A chore that passed by changing records alone is bookkeeping done
    // with ktb itself (counting a story done): no tier ran, so there is
    // nothing to estimate. Other work with no count gets the tier's figure,
    // since an agent may have written even a record.
    let ran_none = a.tokens.is_none() && out.pass && t.kind == "chore" && records_only;
    let tokens = a.tokens.unwrap_or_else(|| {
        if ran_none {
            0
        } else {
            estimate_tokens(&t.tier)
        }
    });
    let estimated = a.tokens.is_none() && !ran_none;
    if out.pass {
        if a.commit && !files.is_empty() && cfg.team.shares() {
            // Teammates' routers learn from this clone's counts.
            ktesio_guard::team::share(&repo.root, store)?;
        }
        if a.commit && (merging || !files.is_empty()) {
            // The index as it was: a failed commit must not leave this
            // task's paths staged, where the next verify would count them
            // as its own.
            let index = if merging {
                None
            } else {
                Some(git_checked(repo, &["write-tree"], "", LOCK_WAIT)?)
            };
            let intent_ref = if t.intent.is_empty() {
                String::new()
            } else {
                repo.get(&t.intent)?
                    .map(|r| r.meta.tracker)
                    .unwrap_or_default()
            };
            let msg = if merging {
                String::new()
            } else {
                let mut m =
                    task_message(repo, cfg, &t, &intent_ref, &files, records_only, follow_up);
                m.push_str(&review_trailer(&out.review, &t));
                for id in &warned {
                    m.push_str(&format!("Ktesio-Warn: {id}\n"));
                }
                m
            };
            // A staging step that fails after another wrote the index
            // restores too.
            let mut wrote = false;
            if let Err(e) = stage(repo, &stray, &sparse, &mut wrote) {
                return Err(if wrote {
                    restore_index(repo, index.as_deref(), &staged_spec(&stray, &[]), &noted, e)
                } else {
                    e
                });
            }
            let msg = with_message(&a.message, msg);
            // The moves' paths, once staged, for a restore.
            let mut staged_moves: Vec<String> = Vec::new();
            let mut kept = Vec::new();
            // A planned task's commit takes its own paths and the moves for
            // it. What another task or session staged since the checks
            // started is theirs: it stays staged and out of it (#266).
            let only = if merging {
                Ok(None)
            } else {
                commit_moves(
                    repo,
                    store,
                    &t,
                    &msg,
                    (&all, head.is_some()),
                    &mut out,
                    &mut kept,
                )
                .inspect(|moved| staged_moves.clone_from(moved))
                .and_then(|moved| match &stray {
                    Staging::Only { own, removed } => {
                        split_staged(repo, own, removed, &t.files, &moved)
                    }
                    Staging::Except { .. } => Ok(None),
                })
                // With others' changes staged, the message goes in a
                // file and the task's paths on stdin: `git commit
                // --only` takes just them.
                .and_then(|only| match only {
                    Some(o) => msg_file(repo, &msg).map(|f| Some((o, f))),
                    None => Ok(None),
                })
            };
            let only = match only {
                Ok(only) => only,
                Err(e) => {
                    // Nothing of this attempt stays staged or in the tree.
                    // Moves written before a failure inside it are staged too.
                    staged_moves.extend(out.moved.iter().map(|m| m.path.clone()));
                    for m in out.moved.drain(..) {
                        let _ = std::fs::remove_file(repo.root.join(&m.path));
                    }
                    let spec = staged_spec(&stray, &staged_moves);
                    return Err(restore_index(repo, index.as_deref(), &spec, &noted, e));
                }
            };
            let (only, msg_file) = match only {
                Some((o, f)) => (Some(o), Some(f)),
                None => (None, None),
            };
            let file_arg = msg_file
                .as_ref()
                .map(|f| f.display().to_string())
                .unwrap_or_default();
            let stdin: String = match &only {
                Some((mine, _)) => mine.iter().map(|p| format!(":(literal){p}\0")).collect(),
                None => msg.clone(),
            };
            // A merge keeps git's own message, minus its comment lines,
            // unless the person gave one.
            let how: Vec<&str> = if merging && a.message.trim().is_empty() {
                vec!["commit", "-q", "--no-edit", "--cleanup=strip"]
            } else if merging {
                vec!["commit", "-q", "-F", "-", "--cleanup=strip"]
            } else if only.is_some() {
                vec![
                    "commit",
                    "-q",
                    "-F",
                    &file_arg,
                    "--only",
                    "--pathspec-from-file=-",
                    "--pathspec-file-nul",
                ]
            } else {
                vec!["commit", "-q", "-F", "-"]
            };
            // A merge's message is not verify's, so its trailers go on by git.
            let warn: Vec<String> = warned
                .iter()
                .filter(|_| merging)
                .map(|id| format!("--trailer=Ktesio-Warn: {id}"))
                .collect();
            let mut args = how;
            args.extend(warn.iter().map(String::as_str));
            let limit = std::time::Duration::from_secs(cfg.verify.commit_timeout_s.max(1));
            let ok = git_commit(repo, &args, &stdin, limit);
            if let Some(f) = &msg_file {
                let _ = std::fs::remove_file(f);
            }
            if let Some((_, theirs)) = &only {
                // Staged since the checks started; the rest is named above.
                let since: Vec<String> = theirs
                    .iter()
                    .filter(|p| !out.left_out.contains(p))
                    .cloned()
                    .collect();
                if !since.is_empty() {
                    out.flags.push(staged_flag(&since));
                    out.left_out.extend(since);
                    out.left_out.sort();
                }
            }
            match ok {
                Commit::Made(flag) => out.flags.extend(flag),
                Commit::Unsure(e) => {
                    // Drop the lock without publishing a terminal outcome.
                    // Recovery must inspect Git before another worker starts.
                    receipt.take();
                    return Err(e);
                }
                Commit::Failed(e) => {
                    // The moves were for this commit.
                    for m in out.moved.drain(..) {
                        let _ = std::fs::remove_file(repo.root.join(&m.path));
                    }
                    let spec = staged_spec(&stray, &staged_moves);
                    return Err(restore_index(repo, index.as_deref(), &spec, &noted, e));
                }
            }
            // Only now: the commit is what they were due for.
            out.flags
                .extend(ktesio_model::keep_moves(repo, &kept, None));
            // The commit is made: its sha comes from the git dir's files first,
            // falling back to git. `done` is never said without it.
            out.sha = match ktesio_model::read_head_native(&repo.root) {
                ktesio_model::HeadState::Commit(sha) => sha,
                _ => match git(&repo.root, &["rev-parse", "HEAD"]) {
                    Ok(sha) => sha.trim().to_string(),
                    Err(e) => bounded::head_commit(&repo.root).ok_or_else(|| {
                        Error::env(format!(
                            "the commit was made, but git could not name it: {e}. Check `git log -1`; verify a planned task again to record it as done"
                        ))
                    })?,
                },
            };
        } else if a.commit && !in_git {
            out.flags
                .push("not a git repository: nothing was committed".into());
        }
        if !out.sha.is_empty() {
            match ktesio_guard::follow_moves(store, &t.slice, &t.intent, &out.moved) {
                Ok(c) => {
                    out.slice_intent = ktesio_guard::SliceIntent::then(out.slice_intent.take(), c)
                }
                Err(e) => out
                    .flags
                    .push(format!("slice not carried to the moved intent: {e}")),
            }
        }
        if !unnamed.is_empty() {
            out.flags.push(unnamed_flag(&unnamed, !out.sha.is_empty()));
        }
        if !out.sha.is_empty() && !junk.is_empty() {
            let names: Vec<&str> = junk.iter().take(5).map(String::as_str).collect();
            let more = junk.len() - names.len();
            out.flags.push(format!(
                "left out of the commit: {} untracked tool or build path(s) git doesn't ignore: {}{}; ignore them{}",
                junk.len(),
                names.join(", "),
                if more > 0 {
                    format!(" (+{more} more)")
                } else {
                    String::new()
                },
                if junk.iter().any(|j| j.ends_with("node_modules")) {
                    " (`node_modules` with no slash also matches a link)"
                } else {
                    ""
                }
            ));
        }
        if !out.sha.is_empty() && !before.is_empty() {
            let names: Vec<&str> = before.iter().take(5).map(String::as_str).collect();
            let more = before.len() - names.len();
            out.flags.push(format!(
                "left out of the commit: {} untracked file(s) {}: {}{}; `git add` one to include it",
                before.len(),
                if merging {
                    "that are not part of the merge"
                } else if a.tracked {
                    "(--tracked)"
                } else {
                    "from before this slice that no task names"
                },
                names.join(", "),
                if more > 0 {
                    format!(" (+{more} more)")
                } else {
                    String::new()
                }
            ));
        }
        if check_only {
            out.flags
                .push("check task: its checks passed, nothing to commit".into());
        }
        out.next = "done".into();
    } else if out.next != "stop" {
        // A stuck attempt skips the same-tier retry.
        out.next = match if a.stuck { attempts.max(2) } else { attempts } {
            1 => "retry".into(),
            2 => match tier_up(&t.tier) {
                Some(up) => {
                    out.tier = Some(up.into());
                    "escalate".into()
                }
                None => "stop".into(),
            },
            _ => "stop".into(),
        };
    }
    if out.next == "stop" && !t.id.is_empty() {
        out.failure.push_str(&format!("\nStop here. Inspect ktb verify {} --status and preserve the failed attempt. Request a bounded repair and fresh verification approval on this task.",t.id));
    } else if let Some(hint) = repo_hint {
        out.failure.push_str(&hint);
    }
    if follow_up {
        if out.pass {
            after_commit(&mut out, uses(store, &t))?;
            out.flags.push(
                match (merging, out.sha.is_empty()) {
                    (false, _) => "follow-up fix on a done task: committed, not counted",
                    (true, false) => "merge concluded: not counted as an attempt",
                    (true, true) => "merge in progress: verify with commit to conclude it",
                }
                .into(),
            );
            if elsewhere {
                out.flags.push(format!(
                    "{} is not in this checkout's run state: read from this branch's commits, scoped to the files slice {}'s commits changed",
                    t.id, t.slice
                ));
            }
            if !out.sha.is_empty() {
                let synced = ktesio_index::sync(repo, cfg, store, false);
                after_commit(&mut out, synced.map(drop).map_err(Into::into))?;
            }
        } else if out.next != "stop" {
            out.next = "retry".into();
            out.tier = None;
        }
        out.ms = t0.elapsed().as_millis() as u64;
        return Ok(out);
    }
    let model = a
        .model
        .clone()
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| {
            host.and_then(|h| cfg.tiers.get(h))
                .and_then(|ts| ts.get(&t.tier))
                .map(|x| x.model.clone())
                .unwrap_or_default()
        });
    let status = if out.pass {
        "done"
    } else if out.next == "stop" {
        "stopped"
    } else {
        "failed"
    };
    // A stopped task's status move: files and the slice it carries, never
    // after a commit.
    if !t.id.is_empty() && status == "stopped" && !t.intent.is_empty() {
        match stopped_moves(repo, &t.intent) {
            Ok(m) => {
                out.moved = m.moved;
                out.flags
                    .extend(ktesio_model::keep_moves(repo, &m.kept, None));
            }
            Err(e) => out.flags.push(format!("status move not written: {e}")),
        }
        match ktesio_guard::follow_moves(store, &t.slice, &t.intent, &out.moved) {
            Ok(c) => out.slice_intent = ktesio_guard::SliceIntent::then(out.slice_intent.take(), c),
            Err(e) => out
                .flags
                .push(format!("slice not carried to the moved intent: {e}")),
        }
    }
    // What the run state says of this attempt lands in one transaction: a
    // crash after the commit keeps all of it or none, and none is healed
    // from the commit's trailer by the next verify.
    let new_tier = out.tier.clone().unwrap_or_else(|| t.tier.clone());
    let ms = a.ms.unwrap_or(t0.elapsed().as_millis() as u64) as i64;
    let pass = out.pass;
    let stored = in_one(store, |s| {
        if local {
            still_current(s, &t)?;
        }
        if pass {
            uses(s, &t)?;
        }
        let lang = ktesio_guard::task_lang(&t.files);
        s.conn
            .execute(
                "INSERT INTO outcomes(at, task, kind, tier, pass, first_try, tokens, estimated, ms, retries, slice, sha, planning, host, model, usd, note, lang)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, ?13, ?14, ?15, ?16, ?17)",
                params![
                    now(),
                    if t.id.is_empty() { &a.task } else { &t.id },
                    t.kind,
                    t.tier,
                    pass,
                    pass && attempts == 1,
                    tokens as i64,
                    estimated,
                    ms,
                    (attempts - 1) as i64,
                    t.slice,
                    out.sha,
                    host.unwrap_or(""),
                    model,
                    a.usd.unwrap_or(0.0),
                    note,
                    lang,
                ],
            )
            .map_err(st)?;
        let row = s.conn.last_insert_rowid();
        if !t.id.is_empty() {
            s.conn
                .execute(
                    "UPDATE tasks SET attempts=?2, status=?3, tier=?4, tokens=tokens+?5 WHERE id=?1",
                    params![t.id, attempts as i64, status, new_tier, tokens as i64],
                )
                .map_err(st)?;
            if pass {
                // The slice's last task: it stops being open.
                ktesio_guard::task_done(s, &t.slice)?;
            }
        }
        Ok(row)
    });
    drop(_publication);
    let stored = stored.map(|row| out.outcome = row);
    after_commit(&mut out, stored)?;
    if cfg.team.auto_share && !t.id.is_empty() {
        let _ = ktesio_guard::team::share(&repo.root, store);
    }
    if out.pass && !out.sha.is_empty() && !a.skip_sync {
        let synced = ktesio_index::sync(repo, cfg, store, false);
        after_commit(&mut out, synced.map(drop).map_err(Into::into))?;
    }
    out.ms = t0.elapsed().as_millis() as u64;
    Ok(out)
}

/// Run `f` in one `BEGIN IMMEDIATE` transaction: all of its writes land,
/// or none do (dropped uncommitted, it rolls back). The state helpers take
/// `&Store`, so it is opened on the shared connection.
fn in_one<T>(store: &Store, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
    use ktesio_store::rusqlite::{Transaction, TransactionBehavior};
    let tx = Transaction::new_unchecked(&store.conn, TransactionBehavior::Immediate).map_err(st)?;
    let v = f(store)?;
    tx.commit().map_err(st)?;
    Ok(v)
}

/// The assumptions task `t` used, as written once its work passed.
fn uses(store: &Store, t: &Task) -> Result<()> {
    for asm in &t.asms {
        store
            .conn
            .execute(
                "INSERT OR IGNORE INTO asm_uses(asm, task) VALUES(?1, ?2)",
                params![asm, t.id],
            )
            .map_err(st)?;
    }
    Ok(())
}

fn still_current(store: &Store, t: &Task) -> Result<()> {
    ktesio_guard::check_questions(store, t)?;
    let current = ktesio_guard::task(store, &t.id)?;
    if current.is_some_and(|mut now| {
        // Verification itself may have carried the intent to its new id.
        now.intent.clone_from(&t.intent);
        now == *t
    }) {
        return Ok(());
    }
    Err(Error::usage(format!(
        "{} changed while verifying: check its current plan and retry",
        t.id
    )))
}

/// The state of task `t`, whose commit `sha` landed without it: the
/// assumptions it used, done, and its slice settled. Its attempts stay as
/// they are; an outcome is added only when none for `sha` was kept, and
/// its row id returned.
fn heal(store: &Store, t: &Task, sha: &str) -> Result<Option<i64>> {
    still_current(store, t)?;
    uses(store, t)?;
    let kept: bool = store
        .conn
        .prepare_cached("SELECT 1 FROM outcomes WHERE task=?1 AND sha=?2")
        .map_err(st)?
        .exists(params![t.id, sha])
        .map_err(st)?;
    let row = if kept {
        None
    } else {
        let lang = ktesio_guard::task_lang(&t.files);
        store
            .conn
            .execute(
                "INSERT INTO outcomes(at, task, kind, tier, pass, first_try, tokens, estimated, ms, retries, slice, sha, planning, host, model, usd, note, lang)
                 VALUES(?1, ?2, ?3, ?4, 1, ?5, 0, 0, 0, ?6, ?7, ?8, 0, '', '', 0, '', ?9)",
                params![
                    now(),
                    t.id,
                    t.kind,
                    t.tier,
                    t.attempts == 0,
                    t.attempts as i64,
                    t.slice,
                    sha,
                    lang,
                ],
            )
            .map_err(st)?;
        Some(store.conn.last_insert_rowid())
    };
    store
        .conn
        .execute("UPDATE tasks SET status='done' WHERE id=?1", params![t.id])
        .map_err(st)?;
    ktesio_guard::task_done(store, &t.slice)?;
    Ok(row)
}

/// A step after the commit. Once the commit landed, its failure must not
/// replace the reply: the caller could not tell the task passed and was
/// committed. It goes in `index_error` instead. Before a commit it fails
/// verify as it always did.
fn after_commit(out: &mut VerifyOut, step: Result<()>) -> Result<()> {
    match step {
        Err(e) if !out.sha.is_empty() => {
            if !out.index_error.is_empty() {
                out.index_error.push_str("; ");
            }
            out.index_error.push_str(&e.to_string());
            Ok(())
        }
        r => r,
    }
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

    /// int-7j94kj#ac1: a git that fails before it read its stdin is reported
    /// with its own words. The input is more than a pipe holds, so the write
    /// always meets the closed end.
    #[test]
    fn a_git_that_fails_early_says_why() {
        let repo = Repo::new(std::env::temp_dir());
        let out = piped(&repo, &["--no-such-option"], &"x\n".repeat(1 << 20)).unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && err.contains("no-such-option"),
            "{err}"
        );
    }

    /// int-7j94kj#ac5: one `git status` names what `git diff HEAD` and
    /// `ls-files --others` did: the new path of a rename, names with
    /// spaces, untracked files on their own, and before the first commit
    /// everything staged.
    #[test]
    fn changes_come_from_one_status() {
        let d = std::env::temp_dir().join(format!("kt-changes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(d.join("src")).unwrap();
        let repo = Repo::new(d.clone());
        let g = |args: &[&str]| {
            let mut a = vec!["-c", "user.name=t", "-c", "user.email=t@t.t"];
            a.extend(args);
            assert!(git(&d, &a).is_ok(), "{args:?}");
        };
        let put = |p: &str, s: &str| std::fs::write(d.join(p), s).unwrap();
        g(&["init", "-q"]);
        // Local settings beat a contributor's global ignore file and
        // rename settings, so the asserts below hold on any machine.
        g(&["config", "status.renames", "true"]);
        std::fs::create_dir_all(d.join(".git/info")).unwrap();
        put(".git/info/exclude", "!.DS_Store\n");
        put("src/old.txt", "one\ntwo\nthree\n");
        put("src/keep.txt", "k\n");
        put("src/gone.txt", "g\n");
        g(&["add", "-A"]);
        let c = changes(&repo).unwrap();
        assert_eq!(
            c.files,
            ["src/gone.txt", "src/keep.txt", "src/old.txt"],
            "staged before the first commit"
        );
        assert!(c.untracked.is_empty());
        g(&["commit", "-qm", "start"]);
        assert!(changes(&repo).unwrap().files.is_empty());

        g(&["mv", "src/old.txt", "src/new name.txt"]);
        put("src/keep.txt", "k2\n");
        std::fs::remove_file(d.join("src/gone.txt")).unwrap();
        std::fs::create_dir_all(d.join("src/fresh")).unwrap();
        put("src/fresh/a b.txt", "x\n");
        put(".DS_Store", "junk");
        let c = changes(&repo).unwrap();
        assert_eq!(
            c.files,
            [
                "src/fresh/a b.txt",
                "src/gone.txt",
                "src/keep.txt",
                "src/new name.txt"
            ]
        );
        assert_eq!(c.untracked, [".DS_Store", "src/fresh/a b.txt"]);
    }

    /// int-7j94kj#ac6, int-t08761#ac16: the cache key comes from a raw diff: a repo's
    /// `diff.external` and textconv never run, the key still moves with
    /// each change, named in `files` or not, and staging does not move it.
    #[test]
    fn tree_key_runs_no_external_diff() {
        let d = std::env::temp_dir().join(format!("kt-tree-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let repo = Repo::new(d.clone());
        let g = |args: &[&str]| {
            let mut a = vec!["-c", "user.name=t", "-c", "user.email=t@t.t"];
            a.extend(args);
            assert!(git(&d, &a).is_ok(), "{args:?}");
        };
        let put = |p: &str, s: &str| std::fs::write(d.join(p), s).unwrap();
        g(&["init", "-q"]);
        for p in ["a.txt", "b.txt", "c.txt"] {
            put(p, "one\n");
        }
        g(&["add", "-A"]);
        g(&["commit", "-qm", "start"]);
        // Each tool, if run, leaves a mark in `ran` (git's sh adds the
        // tool's arguments after `"$@"`; `:` swallows them).
        let ran = d.join("ran");
        let tool = format!("printf x >> '{}'; :", ran.display());
        g(&["config", "diff.external", &tool]);
        g(&["config", "diff.t.textconv", &tool]);
        put(".gitattributes", "*.txt diff=t\n");
        g(&["add", ".gitattributes"]);
        g(&["commit", "-qm", "attrs"]);
        let files = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let head = || git(&d, &["rev-parse", "HEAD"]).ok();
        let key = |f: &[String]| {
            tree_key(&repo, head().as_deref(), f).expect("a readable tree has a key")
        };
        let k0 = key(&[]);
        for p in ["a.txt", "b.txt", "c.txt"] {
            put(p, "two\n");
        }
        let k1 = key(&files(&["a.txt", "b.txt", "c.txt"]));
        assert!(!ran.exists(), "an external diff or textconv ran");
        assert_ne!(k0, k1);
        // Not in `files`: the raw diff names it, so its content counts.
        let k2 = key(&[]);
        put("a.txt", "three\n");
        let k3 = key(&[]);
        assert_ne!(k2, k3);
        // Staging changes no content, so it keeps the key, and the checks
        // that passed before `git add` stay cached.
        g(&["add", "a.txt"]);
        assert_eq!(k3, key(&[]), "staging moves the key");
        std::fs::remove_file(d.join("b.txt")).unwrap();
        assert_ne!(k3, key(&[]), "a deletion moves the key");
        assert_eq!(key(&[]), key(&[]));
        assert!(!ran.exists(), "an external diff or textconv ran");

        // A changed submodule, moved to another commit or edited inside, can
        // change again unseen: no key, though a config hides the edit.
        let sub = d.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let gs = |args: &[&str]| {
            let mut a = vec!["-c", "user.name=t", "-c", "user.email=t@t.t"];
            a.extend(args);
            assert!(git(&sub, &a).is_ok(), "{args:?}");
        };
        gs(&["init", "-q"]);
        std::fs::write(sub.join("f"), "good\n").unwrap();
        gs(&["add", "f"]);
        gs(&["commit", "-qm", "s1"]);
        g(&["-c", "advice.addEmbeddedRepo=false", "add", "sub"]);
        g(&["commit", "-qm", "sub"]);
        key(&[]);
        let keyed = |f: &[&str]| tree_key(&repo, head().as_deref(), &files(f)).is_some();
        std::fs::write(sub.join("f"), "edited\n").unwrap();
        assert!(!keyed(&[]), "an edit in a submodule");
        g(&["config", "diff.ignoreSubmodules", "all"]);
        assert!(!keyed(&[]), "the same, hidden by a config");
        gs(&["commit", "-qam", "s2"]);
        assert!(!keyed(&[]), "a submodule at another commit");
        gs(&["checkout", "-q", "HEAD~1"]);
        assert!(keyed(&[]), "as committed, it has a key");
        // An untracked repo inside this one, as git status lists it.
        std::fs::rename(&sub, d.join("nest")).unwrap();
        std::fs::create_dir(&sub).unwrap();
        assert!(!keyed(&["nest/"]), "a nested repo");
    }

    /// int-t08761#ac2: a diff git can't give leaves no key, whatever the
    /// files git status named.
    #[test]
    fn tree_key_needs_the_diff() {
        let d = std::env::temp_dir().join(format!("kt-tree-nodiff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let repo = Repo::new(d.clone());
        std::fs::write(d.join("a.txt"), "one\n").unwrap();
        assert!(git(&d, &["init", "-q"]).is_ok());
        let files = ["a.txt".to_string()];
        assert!(tree_key(&repo, None, &files).is_some());
        // No commit for `git diff HEAD` to read.
        assert_eq!(tree_key(&repo, Some("gone"), &files), None);
    }

    /// int-7j94kj#ac6: a changed file the key can't read (no access, or a
    /// name that isn't UTF-8 and reads back lossy) leaves the tree without a
    /// key, so its checks run rather than pass from the cache.
    #[cfg(unix)]
    #[test]
    fn tree_key_skips_a_file_it_cannot_read() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("kt-tree-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let repo = Repo::new(d.clone());
        let g = |args: &[&str]| {
            let mut a = vec!["-c", "user.name=t", "-c", "user.email=t@t.t"];
            a.extend(args);
            assert!(git(&d, &a).is_ok(), "{args:?}");
        };
        let a = d.join("a.txt");
        // Linux takes any bytes in a name; macOS refuses this one.
        let odd = d.join(std::ffi::OsStr::from_bytes(b"caf\xe9.txt"));
        let odd_ok = std::fs::write(&odd, "one\n").is_ok();
        std::fs::write(&a, "one\n").unwrap();
        g(&["init", "-q"]);
        g(&["add", "-A"]);
        g(&["commit", "-qm", "start"]);
        std::fs::write(&a, "two\n").unwrap();
        let head = git(&d, &["rev-parse", "HEAD"]).ok();
        let key = || tree_key(&repo, head.as_deref(), &[]);
        assert!(key().is_some());
        if odd_ok {
            std::fs::write(&odd, "two\n").unwrap();
            assert_eq!(key(), None, "a lossy name was keyed");
            std::fs::remove_file(&odd).unwrap();
            assert!(key().is_some(), "a deletion needs no read");
            // Untracked, only git status names it.
            let new = d.join(std::ffi::OsStr::from_bytes(b"n\xe9w.txt"));
            std::fs::write(&new, "one\n").unwrap();
            let listed = changes(&repo).unwrap().files;
            let k = tree_key(&repo, head.as_deref(), &listed);
            assert_eq!(k, None, "an untracked lossy name was keyed");
            std::fs::remove_file(&new).unwrap();
        }
        std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads any file: nothing to show there.
        if std::fs::read(&a).is_err() {
            assert_eq!(key(), None, "an unreadable file was keyed");
        }
        std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(key().is_some());
    }

    /// int-7j94kj#ac1: the lock a git error names, in English and in
    /// locales that quote it otherwise, so a held lock is waited out in
    /// any language.
    #[test]
    fn the_held_lock_is_named_in_any_locale() {
        let en = "fatal: Unable to create '/r/.git/index.lock': File exists.";
        assert_eq!(lock_named(en), Some("/r/.git/index.lock"));
        let de = "fatal: Konnte '/r/.git/index.lock' nicht erstellen: Die Datei existiert bereits.";
        assert_eq!(lock_named(de), Some("/r/.git/index.lock"));
        let fr = "fatal : Impossible de créer « /r/.git/index.lock » : Le fichier existe.";
        assert_eq!(lock_named(fr), Some("/r/.git/index.lock"));
        let ja = "fatal: \u{201c}/r/my repo/.git/index.lock\u{201d} を作成できません";
        assert_eq!(lock_named(ja), Some("/r/my repo/.git/index.lock"));
        assert_eq!(lock_named("fatal: not a git repository"), None);
    }

    /// int-j8j0f3#ac1, int-j8j0f3#ac3: what names a new file as a path or
    /// module, and the near misses.
    #[test]
    fn a_new_file_is_named_as_a_path_or_module() {
        assert_eq!(name_of("src/test-body-settle.ts"), Some("test-body-settle"));
        assert_eq!(name_of("src/rowset/index.ts"), Some("rowset"));
        assert_eq!(name_of("pkg/rows/__init__.py"), Some("rows"));
        assert_eq!(name_of("src/settle/mod.rs"), Some("settle"));
        assert_eq!(name_of("src/ab.ts"), None);
        assert_eq!(name_of("index.ts"), None);
        let n = "test-body-settle";
        assert!(names_file("import x from './test-body-settle';", n));
        assert!(names_file(
            "import x from \"../test/test-body-settle.js\";",
            n
        ));
        assert!(names_file("mod settle;", "settle"));
        assert!(names_file("use crate::settle::x;", "settle"));
        assert!(names_file("from rows import x", "rows"));
        assert!(names_file("#include \"rows.h\"", "rows"));
        assert!(!names_file("the plan is to settle", "plan"));
        assert!(!names_file("unsettled", "settle"));
        assert!(!names_file("'./settle_all'", "settle"));
        assert!(!names_file("'./settle-old'", "settle"));
        assert!(!names_file("anything", ""));
        assert!(cites("// int-abc123#ac1\n", "int-abc123#ac1"));
        assert!(cites("// int-abc123#ac1b\n", "int-abc123#ac1"));
        assert!(!cites("// int-abc123#ac12\n", "int-abc123#ac1"));
        assert!(unscanned("docs/plan.md"));
        assert!(unscanned("web/dist/app.js"));
        assert!(!unscanned("src/build.rs"));
        assert!(!unscanned("src/out.ts"));
        assert_eq!(c_quote("a \"b\"\\c\td"), "a \\\"b\\\"\\\\c\\td");
    }

    /// int-7j94kj#ac7: one grep's lines settle every check: `#ac10` alone
    /// leaves ac1 uncited, and a check cited under the id the intent had
    /// before a status move counts.
    #[test]
    fn uncited_reads_every_check_from_one_grep() {
        let needles = |acs: &[&str]| -> Vec<Vec<String>> {
            acs.iter()
                .map(|ac| vec![format!("int-new000#{ac}"), format!("int-old000#{ac}")])
                .collect()
        };
        let n = needles(&["ac1", "ac10", "ac2"]);
        let missing =
            |text: &str, needles: &[Vec<String>]| uncited(text, needles, &BTreeSet::new()).0;
        assert_eq!(
            missing("test.rs\0/// int-new000#ac10: rows load\n", &n),
            ["int-new000#ac1", "int-new000#ac2"]
        );
        let text = "test.rs\0/// int-new000#ac10\ntest.rs\0// int-old000#ac2, int-new000#ac1.\n";
        assert!(missing(text, &n).is_empty());
        assert_eq!(missing("", &needles(&["ac3"])), ["int-new000#ac3"]);
    }

    fn subject_cut(s: &str) -> String {
        subject_cut_to(s, SUBJECT).into_owned()
    }

    /// int-kdeerq#ac1: the trailer-block rule agrees with git's own parser.
    #[test]
    fn trailer_blocks_as_git_reads_them() {
        let cases = [
            ("Fix a\n\nCo-Authored-By: C <c@x>", true),
            ("Fix a\n\nWhy.\n\nCo-Authored-By: C\n <c@x>", true),
            ("Fix a\n\nCloses #1\nSigned-off-by: T <t@x>", true),
            (
                "Fix a\n\nCloses #1\nFixes #2\nResolves #3\nCloses #4\nSigned-off-by: T <t@x>",
                false,
            ),
            ("Fix a\n\nWhy.\n  \n(cherry picked from commit 0a)", true),
            ("Fix a\n\nKey:value\nOther-Key :value", true),
            ("Fix a\r\n\r\nCo-Authored-By: C <c@x>", true),
            ("Fix a\n\nCo-Authored-By: C <c@x>\n# a comment", true),
            (
                "Fix a\n\nNote: the line moved\nand the test with it.",
                false,
            ),
            ("Fix a\n\nCo Authored: C", false),
            ("Fix: a\nKey: value", false),
            ("Fix: a", false),
            ("Fix a\n\n: no token", false),
            ("Fix a\n\n folded with nothing above", false),
            (
                "Fix a\n\nCloses #1\nFixes #2\nResolves #3\nSigned-off-by: T <t@x>",
                true,
            ),
            ("Fix a\n\nKey: v\n# note\nKey2: v", true),
            ("Fix a\n\nWhy it moved\n# note\nKey: v", false),
            ("Fix a\n\nWhy it moved\n folded\nKey: v", false),
            ("Fix a\n\nReviewed-by:\nKey: v", true),
            ("Fix a\n\nhttps://x.y/z", false),
            ("Fix a\n\nCo-Authored-By: C\nhttps://x.y/z", false),
            ("Fix a\n\nKey:/x\nOther: //x", true),
            ("Fix a\n\nSee https://x.y/z", false),
            ("Fix a\n\nKey: v\n\x0c\nKey2: v", false),
            (
                "Fix a\n\nWhy.\n\nCo-Authored-By: C <c@x>\nRefs ABC-1",
                false,
            ),
        ];
        for (m, want) in cases {
            assert_eq!(Trackers::ends_in_trailers(m), want, "{m:?}");
            // Older git reads a URL as a trailer: compare the rest only.
            if m.contains("://") {
                continue;
            }
            // git joins a trailer it adds to the block it found, or opens
            // a paragraph of its own.
            let git = std::process::Command::new("git")
                .args([
                    "interpret-trailers",
                    "--no-divider",
                    "--trailer",
                    "X-Probe: 1",
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .and_then(|mut c| {
                    use std::io::Write;
                    c.stdin.take().unwrap().write_all(m.as_bytes())?;
                    c.wait_with_output()
                });
            if let Some(o) = git.ok().filter(|o| o.status.success()) {
                let joined = !String::from_utf8_lossy(&o.stdout).contains("\n\nX-Probe");
                assert_eq!(joined, want, "git differs on {m:?}");
            }
        }
    }

    /// int-p040h9#ac1: with no trailers, a goal paragraph that reads like
    /// one stays out of the caller's message; real trailers still join it.
    #[test]
    fn a_callers_message_takes_only_real_trailers() {
        let goal = "Add x\n\nKtesio-Intent: int-zzzzzz (see notes)\n\n".to_string();
        assert_eq!(with_message("Custom", goal), "Custom\n");
        let real = "Add x\n\nKtesio-Intent: int-zzzzzz\nKtesio-Warn: ctl-aaaaaa\n";
        assert_eq!(
            with_message("Custom", real.to_string()),
            "Custom\n\nKtesio-Intent: int-zzzzzz\nKtesio-Warn: ctl-aaaaaa\n"
        );
    }

    #[test]
    fn lens_choice() {
        let r = lenses(&["src/App.tsx".into()], &BTreeSet::new(), &BTreeSet::new());
        assert!(r.lenses.contains(&"ux") && r.lenses.contains(&"copy"));
        assert_eq!(r.when, "slice");
        let tags: BTreeSet<String> = ["money".to_string()].into();
        let r = lenses(&["src/pay.rs".into()], &tags, &BTreeSet::new());
        assert!(r.lenses.contains(&"security"));
        assert_eq!(r.when, "task");
        let r = lenses(&["Cargo.toml".into()], &BTreeSet::new(), &BTreeSet::new());
        assert!(r.lenses.contains(&"security"));
        // int-5fdy3m#ac2: every lens, in order, is one `status` reads back
        // from a branch's commits.
        let all: BTreeSet<String> = ["security".into(), "hot".into()].into();
        let r = lenses(&["src/App.tsx".into()], &all, &BTreeSet::new());
        assert_eq!(r.lenses, ktesio_model::LENSES);
    }

    /// int-3naq4k#ac3
    #[test]
    fn subjects_cut_at_words() {
        let s = "Add the release notes generator that reads every merged pull request title";
        assert_eq!(
            subject_cut(s),
            "Add the release notes generator that reads every merged pull request"
        );
        assert_eq!(subject_cut("short"), "short");
    }

    /// int-5y8as8#ac1
    #[test]
    fn subjects_end_on_a_whole_phrase() {
        // A clause that does not fit ends before the phrase that was cut.
        assert_eq!(
            subject_cut(
                "Rename the Ktesio Build skills and agents from kb-* to ktb-* for ktb 0.0.4: ktb init's new files, AGENTS.md, the kit guide and ADR 0009 (dec-n879am)"
            ),
            "Rename the Ktesio Build skills and agents from kb-* to ktb-*"
        );
        // A clause that fits is the subject.
        assert_eq!(
            subject_cut(
                "add a test citing int-2wrfgc#ac3: the packaged ktb-build skill names the merge steps"
            ),
            "add a test citing int-2wrfgc#ac3"
        );
        assert_eq!(
            subject_cut(
                "Restore the kit's design documents from the archive (22 files under docs/kit and docs/design)"
            ),
            "Restore the kit's design documents from the archive"
        );
        assert_eq!(
            subject_cut(
                "Add --message to verify; update the README, the docs site and the help text for it"
            ),
            "Add --message to verify"
        );
        // A break too early to be the subject is passed over, and no word
        // that only leads on is left at the end.
        assert_eq!(
            subject_cut(
                "Fix plan: a re-plan of an open slice keeps the ids of its tasks and the state of each one"
            ),
            "Fix plan: a re-plan of an open slice keeps the ids of its tasks"
        );
        assert_eq!(
            subject_cut(
                "Make the importer keep every acceptance check and retire specs with a superseded status"
            ),
            "Make the importer keep every acceptance check and retire specs"
        );
        // Not `e.g.`, and one long word is cut as it is.
        assert_eq!(
            subject_cut(
                "Document the flags of the run command in the README, e.g. the dry run and the host flag"
            ),
            "Document the flags of the run command in the README, e.g. the dry run"
        );
        let word = "x".repeat(90);
        assert_eq!(subject_cut(&word).len(), 72);
        // Never inside a character.
        let wide = "Écrire les règles de césure des sujets de commit pour qu'ils restent lisibles à l'écran";
        assert!(subject_cut(wide).len() <= 72 && wide.starts_with(&subject_cut(wide)));
    }

    /// int-jvm7xw#ac1: a cut ends before a code span, bracket or quote it
    /// would leave open, or drops the mark when that leaves too little.
    #[test]
    fn subjects_close_what_they_open() {
        assert_eq!(
            subject_cut(
                "In ktesio.toml's [verify] section add `commands = [\"mise run type-check\", \"mise run lint\"]` so verify runs the lanes"
            ),
            "In ktesio.toml's [verify] section add"
        );
        assert_eq!(
            subject_cut(
                "Rename the setting that holds the lanes (it was called commands, then lanes, then steps in the docs)"
            ),
            "Rename the setting that holds the lanes"
        );
        assert_eq!(
            subject_cut(
                "Say \"verify holds the commit when a tracked change it would leave out was in the tree\" in the docs"
            ),
            "Say verify holds the commit when a tracked change it would leave out"
        );
        // A span or bracket closed within the cut stays.
        assert_eq!(
            subject_cut(
                "Teach `ktb check` (and the digest) to name forked supersedes chains with every live head and its links"
            ),
            "Teach `ktb check` (and the digest) to name forked supersedes chains"
        );
        assert_eq!(unclosed("a `b` (c) [d] \"e\""), None);
        assert_eq!(unclosed("a `b ( c"), Some(2));
        assert_eq!(unclosed("1) a (b"), Some(5));
        // A quote that opens inside a bracket that closes after it: the
        // second cut leaves neither open.
        assert_eq!(
            subject_cut(
                "Teach the importer about (say \"done) and closed lines in the ledger, which keeps them under each entry\""
            ),
            "Teach the importer about"
        );
    }

    /// int-5y8as8#ac3
    /// int-6215cs#ac14: many scoped lanes make no long flag.
    #[test]
    fn left_out_commands_are_named_briefly() {
        assert_eq!(briefly(&["echo web", "echo api"]), "`echo web`, `echo api`");
        let long: Vec<String> = (0..40)
            .map(|i| format!("npm --workspace app-{i} {}", "é".repeat(150)))
            .collect();
        let long: Vec<&str> = long.iter().map(String::as_str).collect();
        let s = briefly(&long);
        assert!(s.starts_with("`npm --workspace app-0 é"), "{s}");
        assert!(s.ends_with("é…` (+35 more)"), "{s}");
        assert!(s.chars().count() < 400, "{s}");
    }

    #[test]
    fn changed_files_are_named_briefly() {
        let f = |v: &[&str]| what_changed(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(f(&["docs/adr/0009-kit.md"]), "0009-kit.md");
        assert_eq!(f(&["src/a.rs", "src/b.rs"]), "a.rs and b.rs");
        // int-jvm7xw#ac3: one name of many says little of the rest.
        assert_eq!(f(&["src/a.rs", "src/b.rs", "c.rs"]), "");
        // A record goes with the fix it explains; it is not what was fixed.
        assert_eq!(f(&[".ktesio/decisions/dec-aaaaaa.md", "src/a.rs"]), "a.rs");
        assert_eq!(f(&[".ktesio/decisions/dec-aaaaaa.md"]), "dec-aaaaaa.md");
    }
}
