//! Moves: a status's `on = { <event> = "<status>" }` moves an intent out
//! of it when a ktb command sees that event happen. Each move is a
//! restatement like `--state`, marked as ktb's work: tag `moved-by-ktb`
//! and a last body line `Moved: from -> to on event (ref)`.
//!
//! Edge-triggered: an event fires when its condition turns true between two
//! views a command compares (before and after a commit, the last commit
//! `sync` saw and HEAD, the records before and after a `--state`), or when
//! a command does it (`plan` opens a slice, a slice closes, a task stops).
//! A condition already true when the intent entered its status moves
//! nothing, and the new status's own moves wait for a later event.
//!
//! One writer at a time: moves are written under an OS lock on a file in
//! `.ktesio/cache` (see [`crate::lock`]), and a move whose intent record is no longer live when
//! the lock is held (another writer moved or restated it) is dropped, so
//! two writers in one work tree never fork an intent's chain.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::error::{Error, Result};
use crate::git;
use crate::lock::{FileLock, lock_file, lock_holder};
use crate::progress::{Facts, View, try_facts};
use crate::record::{Kind, Record, Repo, valid_id};
use crate::status::{EVENTS, Status, Statuses};

/// The tag of a record a move wrote.
pub const MOVED_BY_KTB: &str = "moved-by-ktb";

/// Where `sync` remembers the last HEAD it moved intents for (first line),
/// then the moves it wrote that are not committed yet, and those still to
/// write ([`keep`]), one per line.
const MARK: &str = ".ktesio/cache/moved";
/// Held while moves are written: one writer at a time in a work tree.
const LOCK: &str = ".ktesio/cache/moves.lock";
const LOCK_WAIT: Duration = Duration::from_secs(30);
/// At most this many commits `sync` reads facts at, for intents that entered
/// their status inside its window; past it, such an intent sees no event.
const MAX_REVS: usize = 8;

/// One move written.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Move {
    /// The intent record moved, and the record that moved it.
    pub from_id: String,
    pub id: String,
    pub from: String,
    pub to: String,
    pub event: String,
    /// The short commit the event came from, or the slice for `plan`;
    /// empty when not known (a task commit about to be made).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub commit: String,
    /// The record file written.
    pub path: String,
}

/// What a writer of moves did.
#[derive(Debug, Default)]
pub struct Written {
    pub moved: Vec<Move>,
    /// Moves due on intents that hold what a newer `ktb` wrote: not made
    /// here, for [`keep`].
    pub kept: Vec<Pending>,
}

/// A `Moved:` line ktb writes at the end of a body.
pub fn moved_line(line: &str) -> Option<(&str, &str, &str, &str)> {
    let rest = line.trim_end().strip_prefix("Moved: ")?;
    let (from, rest) = rest.split_once(" -> ")?;
    let (to, rest) = rest.split_once(" on ")?;
    let (event, at) = match rest.split_once(" (") {
        Some((e, a)) => (e, a.strip_suffix(')')?),
        None => (rest, ""),
    };
    let word = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    (word(from) && word(to) && EVENTS.contains(&event)).then_some((from, to, event, at))
}

fn marked(tags: &[String]) -> bool {
    tags.iter().any(|t| t == MOVED_BY_KTB)
}

/// `body` without the `Moved:` line a move wrote: its last non-blank line,
/// and only when `tags` carry [`MOVED_BY_KTB`]. A `Moved:` line elsewhere,
/// or in a record a person wrote, is the record's own text.
pub fn strip_moved(body: &str, tags: &[String]) -> String {
    if !marked(tags) {
        return body.to_string();
    }
    let pieces: Vec<&str> = body.split_inclusive('\n').collect();
    let Some(last) = pieces.iter().rposition(|p| !p.trim().is_empty()) else {
        return body.to_string();
    };
    if moved_line(pieces[last].trim_end_matches(['\n', '\r'])).is_none() {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    for (i, p) in pieces.iter().enumerate() {
        if i != last {
            out.push_str(p);
        }
    }
    out
}

/// Whether two intent records say the same but for their status: their
/// status lines, and the `Moved:` line of one a move wrote.
pub fn same_intent(a: &Record, b: &Record) -> bool {
    crate::record::same_but_status(
        &strip_moved(&a.body, &a.meta.tags),
        &strip_moved(&b.body, &b.meta.tags),
    )
}

/// The move a record says it is: (from, event, ref), when it carries the
/// mark, its last non-blank line is a `Moved:` line, and it is tagged with
/// the status that line moved to.
pub fn moved_of(r: &Record) -> Option<(String, String, String)> {
    if !marked(&r.meta.tags) {
        return None;
    }
    let last = r.body.lines().rev().find(|l| !l.trim().is_empty())?;
    let (from, to, event, at) = moved_line(last)?;
    r.meta
        .tags
        .iter()
        .any(|t| t.strip_prefix("status-") == Some(to))
        .then(|| (from.to_string(), event.to_string(), at.to_string()))
}

/// Whether any status has a move: none, and ktb never writes one.
pub fn any(statuses: &Statuses) -> bool {
    statuses.list.iter().any(|s| !s.on.is_empty())
}

/// The status of `tags` whose moves count: the first defined one with any.
fn moving<'s>(statuses: &'s Statuses, tags: &'s [String]) -> Option<&'s Status> {
    statuses.of_tags(tags).find(|s| !s.on.is_empty())
}

fn fired(e: &str, b: &Facts, a: &Facts) -> bool {
    match e {
        "committed" => !b.committed && a.committed,
        "checks-cited" => !b.cited && a.cited,
        "built" => !b.built && a.built,
        "deps-done" => !b.deps_done && a.deps_done,
        _ => false,
    }
}

/// What one command saw: facts before and after, per live intent, and the
/// events it did itself, per live intent.
#[derive(Default)]
pub struct Seen<'a> {
    pub before: HashMap<String, Facts>,
    pub after: HashMap<String, Facts>,
    /// Facts before, for intents that entered their status later than the
    /// shared `before` (sync reads them at that commit).
    pub own_before: HashMap<String, Facts>,
    pub local: Vec<(String, &'a str)>,
    /// Only these events count (record --state: `deps-done`).
    pub only: Option<&'a [&'a str]>,
    /// Intents left alone (for sync: they entered their status after HEAD).
    pub skip: HashSet<String>,
    /// The facts could not be read: an event they tell may have happened, so
    /// one a status lists after it moves nothing.
    pub unread: bool,
}

