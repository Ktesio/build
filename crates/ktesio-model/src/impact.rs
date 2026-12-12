//! What a decision shaped: the commits on HEAD made since it was written
//! that touch its paths and cite it, and how many others touch them.
//! Read-only; `record` shows it when a decision is superseded, so the
//! person sees what the new direction must revisit.

use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::error::Result;
use crate::record::{Kind, Record, Repo};

/// Commits listed across all superseded decisions of one reply; what is cut
/// is counted in each decision's `more`.
pub const MAX_COMMITS: usize = 50;

/// Unfinished tasks listed per superseded decision; the rest are counted in
/// `tasks_more`.
pub const MAX_TASKS: usize = 50;

/// Commits that touch a decision's paths without citing it, listed per
/// decision; the rest are counted in `path_only`.
pub const MAX_PATH_ONLY: usize = 3;

/// A subject longer than this is clipped, with a `…`.
const MAX_SUBJECT: usize = 100;

/// One commit that built on a decision.
#[derive(Debug, Clone, Serialize)]
pub struct BuiltCommit {
    pub sha: String,
    pub subject: String,
    /// The `Ktesio-Task:` trailer of the message when it is a task id;
    /// empty without one.
    pub task: String,
}

/// What was built on one superseded decision.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BuiltOn {
    pub id: String,
    /// Commits that touch the decision's paths and cite it: they change a
    /// record that cites it, or their message names it or one of its
    /// intents. Newest first, at most `MAX_COMMITS` over the whole reply.
    pub commits: Vec<BuiltCommit>,
    /// Commits left out of `commits`.
    #[serde(skip_serializing_if = "is_zero")]
    pub more: usize,
    /// Commits that touch the decision's paths without citing it.
    #[serde(skip_serializing_if = "is_zero")]
    pub path_only: usize,
    /// The newest of those, at most `MAX_PATH_ONLY`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path_only_newest: Vec<BuiltCommit>,
    /// Unfinished tasks of this checkout whose files fall under the
    /// decision's paths, at most `MAX_TASKS`; filled by the caller that can
    /// read the run state.
    pub tasks: Vec<String>,
    /// Tasks left out of `tasks`.
    #[serde(skip_serializing_if = "is_zero")]
    pub tasks_more: usize,
    /// Why a list may be short: git failed, or the run state could not be
    /// read. A repo with no commits and a missing run state say nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The decision's own paths, normalised by [`normal_paths`], for
    /// matching tasks. Not part of the reply.
    #[serde(skip)]
    pub paths: Vec<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// `paths` as the commit list and the task match both read them: a leading
/// `./` and a trailing `/` trimmed, empty and `.` entries dropped, repeats
/// dropped.
pub fn normal_paths(paths: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in paths {
        let mut p = p.trim();
        while let Some(rest) = p.strip_prefix("./") {
            p = rest;
        }
        let p = p.trim_end_matches('/');
        if !p.is_empty() && p != "." && !out.iter().any(|o| o == p) {
            out.push(p.to_string());
        }
    }
    out
}

/// Pathspecs for normalised `paths`, relative to the repo root (git runs
/// there, which can be below the git toplevel): a glob needs git's glob
/// magic (and its folder form, as `path_matches` reads `src/*` as also
/// covering what is below), any other path is taken literally, as a file or
/// a folder.
fn pathspecs(paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for p in paths {
        if p.contains('*') {
            out.push(format!(":(glob){p}"));
            out.push(format!(":(glob){p}/**"));
        } else {
            out.push(format!(":(literal){p}"));
        }
    }
    out
}

/// Characters that change how a line reads or prints, besides control
/// characters: bidi marks and overrides, zero-width and line separators.
fn is_format(c: char) -> bool {
    matches!(c, '\u{61C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
        | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// A commit subject made safe to print and capped in length.
fn subject_of(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|c| !c.is_control() && !is_format(*c))
        .collect();
    if s.chars().count() <= MAX_SUBJECT {
        return s;
    }
    let mut t: String = s.chars().take(MAX_SUBJECT - 1).collect();
    t.push('…');
    t
}

/// The `Ktesio-Task:` id in the last paragraph of a commit message, when it
/// is a task id (`tsk-` and six id characters); otherwise empty.
fn task_of(msg: &str) -> String {
    let last = msg.trim().rsplit("\n\n").next().unwrap_or("");
    last.lines()
        .find_map(|l| l.strip_prefix("Ktesio-Task:"))
        .map(str::trim)
        .filter(|t| crate::branch::is_id(t, "tsk-"))
        .map(str::to_string)
        .unwrap_or_default()
}

/// What git printed, or why it did not run.
struct Run {
    code: Option<i32>,
    out: String,
    err: String,
}

fn run(root: &Path, args: &[&str]) -> std::result::Result<Run, String> {
    let o = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("git did not run: {e}"))?;
    Ok(Run {
        code: o.status.code(),
        out: String::from_utf8_lossy(&o.stdout).into_owned(),
        err: String::from_utf8_lossy(&o.stderr).into_owned(),
    })
}

