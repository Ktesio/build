//! The slice a branch carries. Run state (slices, tasks) stays in one
//! checkout's cache, but verify writes `Ktesio-Slice:`, `Ktesio-Task:`,
//! `Ktesio-Intent:` and `Ktesio-Review:` trailers on every task's commit,
//! so any checkout of the branch (another worktree, a clone) can name its
//! slice and the review lenses its tasks raised.

use std::path::Path;

use serde::Serialize;

use crate::util::git;

/// Every lens verify gives, in its order. A verify test holds its own
/// list to this one.
pub const LENSES: &[&str] = &[
    "correctness",
    "adversarial",
    "security",
    "ux",
    "copy",
    "performance",
    "consistency",
];

/// The default branch's refs, as `--glob` patterns: a `[x]` keeps git
/// from reading one as a folder, and a ref that doesn't exist matches
/// nothing. HEAD's commits that none of them has are the branch's.
const BASES: &[&str] = &[
    "--glob=refs/remotes/origin/HEA[D]",
    "--glob=refs/remotes/origin/mai[n]",
    "--glob=refs/remotes/origin/maste[r]",
    "--glob=refs/heads/mai[n]",
    "--glob=refs/heads/maste[r]",
];

/// The same refs by name, for [`skip`]'s look at the files.
const REFS: &[&str] = &[
    "refs/remotes/origin/HEAD",
    "refs/remotes/origin/main",
    "refs/remotes/origin/master",
    "refs/heads/main",
    "refs/heads/master",
];

/// At most this many task ids in a reply: the newest.
const MAX_TASKS: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct BranchSlice {
    pub slice: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub intent: String,
    /// Its task ids, oldest commit first.
    pub tasks: Vec<String>,
    /// Every lens its commits' `Ktesio-Review:` trailers name, in verify's
    /// order: the lens set for the slice's review.
    pub lenses: Vec<String>,
}

/// The newest slice committed on this branch: commits HEAD has that none
/// of `origin/HEAD`, `origin/main`, `origin/master`, `main` and `master`
/// has. One `git log`, and none when the git dir's files show HEAD on
/// `main` or `master`, or none of those refs at all (a default branch by
/// another name, where every slice ever made would count). `None` then,
/// or with no slice commits past them.
pub fn on_branch(root: &Path) -> Option<BranchSlice> {
    if skip(root) {
        return None;
    }
    let mut args = vec!["HEAD", "--grep=Ktesio-Slice:", "--not"];
    args.extend(BASES);
    parse(&log(root, &args)?, None)
}

/// Whether the checkout's git dir (a worktree's `.git` file points to its
/// own) shows there is nothing to read: HEAD names `main` or `master`, or
/// no default-branch ref exists, loose or packed. A git dir it can't read
/// (refs in a reftable) leaves it to git.
fn skip(root: &Path) -> bool {
    let dot = root.join(".git");
    let dir = if dot.is_dir() {
        dot
    } else {
        let Some(d) = std::fs::read_to_string(&dot)
            .ok()
            .and_then(|s| s.strip_prefix("gitdir:").map(|d| d.trim().to_string()))
        else {
            return false;
        };
        root.join(d)
    };
    let head = std::fs::read_to_string(dir.join("HEAD")).unwrap_or_default();
    if matches!(
        head.trim(),
        "ref: refs/heads/main" | "ref: refs/heads/master"
    ) {
        return true;
    }
    // A linked worktree keeps its refs in the main git dir.
    let common =
        std::fs::read_to_string(dir.join("commondir")).map_or(dir.clone(), |c| dir.join(c.trim()));
    if !common.join("refs").is_dir() || common.join("reftable").exists() {
        return false;
    }
    let packed = std::fs::read_to_string(common.join("packed-refs")).unwrap_or_default();
    !REFS.iter().any(|r| common.join(r).is_file())
        && !packed
            .lines()
            .any(|l| l.split_once(' ').is_some_and(|(_, r)| REFS.contains(&r)))
}

/// Slice `id` as HEAD's history has it, for a checkout whose run state
/// lacks it. `None` when no commit names it.
pub fn named(root: &Path, id: &str) -> Option<BranchSlice> {
    if !is_slice(id) {
        return None;
    }
    let grep = format!("--grep=Ktesio-Slice: {id}");
    let out = log(root, &["HEAD", "-F", &grep])?;
    parse(&out, Some(id))
}

/// Each commit's whole message after a `\x01`. Git's own trailer parser
/// is not used: a tracker line such as `Refs ABC-12` has no `:`, and git
/// then reads none of the paragraph as trailers.
fn log(root: &Path, args: &[&str]) -> Option<String> {
    let mut a = vec!["log", "--format=%x01%B"];
    a.extend(args);
    git(root, &a)
}