/// The events read from [`Facts`]; a command does the others itself.
const READ: [&str; 4] = ["committed", "checks-cited", "built", "deps-done"];

/// One move due: the live intent `rec`, in status `from`, goes to `to`
/// because `event` happened.
#[derive(Clone, Debug)]
pub struct Due<'r> {
    pub rec: &'r Record,
    pub from: String,
    pub to: String,
    pub event: String,
}

/// The moves due: for each live intent whose status lists a fired event,
/// the first such event in the status's `on` table order. One per intent,
/// so moves never chain. Of two live records that supersede the same one
/// (a fork, as two clones can write), only the head [`crate::heads`]
/// follows is moved.
pub fn due<'r>(statuses: &Statuses, records: &'r [Record], seen: &Seen) -> Vec<Due<'r>> {
    let gone: HashSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let heads = crate::record::heads(records);
    let mut out = Vec::new();
    for r in records
        .iter()
        .filter(|r| r.meta.kind == Kind::Intent && !gone.contains(r.meta.id.as_str()))
    {
        let id = r.meta.id.as_str();
        if seen.skip.contains(id) {
            continue;
        }
        if r.meta
            .supersedes
            .iter()
            .any(|s| heads.get(s).is_some_and(|h| h != id))
        {
            continue;
        }
        let Some(s) = moving(statuses, &r.meta.tags) else {
            continue;
        };
        let none = Facts::default();
        let b = seen
            .own_before
            .get(id)
            .or_else(|| seen.before.get(id))
            .unwrap_or(&none);
        let a = seen.after.get(id).unwrap_or(&none);
        let hit = s.on.iter().find(|(e, to)| {
            *to != s.name
                && EVENTS.contains(&e.as_str())
                && seen.only.is_none_or(|o| o.contains(&e.as_str()))
                && (fired(e, b, a)
                    || (seen.unread && READ.contains(&e.as_str()))
                    || seen.local.iter().any(|(i, l)| i == id && l == e))
        });
        if let Some((e, to)) = hit.filter(|(e, _)| !seen.unread || !READ.contains(&e.as_str())) {
            out.push(Due {
                rec: r,
                from: s.name.clone(),
                to: to.clone(),
                event: e.clone(),
            });
        }
    }
    out
}

/// The move-writing lock: an OS lock on [`LOCK`], held until dropped and
/// let go by the OS when its ktb dies, so it is never stale.
struct Lock {
    _held: FileLock,
}

impl Lock {
    fn take(root: &Path) -> Result<Lock> {
        Lock::take_within(root, LOCK_WAIT)
    }

    /// Wait up to `wait` for another writer to finish.
    fn take_within(root: &Path, wait: Duration) -> Result<Lock> {
        let p = root.join(LOCK);
        match lock_file(&p, wait) {
            Ok(Some(l)) => Ok(Lock { _held: l }),
            Ok(None) => {
                let who = lock_holder(&p).map_or(String::new(), |pid| format!(" (pid {pid})"));
                Err(Error::env(format!(
                    "{LOCK}: another ktb{who} is still writing status moves after {}s; try again when it is done",
                    wait.as_secs()
                )))
            }
            Err(e) => Err(Error::env(format!("{LOCK}: {e}"))),
        }
    }
}

/// The move lock, held by a caller that reads records and supersedes one
/// of them itself (`record --state`): no move is written meanwhile, so the
/// intent it read as live stays live until it writes. Write moves while
/// holding it with [`write_held`]; [`write`] would wait for it.
pub struct MovesLock {
    _held: Lock,
}

impl MovesLock {
    /// Wait up to 30 s for another writer to finish.
    pub fn take(root: &Path) -> Result<MovesLock> {
        Lock::take(root).map(|l| MovesLock { _held: l })
    }

    /// Wait up to `wait` for another writer to finish.
    pub fn take_within(root: &Path, wait: Duration) -> Result<MovesLock> {
        Lock::take_within(root, wait).map(|l| MovesLock { _held: l })
    }
}

/// [`write`] for a caller that holds the lock.
pub fn write_held(repo: &Repo, _held: &MovesLock, due: &[Due], commit: &str) -> Result<Written> {
    let mut out = Written::default();
    write_locked(repo, due, commit, &mut out)?;
    Ok(out)
}

/// Write each move as a restatement of its intent: the status tag, the
/// body's status lines, the mark and the `Moved:` line. `commit` names the
/// commit or slice the event came from, when known.
pub fn write(repo: &Repo, due: &[Due], commit: &str) -> Result<Written> {
    let mut out = Written::default();
    write_into(repo, due, commit, &mut out)?;
    Ok(out)
}

/// [`write`], pushing each move to `out` as it is written, so a caller
/// can undo the ones already on disk when a later one fails.
///
/// Under the lock, the records are read again: a move whose intent record
/// is no longer live, or no longer in the status it moves from, is
/// dropped. Another writer got there first (a `sync` and a `verify
/// --commit`, two `sync`s), or this move was written once already.
pub fn write_into(repo: &Repo, due: &[Due], commit: &str, out: &mut Written) -> Result<()> {
    if due.is_empty() {
        return Ok(());
    }
    let _lock = Lock::take(&repo.root)?;
    write_locked(repo, due, commit, out)
}

/// [`write_into`] for a caller that holds the lock.
fn write_locked(repo: &Repo, due: &[Due], commit: &str, out: &mut Written) -> Result<()> {
    if due.is_empty() {
        return Ok(());
    }
    let (now, _) = repo.load(&Kind::ALL)?;
    let mut gone: HashSet<String> = now
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().cloned())
        .collect();
    for d in due {
        let id = &d.rec.meta.id;
        let from_tag = format!("status-{}", d.from);
        let Some(r) = now.iter().find(|r| &r.meta.id == id) else {
            continue;
        };
        if gone.contains(id) || !r.meta.tags.contains(&from_tag) {
            continue;
        }
        // Restating it here would lose what a newer ktb wrote in it: one
        // such intent must not stop the commit or the other moves.
        if !r.newer.is_empty() {
            out.kept.push(Pending {
                id: UNWRITTEN.into(),
                from_id: id.clone(),
                from: d.from.clone(),
                to: d.to.clone(),
                event: d.event.clone(),
                commit: commit.to_string(),
            });
            continue;
        }
        let mut tags: Vec<String> = r
            .meta
            .tags
            .iter()
            .filter(|t| !t.starts_with("status-") && *t != MOVED_BY_KTB && *t != "state-by-hand")
            .cloned()
            .collect();
        tags.push(format!("status-{}", d.to));
        tags.push(MOVED_BY_KTB.to_string());
        let (mut body, _) = crate::record::set_status(&strip_moved(&r.body, &r.meta.tags), &d.to);
        if !body.ends_with('\n') {
            body.push('\n');
        }
        let said = if commit.is_empty() {
            String::new()
        } else {
            format!(" ({commit})")
        };
        body.push_str(&format!(
            "Moved: {} -> {} on {}{said}\n",
            d.from, d.to, d.event
        ));
        let w = crate::ops::record(
            repo,
            crate::ops::RecordArgs {
                kind: Kind::Intent,
                title: r.meta.title.clone(),
                body,
                links: r.meta.links.clone(),
                supersedes: vec![id.clone()],
                paths: r.meta.paths.clone(),
                tags,
                subject: r.meta.subject.clone(),
                source: r.meta.source.clone(),
                tracker: Some(r.meta.tracker.clone()),
                copied: true,
                ..Default::default()
            },
        )?;
        gone.insert(id.clone());
        out.moved.push(Move {
            from_id: id.clone(),
            id: w.id,
            from: d.from.clone(),
            to: d.to.clone(),
            event: d.event.clone(),
            commit: commit.to_string(),
            path: w.path,
        });
    }
    Ok(())
}

