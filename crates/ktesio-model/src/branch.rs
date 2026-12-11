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

/// A commit of a slice, as `plan --close` lists it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SliceCommit {
    pub sha: String,
    pub subject: String,
    /// Its `Ktesio-Task:` trailer; empty when it has none.
    pub task: String,
}

/// The commits reachable from HEAD whose trailer paragraph has the line
/// `Ktesio-Slice: <slice>` exactly, newest first. A commit that reverts
/// slice work (it carries `Ktesio-Reverted:`) is not one of the slice's own.
pub fn slice_commits(root: &Path, slice: &str) -> Vec<SliceCommit> {
    let Some(out) = git(root, &["log", "--format=%x01%H%x00%s%x00%B", "HEAD"]) else {
        return Vec::new();
    };
    parse_slice_commits(&out, slice)
}

/// [`slice_commits`] over `git log`'s output: each commit after a `\x01`
/// as sha, subject and message, split by NULs.
fn parse_slice_commits(out: &str, slice: &str) -> Vec<SliceCommit> {
    let mut v = Vec::new();
    for c in out.split('\u{1}').filter(|c| !c.is_empty()) {
        let mut f = c.splitn(3, '\0');
        let (Some(sha), Some(subject), Some(msg)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        let lines: Vec<&str> = last_paragraph(msg).lines().map(str::trim).collect();
        let key = |k: &'static str| {
            lines
                .iter()
                .filter_map(move |l| l.strip_prefix(k))
                .map(str::trim)
        };
        if !key("Ktesio-Slice:").any(|s| s == slice) || key("Ktesio-Reverted:").next().is_some() {
            continue;
        }
        v.push(SliceCommit {
            sha: sha.trim().to_string(),
            subject: subject.to_string(),
            task: key("Ktesio-Task:").next().unwrap_or_default().to_string(),
        });
    }
    v
}

/// A task this branch's commits carry, for a checkout whose run state
/// lacks it (the slice was planned in another worktree or clone).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BranchTask {
    pub id: String,
    pub slice: String,
    pub intent: String,
    /// Its goal as its first commit put it: the body before the trailers,
    /// else the subject without a `type(scope): ` prefix.
    pub goal: String,
    /// The conventional type of that subject (`fix`, `docs`...), if any.
    pub kind: String,
    pub asms: Vec<String>,
    /// Every file the slice's commits on this branch changed: the scope
    /// of a follow-up, as the done tasks' files are where it was planned.
    pub files: Vec<String>,
}

/// Task `id` as this branch's own commits have it (those `status` reads
/// for `review`): `None` on `main` or `master`, when no default-branch
/// ref exists, or when no commit past them names it.
pub fn task(root: &Path, id: &str) -> Option<BranchTask> {
    if !is_id(id, "tsk-") || skip(root) {
        return None;
    }
    let mut a = vec![
        "-c",
        "core.quotePath=false",
        "log",
        "-z",
        "--format=%x01%B%x02",
        "--name-only",
        "HEAD",
        "--grep=Ktesio-Slice:",
        "--not",
    ];
    a.extend(BASES);
    parse_task(&git(root, &a)?, id)
}

/// Conventional commit types: a subject's `type: ` prefix is one of these.
const TYPES: &[&str] = &[
    "feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert",
];

