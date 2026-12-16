//! A git operation stopped half way: a rebase, cherry-pick, revert, am or
//! merge that has a commit of its own still to make.

use std::path::Path;

use ktesio_model::Result;

use crate::gitread;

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
/// made there are the person's.
pub(crate) fn operation(root: &Path) -> Result<Option<Op>> {
    let dir = gitread::read(root, &["rev-parse", "--git-dir"])?;
    let dir = root.join(dir.trim_end_matches(['\r', '\n']));
    let has = |f: &str| dir.join(f).exists();
    let head = |f: &str| -> Result<bool> {
        Ok(has(f)
            || has("reftable")
                && gitread::find(root, &["rev-parse", "-q", "--verify", f])?.is_some())
    };
    Ok(if has("MERGE_HEAD") {
        Some(Op::Merge)
    } else if has("rebase-apply") {
        Some(if has("rebase-apply/applying") {
            Op::Am
        } else {
            Op::Rebase
        })
    } else if has("rebase-merge") {
        has("MERGE_MSG").then_some(Op::Rebase)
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
pub(crate) fn refusal(op: Option<Op>, unmerged: &[String], commit: bool) -> Option<String> {
    let (what, git, quit) = match op {
        Some(Op::Merge) => return None,
        Some(Op::Rebase) => ("a rebase", "git rebase", false),
        Some(Op::Am) => ("a `git am`", "git am", false),
        Some(Op::CherryPick) => ("a cherry-pick", "git cherry-pick", true),
        Some(Op::Revert) => ("a revert", "git revert", true),
        None => ("", "", false),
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
    if what.is_empty() {
        return (!unmerged.is_empty()).then(|| {
            format!(
                "unmerged paths, as a `git stash pop` that hit a conflict leaves them: {left}. Nothing was checked or committed. Resolve each one, `git add` or `git rm` it, then verify again"
            )
        });
    }
    let quit = if quit {
        format!(
            ". To make them this task's commit instead, `{git} --quit` ends it and keeps the changes"
        )
    } else {
        String::new()
    };
    if !unmerged.is_empty() {
        Some(format!(
            "{what} stopped on a conflict, unmerged: {left}. Nothing was checked or committed. Resolve each path, `git add` or `git rm` it, then finish with `{git} --continue` (or drop it with `{git} --abort`); don't commit inside it{quit}"
        ))
    } else {
        commit.then(|| {
            format!(
                "{what} is stopped and the next commit is its own, so verify makes none. Finish it with `{git} --continue` (or drop it with `{git} --abort`), then verify again; `ktb verify` without `--commit` checks the tree before that{quit}"
            )
        })
    }
}