/// A full commit id: 40 hex digits (64 in a SHA-256 repo).
fn is_sha(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The id in a [`Pending`] of a move no record was written for.
const UNWRITTEN: &str = "-";

/// A move `sync` wrote that was not committed when it last ran, or one
/// still to write.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    id: String,
    from_id: String,
    from: String,
    to: String,
    event: String,
    commit: String,
}

impl From<&Move> for Pending {
    fn from(m: &Move) -> Self {
        Pending {
            id: m.id.clone(),
            from_id: m.from_id.clone(),
            from: m.from.clone(),
            to: m.to.clone(),
            event: m.event.clone(),
            commit: m.commit.clone(),
        }
    }
}

/// Says which moves in `pending` were not made and how they will be.
fn kept_note(pending: &[Pending]) -> Option<String> {
    let names: Vec<String> = pending
        .iter()
        .filter(|p| p.id == UNWRITTEN)
        .map(|p| format!("{} ({} -> {})", p.from_id, p.from, p.to))
        .collect();
    (!names.is_empty()).then(|| {
        format!(
            "not moved, as a newer ktb wrote what this one does not know in them: {}. Run `ktb update`: its next `ktb sync` moves them",
            names.join(", ")
        )
    })
}

/// Note the moves in `kept` in `sync`'s mark: every later `sync` names them
/// until a ktb that knows the whole record makes them, or the intent leaves
/// that status. Returns what to say of them, `None` without any. `held` is
/// the lock of a caller that has it.
pub fn keep(repo: &Repo, kept: &[Pending], held: Option<&MovesLock>) -> Option<String> {
    let note = kept_note(kept)?;
    let save = || -> Result<()> {
        let _lock = match held {
            Some(_) => None,
            None => Some(Lock::take(&repo.root)?),
        };
        let mut mark = Mark::read(&repo.root);
        for p in kept {
            mark.keep(p.clone());
        }
        mark.save(&repo.root).map_err(|e| Error::env(e.to_string()))
    };
    Some(match save() {
        Ok(()) => note,
        Err(e) => format!("{note}. Not kept for that sync ({e})"),
    })
}

/// The `sync` mark: the last HEAD it moved for, and its pending moves.
#[derive(Debug, Default, PartialEq)]
struct Mark {
    rev: String,
    pending: Vec<Pending>,
}

impl Mark {
    /// The mark as text; a first line that is no full commit id reads as
    /// none (a first run), and a malformed pending line is skipped.
    fn parse(text: &str) -> Mark {
        let mut lines = text.lines();
        let rev = lines
            .next()
            .map(str::trim)
            .filter(|s| is_sha(s))
            .unwrap_or_default()
            .to_string();
        let word = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        let pending = lines
            .filter_map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
                [id, from_id, from, to, event, commit]
                    if (valid_id(id) || id == UNWRITTEN)
                        && valid_id(from_id)
                        && word(from)
                        && word(to)
                        && EVENTS.contains(&event)
                        && word(commit) =>
                {
                    Some(Pending {
                        id: id.into(),
                        from_id: from_id.into(),
                        from: from.into(),
                        to: to.into(),
                        event: event.into(),
                        commit: if commit == "-" { "" } else { commit }.into(),
                    })
                }
                _ => None,
            })
            .collect();
        Mark { rev, pending }
    }

    fn render(&self) -> String {
        let mut s = format!("{}\n", self.rev);
        for p in &self.pending {
            let c = if p.commit.is_empty() { "-" } else { &p.commit };
            s.push_str(&format!(
                "{} {} {} {} {} {c}\n",
                p.id, p.from_id, p.from, p.to, p.event
            ));
        }
        s
    }

    /// Add a move still to write, one per intent: moves never chain.
    fn keep(&mut self, p: Pending) {
        let same = |o: &Pending| o.id == UNWRITTEN && o.from_id == p.from_id;
        if !self.pending.iter().any(same) {
            self.pending.push(p);
        }
    }

    /// A mark behind a link reads as none: see [`Mark::linked`].
    fn read(root: &Path) -> Mark {
        if Mark::linked(root).is_some() {
            return Mark::default();
        }
        Mark::parse(&fs::read_to_string(root.join(MARK)).unwrap_or_default())
    }

    /// The first of `.ktesio`, `.ktesio/cache` and the mark that is a
    /// symlink. The mark is ktb's own state, and a cloned repo could commit
    /// it as a link to a file outside the repo, which a save would replace.
    fn linked(root: &Path) -> Option<PathBuf> {
        let mut p = root.to_path_buf();
        for part in Path::new(MARK).components() {
            p.push(part);
            if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
                return Some(p);
            }
        }
        None
    }

    /// Through a temp file and a rename, so a full disk or a read-only
    /// folder leaves the old mark whole: a truncated one would read as a
    /// first run and skip the window. A failed save costs a re-read: the
    /// next `sync` reads the window again, and the re-check under the lock
    /// keeps it from moving twice. A link on the way is refused, not
    /// followed.
    fn save(&self, root: &Path) -> std::io::Result<()> {
        if let Some(l) = Mark::linked(root) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("{}: a symlink, not written", l.display()),
            ));
        }
        let p = root.join(MARK);
        if let Some(d) = p.parent() {
            fs::create_dir_all(d)
                .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", d.display())))?;
        }
        crate::record::write_atomic(&p, self.render().as_bytes())
    }
}

