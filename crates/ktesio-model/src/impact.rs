//! What a decision shaped: the commits on HEAD made since it was written
//! that touch its paths. Read-only; `record` shows it when a decision is
//! superseded, so the person sees what the new direction must revisit.

use serde::Serialize;

use crate::error::Result;
use crate::record::{Kind, Repo};
use crate::util::git;

/// Commits listed per superseded decision; the rest are counted in `more`.
pub const MAX_COMMITS: usize = 50;

/// One commit that built on a decision.
#[derive(Debug, Clone, Serialize)]
pub struct BuiltCommit {
    pub sha: String,
    pub subject: String,
    /// The `Ktesio-Task:` trailer of the message; empty without one.
    pub task: String,
}

/// What was built on one superseded decision.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BuiltOn {
    pub id: String,
    /// Newest first, at most `MAX_COMMITS`.
    pub commits: Vec<BuiltCommit>,
    /// Commits left out of `commits`.
    #[serde(skip_serializing_if = "is_zero")]
    pub more: usize,
    /// Unfinished tasks of this checkout whose files fall under the
    /// decision's paths; filled by the caller that can read the run state.
    pub tasks: Vec<String>,
    /// The decision's own paths, for matching tasks. Not part of the reply.
    #[serde(skip)]
    pub paths: Vec<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A pathspec for `p`: a glob needs git's glob magic (and its folder form,
/// as `path_matches` reads `src/*` as also covering what is below), any
/// other path is taken literally, as a file or a folder.
fn pathspecs(paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for p in paths {
        let p = p.trim_start_matches("./").trim_end_matches('/');
        if p.is_empty() {
            continue;
        }
        if p.contains('*') {
            out.push(format!(":(top,glob){p}"));
            out.push(format!(":(top,glob){p}/**"));
        } else {
            out.push(format!(":(top,literal){p}"));
        }
    }
    out
}

/// The `Ktesio-Task:` id in the last paragraph of a commit message.
fn task_of(msg: &str) -> String {
    let last = msg.trim().rsplit("\n\n").next().unwrap_or("");
    last.lines()
        .find_map(|l| l.strip_prefix("Ktesio-Task:"))
        .map(|t| t.trim().chars().filter(|c| !c.is_control()).collect())
        .unwrap_or_default()
}

/// Commits reachable from HEAD made on or after `since` (a `YYYY-MM-DD`
/// date) that touch `paths`, newest first, and how many more there were.
/// A repo without commits, or without git, has none.
fn commits(repo: &Repo, since: &str, paths: &[String]) -> (Vec<BuiltCommit>, usize) {
    let specs = pathspecs(paths);
    if specs.is_empty() {
        return (Vec::new(), 0);
    }
    let since = (!since.is_empty()).then(|| format!("--since={since}T00:00:00Z"));
    let run = |head: &[&str], tail: &[String]| {
        let mut args: Vec<&str> = vec!["log", "--topo-order", "--no-show-signature"];
        args.extend_from_slice(head);
        args.extend(since.as_deref());
        args.push("--");
        args.extend(tail.iter().map(String::as_str));
        git(&repo.root, &args)
    };
    let cap = format!("-n{MAX_COMMITS}");
    let Some(out) = run(&["-z", &cap, "--format=%H%x1f%s%x1f%B"], &specs) else {
        return (Vec::new(), 0);
    };
    let found: Vec<BuiltCommit> = out
        .split('\0')
        .filter_map(|c| {
            let mut f = c.trim_start_matches('\n').splitn(3, '\x1f');
            let (sha, subject, msg) = (f.next()?, f.next()?, f.next()?);
            Some(BuiltCommit {
                sha: sha.to_string(),
                subject: subject.chars().filter(|c| !c.is_control()).collect(),
                task: task_of(msg),
            })
        })
        .collect();
    let more = if found.len() == MAX_COMMITS {
        // Counting is one cheap walk, and only for a path with this many.
        let mut args = vec!["rev-list", "--count", "HEAD"];
        let s;
        if let Some(x) = since.as_deref() {
            s = x.to_string();
            args.push(&s);
        }
        args.push("--");
        args.extend(specs.iter().map(String::as_str));
        git(&repo.root, &args)
            .and_then(|n| n.trim().parse::<usize>().ok())
            .map_or(0, |n| n.saturating_sub(found.len()))
    } else {
        0
    };
    (found, more)
}

/// For each decision in `superseded`, the commits built on it. Ids that are
/// not decisions are left out; the unfinished tasks are for the caller to
/// fill from `paths`.
pub fn built_on(repo: &Repo, superseded: &[String]) -> Result<Vec<BuiltOn>> {
    let (all, _) = repo.load(&[Kind::Decision])?;
    let mut out = Vec::new();
    for id in superseded {
        let Some(d) = all.iter().find(|r| &r.meta.id == id) else {
            continue;
        };
        let (commits, more) = commits(repo, &d.meta.created, &d.meta.paths);
        out.push(BuiltOn {
            id: id.clone(),
            commits,
            more,
            tasks: Vec::new(),
            paths: d.meta.paths.clone(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailer_is_read_from_the_last_paragraph_only() {
        assert_eq!(
            task_of("a\n\nKtesio-Task: tsk-abc123\nKtesio-Intent: int-x\n"),
            "tsk-abc123"
        );
        assert_eq!(task_of("Ktesio-Task: tsk-abc123\n\nbody\n"), "");
        assert_eq!(task_of("subject only\n"), "");
    }

    #[test]
    fn globs_get_magic_and_paths_stay_literal() {
        let p = pathspecs(&["src/a.rs".into(), "web/*.ts".into(), String::new()]);
        assert_eq!(
            p,
            [
                ":(top,literal)src/a.rs",
                ":(top,glob)web/*.ts",
                ":(top,glob)web/*.ts/**"
            ]
        );
    }
}
