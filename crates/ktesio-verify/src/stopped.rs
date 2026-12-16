//! A git operation stopped half way: a rebase, cherry-pick, revert, am or
//! merge that has a commit of its own still to make.

use std::path::Path;

use ktesio_model::{Result, git};

/// An operation whose next commit is its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Merge,
    Rebase,
    Am,
    CherryPick,
    Revert,
}

/// An operation stopped here, and what it has still to do.
#[derive(Debug)]
pub(crate) struct Stopped {
    pub(crate) op: Op,
    list: List,
}

/// What the sequencer has listed of a cherry-pick or revert of several.
#[derive(Debug, Default)]
struct List {
    /// Commits to revert, not to pick.
    revert: bool,
    /// Asked for with `--no-commit`: they all go in one commit, and
    /// `--continue` does not go on from a conflict.
    no_commit: bool,
    /// The ones it has not come to yet, each its id and subject.
    rest: Vec<String>,
}

/// Who is told the way out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum To {
    /// A planned task's verify: the changes must stay for its own commit.
    Task,
    /// A free-text verify.
    Free,
    /// `ktb run`, before its agent starts: no task's work is in it.
    Run,
}

/// The operation stopped in this checkout. One `rev-parse` for its git dir,
/// the rest from the files git keeps there; a repo with its refs in a
/// reftable keeps two of them as refs, and is asked. A rebase stopped at
/// `edit`, `break` or `exec` owes no commit: those made there are the
/// person's, and a revert, pick or merge begun there is one of its own. One
/// that owes a commit keeps `stopped-sha`, with no `amend` unless it stopped
/// in a `fixup` or `squash`. A merge that `rebase -r` makes again is the
/// rebase's, with the author of the first one.
pub(crate) fn operation(root: &Path) -> Result<Option<Stopped>> {
    let dir = git(root, &["rev-parse", "--git-dir"])?;
    let dir = root.join(dir.trim_end_matches(['\r', '\n']));
    let has = |f: &str| dir.join(f).exists();
    let head = |f: &str| -> Result<bool> {
        Ok(has(f)
            || has("reftable")
                && ktesio_model::git_find(root, &["rev-parse", "-q", "--verify", f])?.is_some())
    };
    let list = List::read(&dir);
    let owed = (has("rebase-merge/stopped-sha") || has("rebase-merge") && has("MERGE_HEAD"))
        && (!has("rebase-merge/amend") || has("rebase-merge/message-squash"));
    let op = if owed {
        has("MERGE_MSG").then_some(Op::Rebase)
    } else if has("MERGE_HEAD") {
        Some(Op::Merge)
    } else if has("rebase-apply") {
        Some(if has("rebase-apply/applying") {
            Op::Am
        } else {
            Op::Rebase
        })
    } else if head("CHERRY_PICK_HEAD")? {
        Some(Op::CherryPick)
    } else if list.no_commit && !list.rest.is_empty() {
        // `git cherry-pick --no-commit` leaves no CHERRY_PICK_HEAD.
        Some(if list.revert {
            Op::Revert
        } else {
            Op::CherryPick
        })
    } else if head("REVERT_HEAD")? {
        Some(Op::Revert)
    } else {
        None
    };
    let list = match op {
        Some(Op::CherryPick) => list,
        // `git revert` of one commit leaves a list of picks as it was.
        Some(Op::Revert) if list.revert => list,
        _ => List::default(),
    };
    Ok(op.map(|op| Stopped { op, list }))
}

impl List {
    /// Its lines are `pick <id> <subject>`, or `revert`, and the first is
    /// where it stopped. No list: one commit was asked for.
    fn read(dir: &Path) -> List {
        let todo = std::fs::read_to_string(dir.join("sequencer/todo")).unwrap_or_default();
        let mut lines = todo
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .peekable();
        let opts = std::fs::read_to_string(dir.join("sequencer/opts")).unwrap_or_default();
        List {
            no_commit: opts.lines().any(|l| l.trim() == "no-commit = true"),
            revert: lines.peek().is_some_and(|l| l.starts_with("revert ")),
            rest: lines
                .skip(1)
                .filter_map(|l| l.split_once(' ').map(|(_, c)| c.trim().to_string()))
                .collect(),
        }
    }
}

/// How many paths or commits a refusal names.
const SHOWN: usize = 8;

/// The first [`SHOWN`] of `names`, and how many more there are.
fn some(names: &[String], by: &str) -> String {
    let more = names.len().saturating_sub(SHOWN);
    let more = if more > 0 {
        format!(" (+{more} more)")
    } else {
        String::new()
    };
    format!("{}{more}", names[..names.len().min(SHOWN)].join(by))
}

/// Why `ktb run` starts no agent over a revert with nothing unmerged that
/// holds `paths` the task doesn't name.
pub(crate) fn not_its_revert(paths: &[String]) -> String {
    format!(
        "a revert is not committed yet, and it changes what the next task does not name: {}. That task's commit would take it in, so no agent was started. Finish it with `git revert --continue`, which makes its commit (or drop it with `git revert --abort`), and run again. If it is a task's work, `ktb verify TASK --commit` commits it",
        some(paths, ", ")
    )
}