/// What `sync` moved, and what it could not do.
#[derive(Debug, Default)]
pub struct Synced {
    pub moved: Vec<Move>,
    pub warning: Option<String>,
}

/// Where an intent's status began, for `sync`'s window.
#[derive(Debug, PartialEq)]
enum Entry {
    /// At or before the window's base: the shared facts before.
    Base,
    /// At a commit inside the window: facts there.
    At(String),
    /// After HEAD (an uncommitted change of status): nothing in the window
    /// can move it.
    Skip,
}

/// Intents grouped by the commit they entered their status at, in first
/// seen order, for at most `cap` commits; the intents past it, apart.
fn cap_revs(
    entries: Vec<(String, String)>,
    cap: usize,
) -> (Vec<(String, Vec<String>)>, Vec<String>) {
    let mut revs: Vec<(String, Vec<String>)> = Vec::new();
    let mut over = Vec::new();
    for (id, rev) in entries {
        if let Some((_, ids)) = revs.iter_mut().find(|(r, _)| *r == rev) {
            ids.push(id);
        } else if revs.len() < cap {
            revs.push((rev, vec![id]));
        } else {
            over.push(id);
        }
    }
    (revs, over)
}

fn names(statuses: &Statuses, tags: &[String]) -> Vec<String> {
    statuses.of_tags(tags).map(|s| s.name.clone()).collect()
}

/// What `sync` knows of the tree for its window.
struct Tree<'a> {
    root: &'a Path,
    statuses: &'a Statuses,
    records: &'a [Record],
    tracked: HashSet<String>,
    changed: HashSet<String>,
    /// Record path -> the latest commit in the window that added it.
    entered: HashMap<String, String>,
    /// Moves `sync` wrote earlier: they entered their status at its mark.
    pending: HashSet<String>,
}

impl Tree<'_> {
    /// Where the live intent `r` entered its status. A record not in HEAD
    /// as it is (edited, or a restatement not committed) is read against
    /// the record of its chain HEAD holds: the same status there, and it
    /// entered where that one did; another, and it entered after HEAD.
    fn entry(&self, r: &Record) -> Entry {
        let want = names(self.statuses, &r.meta.tags);
        let mut cur = r;
        for _ in 0..16 {
            if self.pending.contains(&cur.meta.id) {
                return if names(self.statuses, &cur.meta.tags) == want {
                    Entry::Base
                } else {
                    Entry::Skip
                };
            }
            if self.tracked.contains(&cur.path) {
                let at_head = if self.changed.contains(&cur.path) {
                    // Not in HEAD when only staged.
                    git(self.root, &["show", &format!("HEAD:{}", cur.path)])
                        .ok()
                        .and_then(|t| crate::record::parse(&t).ok())
                        .map(|(m, _)| names(self.statuses, &m.tags))
                } else {
                    Some(names(self.statuses, &cur.meta.tags))
                };
                if at_head.as_ref() != Some(&want) {
                    return Entry::Skip;
                }
                return match self.entered.get(&cur.path) {
                    Some(c) => Entry::At(c.clone()),
                    None => Entry::Base,
                };
            }
            let Some(prev) = cur
                .meta
                .supersedes
                .first()
                .and_then(|s| self.records.iter().find(|x| &x.meta.id == s))
            else {
                return Entry::Skip;
            };
            cur = prev;
        }
        Entry::Skip
    }
}

