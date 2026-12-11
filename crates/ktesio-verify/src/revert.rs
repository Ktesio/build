//! Backing code out while the records stay (dec-4sx8xk, dec-8ng09t): the
//! one git sequence `reject --revert` and `plan --close --revert` share.

use std::path::Path;

use ktesio_model::{Error, Repo, Result, git};
use ktesio_store::Store;
use ktesio_store::rusqlite::params;

use crate::st;

/// Run git in `root`; stdout on success, else the first line of its stderr
/// (empty when it said nothing), without control characters.
fn run(root: &Path, args: &[&str]) -> std::result::Result<String, String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let first = err.lines().map(str::trim).find(|l| !l.is_empty());
    Err(first
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect())
}

/// Why `revert_keep_records` stopped. Tree, index and HEAD are back as they
/// were.
#[derive(Debug)]
pub(crate) enum Fail {
    /// The named commits change nothing outside `.ktesio/`, or are already
    /// reverted: there is nothing to commit.
    Nothing,
    /// A git step failed: its name and the first line of git's stderr.
    Step(&'static str, String),
}

impl Fail {
    /// One sentence for the person, with git's own words after it.
    pub(crate) fn say(&self) -> String {
        let (what, hint) = match self {
            Fail::Nothing => {
                return "nothing to commit: the commits change nothing outside .ktesio/, or are already reverted".into();
            }
            Fail::Step("git revert", w) => ("git revert failed (conflict?)", w),
            Fail::Step("git commit", w) => ("git commit was refused (a hook?)", w),
            Fail::Step(s, w) => return format!("{s} failed{}", tail(w)),
        };
        format!("{what}{}", tail(hint))
    }
}

fn tail(why: &str) -> String {
    if why.is_empty() {
        String::new()
    } else {
        format!(": {why}")
    }
}

/// A revert, cherry-pick, merge or rebase the person started and has not
/// finished: `git revert --abort` would cancel it.
fn in_progress(root: &Path) -> Option<&'static str> {
    let dir = git(root, &["rev-parse", "--absolute-git-dir"])?;
    let dir = Path::new(dir.trim());
    [
        ("REVERT_HEAD", "a revert"),
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("MERGE_HEAD", "a merge"),
        ("sequencer", "a cherry-pick or revert sequence"),
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase"),
    ]
    .into_iter()
    .find(|(f, _)| dir.join(f).exists())
    .map(|(_, what)| what)
}

/// Nothing may be in progress and no tracked file changed: either would end
/// up in the revert, or be cancelled by its abort.
pub(crate) fn require_clean(root: &Path) -> Result<()> {
    if let Some(what) = in_progress(root) {
        return Err(Error::usage(format!(
            "{what} is in progress; finish or abort it before reverting"
        )));
    }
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
/// restored to exactly HEAD (index and tree), the paths in `add` staged (a
/// record written for this revert; no other `.ktesio/` file is), then one
/// commit with `msg`. On any failure the revert is aborted and tracked
/// state reset to the HEAD recorded first (the caller saw it clean, so
/// nothing is lost; untracked files are not touched), whether git refused
/// the revert or a hook refused the commit. Call [`require_clean`] first.
pub(crate) fn revert_keep_records(
    root: &Path,
    commits: &[String],
    msg: &str,
    add: &[&str],
) -> std::result::Result<(), Fail> {
    let head = run(root, &["rev-parse", "HEAD"]).map_err(|w| Fail::Step("git rev-parse", w))?;
    let head = head.trim();
    let undo = |f: Fail| {
        let _ = git(root, &["revert", "--abort"]);
        let _ = git(root, &["reset", "-q", "--hard", head]);
        f
    };
    let mut args: Vec<&str> = vec!["revert", "--no-commit"];
    args.extend(commits.iter().map(String::as_str));
    run(root, &args).map_err(|w| undo(Fail::Step("git revert", w)))?;
    // A record the reverted commits deleted comes back, one they added goes:
    // `.ktesio/` ends up exactly as HEAD has it.
    if git(
        root,
        &["diff", "--cached", "--quiet", "HEAD", "--", ".ktesio"],
    )
    .is_none()
    {
        let restore = [
            "restore",
            "--source=HEAD",
            "--staged",
            "--worktree",
            "--",
            ".ktesio",
        ];
        run(root, &restore).map_err(|w| undo(Fail::Step("restoring .ktesio", w)))?;
    }
    if !add.is_empty() {
        let mut a = vec!["add", "--"];
        a.extend(add);
        run(root, &a).map_err(|w| undo(Fail::Step("git add", w)))?;
    }
    if git(root, &["diff", "--cached", "--quiet", "HEAD"]).is_some() {
        return Err(undo(Fail::Nothing));
    }
    run(root, &["commit", "-q", "-m", msg]).map_err(|w| undo(Fail::Step("git commit", w)))?;
    Ok(())
}

/// Revert exactly the named commits of `slice` (full shas or prefixes),
/// newest first, in one commit with `Ktesio-Slice:` and `Ktesio-Reverted:`
/// trailers, and count their outcomes as wasted. Refuses, changing nothing,
/// a slice this store does not know, a sha that is no commit of the slice or
/// that a revert already names, a dirty tracked tree, a revert or merge in
/// progress, and a revert that fails. The full shas reverted, newest first.
pub fn revert_slice(
    repo: &Repo,
    store: &Store,
    slice: &str,
    shas: &[String],
) -> Result<Vec<String>> {
    let known = store
        .conn
        .prepare_cached("SELECT 1 FROM slices WHERE id=?1")
        .and_then(|mut q| q.exists([slice]))
        .map_err(st)?;
    if !known {
        return Err(Error::usage(format!("unknown slice {slice}")));
    }
    let history = ktesio_model::slice_history(&repo.root, slice);
    let listed = &history.commits;
    let mut want = Vec::new();
    for s in shas {
        let spec = format!("{s}^{{commit}}");
        let full = if s.starts_with('-') || s.is_empty() {
            None
        } else {
            git(&repo.root, &["rev-parse", "--verify", "--quiet", &spec])
        };
        let Some(full) = full.map(|f| f.trim().to_string()) else {
            return Err(Error::usage(format!("unknown or ambiguous commit {s}")));
        };
        let short = &full[..full.len().min(12)];
        if let Some(r) = history.reverted.iter().find(|r| r.sha == full) {
            return Err(Error::usage(format!(
                "{short} is already reverted by {}",
                &r.by[..r.by.len().min(12)]
            )));
        }
        if !listed.iter().any(|c| c.sha == full) {
            return Err(Error::usage(format!(
                "{short} is not a commit of slice {slice}; `ktb plan --close {slice}` lists them"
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
    let what = match commits.len() {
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
    // No `.ktesio/` file is staged: the commit holds code only.
    revert_keep_records(&repo.root, &commits, &msg, &[]).map_err(|f| match f {
        Fail::Nothing => Error::usage(f.say()),
        f => Error::env(format!(
            "{}; nothing was reverted; revert by hand: git revert {}",
            f.say(),
            commits.join(" ")
        )),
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
