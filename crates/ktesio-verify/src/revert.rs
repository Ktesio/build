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
    Err(first_line(&String::from_utf8_lossy(&out.stderr)))
}

/// The first line git wrote to stderr (empty when it said nothing),
/// without control characters.
fn first_line(err: &str) -> String {
    let first = err.lines().map(str::trim).find(|l| !l.is_empty());
    first
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect()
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
    /// The commit ran past `[verify] commit_timeout_s` and was stopped.
    Stopped(std::time::Duration),
    /// A step failed and putting tracked files back failed too (git's first
    /// line): the tree may hold part of the revert.
    Stuck(Box<Fail>, String),
}

impl Fail {
    /// One sentence for the person, with git's own words after it.
    pub(crate) fn say(&self) -> String {
        let (what, hint) = match self {
            Fail::Nothing => {
                return "nothing to commit: the commits change nothing outside .ktesio/, or are already reverted".into();
            }
            Fail::Step("git revert", w) => ("git revert failed (conflict?)", w),
            Fail::Step("git commit", w) => ("git commit was refused", w),
            Fail::Step(s, w) => return format!("{s} failed{}", tail(w)),
            Fail::Stopped(limit) => return crate::bounded::stopped(*limit),
            Fail::Stuck(f, w) => {
                return format!("{}; putting the files back failed{}", f.say(), tail(w));
            }
        };
        format!("{what}{}", tail(hint))
    }

    /// What is left in the tree, for the end of an error.
    pub(crate) fn left(&self) -> &'static str {
        match self {
            Fail::Stuck(..) => "the tree may hold part of the revert: check `git status`",
            _ => "nothing was reverted",
        }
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
/// up in the revert, or be cancelled by its abort. Git must be in this
/// checkout.
pub(crate) fn require_clean(root: &Path) -> Result<()> {
    crate::gitread::own_checkout(root)?;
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

/// Refuse, before anything changes, a commit git cannot revert in one go (a
/// merge needs `-m`) and a revert that would overwrite an ignored local file
/// a named commit touches, such as a committed-then-untracked `secret.env`.
pub(crate) fn refuse_unsafe(root: &Path, commits: &[String]) -> Result<()> {
    let mut paths: Vec<String> = Vec::new();
    for c in commits {
        let short = &c[..c.len().min(12)];
        let parents = run(root, &["rev-list", "--parents", "-n1", c]).unwrap_or_default();
        if parents.split_whitespace().count() > 2 {
            return Err(Error::usage(format!(
                "{short} is a merge commit; revert it by hand with -m"
            )));
        }
        let files = run(
            root,
            &["diff-tree", "--no-commit-id", "--name-only", "-r", "-z", c],
        )
        .unwrap_or_default();
        for f in files.split('\0').filter(|f| !f.is_empty()) {
            if !paths.iter().any(|p| p == f) {
                paths.push(f.to_string());
            }
        }
    }
    let mut ignored: Vec<String> = Vec::new();
    for chunk in paths.chunks(256) {
        let mut a = vec![
            "--literal-pathspecs",
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--",
        ];
        a.extend(chunk.iter().map(String::as_str));
        let out = run(root, &a).unwrap_or_default();
        ignored.extend(
            out.split('\0')
                .filter(|f| !f.is_empty())
                .map(|f| f.chars().filter(|c| !c.is_control()).collect::<String>()),
        );
    }
    if ignored.is_empty() {
        return Ok(());
    }
    let more = ignored.len().saturating_sub(3);
    let names: Vec<&str> = ignored.iter().take(3).map(String::as_str).collect();
    Err(Error::usage(format!(
        "the commits touch ignored local files that a revert would overwrite: {}{}; move them aside first",
        names.join(", "),
        if more > 0 {
            format!(" (and {more} more)")
        } else {
            String::new()
        }
    )))
}

/// `git revert --no-commit` over `commits` (newest first), `.ktesio/`
/// restored to exactly HEAD (index and tree), the paths in `add` staged (a
/// record written for this revert; no other `.ktesio/` file is), then one
/// commit with `msg`. On any failure the revert is aborted and tracked
/// state reset to the HEAD recorded first with `reset --merge` (the caller
/// saw it clean; edits made since are kept, or the failure says the reset
/// refused), whether git refused the revert or a hook refused the commit.
/// Untracked files are not touched, the paths in `add` included. Call
/// [`require_clean`] first.
pub(crate) fn revert_keep_records(
    root: &Path,
    commits: &[String],
    msg: &str,
    add: &[&str],
) -> std::result::Result<(), Fail> {
    let head = run(root, &["rev-parse", "HEAD"]).map_err(|w| Fail::Step("git rev-parse", w))?;
    let head = head.trim();
    // Back to HEAD. What `add` staged goes out of the index first, so a
    // record written for this revert stays on disk, untracked: a reset
    // would delete a staged file HEAD lacks. `--merge` keeps tracked edits
    // made meanwhile; when git refuses it, say so rather than discard them.
    let undo = |f: Fail| {
        if !add.is_empty() {
            let mut a = vec!["reset", "-q", "--"];
            a.extend(add);
            let _ = git(root, &a);
        }
        let _ = git(root, &["revert", "--abort"]);
        match run(root, &["reset", "-q", "--merge", head]) {
            Ok(_) => f,
            Err(w) => Fail::Stuck(Box::new(f), w),
        }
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
    let limit = crate::bounded::limit_in(root);
    match crate::bounded::run(root, &["commit", "-q", "-m", msg], "", limit) {
        Ok(crate::bounded::Ended::Done(out)) if out.status.success() => Ok(()),
        Ok(crate::bounded::Ended::Done(out)) => Err(undo(Fail::Step(
            "git commit",
            first_line(&String::from_utf8_lossy(&out.stderr)),
        ))),
        // A post-commit hook hung: the revert is made.
        Ok(crate::bounded::Ended::Stopped {
            landed: Some(true), ..
        }) => Ok(()),
        // Not made, or HEAD unreadable: resetting to `head` drops it either way.
        Ok(crate::bounded::Ended::Stopped { .. }) => Err(undo(Fail::Stopped(limit))),
        Err(e) => Err(undo(Fail::Step("git commit", e.to_string()))),
    }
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
    refuse_unsafe(&repo.root, &commits)?;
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
            "{}; {}; revert by hand: git revert {}",
            f.say(),
            f.left(),
            commits.join(" ")
        )),
    })?;
    let by = git(&repo.root, &["rev-parse", "--short=12", "HEAD"]).unwrap_or_default();
    let by = by.trim();
    let late = |e: Error| {
        Error::env(format!(
            "reverted in {by}, but counting its outcomes as wasted failed: {e}"
        ))
    };
    let mut q = store
        .conn
        .prepare_cached("UPDATE outcomes SET wasted=1 WHERE sha=?1")
        .map_err(|e| late(st(e)))?;
    for c in &commits {
        q.execute(params![c]).map_err(|e| late(st(e)))?;
    }
    Ok(commits)
}