/// Why verify makes no commit, or runs nothing, over what is `stopped` (not
/// a merge, which verify concludes) or the `unmerged` paths; None when it
/// may go on. For a planned task the way out must leave its change
/// uncommitted: what `--continue` commits has no trailer, and the task would
/// then have no work to show. A revert keeps no author and no message but
/// git's usual one, and `git revert --no-commit` leaves one open that never
/// stopped: with nothing unmerged and no other commit to revert, it is the
/// next commit's.
pub(crate) fn refusal(
    stopped: Option<&Stopped>,
    unmerged: &[String],
    commit: bool,
    to: To,
) -> Option<String> {
    let rest: &[String] = stopped.map_or(&[], |s| &s.list.rest);
    // What it is, its git command, and whether `--quit` keeps its changes.
    let op = match stopped.map(|s| s.op) {
        Some(Op::Merge) => return None,
        Some(Op::Rebase) => Some(("a rebase", "git rebase", false)),
        Some(Op::Am) => Some(("a `git am`", "git am", false)),
        Some(Op::CherryPick) => Some(("a cherry-pick", "git cherry-pick", true)),
        Some(Op::Revert) => Some(("a revert", "git revert", true)),
        None => None,
    };
    let left = some(unmerged, ", ");
    let Some((what, git, quits)) = op else {
        return (!unmerged.is_empty()).then(|| {
            format!(
                "unmerged paths, as a `git stash pop` that hit a conflict leaves them: {left}. Nothing was checked or committed. Resolve each one, `git add` or `git rm` it, then {}",
                if to == To::Run { "run again" } else { "verify again" }
            )
        });
    };
    if git == "git revert" && rest.is_empty() {
        return (!unmerged.is_empty()).then(|| {
            format!(
                "{what} stopped on a conflict, unmerged: {left}. Nothing was checked or committed. {}",
                match to {
                    To::Run => "Resolve each path and `git add` or `git rm` it, then finish it with `git revert --continue`, which makes its commit (or drop it with `git revert --abort`), and run again",
                    _ => "Resolve each path and `git add` or `git rm` it, then verify again: the commit is verify's to make. `git revert --abort` drops the changes",
                }
            )
        });
    }
    let why = if !unmerged.is_empty() {
        format!(
            "{what} stopped on a conflict, unmerged: {left}. Nothing was checked or committed. Resolve each path and `git add` or `git rm` it, then"
        )
    } else if commit {
        format!(
            "{what} is stopped and the next commit is its own, so verify makes none (`ktb verify` without `--commit` checks the tree as it is). To go on,"
        )
    } else {
        return None;
    };
    let (done, again) = match stopped.is_some_and(|s| s.list.revert) {
        true => ("reverted", "git revert"),
        false => ("picked", "git cherry-pick"),
    };
    let ids: Vec<&str> = rest.iter().filter_map(|c| c.split(' ').next()).collect();
    if !rest.is_empty() && stopped.is_some_and(|s| s.list.no_commit) {
        let bring = if ids.len() > SHOWN {
            format!(
                "(copy the rest from `sequencer/todo` in the git dir first), then `{again} --no-commit` with them"
            )
        } else {
            format!("then `{again} --no-commit {}`", ids.join(" "))
        };
        return Some(format!(
            "{why} run `{git} --quit`, which ends it and keeps the changes, {bring} to have the {} commit(s) not {done} yet in the same commit too ({}), and {}. `{git} --abort` drops the changes",
            rest.len(),
            some(rest, "; "),
            match to {
                To::Run =>
                    "commit it all, then run again: no task's work is in it yet, so no agent was started",
                _ => "verify again",
            }
        ));
    }
    // What `--quit` forgets, with the command that does it after all.
    let dropped = if rest.is_empty() {
        String::new()
    } else {
        format!(
            ". `--quit` also drops the {} commit(s) not {done} yet ({}): {}",
            rest.len(),
            some(rest, "; "),
            if ids.len() > SHOWN {
                format!(
                    "copy them from `sequencer/todo` in the git dir first, and `{again}` them after verify's commit"
                )
            } else {
                format!("after verify's commit, run `{again} {}`", ids.join(" "))
            }
        )
    };
    Some(match to {
        To::Task if quits => format!(
            "{why} run `{git} --quit`, which ends it and keeps the changes for this task's commit, and verify again. Not `{git} --continue`: that makes a commit which is not the task's. `{git} --abort` drops the changes{dropped}"
        ),
        To::Task => format!(
            "{why} finish it with `{git} --continue` (or drop it with `{git} --abort`). The commits it makes are its own, not this task's: make and verify the task's change after it"
        ),
        To::Free if quits => format!(
            "{why} finish it with `{git} --continue`, which makes its commit (or drop it with `{git} --abort`). To have verify commit the changes instead, `{git} --quit` ends it and keeps them{dropped}"
        ),
        To::Free => format!(
            "{why} finish it with `{git} --continue`, which makes its commit (or drop it with `{git} --abort`)"
        ),
        To::Run => format!(
            "{why} finish it with `{git} --continue`, which makes its commit (or drop it with `{git} --abort`), and run again: no task's work is in it yet, so no agent was started"
        ),
    })
}

/// What a planned task is told in the middle of a merge, which is nobody's
/// work and is concluded on its own.
pub(crate) const MERGE_FIRST: &str =
    "conclude the merge first (`ktb verify merge --commit`) or drop it (`git merge --abort`)";
