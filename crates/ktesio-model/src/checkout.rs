//! Which checkout git answers for, and what is another one.

use std::path::{Path, PathBuf};

use crate::{Error, Result, git, git_dir};

fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// The git dir the linked worktrees of a repo share, from one of its git
/// dirs.
fn shared(dir: &Path) -> PathBuf {
    std::fs::read_to_string(dir.join("commondir"))
        .map_or_else(|_| dir.to_path_buf(), |c| real(&dir.join(c.trim())))
}

/// Whether the folder `at` is a linked worktree of the repo `root` is in:
/// its own checkout, kept inside this one, as agents do under
/// `.claude/worktrees/`. The git dir its `.git` file names must name that
/// file back (`gitdir`): a copy of the file, or a worktree moved by hand
/// until `git worktree repair`, is none.
pub fn linked_worktree(root: &Path, at: &Path) -> bool {
    let Some(top) = root.ancestors().find(|d| d.join(".git").exists()) else {
        return false;
    };
    let (Some(ours), Some(theirs)) = (git_dir(top), git_dir(at)) else {
        return false;
    };
    let dot = at.join(".git");
    // Full, or from the git dir with `worktree.useRelativePaths`.
    let back = std::fs::read_to_string(theirs.join("gitdir"))
        .is_ok_and(|g| real(&real(&theirs).join(g.trim())) == real(&dot));
    dot.is_file() && back && real(&theirs).parent() == Some(&shared(&real(&ours)).join("worktrees"))
}

/// Other checkouts (main worktree and linked worktrees) sharing the same git
/// repository as `root`, discovered from `.git` metadata without spawning git.
/// Empty when `GIT_*` overrides are set or `root` is not a git checkout root.
pub fn sibling_worktrees(root: &Path) -> Vec<PathBuf> {
    if PLACES.iter().any(|v| std::env::var_os(v).is_some()) {
        return Vec::new();
    }
    let Some(ours) = git_dir(root) else {
        return Vec::new();
    };
    let me = real(root);
    let common = shared(&real(&ours));
    let mut out = Vec::new();
    let mut push = |cand: PathBuf| {
        let c = real(&cand);
        if c != me && c.is_dir() && !out.contains(&c) {
            out.push(c);
        }
    };
    if common.file_name().and_then(|s| s.to_str()) == Some(".git") {
        if let Some(main) = common.parent() {
            if main.join(".git").is_dir() {
                push(main.to_path_buf());
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(common.join("worktrees")) {
        for ent in rd.flatten() {
            let wt_gitdir = ent.path();
            let Ok(back) = std::fs::read_to_string(wt_gitdir.join("gitdir")) else {
                continue;
            };
            let dot = real(&wt_gitdir).join(back.trim());
            if dot.file_name().and_then(|s| s.to_str()) != Some(".git") {
                continue;
            }
            if let Some(wt_root) = dot.parent() {
                if wt_root.join(".git").is_file()
                    && git_dir(wt_root).is_some_and(|d| real(&d) == real(&wt_gitdir))
                {
                    push(wt_root.to_path_buf());
                }
            }
        }
    }
    out
}

/// The inherited variables that say where git reads and writes.
const PLACES: [&str; 5] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
];

/// An error when an inherited variable points git at another checkout than
/// the one `root` is in: every read would come from there, and the commit
/// land there, or be made from that one's index. They are never cleared,
/// since git sets them for a hook of this checkout. One `rev-parse`, only
/// with one set; what git would find without them is read from the `.git`
/// on disk. With no `.git` there, they say where the repo is, and its work
/// tree must hold `root`. The index must be in the checkout's own git dir,
/// where git keeps the one it gives a hook. `GIT_DIR` alone, as git sets it
/// for a hook in a linked worktree, makes git take the folder it runs in
/// for the whole work tree: with the root in a subfolder of the repo that
/// is wrong too, and the error says what to set.
pub fn own_checkout(root: &Path) -> Result<()> {
    let set: Vec<&str> = PLACES
        .into_iter()
        .filter(|v| std::env::var_os(v).is_some())
        .collect();
    if set.is_empty() {
        return Ok(());
    }
    let out = git(
        root,
        &[
            "rev-parse",
            "--absolute-git-dir",
            "--show-toplevel",
            "--git-common-dir",
            "--git-path",
            "index",
            "--git-path",
            "objects",
        ],
    )
    .map_err(|e| {
        Error::env(format!(
            "with {} set in the environment, {e}",
            set.join(" and ")
        ))
    })?;
    let mut lines = out.lines().map(|l| root.join(l));
    let mut next = || lines.next().unwrap_or_default();
    let (dir, top, common) = (real(&next()), real(&next()), real(&next()));
    let (index, objects) = (next(), real(&next()));
    // The file may not be there; the folder it is in is.
    let index = index.parent().map(real).unwrap_or_default();
    let root = real(root);
    let own = match root.ancestors().find(|d| d.join(".git").exists()) {
        Some(at) => {
            let same = git_dir(at).is_some_and(|d| real(&d) == dir);
            let alone = set.contains(&"GIT_DIR") && !set.contains(&"GIT_WORK_TREE");
            if same && at != top && alone {
                return Err(Error::env(format!(
                    "GIT_DIR is set without GIT_WORK_TREE, as in a hook git runs in a linked worktree, so git takes {} for the whole work tree, which is {}. Nothing was read or committed. Run this with `GIT_WORK_TREE='{}'` set",
                    top.display(),
                    at.display(),
                    at.display()
                )));
            }
            same && at == top
        }
        None => root.starts_with(&top),
    };
    let ours = shared(&dir);
    let within = common == ours
        && objects.starts_with(real(&ours.join("objects")))
        && index.starts_with(&dir);
    if own && within {
        return Ok(());
    }
    Err(Error::env(format!(
        "{} in the environment points git at another checkout ({}, git dir {}, index in {}), not at {}: nothing was read or committed. Unset it and run this again",
        set.join(" and "),
        top.display(),
        dir.display(),
        index.display(),
        root.display()
    )))
}
