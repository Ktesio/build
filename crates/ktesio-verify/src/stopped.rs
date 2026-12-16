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

/// The operation stopped in this checkout. One `rev-parse` for its git dir,
/// the rest from the files git keeps there; a repo with its refs in a
/// reftable keeps two of them as refs, and is asked. A rebase stopped with
/// nothing to commit (`edit`, `break`, `exec`) has no `MERGE_MSG`: commits
/// made there are the person's. A merge that `rebase -r` makes again is the
/// rebase's, with the author of the first one.
pub(crate) fn operation(root: &Path) -> Result<Option<Op>> {
    let dir = git(root, &["rev-parse", "--git-dir"])?;
    let dir = root.join(dir.trim_end_matches(['\r', '\n']));
    let has = |f: &str| dir.join(f).exists();
    let head = |f: &str| -> Result<bool> {
        Ok(has(f)
            || has("reftable")
                && ktesio_model::git_find(root, &["rev-parse", "-q", "--verify", f])?.is_some())
    };
    Ok(if has("rebase-merge") && has("MERGE_MSG") {
        Some(Op::Rebase)
    } else if has("MERGE_HEAD") {
        Some(Op::Merge)
    } else if has("rebase-apply") {
        Some(if has("rebase-apply/applying") {
            Op::Am
        } else {
            Op::Rebase
        })
    } else if has("rebase-merge") {
        None
    } else if head("CHERRY_PICK_HEAD")? {
        Some(Op::CherryPick)
    } else if head("REVERT_HEAD")? {
        Some(Op::Revert)
    } else {
        None
    })
}

/// Why verify makes no commit, or runs nothing, over `op` (not a merge,
/// which verify concludes) or the `unmerged` paths; None when it may go on.
/// For a planned `task` the way out must leave its change uncommitted: what
/// `--continue` commits has no trailer, and the task would then have no
/// work to show.
pub(crate) fn refusal(
    op: Option<Op>,
    unmerged: &[String],
    commit: bool,
    task: bool,
) -> Option<String> {
    // What it is, its git command, and whether `--quit` keeps its changes.
    let op = match op {
        Some(Op::Merge) => return None,
        Some(Op::Rebase) => Some(("a rebase", "git rebase", false)),
        Some(Op::Am) => Some(("a `git am`", "git am", false)),
        Some(Op::CherryPick) => Some(("a cherry-pick", "git cherry-pick", true)),
        Some(Op::Revert) => Some(("a revert", "git revert", true)),
        None => None,
    };
    let left = {
        let names: Vec<&str> = unmerged.iter().take(8).map(String::as_str).collect();
        let more = unmerged.len() - names.len();
        let more = if more > 0 {
            format!(" (+{more} more)")
        } else {
            String::new()
        };
        format!("{}{more}", names.join(", "))
    };
    let Some((what, git, quits)) = op else {
        return (!unmerged.is_empty()).then(|| {
            format!(
                "unmerged paths, as a `git stash pop` that hit a conflict leaves them: {left}. Nothing was checked or committed. Resolve each one, `git add` or `git rm` it, then verify again"
            )
        });
    };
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
    Some(if task && quits {
        format!(
            "{why} run `{git} --quit`, which ends it and keeps the changes for this task's commit, and verify again. Not `{git} --continue`: that makes a commit which is not the task's. `{git} --abort` drops the changes"
        )
    } else if task {
        format!(
            "{why} finish it with `{git} --continue` (or drop it with `{git} --abort`). The commits it makes are its own, not this task's: make and verify the task's change after it"
        )
    } else {
        let quit = if quits {
            format!(
                ". To have verify commit the changes instead, `{git} --quit` ends it and keeps them"
            )
        } else {
            String::new()
        };
        format!(
            "{why} finish it with `{git} --continue`, which makes its commit (or drop it with `{git} --abort`){quit}"
        )
    })
}

/// What a planned task is told in the middle of a merge, which is nobody's
/// work and is concluded on its own.
pub(crate) const MERGE_FIRST: &str =
    "conclude the merge first (`ktb verify merge --commit`) or drop it (`git merge --abort`)";
