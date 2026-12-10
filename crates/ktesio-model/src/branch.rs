//! The slice a branch carries. Run state (slices, tasks) stays in one
//! checkout's cache, but verify writes `Ktesio-Slice:`, `Ktesio-Task:`,
//! `Ktesio-Intent:` and `Ktesio-Review:` trailers on every task's commit,
//! so any checkout of the branch (another worktree, a clone) can name its
//! slice and the review lenses its tasks raised.

use std::path::Path;

use serde::Serialize;

use crate::util::git;

/// Verify's lens order; a lens it does not know goes last.
const ORDER: &[&str] = &[
    "correctness",
    "adversarial",
    "security",
    "ux",
    "copy",
    "performance",
    "consistency",
];

/// Refs taken for the default branch, first that exists.
const BASES: &[&str] = &[
    "refs/remotes/origin/HEAD",
    "refs/heads/main",
    "refs/heads/master",
];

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

/// The newest slice committed on this branch: commits HEAD has that the
/// default branch (`origin/HEAD`, else `main`, else `master`) lacks. `None`
/// with no default branch, on it, or with no slice commits past it.
pub fn on_branch(root: &Path) -> Option<BranchSlice> {
    let mut args = vec!["for-each-ref", "--format=%(refname)"];
    args.extend(BASES);
    let refs = git(root, &args)?;
    let base = BASES.iter().find(|b| refs.lines().any(|l| l == **b))?;
    let not = format!("^{base}");
    let out = log(root, &["HEAD", &not, "--grep=Ktesio-Slice:"])?;
    parse(&out, None)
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

fn log(root: &Path, args: &[&str]) -> Option<String> {
    let mut a = vec![
        "log",
        "--format=%x01%(trailers:key=Ktesio-Slice,key=Ktesio-Task,key=Ktesio-Intent,key=Ktesio-Review,unfold)",
    ];
    a.extend(args);
    git(root, &a)
}

fn is_slice(id: &str) -> bool {
    id.len() == 10 && id.starts_with("slc-") && id.bytes().skip(4).all(crate::util::is_id_char)
}

/// The slice of `want`, else of the newest commit naming one, from `log`'s
/// output (newest commit first).
fn parse(out: &str, want: Option<&str>) -> Option<BranchSlice> {
    let mut b: Option<BranchSlice> = None;
    let mut found: Vec<String> = Vec::new();
    for commit in out.split('\u{1}') {
        let value = |key: &'static str| {
            commit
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
        for t in value("Ktesio-Task:").filter(|t| t.starts_with("tsk-")) {
            if !b.tasks.iter().any(|x| x == t) {
                b.tasks.push(t.to_string());
            }
        }
        if let Some(i) = value("Ktesio-Intent:").find(|i| !i.is_empty()) {
            // The oldest commit's intent wins: walking newest first.
            b.intent = i.to_string();
        }
        for l in value("Ktesio-Review:").flat_map(|v| v.split(',')) {
            let l = l.trim();
            let word = !l.is_empty() && l.bytes().all(|c| c.is_ascii_lowercase() || c == b'-');
            if word && !found.iter().any(|x| x == l) {
                found.push(l.to_string());
            }
        }
    }
    let mut b = b?;
    b.tasks.reverse();
    let rank = |l: &String| ORDER.iter().position(|o| o == l).unwrap_or(ORDER.len());
    found.sort_by_key(rank);
    b.lenses = found;
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\u{1}Ktesio-Task: tsk-cccccc\nKtesio-Slice: slc-bbbbbb\nKtesio-Review: correctness, adversarial, consistency\n\n\
\u{1}Ktesio-Task: tsk-aaaaaa\nKtesio-Slice: slc-aaaaaa\nKtesio-Intent: int-aaaaaa\nKtesio-Review: correctness, adversarial, security, consistency\n\n\
\u{1}Ktesio-Task: tsk-bbbbbb\nKtesio-Slice: slc-bbbbbb\nKtesio-Intent: int-bbbbbb\nKtesio-Review: correctness, adversarial, ux, copy, consistency\n\n\
\u{1}Ktesio-Task: tsk-dddddd\nKtesio-Slice: slc-bbbbbb\n\n";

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
        let odd = "\u{1}Ktesio-Slice: slc-AB\n\u{1}Ktesio-Slice: slc-cccccc\nKtesio-Review: Bad, ok-lens, $(x)\n";
        let b = parse(odd, None).unwrap();
        assert_eq!(b.slice, "slc-cccccc");
        assert_eq!(b.lenses, ["ok-lens"]);
        assert!(named(Path::new("."), "slc-../x").is_none());
    }
}