/// [`task`] over `git log -z`'s output: each commit's message after
/// `\x01`, then `\x02`, a NUL and a newline, and its changed files, each
/// ending in a NUL; newest commit first.
fn parse_task(out: &str, id: &str) -> Option<BranchTask> {
    let commits: Vec<(&str, &str)> = out
        .split('\u{1}')
        .filter_map(|c| c.split_once('\u{2}'))
        .collect();
    let value = |msg: &str, key: &str| -> Vec<String> {
        last_paragraph(msg)
            .lines()
            .filter_map(|l| l.strip_prefix(key))
            .map(|v| v.trim().to_string())
            .collect()
    };
    // Oldest first: the task's first commit says its goal.
    let mine: Vec<&str> = commits
        .iter()
        .rev()
        .map(|c| c.0)
        .filter(|m| value(m, "Ktesio-Task:").iter().any(|t| t == id))
        .collect();
    // The task's own commit, not a follow-up to it: with only follow-ups
    // here, the task itself is on the default branch already.
    let follow_up = format!("Follow-up to {id},");
    let first = *mine.iter().find(|m| {
        !m.split_once("\n\n")
            .is_some_and(|(_, b)| b.starts_with(&follow_up))
    })?;
    let slice = value(first, "Ktesio-Slice:")
        .into_iter()
        .find(|s| is_slice(s))?;
    let mut t = BranchTask {
        id: id.to_string(),
        intent: mine
            .iter()
            .flat_map(|m| value(m, "Ktesio-Intent:"))
            .find(|i| is_id(i, "int-"))
            .unwrap_or_default(),
        ..Default::default()
    };
    for m in &mine {
        for a in value(m, "Ktesio-Assumption:") {
            if is_id(&a, "asm-") && !t.asms.contains(&a) {
                t.asms.push(a);
            }
        }
    }
    let msg = first.trim();
    let (subject, rest) = msg.split_once("\n\n").unwrap_or((msg, ""));
    let subject = subject.trim();
    // `fix(scope)!: goal` gives `fix` and `goal`.
    let typed = subject.split_once(": ").and_then(|(p, s)| {
        let k = p.split(['(', '!']).next().unwrap_or("");
        TYPES.contains(&k).then_some((k, s.trim()))
    });
    let (kind, plain) = typed.map_or((String::new(), subject), |(k, s)| (k.to_string(), s));
    // The body before the trailer paragraph holds the whole goal when the
    // subject cut it.
    let body = rest
        .trim_end()
        .rsplit_once("\n\n")
        .map_or("", |(b, _)| b)
        .trim();
    t.goal = if body.is_empty() || body.starts_with("Follow-up to ") {
        plain.to_string()
    } else {
        body.to_string()
    };
    t.kind = kind;
    for (m, names) in &commits {
        if value(m, "Ktesio-Slice:").contains(&slice) {
            let names = names.strip_prefix("\0\n").unwrap_or(names);
            for f in names.split('\0') {
                // `*` would read as a glob in the scope.
                if !f.is_empty() && !f.contains('*') && !t.files.iter().any(|x| x == f) {
                    t.files.push(f.to_string());
                }
            }
        }
    }
    if t.files.is_empty() {
        // No scope to give: an empty one would let a follow-up take every
        // change in the tree.
        return None;
    }
    t.files.sort();
    t.slice = slice;
    Some(t)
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

    /// int-4scabw#ac1, int-4scabw#ac2: a task from the branch's log, newest
    /// first: its slice, intent and assumptions, the goal its first commit
    /// gave, and every file of its slice's commits.
    #[test]
    fn a_task_from_the_branch() {
        let log = "\u{1}fix: follow-up in b.rs: add b\n\nFollow-up to tsk-bbbbbb, which was done before this commit. The task's goal:\n\nAdd b\n\nKtesio-Task: tsk-bbbbbb\nKtesio-Slice: slc-aaaaaa\n\u{2}\0\nsrc/b2.rs\0\0\
\u{1}feat(ui)!: add b\n\nKtesio-Task: tsk-bbbbbb\nKtesio-Slice: slc-aaaaaa\nKtesio-Intent: int-aaaaaa\nKtesio-Assumption: asm-aaaaaa\n\u{2}\0\nsrc/b.rs\0\0\
\u{1}feat: other slice\n\nKtesio-Task: tsk-cccccc\nKtesio-Slice: slc-cccccc\n\u{2}\0\nsrc/c.rs\0\0\
\u{1}fix: a long goal cut…\n\nA long goal\nover two lines\n\nKtesio-Task: tsk-aaaaaa\nKtesio-Slice: slc-aaaaaa\nKtesio-Intent: int-aaaaaa\n\u{2}\0\nsrc/a.rs\0 odd\tname \0docs/*.md\0\0";
        let b = parse_task(log, "tsk-bbbbbb").unwrap();
        assert_eq!(
            (
                b.slice.as_str(),
                b.intent.as_str(),
                b.goal.as_str(),
                b.kind.as_str()
            ),
            ("slc-aaaaaa", "int-aaaaaa", "add b", "feat")
        );
        assert_eq!(b.asms, ["asm-aaaaaa"]);
        assert_eq!(
            b.files,
            [" odd\tname ", "src/a.rs", "src/b.rs", "src/b2.rs"]
        );
        let a = parse_task(log, "tsk-aaaaaa").unwrap();
        assert_eq!(
            (a.goal.as_str(), a.kind.as_str()),
            ("A long goal\nover two lines", "fix")
        );
        assert!(parse_task(log, "tsk-dddddd").is_none());
        // A subject with no type keeps its words; an id in prose is no trailer.
        let plain = "\u{1}update: b\n\nKtesio-Task: tsk-bbbbbb\nKtesio-Slice: slc-aaaaaa\n\u{2}\0\nb\0\0\u{1}x tsk-dddddd\n\nKtesio-Slice: slc-aaaaaa\n\u{2}\0\n";
        let p = parse_task(plain, "tsk-bbbbbb").unwrap();
        assert_eq!((p.goal.as_str(), p.kind.as_str()), ("update: b", ""));
        assert!(parse_task(plain, "tsk-dddddd").is_none());
        // Only follow-ups here: the task is on the default branch. No
        // files: no scope to give.
        let only = "\u{1}fix: follow-up in a: b\n\nFollow-up to tsk-bbbbbb, which was done before this commit.\n\nKtesio-Task: tsk-bbbbbb\nKtesio-Slice: slc-aaaaaa\n\u{2}\0\na\0\0";
        assert!(parse_task(only, "tsk-bbbbbb").is_none());
        let empty = "\u{1}fix: b\n\nKtesio-Task: tsk-bbbbbb\nKtesio-Slice: slc-aaaaaa\n\u{2}\0\n";
        assert!(parse_task(empty, "tsk-bbbbbb").is_none());
        assert!(task(Path::new("."), "tsk-../x").is_none());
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

    #[test]
    fn slice_commits_match_the_trailer_line_exactly() {
        let log = "\u{1}aaa\0feat: c\0feat: c\n\nKtesio-Task: tsk-cccccc\nKtesio-Slice: slc-bbbbbb\n\
\u{1}bbb\0fix: prose\0fix: prose\n\nKtesio-Slice: slc-bbbbbb is named here\n\nbody\n\
\u{1}ccc\0feat: b\0feat: b\n\nKtesio-Slice: slc-bbbbbb\nRefs ABC-12\n\
\u{1}ddd\0feat: x\0feat: x\n\nKtesio-Slice: slc-bbbbbbb\n\
\u{1}eee\0Revert slice work\0Revert slice work\n\nKtesio-Slice: slc-bbbbbb\nKtesio-Reverted: ccc\n";
        let v = parse_slice_commits(log, "slc-bbbbbb");
        let shas: Vec<&str> = v.iter().map(|c| c.sha.as_str()).collect();
        assert_eq!(shas, ["aaa", "ccc"]);
        assert_eq!(
            (v[0].subject.as_str(), v[0].task.as_str()),
            ("feat: c", "tsk-cccccc")
        );
        assert_eq!(v[1].task, "");
    }
}