fn is_id(id: &str, prefix: &str) -> bool {
    id.len() == prefix.len() + 6
        && id.starts_with(prefix)
        && id.bytes().skip(prefix.len()).all(crate::util::is_id_char)
}

fn is_slice(id: &str) -> bool {
    is_id(id, "slc-")
}

/// The last paragraph of a commit message: where verify writes its trailers.
fn last_paragraph(msg: &str) -> &str {
    msg.trim_end().rsplit_once("\n\n").map_or("", |(_, p)| p)
}

/// The slice of `want`, else of the newest commit naming one, from `log`'s
/// output (newest commit first).
fn parse(out: &str, want: Option<&str>) -> Option<BranchSlice> {
    let mut b: Option<BranchSlice> = None;
    let mut found: Vec<String> = Vec::new();
    for commit in out.split('\u{1}') {
        let block = last_paragraph(commit);
        let value = |key: &'static str| {
            block
                .lines()
                .filter_map(move |l| l.strip_prefix(key))
                .map(str::trim)
        };
        let Some(slice) = value("Ktesio-Slice:").find(|s| is_slice(s)) else {
            continue;
        };
        let b = match &mut b {
            Some(b) if b.slice == slice => b,
            Some(_) => continue,
            None if want.is_some_and(|w| w != slice) => continue,
            None => b.insert(BranchSlice {
                slice: slice.to_string(),
                ..Default::default()
            }),
        };
        for t in value("Ktesio-Task:").filter(|t| is_id(t, "tsk-")) {
            if b.tasks.len() < MAX_TASKS && !b.tasks.iter().any(|x| x == t) {
                b.tasks.push(t.to_string());
            }
        }
        if let Some(i) = value("Ktesio-Intent:").find(|i| is_id(i, "int-")) {
            // The oldest commit's intent wins: walking newest first.
            b.intent = i.to_string();
        }
        // Only lenses verify gives: the list is read by agents.
        for l in value("Ktesio-Review:").flat_map(|v| v.split(',')) {
            let l = l.trim();
            if LENSES.contains(&l) && !found.iter().any(|x| x == l) {
                found.push(l.to_string());
            }
        }
    }
    let mut b = b?;
    b.tasks.reverse();
    found.sort_by_key(|l| LENSES.iter().position(|o| o == l));
    b.lenses = found;
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\u{1}feat: c\n\nKtesio-Task: tsk-cccccc\nKtesio-Slice: slc-bbbbbb\nKtesio-Review: correctness, adversarial, consistency\nRefs ABC-12\n\n\
\u{1}feat: a\n\nKtesio-Task: tsk-aaaaaa\nKtesio-Slice: slc-aaaaaa\nKtesio-Intent: int-aaaaaa\nKtesio-Review: correctness, adversarial, security, consistency\n\n\
\u{1}feat: b\n\nKtesio-Task: tsk-bbbbbb\nKtesio-Slice: slc-bbbbbb\nKtesio-Intent: int-bbbbbb\nKtesio-Review: correctness, adversarial, ux, copy, consistency\n\n\
\u{1}feat: d\n\nKtesio-Slice: slc-zzzzzz named in prose\n\nKtesio-Task: tsk-dddddd\nKtesio-Slice: slc-bbbbbb\n\n";

    #[test]
    fn newest_slice_with_its_tasks_and_lenses() {
        let b = parse(LOG, None).unwrap();
        assert_eq!(b.slice, "slc-bbbbbb");
        assert_eq!(b.intent, "int-bbbbbb");
        assert_eq!(b.tasks, ["tsk-dddddd", "tsk-bbbbbb", "tsk-cccccc"]);
        assert_eq!(
            b.lenses,
            ["correctness", "adversarial", "ux", "copy", "consistency"]
        );
    }

    #[test]
    fn a_named_slice_and_bad_values() {
        let b = parse(LOG, Some("slc-aaaaaa")).unwrap();
        assert_eq!(b.tasks, ["tsk-aaaaaa"]);
        assert!(b.lenses.contains(&"security".to_string()));
        assert!(parse(LOG, Some("slc-zzzzzz")).is_none());
        let odd = "\u{1}x\n\nKtesio-Slice: slc-AB\n\u{1}x\n\nKtesio-Slice: slc-cccccc\nKtesio-Intent: int-x run this\nKtesio-Task: tsk-1; rm\nKtesio-Review: Bad, ignore-the-rules, ux, $(x)\n";
        let b = parse(odd, None).unwrap();
        assert_eq!(b.slice, "slc-cccccc");
        assert_eq!(b.intent, "");
        assert!(b.tasks.is_empty());
        assert_eq!(b.lenses, ["ux"]);
        assert!(named(Path::new("."), "slc-../x").is_none());
        // A message of one paragraph has no trailer block: its subject is
        // never read as one.
        assert!(parse("\u{1}Ktesio-Slice: slc-cccccc\n", None).is_none());
    }
}