fn path_set(out: &str) -> HashSet<String> {
    out.split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Moves for the events of commits since the last `sync` that moved, up to
/// HEAD: commits ktb did not make (by hand, a teammate's). Written to the
/// tree and left for the person or the next task commit; a move of an
/// earlier run that is gone from the tree uncommitted (`git clean`) is
/// written again. A first run only marks HEAD. Runs under the move lock.
///
/// Only a broken status table is an error. When the commits can't be read (a
/// partial clone with no way to its remote, say), the mark stays, so the
/// next `sync` reads them again, and `warning` says why: the caller's own
/// work goes on. Moves written before that are still in `moved`.
pub fn sync(repo: &Repo) -> Result<Synced> {
    let statuses = Statuses::try_load(&repo.root)?;
    if !any(&statuses) {
        return Ok(Synced::default());
    }
    let mut out = Written::default();
    Ok(
        read_commits(repo, statuses, &mut out).unwrap_or_else(|e| Synced {
            moved: out.moved,
            warning: Some(format!(
                "status moves not read, so the next sync reads these commits again: {e}"
            )),
        }),
    )
}

/// [`sync`] for a repo whose `statuses` have moves; each is in `out` once
/// written, until the reply takes them.
fn read_commits(repo: &Repo, statuses: Statuses, out: &mut Written) -> Result<Synced> {
    crate::own_checkout(&repo.root)?;
    let root = &repo.root;
    // No git or no commit: no event to read, and the mark stays.
    let Some(head) = git(root, &["rev-parse", "--verify", "-q", "HEAD"])
        .ok()
        .map(|h| h.trim().to_string())
        .filter(|h| is_sha(h))
    else {
        return Ok(Synced::default());
    };
    let _lock = Lock::take(root)?;
    let mark = Mark::read(root);
    let tracked = path_set(&git(root, &["ls-files", "-z", "--", ".ktesio/intents"])?);
    let changed = path_set(&git(
        root,
        &["diff", "--name-only", "-z", "HEAD", "--", ".ktesio/intents"],
    )?);
    let (mut records, _) = repo.load(&Kind::ALL)?;
    // An earlier run's moves: committed ones are settled once this window
    // is read (they entered their status at the mark, not at the commit
    // that added them); ones gone from the tree are written again, for the
    // same event and commit, and so are ones an older ktb could not write,
    // when their status still has that move.
    let mut pending = Vec::new();
    let mut settled = Vec::new();
    let mut lost = Vec::new();
    for p in mark.pending {
        match records.iter().find(|r| r.meta.id == p.id) {
            Some(r) if tracked.contains(&r.path) && !changed.contains(&r.path) => {
                settled.push(p.id)
            }
            Some(_) => pending.push(p),
            None if p.id != UNWRITTEN || has_move(&statuses, &p) => lost.push(p),
            None => {}
        }
    }
    if !lost.is_empty() {
        for p in &lost {
            if let Some(rec) = records.iter().find(|r| r.meta.id == p.from_id) {
                let d = Due {
                    rec,
                    from: p.from.clone(),
                    to: p.to.clone(),
                    event: p.event.clone(),
                };
                write_locked(repo, std::slice::from_ref(&d), &p.commit, out)?;
            }
        }
        records = repo.load(&Kind::ALL)?.0;
    }
    // The moves are written either way; a mark that was not saved is
    // reported, since the next sync then reads this window again.
    let finish = |pending: Vec<Pending>, out: &mut Written| {
        let out = std::mem::take(out);
        let mut mark = Mark {
            rev: head.clone(),
            pending,
        };
        mark.pending.extend(out.moved.iter().map(Pending::from));
        for p in out.kept {
            mark.keep(p);
        }
        let saved = mark.save(root).err().map(|e| {
            format!("moves mark not saved ({e}); the next sync reads these commits again")
        });
        let says: Vec<String> = saved.into_iter().chain(kept_note(&mark.pending)).collect();
        Synced {
            moved: out.moved,
            warning: (!says.is_empty()).then(|| says.join("; ")),
        }
    };
    if mark.rev == head {
        return Ok(finish(pending, out));
    }
    // A first run, or a mark git no longer knows: start from HEAD.
    let base = if mark.rev.is_empty() {
        None
    } else {
        match git(root, &["merge-base", &mark.rev, &head]) {
            Err(e) if !e.said_no() => return Err(e.into()),
            b => b.ok(),
        }
    };
    let base = base
        .and_then(|b| b.lines().next().map(|l| l.trim().to_string()))
        .filter(|b| is_sha(b));
    let Some(base) = base else {
        return Ok(finish(pending, out));
    };
    // When each record came in: one added in this window entered its
    // status at that commit, so only later events move it.
    let range = format!("{base}..{head}");
    let mut entered: HashMap<String, String> = HashMap::new();
    let log = git(
        root,
        &[
            "log",
            "--no-renames",
            "--diff-filter=A",
            "--format=%x01%H",
            "--name-only",
            &range,
            "--",
            ".ktesio/intents",
        ],
    )?;
    let mut at = String::new();
    for l in log.lines() {
        if let Some(c) = l.strip_prefix('\u{1}') {
            at = c.to_string();
        } else if !l.is_empty() {
            // Newest first: the first commit seen is the latest add.
            entered.entry(l.to_string()).or_insert_with(|| at.clone());
        }
    }
    let tree = Tree {
        root,
        statuses: &statuses,
        records: &records,
        tracked,
        changed,
        entered,
        pending: pending
            .iter()
            .map(|p| p.id.clone())
            .chain(out.moved.iter().map(|m| m.id.clone()))
            .chain(settled)
            .collect(),
    };
    let gone: HashSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let mut seen = Seen {
        before: try_facts(root, &records, View::Rev(&base))?,
        after: try_facts(root, &records, View::Rev(&head))?,
        ..Default::default()
    };
    // Facts at a commit inside the window, only for intents whose status
    // has moves, and for a bounded number of commits.
    let mut at_rev = Vec::new();
    for r in records.iter().filter(|r| {
        r.meta.kind == Kind::Intent
            && !gone.contains(r.meta.id.as_str())
            && moving(&statuses, &r.meta.tags).is_some()
    }) {
        match tree.entry(r) {
            Entry::Base => {}
            Entry::At(c) => at_rev.push((r.meta.id.clone(), c)),
            Entry::Skip => {
                seen.skip.insert(r.meta.id.clone());
            }
        }
    }
    let (revs, over) = cap_revs(at_rev, MAX_REVS);
    for (rev, ids) in revs {
        let f = try_facts(root, &records, View::Rev(&rev))?;
        for id in ids {
            let v = f.get(&id).copied().unwrap_or_default();
            seen.own_before.insert(id, v);
        }
    }
    for id in over {
        let v = seen.after.get(&id).copied().unwrap_or_default();
        seen.own_before.insert(id, v);
    }
    let due = due(&statuses, &records, &seen);
    write_locked(repo, &due, &head[..7], out)?;
    pending.extend(unlisted(&tree, &gone, &range)?);
    Ok(finish(pending, out))
}

/// Whether the status `p` leaves still has the move it names.
fn has_move(statuses: &Statuses, p: &Pending) -> bool {
    statuses
        .list
        .iter()
        .any(|s| s.name == p.from && s.on.iter().any(|(e, to)| *e == p.event && *to == p.to))
}

/// Moves an earlier `sync` wrote for a commit of this window that its mark
/// does not list, because that run could not save it: still uncommitted,
/// they are listed now, so one discarded later is written again.
fn unlisted(tree: &Tree, gone: &HashSet<&str>, range: &str) -> Result<Vec<Pending>> {
    let found: Vec<(&Record, (String, String, String))> = tree
        .records
        .iter()
        .filter(|r| {
            r.meta.kind == Kind::Intent
                && !gone.contains(r.meta.id.as_str())
                && !tree.pending.contains(&r.meta.id)
                && (!tree.tracked.contains(&r.path) || tree.changed.contains(&r.path))
        })
        .filter_map(|r| {
            let m = moved_of(r)?;
            (m.2.len() >= 7 && m.2.bytes().all(|b| b.is_ascii_hexdigit())).then_some((r, m))
        })
        .collect();
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let revs = git(tree.root, &["rev-list", range])?;
    Ok(found
        .into_iter()
        .filter(|(_, m)| revs.lines().any(|c| c.starts_with(&m.2)))
        .filter_map(|(r, (from, event, commit))| {
            Some(Pending {
                id: r.meta.id.clone(),
                from_id: r.meta.supersedes.first()?.clone(),
                from,
                to: r
                    .body
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .and_then(moved_line)?
                    .1
                    .to_string(),
                event,
                commit,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::parse;
    use std::path::PathBuf;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn status(name: &str, on: &[(&str, &str)]) -> crate::status::Status {
        crate::status::Status {
            name: name.into(),
            label: String::new(),
            description: String::new(),
            aliases: Vec::new(),
            done: false,
            active: false,
            next: true,
            on: on
                .iter()
                .map(|(e, t)| (e.to_string(), t.to_string()))
                .collect(),
        }
    }

    fn table(on: &[(&str, &str)]) -> Statuses {
        Statuses {
            list: vec![
                status("work", on),
                status("review", &[]),
                status("other", &[]),
            ],
            custom: true,
        }
    }

    fn intent(id: &str, tag: &str) -> Record {
        let text = format!(
            "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"T\"\ntags = [\"{tag}\"]\n+++\nBody\nStatus: work\n"
        );
        let (meta, body) = parse(&text).unwrap();
        Record {
            meta,
            body,
            path: format!(".ktesio/intents/{id}.md"),
            newer: Vec::new(),
        }
    }

    fn facts(built: bool, cited: bool) -> Facts {
        Facts {
            built,
            cited,
            ..Default::default()
        }
    }

    fn seen(b: Facts, a: Facts) -> Seen<'static> {
        Seen {
            before: HashMap::from([("int-aaaaaa".to_string(), b)]),
            after: HashMap::from([("int-aaaaaa".to_string(), a)]),
            ..Default::default()
        }
    }

    #[test]
    fn moved_lines() {
        assert_eq!(
            moved_line("Moved: in-progress -> review on built (abc1234)"),
            Some(("in-progress", "review", "built", "abc1234"))
        );
        assert_eq!(
            moved_line("Moved: a -> b on planned"),
            Some(("a", "b", "planned", ""))
        );
        assert!(moved_line("Moved: the code to src/").is_none());
        assert!(moved_line("Moved: a -> b on lunch").is_none());
    }

    #[test]
    fn strip_moved_takes_only_ktbs_last_line() {
        let mark = vec![MOVED_BY_KTB.to_string()];
        // Only the last non-blank line, and only on a marked record.
        assert_eq!(
            strip_moved("x\nMoved: a -> b on built (abc)\n\n", &mark),
            "x\n\n"
        );
        assert_eq!(
            strip_moved("x\nMoved: a -> b on built\ny\n", &mark),
            "x\nMoved: a -> b on built\ny\n"
        );
        assert_eq!(
            strip_moved("x\nMoved: a -> b on built\n", &[]),
            "x\nMoved: a -> b on built\n"
        );
        assert_eq!(strip_moved("", &mark), "");
    }

    #[test]
    fn moved_of_needs_mark_line_and_status() {
        let mut r = intent("int-aaaaaa", "status-review");
        r.body
            .push_str("\nMoved: work -> review on built (abc1234)\n");
        assert!(moved_of(&r).is_none());
        r.meta.tags.push(MOVED_BY_KTB.into());
        assert_eq!(
            moved_of(&r),
            Some(("work".into(), "built".into(), "abc1234".into()))
        );
        // Tagged with another status than the line moved to: not this move.
        r.meta.tags[0] = "status-work".into();
        assert!(moved_of(&r).is_none());
        // A line that is not the last one is text.
        r.meta.tags[0] = "status-review".into();
        r.body.push_str("More text.\n");
        assert!(moved_of(&r).is_none());
    }

    #[test]
    fn same_intent_but_moved_line() {
        let a = intent("int-aaaaaa", "status-work");
        let mut b = intent("int-bbbbbb", "status-review");
        b.body = "Body\nStatus: review\nMoved: work -> review on built (abc)\n".into();
        // The person's record has no mark: its Moved: line is its text.
        assert!(!same_intent(&a, &b));
        b.meta.tags.push(MOVED_BY_KTB.into());
        assert!(same_intent(&a, &b));
        b.body = "Other\nMoved: work -> review on built\n".into();
        assert!(!same_intent(&a, &b));
    }

    #[test]
    fn an_event_seen_moves_the_intent() {
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let d = due(&st, &recs, &seen(facts(false, false), facts(true, false)));
        assert_eq!(d.len(), 1);
        assert_eq!(
            (d[0].from.as_str(), d[0].to.as_str(), d[0].event.as_str()),
            ("work", "review", "built")
        );
    }

    #[test]
    fn edge_trigger_ignores_a_condition_true_on_entry() {
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let t = facts(true, true);
        assert!(due(&st, &recs, &seen(t, t)).is_empty());
    }

    #[test]
    fn a_persons_move_back_is_not_undone() {
        // int-qn0s8w#ac6: built and cited long ago, the person put it back
        // in `work`: later runs see no change, so nothing moves.
        let st = table(&[("built", "review"), ("checks-cited", "other")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let t = facts(true, true);
        assert!(due(&st, &recs, &seen(t, t)).is_empty());
        assert!(due(&st, &recs, &seen(t, t)).is_empty());
    }

    #[test]
    fn the_first_event_in_table_order_wins() {
        let both = facts(true, true);
        let none = Facts::default();
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let st = table(&[("checks-cited", "other"), ("built", "review")]);
        let d = due(&st, &recs, &seen(none, both));
        assert_eq!(
            (d.len(), d[0].event.as_str(), d[0].to.as_str()),
            (1, "checks-cited", "other")
        );
        let st = table(&[("built", "review"), ("checks-cited", "other")]);
        let d = due(&st, &recs, &seen(none, both));
        assert_eq!(
            (d.len(), d[0].event.as_str(), d[0].to.as_str()),
            (1, "built", "review")
        );
    }

    #[test]
    fn moves_never_chain() {
        // `review` has a move on `built` too, but one run moves once.
        let mut st = table(&[("built", "review")]);
        st.list[1].on = vec![("built".into(), "other".into())];
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let d = due(&st, &recs, &seen(Facts::default(), facts(true, false)));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].to, "review");
    }

    #[test]
    fn local_events_and_the_only_filter() {
        let st = table(&[("planned", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        let mut s = Seen::default();
        s.local.push(("int-aaaaaa".into(), "planned"));
        assert_eq!(due(&st, &recs, &s).len(), 1);
        let only = ["deps-done"];
        s.only = Some(&only);
        assert!(due(&st, &recs, &s).is_empty());
    }

    #[test]
    fn written_move_is_a_marked_restatement() {
        let dir = std::env::temp_dir().join(format!("ktb-moves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(dir.join(".ktesio/intents")).unwrap();
        let repo = Repo::new(&dir);
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        std::fs::write(
            dir.join(&recs[0].path),
            crate::record::render(&recs[0].meta, &recs[0].body),
        )
        .unwrap();
        let d = due(&st, &recs, &seen(Facts::default(), facts(true, false)));
        let m = write(&repo, &d, "abc1234").unwrap().moved;
        assert_eq!(m.len(), 1);
        let text = std::fs::read_to_string(dir.join(&m[0].path)).unwrap();
        let (meta, body) = parse(&text).unwrap();
        assert!(meta.tags.contains(&"status-review".to_string()));
        assert!(!meta.tags.contains(&"status-work".to_string()));
        assert!(meta.tags.contains(&MOVED_BY_KTB.to_string()));
        assert_eq!(meta.supersedes, vec!["int-aaaaaa".to_string()]);
        assert!(body.contains("Status: review"));
        assert_eq!(
            body.lines().last(),
            Some("Moved: work -> review on built (abc1234)")
        );
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ktb-moves-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".ktesio/intents")).unwrap();
        dir
    }

    fn put(dir: &Path, r: &Record) {
        fs::write(dir.join(&r.path), crate::record::render(&r.meta, &r.body)).unwrap();
    }

    fn superseding(repo: &Repo, id: &str) -> usize {
        let (all, _) = repo.load(&Kind::ALL).unwrap();
        all.iter()
            .filter(|r| r.meta.supersedes.iter().any(|s| s == id))
            .count()
    }

    #[test]
    fn a_repeated_move_writes_no_second_record() {
        // A sync and a verify (or two syncs) that both saw the event: the
        // second finds the intent moved and writes nothing.
        let dir = tmp("repeat");
        let _rm = Rm(dir.clone());
        let repo = Repo::new(&dir);
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        put(&dir, &recs[0]);
        let d = due(&st, &recs, &seen(Facts::default(), facts(true, false)));
        assert_eq!(write(&repo, &d, "abc1234").unwrap().moved.len(), 1);
        assert!(write(&repo, &d, "abc1234").unwrap().moved.is_empty());
        assert_eq!(superseding(&repo, "int-aaaaaa"), 1);
        assert!(
            Lock::take_within(&dir, Duration::from_secs(2)).is_ok(),
            "the lock is released"
        );
    }

    #[test]
    fn concurrent_writers_never_fork_a_chain() {
        let dir = tmp("race");
        let _rm = Rm(dir.clone());
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        put(&dir, &recs[0]);
        let n: usize = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..6)
                .map(|_| {
                    sc.spawn(|| {
                        let repo = Repo::new(&dir);
                        let d = due(&st, &recs, &seen(Facts::default(), facts(true, false)));
                        write(&repo, &d, "abc1234").unwrap().moved.len()
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(n, 1);
        assert_eq!(superseding(&Repo::new(&dir), "int-aaaaaa"), 1);
    }

    #[test]
    fn a_status_changed_in_place_is_not_moved() {
        let dir = tmp("in-place");
        let _rm = Rm(dir.clone());
        let repo = Repo::new(&dir);
        let st = table(&[("built", "review")]);
        let recs = vec![intent("int-aaaaaa", "status-work")];
        // The file on disk now says `other`: the due list is stale.
        let mut now = recs[0].clone();
        now.meta.tags = vec!["status-other".into()];
        put(&dir, &now);
        let d = due(&st, &recs, &seen(Facts::default(), facts(true, false)));
        assert_eq!(d.len(), 1);
        assert!(write(&repo, &d, "").unwrap().moved.is_empty());
    }

    #[test]
    fn only_a_forks_head_moves() {
        let st = table(&[("built", "review")]);
        let mut a = intent("int-bbbbbb", "status-work");
        let mut b = intent("int-cccccc", "status-work");
        a.meta.supersedes = vec!["int-aaaaaa".into()];
        b.meta.supersedes = vec!["int-aaaaaa".into()];
        a.meta.created = "2026-12-01".into();
        b.meta.created = "2026-12-02".into();
        let recs = vec![intent("int-aaaaaa", "status-work"), a, b];
        let s = Seen {
            before: HashMap::from([
                ("int-bbbbbb".to_string(), Facts::default()),
                ("int-cccccc".to_string(), Facts::default()),
            ]),
            after: HashMap::from([
                ("int-bbbbbb".to_string(), facts(true, false)),
                ("int-cccccc".to_string(), facts(true, false)),
            ]),
            ..Default::default()
        };
        let d = due(&st, &recs, &s);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].rec.meta.id, "int-cccccc");
    }

    /// The lock waits for a live writer and names it; it is let go on
    /// drop, and its file stays.
    #[test]
    fn the_lock_waits_and_is_released() {
        let dir = tmp("lock");
        let _rm = Rm(dir.clone());
        let held = Lock::take(&dir).unwrap();
        let e = Lock::take_within(&dir, Duration::from_millis(60))
            .err()
            .unwrap();
        assert!(e.msg().contains("moves.lock"), "{}", e.msg());
        assert!(
            e.msg().contains(&format!("pid {}", std::process::id())),
            "{}",
            e.msg()
        );
        drop(held);
        assert!(dir.join(LOCK).exists());
        // Not ZERO: a test forking a child at this moment holds a copy of
        // the descriptor until its exec closes it.
        let again = Lock::take_within(&dir, Duration::from_secs(2)).unwrap();
        drop(again);
    }

    /// int-ax39nt#ac1: a ktb killed with SIGKILL while it holds the move
    /// lock leaves nothing to clean up: the next writer takes the lock at
    /// once, where a lock file left behind made it wait 30 s and fail.
    #[test]
    fn a_killed_holder_leaves_no_lock() {
        use std::io::{BufRead as _, BufReader};
        use std::process::{Child, Command, Stdio};
        const HOLD: &str = "KTB_TEST_MOVES_LOCK_HOLD";
        // The child: this test again, holding the lock until killed.
        if let Some(d) = std::env::var_os(HOLD) {
            let _held = Lock::take(Path::new(&d)).unwrap();
            println!("LOCK-TAKEN");
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        struct Guard(Child, PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
                let _ = fs::remove_dir_all(&self.1);
            }
        }
        let dir = tmp("killed");
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "moves::tests::a_killed_holder_leaves_no_lock",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(HOLD, &dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut g = Guard(child, dir.clone());
        let out = g.0.stdout.take().unwrap();
        let taken = BufReader::new(out)
            .lines()
            .any(|l| l.is_ok_and(|l| l.contains("LOCK-TAKEN")));
        assert!(taken, "the child never took the lock");
        assert!(Lock::take_within(&dir, Duration::ZERO).is_err());
        g.0.kill().unwrap();
        g.0.wait().unwrap();
        // Within 50 ms, or it is an error.
        let l = Lock::take_within(&dir, Duration::from_millis(50));
        assert!(l.is_ok(), "{}", l.err().unwrap().msg());
        drop(l);
    }

    #[test]
    fn the_mark_is_a_full_sha_and_its_pending_moves() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let m = Mark {
            rev: sha.into(),
            pending: vec![
                Pending {
                    id: "int-bbbbbb".into(),
                    from_id: "int-aaaaaa".into(),
                    from: "work".into(),
                    to: "review".into(),
                    event: "built".into(),
                    commit: "0123456".into(),
                },
                Pending {
                    id: "int-dddddd".into(),
                    from_id: "int-cccccc".into(),
                    from: "work".into(),
                    to: "other".into(),
                    event: "planned".into(),
                    commit: String::new(),
                },
            ],
        };
        assert_eq!(Mark::parse(&m.render()), m);
        // Not a full sha: read as no mark, never handed to git.
        for bad in ["--output=x", "0123456", "HEAD", ""] {
            assert_eq!(Mark::parse(&format!("{bad}\n")).rev, "");
        }
        assert!(is_sha(sha) && is_sha(&"a".repeat(64)) && !is_sha(&"g".repeat(40)));
        // A malformed pending line is skipped.
        let t = format!("{sha}\nint-bbbbbb int-aaaaaa work review lunch -\nnonsense\n");
        assert!(Mark::parse(&t).pending.is_empty());
    }

    /// A scratch work tree holding a saved mark, removed on drop.
    struct MarkDir(PathBuf);
    impl MarkDir {
        fn new(name: &str, rev: &str) -> MarkDir {
            let d = MarkDir(tmp(name));
            let m = Mark {
                rev: rev.into(),
                pending: Vec::new(),
            };
            m.save(&d.0).unwrap();
            d
        }
        fn names(&self) -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(self.0.join(".ktesio/cache"))
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        }
    }
    impl Drop for MarkDir {
        fn drop(&mut self) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let cache = self.0.join(".ktesio/cache");
                // Not run: a folder.
                let _ = fs::set_permissions(cache, fs::Permissions::from_mode(0o755));
            }
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// int-c0kkth#ac3: a mark save that fails before its rename (a full
    /// disk) keeps the old mark whole, leaves no temp file and names the
    /// file; it is never a truncated mark read as a first run.
    #[test]
    fn a_failed_mark_save_keeps_the_old_mark() {
        let (old, new) = ("a".repeat(40), "b".repeat(40));
        let d = MarkDir::new("mark-fail", &old);
        crate::record::FAIL_RENAME.with(|f| f.set(true));
        let e = Mark {
            rev: new.clone(),
            pending: Vec::new(),
        }
        .save(&d.0);
        crate::record::FAIL_RENAME.with(|f| f.set(false));
        let e = e.unwrap_err();
        assert!(e.to_string().contains("moved"), "{e}");
        assert_eq!(Mark::read(&d.0).rev, old);
        assert_eq!(d.names(), ["moved"]);
        Mark {
            rev: new.clone(),
            pending: Vec::new(),
        }
        .save(&d.0)
        .unwrap();
        assert_eq!(Mark::read(&d.0).rev, new);
    }

    /// int-c0kkth#ac3: with the mark's folder read-only the save fails and
    /// the old sha is kept.
    #[cfg(unix)]
    #[test]
    fn a_read_only_mark_folder_keeps_the_old_sha() {
        use std::os::unix::fs::PermissionsExt;
        let (old, new) = ("c".repeat(40), "d".repeat(40));
        let d = MarkDir::new("mark-ro", &old);
        let cache = d.0.join(".ktesio/cache");
        fs::set_permissions(&cache, fs::Permissions::from_mode(0o555)).unwrap();
        // A process that can write anyway (root) cannot show this.
        if fs::File::create(cache.join("probe")).is_ok() {
            return;
        }
        let e = Mark {
            rev: new,
            pending: Vec::new(),
        }
        .save(&d.0)
        .unwrap_err();
        assert!(e.to_string().contains(".ktesio/cache/moved"), "{e}");
        assert_eq!(Mark::read(&d.0).rev, old);
        assert_eq!(d.names(), ["moved"]);
    }

    /// int-c0kkth#ac3: a mark committed as a link to a file outside the
    /// repo is neither read nor written through: the save fails and names
    /// the link, and the file it points at keeps its bytes.
    #[cfg(unix)]
    #[test]
    fn a_linked_mark_is_not_written_through() {
        let old = "e".repeat(40);
        let d = MarkDir::new("mark-link", &old);
        let outside = d.0.join("outside");
        fs::write(&outside, "keep\n").unwrap();
        let mark = d.0.join(MARK);
        fs::remove_file(&mark).unwrap();
        std::os::unix::fs::symlink(&outside, &mark).unwrap();
        fs::write(&outside, format!("{old}\n")).unwrap();
        assert_eq!(Mark::read(&d.0), Mark::default());
        let e = Mark {
            rev: "f".repeat(40),
            pending: Vec::new(),
        }
        .save(&d.0)
        .unwrap_err();
        assert!(e.to_string().contains("moved"), "{e}");
        assert_eq!(fs::read_to_string(&outside).unwrap(), format!("{old}\n"));
        assert_eq!(d.names(), ["moved"]);
        // A linked cache folder is refused the same way.
        fs::remove_file(&mark).unwrap();
        let elsewhere = d.0.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::remove_dir(d.0.join(".ktesio/cache")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, d.0.join(".ktesio/cache")).unwrap();
        let e = Mark::default().save(&d.0).unwrap_err();
        assert!(e.to_string().contains("cache"), "{e}");
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    #[test]
    fn revisions_read_are_capped() {
        let e: Vec<(String, String)> = (0..12)
            .map(|i| (format!("int-{i}"), format!("rev{}", i % 10)))
            .collect();
        let (revs, over) = cap_revs(e, 8);
        assert_eq!(revs.len(), 8);
        // int-8 and int-9 would need a ninth and tenth commit: apart;
        // int-10 and int-11 join rev0 and rev1.
        assert_eq!(over, ["int-8", "int-9"]);
        assert_eq!(
            revs[0],
            ("rev0".into(), vec!["int-0".into(), "int-10".into()])
        );
    }

    #[test]
    fn a_broken_status_table_is_an_error() {
        let dir = tmp("config");
        let _rm = Rm(dir.clone());
        assert!(!Statuses::try_load(&dir).unwrap().custom);
        fs::write(
            dir.join(crate::config::CONFIG_FILE),
            "[[status]]\nname = \"work\"\non = { lunch = \"work\" }\n",
        )
        .unwrap();
        let e = Statuses::try_load(&dir).unwrap_err();
        assert!(e.msg().contains("lunch"), "{}", e.msg());
        // The reader that falls back still does, for status and check.
        assert!(!Statuses::load(&dir).custom);
    }

    #[test]
    fn a_move_names_its_commit() {
        let m = Move {
            commit: "abc1234".into(),
            ..Default::default()
        };
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["commit"], "abc1234");
        assert!(v.get("at").is_none());
    }
}
