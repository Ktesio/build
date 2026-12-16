//! The git reads verify's verdict, cache key, scope and commit rest on. A
//! git that fails, is missing or refuses the checkout is an error with
//! git's own words, never an empty answer.

use std::path::Path;

use ktesio_model::{Error, Result};

/// Whether `root` is in a git checkout: a `.git` at or above it, or a
/// `GIT_DIR`. Without one there is nothing for git to say; with one, a git
/// that fails is a fault.
pub(crate) fn in_git(root: &Path) -> bool {
    std::env::var_os("GIT_DIR").is_some()
        || root
            .ancestors()
            .any(|d| d.join(".git").symlink_metadata().is_ok())
}

/// An error when an inherited `GIT_DIR` or `GIT_WORK_TREE` points git at
/// another checkout than the one `root` is in: every read would come from
/// there, and the commit land there. They are never cleared, since git sets
/// them for a hook of this checkout. One `rev-parse`, only with one set;
/// what git would find without them is read from the `.git` on disk. With no
/// `.git` there, they say where the repo is, and its work tree must hold
/// `root`.
pub(crate) fn own_checkout(root: &Path) -> Result<()> {
    let set: Vec<&str> = ["GIT_DIR", "GIT_WORK_TREE"]
        .into_iter()
        .filter(|v| std::env::var_os(v).is_some())
        .collect();
    if set.is_empty() {
        return Ok(());
    }
    let set = set.join(" and ");
    let out = read(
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
        Some(at) => crate::bounded::git_dir(at).is_some_and(|d| real(&d) == dir) && at == top,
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

/// Run git in `root`; its stdout, or an error when it exits non-zero.
pub(crate) fn read(root: &Path, args: &[&str]) -> Result<String> {
    let out = output(root, args)?;
    crate::checked(args, out)
}

/// [`read`] for a command whose exit 1 means "there is none" (`rev-parse
/// -q --verify`, `grep`): `None` then.
pub(crate) fn find(root: &Path, args: &[&str]) -> Result<Option<String>> {
    let out = output(root, args)?;
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    crate::checked(args, out).map(Some)
}

fn output(root: &Path, args: &[&str]) -> Result<std::process::Output> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| {
            Error::env(format!(
                "git {} did not start: {e}; is git on PATH?",
                name(args)
            ))
        })
}

/// The subcommand `args` run, past any `-c name=value`.
pub(crate) fn name<'a>(args: &[&'a str]) -> &'a str {
    let mut at = 0;
    while args.get(at) == Some(&"-c") {
        at += 2;
    }
    args.get(at).copied().unwrap_or_default()
}
