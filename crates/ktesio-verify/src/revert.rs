//! Backing code out while the records stay (dec-4sx8xk, dec-8ng09t): the
//! one git sequence `reject --revert` and `plan --close --revert` share.

use std::path::Path;

use ktesio_model::{Error, Repo, Result, git};
use ktesio_store::Store;
use ktesio_store::rusqlite::params;

use crate::st;

/// A tracked change in the tree would end up in the revert: refuse it.
pub(crate) fn require_clean(root: &Path) -> Result<()> {
    let dirty = git(root, &["status", "--porcelain", "--untracked-files=no"]).unwrap_or_default();
    if dirty.trim().is_empty() {
        Ok(())
    } else {
        Err(Error::usage(
            "the working tree has changes; commit or stash them before reverting",
        ))
    }
}

/// `git revert --no-commit` over `commits` (newest first), `.ktesio/`
/// restored from HEAD, then one commit with `msg`. On any failure the
/// revert is aborted, so tree and index stay as they were, and the error
/// names the step that failed.
pub(crate) fn revert_keep_records(
    root: &Path,
    commits: &[String],
    msg: &str,
) -> std::result::Result<(), &'static str> {
    let fail = |what: &'static str| {
        let _ = git(root, &["revert", "--abort"]);
        what
    };
    let mut args: Vec<&str> = vec!["revert", "--no-commit"];
    args.extend(commits.iter().map(String::as_str));
    if git(root, &args).is_none() {
        return Err(fail("git revert"));
    }
    if git(root, &["cat-file", "-e", "HEAD:.ktesio"]).is_some() {
        git(root, &["checkout", "HEAD", "--", ".ktesio"])
            .ok_or_else(|| fail("restoring .ktesio"))?;
    }
    git(root, &["add", "--", ".ktesio"]).ok_or_else(|| fail("git add"))?;
    git(root, &["commit", "-q", "-m", msg]).ok_or_else(|| fail("git commit"))?;
    Ok(())
}

/// Revert exactly the named commits of `slice` (full shas or prefixes),
/// newest first, in one commit with `Ktesio-Slice:` and `Ktesio-Reverted:`
/// trailers, and count their outcomes as wasted. Refuses, changing nothing,
/// a sha that is no commit of the slice, a dirty tracked tree and a revert
/// that fails. The full shas reverted, newest first.
pub fn revert_slice(
    repo: &Repo,
    store: &Store,
    slice: &str,
    shas: &[String],
) -> Result<Vec<String>> {
    let listed = ktesio_model::slice_commits(&repo.root, slice);
    let mut want = Vec::new();
    for s in shas {
        let spec = format!("{s}^{{commit}}");
        let full = if s.starts_with('-') || s.is_empty() {
            None
        } else {
            git(&repo.root, &["rev-parse", "--verify", "--quiet", &spec])
        };
        let Some(full) = full.map(|f| f.trim().to_string()) else {
            return Err(Error::usage(format!("unknown commit {s}")));
        };
        if !listed.iter().any(|c| c.sha == full) {
            return Err(Error::usage(format!(
                "{} is not a commit of slice {slice}; `ktb plan --close {slice}` lists them",
                &full[..full.len().min(12)]
            )));
        }
        if !want.contains(&full) {
            want.push(full);
        }
    }
    // The list is newest first: so is the revert.
    let commits: Vec<String> = listed
        .iter()
        .filter(|c| want.contains(&c.sha))
        .map(|c| c.sha.clone())
        .collect();
    if commits.is_empty() {
        return Ok(commits);
    }
    require_clean(&repo.root)?;
    let short: Vec<&str> = commits.iter().map(|c| &c[..c.len().min(12)]).collect();
    let what = match listed.iter().filter(|c| want.contains(&c.sha)).count() {
        1 => listed
            .iter()
            .find(|c| c.sha == commits[0])
            .map(|c| c.subject.clone())
            .unwrap_or_default(),
        n => format!("{n} commits"),
    };
    let msg = format!(
        "Revert slice {slice} work: {what}\n\nReverts {}.\n\nKtesio-Slice: {slice}\nKtesio-Reverted: {}\n",
        short.join(", "),
        short.join(", ")
    );
    revert_keep_records(&repo.root, &commits, &msg).map_err(|what| {
        Error::env(format!(
            "{what} failed (conflict?); nothing was reverted; revert by hand: git revert {}",
            commits.join(" ")
        ))
    })?;
    let mut q = store
        .conn
        .prepare_cached("UPDATE outcomes SET wasted=1 WHERE sha=?1")
        .map_err(st)?;
    for c in &commits {
        q.execute(params![c]).map_err(st)?;
    }
    Ok(commits)
}