/// `run`, with a failing exit turned into a note.
fn run_ok(root: &Path, args: &[&str]) -> std::result::Result<String, String> {
    let r = run(root, args)?;
    if r.code == Some(0) {
        return Ok(r.out);
    }
    let why = r.err.lines().next().unwrap_or("").trim();
    Err(format!(
        "git {} failed ({}){}{}",
        args.first().unwrap_or(&""),
        r.code.map_or("signal".to_string(), |c| c.to_string()),
        if why.is_empty() { "" } else { ": " },
        why.chars().take(120).collect::<String>()
    ))
}

/// The commits the git dir's `shallow` file lists: grafted roots, which
/// touch every path.
fn shallow(root: &Path) -> HashSet<String> {
    let Ok(r) = run(root, &["rev-parse", "--git-path", "shallow"]) else {
        return HashSet::new();
    };
    let p = r.out.trim();
    if r.code != Some(0) || p.is_empty() {
        return HashSet::new();
    }
    std::fs::read_to_string(root.join(p))
        .map(|t| {
            t.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// What one decision's walk found.
#[derive(Default)]
struct Walk {
    commits: Vec<BuiltCommit>,
    more: usize,
    path_only: usize,
    path_only_newest: Vec<BuiltCommit>,
    note: Option<String>,
}

/// How a commit cites a decision: the files of the records that cite it,
/// and the ids its message may name (the decision and its intents).
#[derive(Default)]
struct Cites {
    records: Vec<String>,
    ids: Vec<String>,
}

/// `text` names `id` as a whole word: no letter, digit or `-` touches it.
fn names(text: &str, id: &str) -> bool {
    let b = text.as_bytes();
    let edge = |c: Option<&u8>| c.is_none_or(|c| !c.is_ascii_alphanumeric() && *c != b'-');
    text.match_indices(id)
        .any(|(i, _)| edge(i.checked_sub(1).and_then(|j| b.get(j))) && edge(b.get(i + id.len())))
}

/// `r` cites `id`: a link or `supersedes` to it, or its id in the body.
fn cites(r: &Record, id: &str) -> bool {
    r.meta.id != id
        && (r
            .meta
            .links
            .iter()
            .any(|l| l.split_once(':').is_some_and(|(_, t)| t == id))
            || r.meta.supersedes.iter().any(|s| s == id)
            || names(&r.body, id))
}

/// What counts as citing decision `d` among `all` records: the files of
/// the records that cite it, and the ids a message may name: `d`, the
/// intents it links to, the intents that cite it, and every intent on
/// those intents' `supersedes` chains, older and newer. Decisions are not
/// followed: a commit that names a decision `d` replaced built on that
/// older choice, and one that names a decision replacing `d` came after.
fn cites_of(all: &[Record], d: &Record) -> Cites {
    let records = all
        .iter()
        .filter(|r| cites(r, &d.meta.id))
        .map(|r| r.path.clone())
        .collect();
    let mut ids: Vec<String> = vec![d.meta.id.clone()];
    let is_intent = |id: &str| Kind::from_id(id) == Some(Kind::Intent);
    for l in &d.meta.links {
        if let Some((_, t)) = l.split_once(':')
            && is_intent(t)
            && !ids.iter().any(|i| i == t)
        {
            ids.push(t.to_string());
        }
    }
    for r in all {
        if r.meta.kind == Kind::Intent && cites(r, &d.meta.id) && !ids.contains(&r.meta.id) {
            ids.push(r.meta.id.clone());
        }
    }
    loop {
        let mut more: Vec<String> = Vec::new();
        for r in all.iter().filter(|r| r.meta.kind == Kind::Intent) {
            let mine = ids[1..].contains(&r.meta.id);
            // Newer: an intent that restates one in the set.
            if !mine && r.meta.supersedes.iter().any(|s| ids[1..].contains(s)) {
                more.push(r.meta.id.clone());
            }
            // Older: the intents one in the set restates.
            if mine {
                more.extend(
                    r.meta
                        .supersedes
                        .iter()
                        .filter(|s| is_intent(s) && !ids.contains(s))
                        .cloned(),
                );
            }
        }
        more.sort();
        more.dedup();
        more.retain(|m| !ids.contains(m));
        if more.is_empty() {
            break;
        }
        ids.extend(more);
    }
    Cites { records, ids }
}

/// Commits on HEAD that touch `paths` (normalised) since decision `d` was
/// written and cite it (`c`), newest first: at most `limit` of them, and
/// how many more there were; the ones that only touch the paths are
/// counted, with the newest `MAX_PATH_ONLY`. The range starts after the
/// commit that added the decision's file; a decision not committed yet has
/// no such commit, so every commit is read and kept when its committer
/// date (UTC) is on or after the decision's `created`. Shallow roots are
/// skipped. A repo without commits has none; a failing or missing git is
/// said in `note`.
fn commits(repo: &Repo, d: &Record, paths: &[String], c: &Cites, limit: usize) -> Walk {
    let specs = pathspecs(paths);
    if specs.is_empty() {
        return Walk::default();
    }
    match walk(repo, d, &specs, c, limit) {
        Ok(w) => w,
        Err(note) => Walk {
            note: Some(note),
            ..Walk::default()
        },
    }
}

fn walk(
    repo: &Repo,
    d: &Record,
    specs: &[String],
    c: &Cites,
    limit: usize,
) -> std::result::Result<Walk, String> {
    let root = repo.root.as_path();
    // No commit yet is no history, not a failure; a missing git or a
    // folder that is no repo is.
    let head = run(root, &["rev-parse", "--verify", "--quiet", "HEAD"])?;
    match head.code {
        Some(0) => {}
        Some(1) => return Ok(Walk::default()),
        _ => return run_ok(root, &["rev-parse", "--verify", "HEAD"]).map(|_| Walk::default()),
    }
    let own = format!(":(literal){}", d.path);
    let added = run_ok(
        root,
        &[
            "log",
            "--no-show-signature",
            "--diff-filter=A",
            "--format=%H",
            "-n1",
            "--",
            &own,
        ],
    )?;
    let added = added.trim();
    let range = format!("{added}..HEAD");
    let mut args = vec!["log", "--no-show-signature", "--format=%H%x1f%ct"];
    if !added.is_empty() {
        args.push(&range);
    }
    args.push("--");
    args.extend(specs.iter().map(String::as_str));
    let listing = run_ok(root, &args)?;
    let skip = shallow(root);
    let by_date = added.is_empty() && !d.meta.created.is_empty();
    let shas: Vec<&str> = listing
        .lines()
        .filter_map(|l| {
            let (sha, ct) = l.split_once('\x1f')?;
            if skip.contains(sha) {
                return None;
            }
            if by_date {
                let at = ct.trim().parse::<u64>().ok()?;
                if crate::util::date(at).as_str() < d.meta.created.as_str() {
                    return None;
                }
            }
            Some(sha)
        })
        .collect();
    // Which of them cite the decision: they change a record that cites it,
    // or their message names it or one of its intents.
    let mut citing: HashSet<String> = HashSet::new();
    if !shas.is_empty() {
        if !c.records.is_empty() {
            let files: Vec<String> = c.records.iter().map(|p| format!(":(literal){p}")).collect();
            let mut args = vec!["log", "--no-show-signature", "--format=%H"];
            if !added.is_empty() {
                args.push(&range);
            }
            args.push("--");
            args.extend(files.iter().map(String::as_str));
            citing.extend(run_ok(root, &args)?.lines().map(str::to_string));
        }
        // One walk with the messages: a fixed string can sit inside a
        // longer word, so each message is read for the whole id.
        let greps: Vec<String> = c.ids.iter().map(|i| format!("--grep={i}")).collect();
        let mut args = vec!["log", "--no-show-signature", "-z", "--format=%H%x1f%B"];
        if !added.is_empty() {
            args.push(&range);
        }
        args.push("--fixed-strings");
        args.extend(greps.iter().map(String::as_str));
        args.push("--");
        args.extend(specs.iter().map(String::as_str));
        let listed: HashSet<&str> = shas.iter().copied().collect();
        for m in run_ok(root, &args)?.split('\0') {
            if let Some((sha, msg)) = m.trim_start_matches('\n').split_once('\x1f')
                && listed.contains(sha)
                && c.ids.iter().any(|i| names(msg, i))
            {
                citing.insert(sha.to_string());
            }
        }
    }
    let (cited, others): (Vec<&str>, Vec<&str>) =
        shas.iter().copied().partition(|s| citing.contains(*s));
    let shown = &cited[..cited.len().min(limit)];
    let newest = &others[..others.len().min(MAX_PATH_ONLY)];
    let mut read = std::collections::HashMap::new();
    if !shown.is_empty() || !newest.is_empty() {
        let mut args = vec![
            "log",
            "--no-walk=unsorted",
            "--no-show-signature",
            "-z",
            "--format=%H%x1f%s%x1f%B",
        ];
        args.extend(shown.iter().chain(newest).copied());
        args.push("--");
        let out = run_ok(root, &args)?;
        for c in out.split('\0') {
            let mut f = c.trim_start_matches('\n').splitn(3, '\x1f');
            if let (Some(sha), Some(subject), Some(msg)) = (f.next(), f.next(), f.next()) {
                read.insert(
                    sha.to_string(),
                    BuiltCommit {
                        sha: sha.to_string(),
                        subject: subject_of(subject),
                        task: task_of(msg),
                    },
                );
            }
        }
    }
    let pick = |list: &[&str]| -> Vec<BuiltCommit> {
        list.iter().filter_map(|s| read.get(*s).cloned()).collect()
    };
    Ok(Walk {
        more: cited.len() - shown.len(),
        commits: pick(shown),
        path_only: others.len(),
        path_only_newest: pick(newest),
        note: None,
    })
}

/// For each decision in `superseded` (repeats counted once), the commits
/// built on it, at most `MAX_COMMITS` over all of them. Ids that are not
/// decisions are left out; the unfinished tasks are for the caller to fill
/// from `paths`.
pub fn built_on(repo: &Repo, superseded: &[String]) -> Result<Vec<BuiltOn>> {
    let (all, _) = repo.load(&Kind::ALL)?;
    let mut out: Vec<BuiltOn> = Vec::new();
    let mut left = MAX_COMMITS;
    for id in superseded {
        if out.iter().any(|b| &b.id == id) {
            continue;
        }
        let Some(d) = all
            .iter()
            .find(|r| &r.meta.id == id && r.meta.kind == Kind::Decision)
        else {
            continue;
        };
        let paths = normal_paths(&d.meta.paths);
        let w = commits(repo, d, &paths, &cites_of(&all, d), left);
        left -= w.commits.len();
        out.push(BuiltOn {
            id: id.clone(),
            commits: w.commits,
            more: w.more,
            path_only: w.path_only,
            path_only_newest: w.path_only_newest,
            note: w.note,
            paths,
            ..BuiltOn::default()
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
    fn a_task_trailer_must_be_a_task_id() {
        assert_eq!(task_of("a\n\nKtesio-Task: tsk-abc123\n"), "tsk-abc123");
        for bad in [
            "tsk-abc12",
            "tsk-abc1234",
            "tsk-ABC123",
            "x\u{202e}tsk-abc123",
            "int-abc123",
        ] {
            assert_eq!(task_of(&format!("a\n\nKtesio-Task: {bad}\n")), "", "{bad}");
        }
    }

    #[test]
    fn an_id_is_named_only_as_a_whole_word() {
        // int-66hah2#ac3
        for ok in [
            "dec-abc123",
            "As dec-abc123 says.",
            "(dec-abc123)",
            "x dec-abc123#ac1",
        ] {
            assert!(names(ok, "dec-abc123"), "{ok}");
        }
        for bad in [
            "dec-abc1234",
            "xdec-abc123",
            "dec-abc123-x",
            "-dec-abc123",
            "dec-abc12",
        ] {
            assert!(!names(bad, "dec-abc123"), "{bad}");
        }
        assert!(names("dec-abc1234 then dec-abc123", "dec-abc123"));
    }

    #[test]
    fn globs_get_magic_and_paths_stay_literal() {
        let p = pathspecs(&normal_paths(&[
            "src/a.rs".into(),
            "web/*.ts".into(),
            String::new(),
        ]));
        assert_eq!(
            p,
            [
                ":(literal)src/a.rs",
                ":(glob)web/*.ts",
                ":(glob)web/*.ts/**"
            ]
        );
    }

    #[test]
    fn paths_are_normalised_once() {
        let n = normal_paths(&[
            "./src/a/".into(),
            "src/a".into(),
            ".".into(),
            "./".into(),
            " ".into(),
            "".into(),
            "././b.rs".into(),
        ]);
        assert_eq!(n, ["src/a", "b.rs"]);
    }

    #[test]
    fn subjects_lose_format_characters_and_are_clipped() {
        assert_eq!(
            subject_of("a\u{202e}b\u{200f}c\u{2066}d\x07e\u{2029}f"),
            "abcdef"
        );
        assert_eq!(subject_of(&"é".repeat(100)), "é".repeat(100));
        let long = subject_of(&"é".repeat(150));
        assert_eq!(long.chars().count(), 100);
        assert!(long.ends_with('…'));
    }
}
