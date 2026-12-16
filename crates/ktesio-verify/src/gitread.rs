//! Which checkout git answers for.

use std::path::Path;

use ktesio_model::{Error, Result, git};

/// An error when an inherited `GIT_DIR` or `GIT_WORK_TREE` points git at
/// another checkout than the one `root` is in: every read would come from
/// there, and the commit land there. They are never cleared, since git sets
/// them for a hook of this checkout. One `rev-parse`, only with one set;
/// what git would find without them is read from the `.git` on disk. With no
/// `.git` there, they say where the repo is, and its work tree must hold
/// `root`. `GIT_DIR` alone, as git sets it for a hook in a linked worktree,
/// makes git take the folder it runs in for the whole work tree: with the
/// root in a subfolder of the repo that is wrong too, and the error says
/// what to set.
pub(crate) fn own_checkout(root: &Path) -> Result<()> {
    let set: Vec<&str> = ["GIT_DIR", "GIT_WORK_TREE"]
        .into_iter()
        .filter(|v| std::env::var_os(v).is_some())
        .collect();
    if set.is_empty() {
        return Ok(());
    }
    let set = set.join(" and ");
    let out = git(
        root,
        &["rev-parse", "--absolute-git-dir", "--show-toplevel"],
    )
    .map_err(|e| Error::env(format!("with {set} set in the environment, {e}")))?;
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut lines = out.lines().map(|l| real(Path::new(l)));
    let (dir, top) = (
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
    );
    let root = real(root);
    let own = match root.ancestors().find(|d| d.join(".git").exists()) {
        Some(at) => {
            let same = ktesio_model::git_dir(at).is_some_and(|d| real(&d) == dir);
            if same && at != top && set == "GIT_DIR" {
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
    if own {
        return Ok(());
    }
    Err(Error::env(format!(
        "{set} in the environment points git at another checkout ({}, git dir {}), not at {}: nothing was read or committed. Unset it and run this again",
        top.display(),
        dir.display(),
        root.display()
    )))
}
