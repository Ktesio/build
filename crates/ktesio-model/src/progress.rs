//! What's left and what's next, derived from committed data only: intents
//! and their `acN:` checks, tests that cite `<intent-id>#acN`,
//! `Ktesio-Intent:` commit trailers, and an intent's own `status-<name>`
//! tag (what its source tracker, or a person, said), read through the flags
//! of the repo's statuses ([`crate::status`]). Local run state only adds a
//! resume hint. Nothing here is stored outside the records, so every clone
//! gives the same answer.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;

use serde::Serialize;

use crate::record::{Kind, Record};
use crate::status::{Status, Statuses};
use crate::{Config, GitError, Trackers, git, git_history};

/// Unfinished intents listed in a `left` reply; `skip` pages to the rest.
const LEFT_MAX: usize = 20;
/// Locations shown per tree signal.
const TOP: usize = 5;
const LINE_MAX: usize = 100;

/// One action, the command for it and why.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Next {
    pub action: String,
    pub cmd: String,
    pub why: String,
}

/// A slice with a task left to do (from local state): `left` names the
/// newest open one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct OpenSlice {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<String>,
    pub id: String,
    pub intent: String,
    /// Planned tasks currently inside verify in this checkout.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub verifying: Vec<String>,
    /// Stopped work still has pending evidence but must not auto-resume.
    #[serde(skip)]
    pub paused: bool,
    pub planned: u32,
    pub stopped: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stopped_tasks: Vec<String>,
    /// Tasks whose last attempt failed, with another one to go.
    #[serde(skip_serializing_if = "no_tasks")]
    pub failed: u32,
    /// Tasks verified and committed.
    pub done: u32,
    /// Tasks not done: planned, stopped or failed.
    pub unfinished: u32,
    /// Set by `status`: the intent was rewritten with another body, so the
    /// slice is not carried to the live one (dec-1tvwj2).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stranded: bool,
    /// Why the host's CLI refused to start on it when it last ran; `next`
    /// says it.
    #[serde(skip)]
    pub refused: String,
    /// With `stranded`: the live intent that replaced `intent`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub live: String,
}

/// A goal run's open cap question (from local state).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CapAsk {
    pub run: String,
    /// The intent whose session reached the cap.
    pub part: String,
    /// `asking` (its session still runs) or `paused`.
    pub state: String,
    /// When it was asked, in Unix seconds.
    pub at: i64,
    /// Seconds an unanswered question waits before pausing the session.
    pub wait_s: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IntentLeft {
    pub id: String,
    pub title: String,
    /// todo, doing or held (its status has `next = false`: not built next).
    pub state: String,
    /// Its status, when the repo defines `[[status]]` and the tag names one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// How ktb moved it into that status, when a `[[status]]` move did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved: Option<MovedIn>,
    /// Cited checks over all checks, e.g. `1/3`; empty when it has none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub acs: String,
    /// Checks cited locally but not committed for an open slice.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uncommitted: Vec<String>,
    /// Checks no tracked test cites yet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// Intents it depends on that are done, over all of them (a goal).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub parts: String,
    /// Unfinished intents it waits on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Signal {
    /// marker, skipped-test or unchecked.
    pub kind: String,
    pub n: usize,
    /// Up to five `path:line: text` locations.
    pub top: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Left {
    /// Unfinished intents in build order.
    pub intents: Vec<IntentLeft>,
    /// Unfinished intents after this page.
    #[serde(skip_serializing_if = "is_zero")]
    pub more: usize,
    /// Unfinished intents in all, held ones included.
    pub total: usize,
    /// Says `intents` is a page: which of how many, and the `skip` of the
    /// next page.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,
    pub done: usize,
    /// Unfinished intents on hold; they are listed after the others.
    #[serde(skip_serializing_if = "is_zero")]
    pub held: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slice: Option<OpenSlice>,
    /// Read from the tree: what a repo without records can still tell.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub signals: Vec<Signal>,
    /// Release files the repo does not have.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// A BMAD or SpecKit source `ktb import` would read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import: Option<String>,
}

impl OpenSlice {
    /// Tasks `ktb run` would start: never tried, or to try again.
    fn to_run(&self) -> u32 {
        self.planned + self.failed
    }
}

fn no_tasks(n: &u32) -> bool {
    *n == 0
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// One status with how many active intents carry it, and how many of those
/// the built rule finds built.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StatusCount {
    #[serde(flatten)]
    pub status: Status,
    pub count: usize,
    pub built: usize,
}

/// The move that put an intent in its status.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MovedIn {
    pub from: String,
    pub event: String,
    /// The commit the event came from, or the one that carries the move;
    /// empty while the move is not committed.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub commit: String,
}

fn is_sha(s: &str) -> bool {
    s.len() >= 7 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The commit that added each of `paths`, newest first; one `git log`.
/// Best effort: a move is shown without its commit.
pub(crate) fn added_in(root: &Path, paths: &[&str]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    if paths.is_empty() {
        return m;
    }
    let mut args = vec![
        "log",
        "--no-renames",
        "--diff-filter=A",
        "--format=%x01%h",
        "--name-only",
        "--",
    ];
    args.extend(paths.iter().copied());
    if let Ok(out) = git(root, &args) {
        let mut at = "";
        for l in out.lines() {
            if let Some(c) = l.strip_prefix('\u{1}') {
                at = c;
            } else if !l.is_empty() && !at.is_empty() {
                m.entry(l.to_string()).or_insert_with(|| at.to_string());
            }
        }
    }
    m
}

/// A status word on intents that the repo does not define.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WordCount {
    pub word: String,
    pub count: usize,
}

/// `status`'s statuses, for a repo that defines `[[status]]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct StatusTable {
    /// The defined statuses in column order.
    pub list: Vec<StatusCount>,
    /// Status tags on active intents that name no defined status: not read
    /// until `ktb record intent --map-status` maps them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub undefined: Vec<WordCount>,
    /// Active intents with a defined status and an undefined tag beside it:
    /// `--map-status` leaves them alone, `--state` settles each.
    #[serde(skip_serializing_if = "is_zero")]
    pub both: usize,
    /// Active intents with no status tag.
    pub untagged: usize,
}

/// Acceptance check ids in an intent body: lines like `ac1: ...`.
pub fn acs_of(body: &str) -> Vec<String> {
    let mut v = Vec::new();
    for l in body.lines() {
        if let Some(head) = ac_id(l) {
            if !v.iter().any(|x| x == head) {
                v.push(head.to_string());
            }
        }
    }
    v
}

/// The `acN` id a line of an intent body opens with, if it is a check.
pub fn ac_id(line: &str) -> Option<&str> {
    let l = line.trim_start_matches(|c: char| c.is_whitespace() || c == '-' || c == '*');
    let (head, _) = l.split_once(':')?;
    let head = head.trim();
    (head.len() > 2 && head.starts_with("ac") && head[2..].bytes().all(|b| b.is_ascii_digit()))
        .then_some(head)
}

/// The bare `acN` of an acceptance id given as `acN`, `int-x#acN` or a
/// goal's `int-g#int-x#acN`.
pub fn ac_bare(ac: &str) -> &str {
    ac.rsplit('#').next().unwrap_or(ac).trim()
}

/// `<intent-id>#acN` citations in one line of text.
/// Collect exact intent acceptance references from a source line.
pub fn citations(line: &str, out: &mut HashSet<String>) {
    let b = line.as_bytes();
    let mut i = 0;
    while let Some(p) = line[i..].find("int-") {
        let s = i + p;
        let id_end = s + 10;
        if b.len() > id_end + 3
            && b[s + 4..id_end].iter().all(|c| crate::util::is_id_char(*c))
            && b[id_end..id_end + 3] == *b"#ac"
        {
            let mut e = id_end + 3;
            while e < b.len() && b[e].is_ascii_digit() {
                e += 1;
            }
            if e > id_end + 3 {
                out.insert(line[s..e].to_string());
            }
        }
        i = s + 4;
    }
}

/// Fixed strings for one fast `git grep -F`; `classify` and `citations`
/// then match exactly (whole words, Markdown items) in Rust. A regex here
/// costs several times more on a large tree.
const CITE: &str = "#ac";
const SIGNALS: &[&str] = &[
    "TODO",
    "FIXME",
    "XXX",
    "HACK",
    "todo!(",
    "unimplemented!(",
    "#[ignore",
    "mark.skip",
    "unittest.skip",
    "@Disabled",
    "@Ignore",
    ".skip(",
    "xit(",
    "xdescribe(",
    "t.Skip(",
    "[ ]",
];

/// Text for people, not code: docs folders, prose extensions, changelogs,
/// READMEs and man pages (`x.1`).
fn prose(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    let ext = name.rsplit_once('.').map(|x| x.1).unwrap_or("");
    p.starts_with("docs/")
        || p.starts_with("doc/")
        || p.contains("/docs/")
        || p.contains("/doc/")
        || matches!(ext, "md" | "markdown" | "txt" | "rst" | "adoc" | "org")
        || (ext.len() == 1 && ext.as_bytes()[0].is_ascii_digit())
        || ["changelog", "changes", "news", "history", "readme"]
            .iter()
            .any(|n| name.starts_with(n))
}

fn classify(path: &str, text: &str) -> Option<&'static str> {
    let has_word = |w: &str| {
        text.match_indices(w).any(|(i, _)| {
            let b = text.as_bytes();
            (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
                && b.get(i + w.len())
                    .is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
        })
    };
    let t = text.trim_start();
    if path.ends_with(".md") && (t.starts_with("- [ ]") || t.starts_with("* [ ]")) {
        // Template checklists are meant to stay unchecked.
        let tpl = path.to_ascii_lowercase().contains("template");
        return (!tpl).then_some("unchecked");
    }
    if prose(path) {
        // Changelogs, READMEs, docs and man pages talk about markers and
        // skipped tests; only code has them.
        return None;
    }
    if [
        "#[ignore",
        "mark.skip",
        "unittest.skip",
        "@Disabled",
        "@Ignore",
    ]
    .iter()
    .any(|p| text.contains(p))
        || [
            "it.skip(",
            "describe.skip(",
            "test.skip(",
            "context.skip(",
            "suite.skip(",
            "t.Skip(",
            "xit(",
            "xdescribe(",
        ]
        .iter()
        .any(|w| has_word(w))
    {
        return Some("skipped-test");
    }
    if ["TODO", "FIXME", "XXX", "HACK"].iter().any(|w| has_word(w))
        || text.contains("todo!(")
        || text.contains("unimplemented!(")
    {
        return Some("marker");
    }
    None
}

fn clip(s: &str) -> String {
    let s: String = s
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let s = s.as_str();
    if s.len() <= LINE_MAX {
        return s.to_string();
    }
    let mut e = LINE_MAX - 3;
    while !s.is_char_boundary(e) {
        e -= 1;
    }
    format!("{}...", &s[..e])
}

/// Words that make a matched line look like it may hold a secret.
const SECRET_WORDS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "private",
    "credential",
    "bearer",
];

/// Paths whose lines are never echoed.
fn secret_path(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    name.starts_with(".env")
        || [".pem", ".key", ".p12", ".pfx"]
            .iter()
            .any(|e| name.ends_with(e))
        || p.contains("secret")
        || p.contains("credential")
}

/// A location to show: the line, unless it may hold a secret.
fn location(path: &str, no: &str, text: &str) -> String {
    let low = text.to_ascii_lowercase();
    if secret_path(path) || SECRET_WORDS.iter().any(|w| low.contains(w)) {
        return clip(&format!("{path}:{no}: (line hidden: it may hold a secret)"));
    }
    clip(&format!("{path}:{no}: {}", text.trim()))
}

/// Matches over tracked files (cached per blob, see [`crate::scan`]):
/// citations, and tree signals when asked. A signal under one of the paths
/// or globs in `skip` (the repo's `[index] skip` list, not the index's
/// built-in skips) is matched but not counted; citations there still count.
fn scan(
    root: &Path,
    signals: bool,
    skip: &[String],
) -> Result<(HashSet<String>, Vec<Signal>), GitError> {
    // Always every pattern, so one cache serves both.
    let out = crate::scan::tracked(root, &patterns(), View::CITATION_EXCLUDES)?;
    let mut cited = HashSet::new();
    let mut sig: BTreeMap<&'static str, Signal> = BTreeMap::new();
    for line in out.lines() {
        // -z: path NUL line-number NUL text.
        let mut parts = line.splitn(3, '\0');
        let (Some(path), Some(no), Some(text)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if text.contains("int-") {
            citations(text, &mut cited);
        }
        if !signals {
            continue;
        }
        if let Some(k) = classify(path, text)
            && !skip.iter().any(|p| crate::util::path_matches(p, path))
        {
            let s = sig.entry(k).or_insert_with(|| Signal {
                kind: k.into(),
                ..Default::default()
            });
            s.n += 1;
            if s.top.len() < TOP {
                s.top.push(location(path, no, text));
            }
        }
    }
    let order = ["marker", "skipped-test", "unchecked"];
    let mut v: Vec<Signal> = sig.into_values().collect();
    v.sort_by_key(|s| order.iter().position(|o| *o == s.kind));
    Ok((cited, v))
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Whether git reads `line` as a trailer by its separator: a token of
/// letters, digits and `-`, optional spaces, then `:` (git's
/// `find_separator`, with the default `trailer.separators`).
fn has_separator(line: &str) -> bool {
    let mut spaced = false;
    for (i, c) in line.bytes().enumerate() {
        if c == b':' {
            // A URL (`https://`) is no trailer to git.
            return i > 0 && !line[i + 1..].starts_with("//");
        }
        if !spaced && (c.is_ascii_alphanumeric() || c == b'-') {
            continue;
        }
        if i > 0 && (c == b' ' || c == b'\t') {
            spaced = true;
            continue;
        }
        return false;
    }
    false
}

/// Whether `message` ends in a paragraph git reads as trailers, by git's
/// own rule (`find_trailer_block_start` in trailer.c): the last paragraph
/// after the subject's, when every line is a trailer, or when it holds a
/// line git writes itself (`Signed-off-by: `, `(cherry picked from commit `)
/// and at least a quarter of its lines are trailers. A line that opens with
/// a space continues the trailer above it; `#` lines are comments. git's
/// default settings are assumed (`core.commentChar`, `trailer.*`).
/// Limit Git's sign-off exception to known footer forms. Otherwise a
/// signed prose example could even make reject --revert undo this commit.
fn trailer_block(message: &str, tracker_line: impl Fn(&str) -> bool) -> bool {
    const GIT_WRITES: [&str; 2] = ["Signed-off-by: ", "(cherry picked from commit "];
    // git's `isspace`: no form feed or vertical tab.
    let blank = |l: &str| l.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'));
    let (mut trailers, mut others, mut held) = (0usize, 0usize, 0usize);
    let (mut git_line, mut seen) = (false, false);
    // Reaching the subject without a blank line never counts.
    for l in message.lines().rev() {
        if l.starts_with('#') {
            others += std::mem::take(&mut held);
        } else if blank(l) {
            if seen {
                others += held;
                return trailers > 0 && (others == 0 || (git_line && trailers * 3 >= others));
            }
        } else {
            seen = true;
            if GIT_WRITES.iter().any(|p| l.starts_with(p)) {
                git_line = true;
                trailers += 1;
                held = 0;
            } else if has_separator(l) || tracker_line(l) {
                trailers += 1;
                held = 0;
            } else if l.starts_with([' ', '\t', '\r']) {
                held += 1;
            } else if issue_line(l) || l.starts_with("BREAKING CHANGE: ") {
                others += 1 + std::mem::take(&mut held);
            } else {
                return false;
            }
        }
    }
    false
}

/// Keep ordinary issue references readable after a config change.
fn issue_line(line: &str) -> bool {
    line.strip_prefix("Refs ")
        .is_some_and(|r| !r.is_empty() && !r.contains(char::is_whitespace))
        || line.split_once(" #").is_some_and(|(verb, n)| {
            matches!(verb, "Closes" | "Fixes" | "Resolves")
                && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
        })
}

/// The final paragraph after the subject. A blank line in an unclosed
/// Markdown fence does not turn its contents into a footer.
fn footer(message: &str) -> &str {
    let msg = message.trim_end_matches([' ', '\t', '\r', '\n']);
    let mut start = 0;
    let mut offset = 0;
    let mut fence: Option<&str> = None;
    let mut subject = false;
    for line in msg.split_inclusive('\n') {
        offset += line.len();
        let text = line.trim_ascii();
        if text.is_empty() {
            if subject {
                start = offset;
            }
            continue;
        }
        subject = true;
        if let Some(marker) = text.chars().next().filter(|c| matches!(c, '`' | '~')) {
            let n = text.len() - text.trim_start_matches(marker).len();
            match fence {
                None if n >= 3 => fence = Some(&text[..n]),
                Some(open) if text.starts_with(open) && n == text.len() => fence = None,
                _ => {}
            }
        }
    }
    if start == 0 || fence.is_some() {
        ""
    } else {
        &msg[start..]
    }
}

/// A prose label or Markdown example can look like a trailer to Git.
/// Never join generated evidence to a paragraph the reader would ignore.
fn example_block(block: &str) -> bool {
    let mut lines = block.lines().peekable();
    while let Some(line) = lines.next() {
        let text = line.trim_ascii();
        if text.starts_with("```")
            || text.starts_with("~~~")
            || (text.starts_with("##") && text.trim_start_matches('#').starts_with([' ', '\t']))
        {
            return true;
        }
        // A Tests trailer can precede a sign-off. Keep the two together
        // without letting a credit turn an example label into evidence.
        if text.eq_ignore_ascii_case("Tests:")
            && lines.peek().is_some_and(|next| {
                next.split_once(':').is_some_and(|(key, value)| {
                    key.eq_ignore_ascii_case("Signed-off-by") && !value.trim_ascii().is_empty()
                })
            })
        {
            continue;
        }
        if line.split_once(':').is_some_and(|(key, value)| {
            value.trim_ascii().is_empty() && !key.contains('-') && has_separator(line)
        }) {
            return true;
        }
    }
    false
}

impl Trackers {
    /// Whether verify can append its trailers to the caller's final paragraph.
    /// Use Git's rules before adding any configured tracker reference.
    pub fn ends_in_trailers(message: &str) -> bool {
        trailer_block(message, |_| false) && !example_block(footer(message))
    }

    /// Git drops a whole trailer block beside a line like `Refs ABC-12`.
    /// Read the same block for digest, rollback, and progress (including a
    /// pending commit), accepting tracker references alongside token headers.
    pub fn build_trailers<'a>(
        &self,
        message: &'a str,
        intents: &HashMap<&str, &Record>,
    ) -> Vec<(&'a str, &'a str)> {
        let block = footer(message);
        if block.is_empty() || example_block(block) {
            return Vec::new();
        }
        let mut evidence = Vec::new();
        let mut lines = block.lines().peekable();
        while let Some(line) = lines.next() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            // A folded credit is fine. A folded value isn't a bare id.
            if lines.peek().is_some_and(|l| l.starts_with([' ', '\t'])) {
                continue;
            }
            let value = value.trim_matches([' ', '\t']);
            let valid = match key {
                "Ktesio-Task" => crate::branch::is_id(value, "tsk-"),
                "Ktesio-Assumption" => crate::branch::is_id(value, "asm-"),
                "Ktesio-Intent" => crate::branch::is_id(value, "int-"),
                "Ktesio-Checks" => true,
                _ => false,
            };
            if valid {
                evidence.push((key, value));
            }
        }
        if !trailer_block(message, |line| self.tracker_line(line, &evidence, intents)) {
            return Vec::new();
        }
        evidence
    }

    fn tracker_line(
        &self,
        line: &str,
        evidence: &[(&str, &str)],
        intents: &HashMap<&str, &Record>,
    ) -> bool {
        if issue_line(line) {
            return true;
        }
        if !self.trailers {
            return false;
        }
        let format = if self.trailer.is_empty() {
            "Refs {ref}"
        } else {
            &self.trailer
        };
        // A bare placeholder has no distinguishing prefix or suffix. Match
        // a heading with spaces only for a valid intent trailer in this block.
        if format == "{ref}" && line.contains(char::is_whitespace) {
            return evidence.iter().any(|&(key, id)| {
                key == "Ktesio-Intent" && intents.get(id).is_some_and(|r| r.meta.tracker == line)
            });
        }
        let Some((before, after)) = format.split_once("{ref}") else {
            return line == format;
        };
        line.strip_prefix(before)
            .and_then(|v| v.strip_suffix(after))
            .is_some_and(|r| !r.trim().is_empty())
    }
}

/// Intent ids carried by `Ktesio-Intent:` trailers since `since` (a
/// date; empty walks all history), and the checks docs and chore commits
/// claim in `Ktesio-Checks:`.
fn built(
    root: &Path,
    since: &str,
    rev: Option<&str>,
    trackers: &Trackers,
    intents: &HashMap<&str, &Record>,
) -> Result<(HashSet<String>, HashSet<String>), GitError> {
    // A bare date means that day at the current time to git: start at
    // UTC midnight, the day `created` is written in.
    let since = format!("--since={since}T00:00:00Z");
    let mut args = vec!["log"];
    args.extend(rev);
    args.extend([
        "--grep=Ktesio-Intent:",
        "--no-show-signature",
        "-z",
        "--format=%B",
    ]);
    if since.len() > "--since=T00:00:00Z".len() {
        args.push(&since);
    }
    // No commit yet is no failure: nothing is built.
    let out = git_history(root, &args)?;
    let (mut ids, mut claimed) = (HashSet::new(), HashSet::new());
    for msg in out.split_terminator('\0') {
        trailers(trackers, intents, msg, &mut ids, &mut claimed);
    }
    Ok((ids, claimed))
}

/// `Ktesio-Intent:` ids and `Ktesio-Checks:` citations in trailer lines.
fn trailers(
    trackers: &Trackers,
    intents: &HashMap<&str, &Record>,
    msg: &str,
    ids: &mut HashSet<String>,
    claimed: &mut HashSet<String>,
) {
    for (key, value) in trackers.build_trailers(msg, intents) {
        match key {
            "Ktesio-Intent" => {
                ids.insert(value.to_string());
            }
            "Ktesio-Checks" => {
                for claim in value.split(',').map(str::trim) {
                    if let Some((id, n)) = claim.split_once("#ac")
                        && crate::branch::is_id(id, "int-")
                        && !n.is_empty()
                        && n.bytes().all(|b| b.is_ascii_digit())
                    {
                        claimed.insert(claim.to_string());
                    }
                }
            }
            _ => {}
        }
    }
}

/// Citations in the tracked files of commit `rev` (no tree signals).
fn scan_rev(root: &Path, rev: &str) -> Result<(HashSet<String>, Vec<Signal>), GitError> {
    scan_blobs(root, crate::scan::Blobs::Rev(rev))
}

/// Citations in what the index holds (what a commit made now would contain).
fn scan_staged(root: &Path) -> Result<(HashSet<String>, Vec<Signal>), GitError> {
    scan_blobs(root, crate::scan::Blobs::Index)
}

/// Every pattern, so the work tree, revisions and the index share one
/// scan cache.
fn patterns() -> Vec<&'static str> {
    std::iter::once(CITE)
        .chain(SIGNALS.iter().copied())
        .collect()
}

/// Citations in a commit or the index, served from the scan cache where it
/// holds the blob. The extra patterns only add lines without a citation,
/// so the answer is the one a grep for [`CITE`] alone gives.
fn scan_blobs(
    root: &Path,
    target: crate::scan::Blobs,
) -> Result<(HashSet<String>, Vec<Signal>), GitError> {
    let out = crate::scan::blobs(root, target, &patterns(), View::CITATION_EXCLUDES)?;
    let mut cited = HashSet::new();
    for line in out.lines() {
        // -z: path NUL line-number NUL text.
        if let Some(text) = line.splitn(3, '\0').nth(2).filter(|t| t.contains("int-")) {
            citations(text, &mut cited);
        }
    }
    Ok((cited, Vec::new()))
}

/// What progress reads, for moves: the work tree (with the trailers of a
/// commit about to be made), or a commit.
#[derive(Clone, Copy, Debug)]
pub enum View<'a> {
    /// Tracked files as they are, the log to HEAD, and the trailers in `msg`.
    Work { msg: &'a str },
    /// As `Work`, but the files as the index holds them: what the commit
    /// about to be made contains, not a person's uncommitted edits.
    Staged { msg: &'a str },
    /// The tree and log of a commit.
    Rev(&'a str),
}

impl View<'_> {
    /// Roots excluded from every citation scan, including verify's work tree
    /// search. The repo's index skips only affect signals.
    pub const CITATION_EXCLUDES: &'static [&'static str] =
        &[".ktesio", ".agents", ".claude", ".codex"];

    /// Whether a repo-relative path can supply a citation.
    pub fn citation_path(path: &str) -> bool {
        !crate::scan::skipped(Self::CITATION_EXCLUDES, path)
    }
}

/// What events read of one intent in one [`View`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    /// A commit carries its `Ktesio-Intent:` trailer.
    pub committed: bool,
    /// It has checks, and every one is cited.
    pub cited: bool,
    /// The built rule holds.
    pub built: bool,
    /// It depends on intents, and every one is finished.
    pub deps_done: bool,
}

/// [`Facts`] per active intent, as `view` shows them. One `git grep` and
/// one `git log`.
pub fn facts(root: &Path, records: &[Record], view: View) -> HashMap<String, Facts> {
    facts_of(&graph_at(root, records, false, &[], view, &[]))
}

/// [`facts`], or an error when git could not say: an empty answer would
/// read as "nothing committed or cited".
pub fn try_facts(
    root: &Path,
    records: &[Record],
    view: View,
) -> Result<HashMap<String, Facts>, GitError> {
    let g = graph_at(root, records, false, &[], view, &[]);
    match g.git {
        Some(e) => Err(e),
        None => Ok(facts_of(&g)),
    }
}

fn facts_of(g: &Graph) -> HashMap<String, Facts> {
    g.st.iter()
        .map(|s| {
            (
                s.rec.meta.id.clone(),
                Facts {
                    committed: s.has_commit,
                    cited: !s.acs.is_empty() && s.missing.is_empty(),
                    built: s.built,
                    deps_done: !s.deps.is_empty() && s.deps_done,
                },
            )
        })
        .collect()
}

/// Release files a repo usually has before it ships.
pub fn missing_release_files(root: &Path) -> Vec<String> {
    let names: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(|s| s.to_ascii_uppercase()))
        .collect();
    let has = |pre: &[&str]| names.iter().any(|n| pre.iter().any(|p| n.starts_with(p)));
    let ci = [
        ".github/workflows",
        ".gitlab-ci.yml",
        ".circleci",
        "azure-pipelines.yml",
        "Jenkinsfile",
        ".buildkite",
        "bitbucket-pipelines.yml",
        ".woodpecker.yml",
    ]
    .iter()
    .any(|p| root.join(p).exists());
    let mut v = Vec::new();
    for (name, pre) in [
        ("README", &["README"][..]),
        ("LICENSE", &["LICENSE", "LICENCE", "COPYING"][..]),
        (
            "CHANGELOG",
            &["CHANGELOG", "CHANGES", "HISTORY", "RELEASES"][..],
        ),
    ] {
        if !has(pre) {
            v.push(name.to_string());
        }
    }
    if !ci {
        v.push("CI".into());
    }
    v
}

/// The BMAD or SpecKit source `ktb import` would read, if any.
pub fn import_source(root: &Path) -> Option<&'static str> {
    let specs = root.join("specs");
    let speckit = root.join(".specify").is_dir()
        || std::fs::read_dir(&specs)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().join("spec.md").is_file());
    if speckit {
        Some("speckit")
    } else if [".bmad-core", "_bmad", "_bmad-output", "bmad"]
        .iter()
        .any(|d| root.join(d).is_dir())
    {
        Some("bmad")
    } else {
        None
    }
}

struct State<'a> {
    uncommitted: Vec<String>,
    rec: &'a Record,
    acs: Vec<String>,
    missing: Vec<String>,
    deps: Vec<&'a str>,
    done: bool,
    /// Every intent it depends on is finished (true with none).
    deps_done: bool,
    /// A commit carries its `Ktesio-Intent:` trailer.
    has_commit: bool,
    /// The built rule holds: its checks are all cited and its dependencies
    /// are done (with no checks: a commit, or its dependencies done).
    /// Built work is never built again, whatever its status.
    built: bool,
    started: bool,
    /// In a status with `next = false` and not done: nothing builds it, or
    /// what waits on it, until a record in another status supersedes it.
    held: bool,
    /// Its defined status, if any.
    status: Option<&'a str>,
}

/// Direct successors, chosen *before* testing for rewrites. Looking only at
/// the final head loses the chosen branch when two forks rejoin.
struct History<'a> {
    by_id: HashMap<&'a str, &'a Record>,
    next: HashMap<&'a str, &'a Record>,
}

impl<'a> History<'a> {
    fn new(records: impl Iterator<Item = &'a Record>) -> Self {
        let mut by_id = HashMap::new();
        let mut next: HashMap<&str, &Record> = HashMap::new();
        for r in records {
            by_id.insert(r.meta.id.as_str(), r);
            // Same fork rule as crate::heads (dec-9f1y6f).
            let key = |r: &'a Record| (&r.meta.created, &r.meta.id);
            for old in &r.meta.supersedes {
                if old != &r.meta.id && next.get(old.as_str()).is_none_or(|n| key(n) < key(r)) {
                    next.insert(old.as_str(), r);
                }
            }
        }
        Self { by_id, next }
    }

    fn intents(records: &'a [Record]) -> Self {
        Self::new(records.iter().filter(|r| r.meta.kind == Kind::Intent))
    }

    /// Visit each selected predecessor once. Once a body changes, no
    /// earlier citation reaches this head, even if the body changes back.
    fn walk(&self, head: &'a Record, mut visit: impl FnMut(&'a str, bool)) {
        if head.meta.supersedes.is_empty() {
            return;
        }
        let mut seen = HashSet::from([head.meta.id.as_str()]);
        let mut queue = VecDeque::from([(head, true)]);
        while let Some((at, same)) = queue.pop_front() {
            for id in &at.meta.supersedes {
                if self
                    .next
                    .get(id.as_str())
                    .is_none_or(|n| n.meta.id != at.meta.id)
                    || !seen.insert(id.as_str())
                {
                    continue;
                }
                let Some(&old) = self.by_id.get(id.as_str()) else {
                    visit(id, false);
                    continue;
                };
                let carries = same
                    && old.meta.kind == Kind::Intent
                    && at.meta.kind == Kind::Intent
                    && crate::moves::same_intent(old, at);
                visit(id, carries);
                queue.push_back((old, carries));
            }
        }
    }

    /// Walks from distinct ends are disjoint. A cycle has no end.
    fn heads(&self, mut visit: impl FnMut(&'a str, &'a Record, bool)) {
        for (&id, &head) in &self.by_id {
            if !self.next.contains_key(id) {
                self.walk(head, |old, same| visit(old, head, same));
            }
        }
    }

    /// The chosen end, and whether the whole path kept the same intent.
    fn resolve(&self, id: &str) -> Option<(&'a str, bool)> {
        self.next.get(id)?;
        let mut result = None;
        self.heads(|old, head, same| {
            if old == id {
                result = Some((head.meta.id.as_str(), same));
            }
        });
        result
    }
}

impl Record {
    /// Superseded ids to report in `check`, with the live record to cite.
    /// Unlike slice tracking this follows replacements of every kind.
    pub fn stale_citation_heads(records: &[Self]) -> HashMap<&str, &Self> {
        let mut heads = HashMap::new();
        History::new(records.iter()).heads(|old, head, same| {
            if !same {
                heads.insert(old, head);
            }
        });
        heads
    }
}

fn stands_for<'a>(heads: &HashMap<&'a str, &'a str>, id: &'a str) -> &'a str {
    heads.get(id).copied().unwrap_or(id)
}

/// The active intent `id` stands for among `records`: itself, or the
/// intent that superseded it.
pub fn live_intent<'a>(records: &'a [Record], id: &'a str) -> &'a str {
    History::intents(records)
        .resolve(id)
        .map_or(id, |(live, _)| live)
}

/// The live intent `id` stands for when it says what `id` says but for its
/// status (each step a `--state` restatement or a ktb move, as
/// [`crate::moves::same_intent`] reads it); else `id` itself. A slice
/// follows its intent to this id (#265).
pub fn status_head<'a>(records: &'a [Record], id: &'a str) -> &'a str {
    match History::intents(records).resolve(id) {
        Some((live, true)) => live,
        _ => id,
    }
}

/// The live intent that stranded `id`'s slice: `id` (read at its status
/// head) was rewritten with another body, and the intent that replaced it
/// (read among intents only, as `graph` reads supersession) is active. A
/// slice planned for `id` never built that intent, so it is not carried to
/// it and fires no move on it (dec-vyps42, dec-1tvwj2). `None` for an
/// intent that is live, only moved by status, or replaced by a non-intent.
pub fn stranded<'a>(records: &'a [Record], id: &'a str) -> Option<&'a str> {
    let history = History::intents(records);
    history.by_id.get(id)?;
    let (live, same) = history.resolve(id)?;
    (!same
        && !records
            .iter()
            .any(|r| r.meta.supersedes.iter().any(|s| s == live)))
    .then_some(live)
}

/// `id` and the intents it superseded, back along `supersedes`, that say
/// what it says but for their status: the ids a citation of its checks may
/// name.
pub fn status_aliases(records: &[Record], id: &str) -> Vec<String> {
    let mut ids = vec![id.to_string()];
    let history = History::intents(records);
    let Some(&head) = history.by_id.get(id) else {
        return ids;
    };
    // A stranded slice can still cite its own earlier status moves, but
    // an id in a cycle (or leading into one) stands only for itself.
    if history.next.contains_key(id) && history.resolve(id).is_none() {
        return ids;
    }
    history.walk(head, |old, same| {
        if same {
            ids.push(old.to_string());
        }
    });
    ids
}

/// The active intents `status` counts done: in a status flagged `done`, or
/// done by their cited checks, trailers and dependencies.
pub fn done_intents(root: &Path, records: &[Record]) -> HashSet<String> {
    graph(root, records, false, &[])
        .st
        .iter()
        .filter(|s| s.done)
        .map(|s| s.rec.meta.id.clone())
        .collect()
}

/// The active intents counted done ([`done_intents`]), and those the built
/// rule finds built: checks all cited and dependencies done (with no
/// checks: a commit, or dependencies done), whatever their status says.
/// One `git grep` and one `git log`.
pub fn done_and_built(root: &Path, records: &[Record]) -> (HashSet<String>, HashSet<String>) {
    let g = graph(root, records, false, &[]);
    let of = |f: fn(&State) -> bool| {
        g.st.iter()
            .filter(|s| f(s))
            .map(|s| s.rec.meta.id.clone())
            .collect()
    };
    (of(|s| s.done), of(|s| s.built))
}

/// Active intents in build order: depth first from the intents nothing
/// depends on (oldest first), dependencies in link order before each intent.
fn order<'a>(intents: &[&'a Record], next: &HashMap<&'a str, &'a str>) -> Vec<&'a Record> {
    let by_id: HashMap<&str, &Record> = intents.iter().map(|r| (r.meta.id.as_str(), *r)).collect();
    let deps = |r: &'a Record| -> Vec<&'a Record> {
        r.meta
            .links
            .iter()
            .filter_map(|l| l.strip_prefix("depends_on:"))
            .map(|id| stands_for(next, id))
            .filter(|id| *id != r.meta.id)
            .filter_map(|id| by_id.get(id).copied())
            .collect()
    };
    let depended: HashSet<&str> = intents
        .iter()
        .flat_map(|r| deps(r))
        .map(|r| r.meta.id.as_str())
        .collect();
    let mut roots: Vec<&Record> = intents
        .iter()
        .copied()
        .filter(|r| !depended.contains(r.meta.id.as_str()))
        .collect();
    // A cycle leaves no root; fall back to every intent.
    let mut rest: Vec<&Record> = intents.to_vec();
    let key = |r: &&Record| (r.meta.created.clone(), r.meta.id.clone());
    roots.sort_by_key(key);
    rest.sort_by_key(key);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    fn visit<'a>(
        r: &'a Record,
        deps: &dyn Fn(&'a Record) -> Vec<&'a Record>,
        seen: &mut HashSet<&'a str>,
        out: &mut Vec<&'a Record>,
    ) {
        if !seen.insert(r.meta.id.as_str()) {
            return;
        }
        for d in deps(r) {
            visit(d, deps, seen, out);
        }
        out.push(r);
    }
    for r in roots.into_iter().chain(rest) {
        visit(r, &deps, &mut seen, &mut out);
    }
    out
}

/// Inputs beyond the records: the host (for skill syntax), local state.
pub struct ProgressArgs<'a> {
    pub host: Option<&'a str>,
    pub left: bool,
    /// Unfinished intents `left` leaves out before its page.
    pub skip: usize,
    /// Open slices with a task left, newest first.
    pub slices: Vec<OpenSlice>,
    /// The slice a run stopped last.
    pub stopped: Option<OpenSlice>,
    pub ask: Option<CapAsk>,
    pub findings: usize,
    pub questions: usize,
    pub assumptions: usize,
    /// `[index] skip`: tree signals leave these paths out.
    pub index_skip: &'a [String],
    /// Whether Copilot is active or configured in `ktesio.toml`.
    pub copilot: bool,
}

/// `next`, and `left` when asked. At most two git processes.
struct Graph<'a> {
    /// Active intents in build order, with their state.
    st: Vec<State<'a>>,
    /// Slice intent -> (live intent, every change was status-only).
    slice_heads: HashMap<&'a str, (&'a str, bool)>,
    done_of: HashMap<&'a str, bool>,
    ids: HashSet<&'a str>,
    empty: bool,
    /// Why git could not say what is cited or built.
    git: Option<GitError>,
    signals: Vec<Signal>,
    statuses: Statuses,
}

impl Graph<'_> {
    fn is_done(&self, id: &str) -> bool {
        self.done_of.get(id).copied().unwrap_or(false)
    }
    fn ready(&self, s: &State) -> bool {
        !s.done && !s.held && s.deps.iter().all(|d| self.is_done(d))
    }
    /// The next intent among `st` entries `keep` allows: the first ready
    /// one, preferring one already started (a goal whose parts are done
    /// counts as started).
    fn pick(&self, keep: impl Fn(&State) -> bool) -> Option<&State<'_>> {
        let mut c = self.st.iter().filter(|s| keep(s) && self.ready(s));
        let first = c.next()?;
        if first.started {
            return Some(first);
        }
        c.find(|s| s.started).or(Some(first))
    }
}

/// Intent states from records and git: one `git grep`, one `git log`.
/// `skip`: the `[index] skip` paths, which tree signals leave out.
fn graph<'a>(root: &Path, records: &'a [Record], want_signals: bool, skip: &[String]) -> Graph<'a> {
    graph_at(
        root,
        records,
        want_signals,
        skip,
        View::Work { msg: "" },
        &[],
    )
}

fn graph_at<'a>(
    root: &Path,
    records: &'a [Record],
    want_signals: bool,
    skip: &[String],
    view: View,
    slices: &[OpenSlice],
) -> Graph<'a> {
    let gone: HashSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let intents: Vec<&Record> = records
        .iter()
        .filter(|r| r.meta.kind == Kind::Intent && !gone.contains(r.meta.id.as_str()))
        .collect();
    let mut next_of = HashMap::new();
    let mut aliases: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut slice_heads = HashMap::new();
    let history = History::intents(records);
    history.heads(|old, head, same| {
        let head = head.meta.id.as_str();
        next_of.insert(old, head);
        if history.by_id.contains_key(old) && (same || !gone.contains(head)) {
            slice_heads.insert(old, (head, same));
        }
        if same {
            aliases.entry(head).or_insert_with(|| vec![head]).push(old);
        }
    });
    let cfg = Config::load(root).unwrap_or_default();
    let statuses = Statuses::of(&cfg);
    let empty = intents.is_empty();
    // A status-only predecessor may have been built before any live
    // intent existed. An undated one must leave the log unbounded.
    let since = intents
        .iter()
        .copied()
        .chain(
            aliases
                .values()
                .flatten()
                .filter_map(|id| history.by_id.get(id).copied()),
        )
        .map(|r| r.meta.created.as_str())
        .map(|d| if is_date(d) { d } else { "" })
        .min()
        .unwrap_or("");
    // The grep and the log run at once: the grep is most of the time.
    let rev = match view {
        View::Rev(r) => Some(r),
        View::Work { .. } | View::Staged { .. } => None,
    };
    let (scanned, logged) = std::thread::scope(|s| {
        let log =
            (!empty).then(|| s.spawn(|| built(root, since, rev, &cfg.trackers, &history.by_id)));
        let scanned = match (rev, view) {
            (Some(r), _) => scan_rev(root, r),
            (None, View::Staged { .. }) => scan_staged(root),
            (None, _) => scan(root, want_signals || empty, skip),
        };
        let logged = match log {
            Some(h) => h.join().expect("git log thread"),
            None => Ok(Default::default()),
        };
        (scanned, logged)
    });
    let mut git = None;
    let (mut cited, signals) = scanned.map_err(|e| git = Some(e)).unwrap_or_default();
    let (mut built, mut claimed) = logged.map_err(|e| git = Some(e)).unwrap_or_default();
    if let View::Work { msg } | View::Staged { msg } = view {
        // The commit about to be made counts as made.
        trailers(&cfg.trackers, &history.by_id, msg, &mut built, &mut claimed);
    }
    cited.extend(claimed.iter().cloned());
    // Only status with an unfinished local plan needs a second view.
    // Read HEAD at most once and keep trailer claims in both views.
    let mut committed = None;

    // State per intent, dependencies first.
    let ordered = order(&intents, &next_of);
    let ids: HashSet<&str> = ordered.iter().map(|r| r.meta.id.as_str()).collect();
    let mut st: Vec<State> = Vec::with_capacity(ordered.len());
    let mut done_of: HashMap<&str, bool> = HashMap::new();
    for r in &ordered {
        let id = r.meta.id.as_str();
        let acs = acs_of(&r.body);
        let same = aliases
            .get(id)
            .map_or(std::slice::from_ref(&id), Vec::as_slice);
        let missing: Vec<String> = acs
            .iter()
            .filter(|ac| !same.iter().any(|i| cited.contains(&format!("{i}#{ac}"))))
            .cloned()
            .collect();
        let mut uncommitted = Vec::new();
        if missing.len() < acs.len() && slices.iter().any(|s| same.contains(&s.intent.as_str())) {
            let at_head = committed.get_or_insert_with(|| {
                let (mut checks, _) = scan_rev(root, "HEAD")
                    .map_err(|e| git = Some(e))
                    .unwrap_or_default();
                checks.extend(claimed.iter().cloned());
                checks
            });
            uncommitted.extend(
                acs.iter()
                    .filter(|ac| {
                        !missing.contains(ac)
                            && !same.iter().any(|i| at_head.contains(&format!("{i}#{ac}")))
                    })
                    .cloned(),
            );
        }
        let mut deps: Vec<&str> = Vec::new();
        for d in r
            .meta
            .links
            .iter()
            .filter_map(|l| l.strip_prefix("depends_on:"))
            .map(|d| stands_for(&next_of, d))
        {
            if d != id && ids.contains(d) && !deps.contains(&d) {
                deps.push(d);
            }
        }
        let deps_done = deps
            .iter()
            .all(|d| done_of.get(d).copied().unwrap_or(false));
        let has_commit = same.iter().any(|i| built.contains(*i));
        // What the intent's source tracker, or a person, said of it.
        let (flag_done, active, next) = statuses.flags(&r.meta.tags);
        let is_built = if acs.is_empty() {
            if deps.is_empty() {
                has_commit
            } else {
                deps_done
            }
        } else {
            missing.is_empty() && uncommitted.is_empty() && deps_done
        };
        let done = flag_done || is_built;
        let held = !done && !next;
        let started = done
            || active
            || has_commit
            || missing.len() < acs.len()
            || deps
                .iter()
                .any(|d| done_of.get(d).copied().unwrap_or(false));
        done_of.insert(id, done);
        st.push(State {
            uncommitted,
            rec: r,
            acs,
            missing,
            deps,
            done,
            deps_done,
            has_commit,
            built: is_built,
            started,
            held,
            status: r
                .meta
                .tags
                .iter()
                .filter_map(|t| t.strip_prefix("status-"))
                .find(|w| statuses.get(w).is_some()),
        });
    }
    Graph {
        st,
        slice_heads,
        done_of,
        ids,
        empty,
        git,
        signals,
        statuses,
    }
}

/// Counts per status, for a repo that defines `[[status]]`.
pub fn status_table(root: &Path, records: &[Record]) -> Option<StatusTable> {
    if !Statuses::load(root).custom {
        return None;
    }
    table_of(&graph(root, records, false, &[]))
}

fn table_of(g: &Graph) -> Option<StatusTable> {
    if !g.statuses.custom {
        return None;
    }
    let mut t = StatusTable {
        list: g
            .statuses
            .list
            .iter()
            .map(|s| StatusCount {
                status: s.clone(),
                count: 0,
                built: 0,
            })
            .collect(),
        ..Default::default()
    };
    for s in &g.st {
        let words = g.statuses.undefined(&s.rec.meta.tags);
        match s.status {
            Some(n) => {
                if let Some(c) = t.list.iter_mut().find(|c| c.status.name == n) {
                    c.count += 1;
                    c.built += usize::from(s.built);
                }
            }
            None if words.is_empty() => t.untagged += 1,
            None => {}
        }
        // Beside a defined status, an old word is not the intent's status.
        if s.status.is_some() {
            t.both += usize::from(!words.is_empty());
            continue;
        }
        for w in words {
            match t.undefined.iter_mut().find(|u| u.word == w) {
                Some(u) => u.count += 1,
                None => t.undefined.push(WordCount {
                    word: w.to_string(),
                    count: 1,
                }),
            }
        }
    }
    t.undefined
        .sort_by(|a, b| b.count.cmp(&a.count).then(a.word.cmp(&b.word)));
    Some(t)
}

/// What `status` says of progress.
pub struct Progress {
    pub next: Next,
    pub left: Option<Left>,
    pub table: Option<StatusTable>,
    /// The slice a run stopped last and how to go on with it.
    pub stopped: Option<String>,
    /// Why git could not say what is cited or built.
    pub git: Option<GitError>,
    /// A sparse checkout leaves `.ktesio` out, with what init installed.
    pub hidden: bool,
}

pub fn progress(root: &Path, records: &[Record], a: ProgressArgs) -> Progress {
    let g = graph_at(
        root,
        records,
        a.left,
        a.index_skip,
        View::Work { msg: "" },
        &a.slices,
    );
    let table = table_of(&g);
    let Graph {
        st,
        done_of,
        ids,
        empty,
        git,
        signals,
        ..
    } = &g;
    let (st, done_of, ids, empty) = (st, done_of, ids, *empty);
    let signals = signals.clone();
    let total = st.len();
    let done_n = st.iter().filter(|s| s.done).count();
    let pick = g.pick(|_| true);
    // On hold, or waiting on an intent that is: these are not stuck.
    let mut parked: HashSet<&str> = HashSet::new();
    for s in st.iter().filter(|s| !s.done) {
        if s.held || s.deps.iter().any(|d| parked.contains(d)) {
            parked.insert(s.rec.meta.id.as_str());
        }
    }
    let held_n = st.iter().filter(|s| s.held).count();
    // A repo's own statuses may hold work for other reasons than a hold.
    let on_hold = if g.statuses.custom { "held" } else { "on hold" };
    let settled = if parked.is_empty() {
        format!("all {total} intents done")
    } else {
        format!(
            "{done_n} of {total} intents done; {held_n} {on_hold}{}",
            match parked.len() - held_n {
                0 => String::new(),
                n => format!(", {n} waiting on them"),
            }
        )
    };

    let skill = |name: &str| {
        let sigil = if a.host == Some("codex") { "$" } else { "/" };
        format!("{sigil}{name}")
    };
    // The unfinished intent with the most parts that waits on `id`.
    let goal_of = |id: &str| -> Option<&State> {
        st.iter()
            .filter(|g| g.deps.contains(&id) && !g.done)
            .max_by_key(|g| g.deps.len())
    };
    // With no intent here, they may be in git but not in this checkout.
    let hidden = if empty {
        crate::scan::sparse_out(root, a.copilot)
    } else {
        Vec::new()
    };
    // Suggest an import only while nothing has been recorded yet.
    let import = import_source(root).filter(|_| records.is_empty());
    // Local state is a hint: ids must be valid, the intent active, and an
    // intent whose checks are all cited needs no resume. An intent a status
    // move gave a new id is read as that id (#265).
    // An intent rewritten with another body is not followed (dec-vyps42): its
    // slice is stranded, and `status` says so instead of dropping it (dec-1tvwj2).
    // The live intent is read among intents only (a decision that supersedes
    // the old intent leaves the live one), as `graph` reads supersession.
    // A stranded slice is named while any task is unfinished, planned or
    // not (all stopped or failed): nothing else would show it. Others need
    // a task to run or a stopped task to inspect. A stopped task alone
    // never puts the slice back in the runnable list.
    let followed = |mut s: OpenSlice| {
        match g.slice_heads.get(s.intent.as_str()) {
            Some(&(head, true)) => s.intent = head.to_string(),
            Some(&(live, false)) => {
                s.stranded = true;
                s.live = live.to_string();
            }
            None => {}
        }
        s
    };
    let wanted = |s: &OpenSlice| {
        s.id.len() == 10
            && s.id.starts_with("slc-")
            && s.id.bytes().skip(4).all(crate::util::is_id_char)
            && (s.intent.is_empty()
                || s.stranded
                || (ids.contains(s.intent.as_str())
                    && !st
                        .iter()
                        .any(|x| x.rec.meta.id == s.intent && x.done && !x.acs.is_empty())))
    };
    let stopped = a.stopped.filter(|s| {
        !a.slices
            .iter()
            .any(|other| other.id == s.id && !other.verifying.is_empty())
    });
    let running = a
        .slices
        .iter()
        .find(|s| !s.verifying.is_empty())
        .cloned()
        .map(followed);
    let slice = running.or_else(|| {
        a.slices
            .into_iter()
            .map(followed)
            .find(|s| !s.paused && (s.to_run() > 0 || s.stranded || !s.stopped_tasks.is_empty()))
            .filter(wanted)
    });
    // Named beside `next`, not by it: someone said stop.
    let stopped = stopped.map(followed)
        .filter(|s| s.to_run() > 0 && !s.stranded && wanted(s))
        .map(|s| {
            format!(
                "{id} stopped with {} task(s) left{}; `ktb run {id}` goes on with it, `ktb plan --close {id}` drops it",
                s.to_run(),
                if s.intent.is_empty() {
                    String::new()
                } else {
                    format!(" for {}", s.intent)
                },
                id = s.id
            )
        });
    let unknown = if git.is_none() {
        ""
    } else {
        "; git did not run, so nothing counts as cited or built"
    };

    let next = if let Some(c) = &a.ask {
        if c.state == "paused" {
            Next {
                action: format!("decide on {}, paused at the goal run's cap", c.part),
                cmd: "ktb run --answer continue|redo|kill".into(),
                why: format!(
                    "goal run {} is waiting: inspect the tree, then continue past the cap, redo the intent or kill its session",
                    c.run
                ),
            }
        } else {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let left = (c.at + c.wait_s as i64 - now).max(0) as u64;
            Next {
                action: format!("answer the cap question for {}", c.part),
                cmd: "ktb run --answer keep|pause|kill".into(),
                why: format!(
                    "goal run {} reached its cap while {} runs; with no answer it pauses in {} min",
                    c.run,
                    c.part,
                    left.div_ceil(60)
                ),
            }
        }
    } else if a.findings > 0 {
        Next {
            action: format!("fix {} invalid record file(s)", a.findings),
            cmd: "ktb check".into(),
            why: "records that fail to parse are left out of recall, packs and progress".into(),
        }
    } else if let Some(s) = slice.as_ref().filter(|s| !s.verifying.is_empty()) {
        Next {
            action: format!("wait for verification of {}", s.verifying.join(", ")),
            cmd: "ktb status --left".into(),
            why: format!("verify is running on {}", s.id),
        }
    } else if let Some(s) = slice.as_ref().filter(|s| s.stranded) {
        // A split: another active intent supersedes it directly, and the
        // live one is only the newest of them.
        let also = records
            .iter()
            .filter(|r| r.meta.kind == Kind::Intent && r.meta.id != s.live)
            .filter(|r| r.meta.supersedes.contains(&s.intent) && ids.contains(r.meta.id.as_str()))
            .map(|r| r.meta.id.as_str())
            .min()
            .map_or(String::new(), |o| format!(" ({o} also supersedes it)"));
        let then = match st.iter().find(|x| x.rec.meta.id == s.live) {
            Some(x) if x.done => format!("{} is already done", s.live),
            Some(x) if x.held => format!("{} is {on_hold}", s.live),
            _ => format!("or plan {}", s.live),
        };
        Next {
            action: format!("close the stranded slice {}", s.id),
            cmd: format!("ktb plan --close {}", s.id),
            why: format!(
                "slice {} was planned for {}, which was rewritten as {} with another body{also}, so it is not carried over: {} task(s) done, {} unfinished; close it{}{then}",
                s.id,
                s.intent,
                s.live,
                s.done,
                s.unfinished,
                if then.starts_with("or ") { ", " } else { "; " }
            ),
        }
    } else if let Some(s) = slice.as_ref()
        && let Some(task) = s.stopped_tasks.first()
    {
        Next {
            action: format!("inspect stopped task {task}"),
            cmd: format!("ktb verify {task} --status"),
            why: format!(
                "{task} stopped. Preserve the edits and receipt. Request a bounded repair on the same task before running any more checks."
            ),
        }
    } else if let Some(s) = &slice {
        let (action, cmd, first) = if s.refused.is_empty() {
            (
                "resume the open slice",
                format!("ktb run {}", s.id),
                String::new(),
            )
        } else {
            (
                "make the host's CLI and ktb fit each other",
                "ktb doctor".into(),
                format!("{}; then `ktb run {}` goes on: ", s.refused, s.id),
            )
        };
        Next {
            action: action.into(),
            cmd,
            why: format!(
                "{first}{} planned task(s){}{}{}; if that work is done or dropped, `ktb plan --close {}`",
                s.planned,
                if s.intent.is_empty() {
                    String::new()
                } else {
                    format!(" for {}", s.intent)
                },
                if s.failed > 0 {
                    format!(", {} to try again", s.failed)
                } else {
                    String::new()
                },
                if s.stopped > 0 {
                    format!(", {} stopped", s.stopped)
                } else {
                    String::new()
                },
                s.id
            ),
        }
    } else if let Some(t) = table.as_ref().filter(|t| !t.undefined.is_empty()) {
        let n: usize = t.undefined.iter().map(|u| u.count).sum();
        let words: Vec<String> = t
            .undefined
            .iter()
            .take(5)
            .map(|u| format!("status-{} ({})", u.word, u.count))
            .collect();
        Next {
            action: format!("map {n} intent(s) whose status tag ktesio.toml does not define"),
            cmd: "ktb record intent --map-status".into(),
            why: format!(
                "{} name no [[status]], so those intents read as untagged; the dry run lists them, then OLD=NEW pairs and --write restate them",
                words.join(", ")
            ),
        }
    } else if let Some(s) = pick {
        let id = s.rec.meta.id.as_str();
        let mut why = Vec::new();
        if let Some(g) = goal_of(id) {
            let gd = g
                .deps
                .iter()
                .filter(|d| done_of.get(*d).copied().unwrap_or(false))
                .count();
            why.push(format!(
                "part of {} ({gd}/{} done)",
                g.rec.meta.id,
                g.deps.len()
            ));
        }
        if !s.acs.is_empty() {
            why.push(format!(
                "{}/{} checks cited{}",
                s.acs.len() - s.missing.len(),
                s.acs.len(),
                if s.missing.is_empty() {
                    String::new()
                } else {
                    format!(", missing {}", s.missing.join(" "))
                }
            ));
        }
        why.push(format!("{done_n}/{total} intents done"));
        if held_n > 0 {
            why.push(format!("{held_n} {on_hold}"));
        }
        Next {
            action: format!("build: {}", clip(&s.rec.meta.title)),
            cmd: format!("{} {id}", skill("ktb-build")),
            why: why.join("; ") + unknown,
        }
    } else if !empty && done_n + parked.len() < total {
        let stuck: Vec<&str> = st
            .iter()
            .filter(|s| !s.done && !parked.contains(s.rec.meta.id.as_str()))
            .take(5)
            .map(|s| s.rec.meta.id.as_str())
            .collect();
        Next {
            action: "untangle intents that wait on each other".into(),
            cmd: format!("ktb recall {} --full", stuck.join(" ")),
            why: format!(
                "{} unfinished intent(s), none ready: their depends_on links form a cycle; supersede one link",
                total - done_n - parked.len()
            ),
        }
    } else if !empty && a.questions > 0 {
        Next {
            action: format!("answer {} open question(s)", a.questions),
            cmd: "ktb recall --kind question".into(),
            why: settled,
        }
    } else if !empty && a.assumptions > 0 {
        Next {
            action: format!("settle {} assumption(s)", a.assumptions),
            cmd: "ktb digest".into(),
            why: settled,
        }
    } else if !empty {
        Next {
            action: "shape the next goal".into(),
            cmd: skill("ktb-shape"),
            why: format!("{settled}; give ktb-shape the next goal"),
        }
    } else if !hidden.is_empty() {
        Next {
            action: "add the records to this sparse checkout".into(),
            cmd: format!("git sparse-checkout add {}", hidden.join(" ")),
            why: "git has this repo's records, but the sparse checkout leaves .ktesio out, so no command sees them; shape and record nothing before they are back".into(),
        }
    } else if let Some(src) = import {
        Next {
            action: format!("import the {src} specs as intents"),
            cmd: format!("ktb import --from {src}"),
            why: "no intents yet, but the repo has a spec source".into(),
        }
    } else {
        let found: Vec<String> = signals
            .iter()
            .map(|s| {
                let (one, many) = match s.kind.as_str() {
                    "marker" => ("marker", "markers"),
                    "skipped-test" => ("skipped test", "skipped tests"),
                    _ => ("unchecked item", "unchecked items"),
                };
                format!("{} {}", s.n, if s.n == 1 { one } else { many })
            })
            .collect();
        Next {
            action: "find what's left and shape it into intents".into(),
            cmd: format!("{} \"what's left\"", skill("ktb-shape")),
            why: if found.is_empty() {
                "no intents yet".into()
            } else {
                format!(
                    "no intents yet; the tree has {} (`ktb status --left`)",
                    found.join(", ")
                )
            },
        }
    };

    let left = a.left.then(|| {
        // Build order, the ones on hold last: they are not next.
        let mut unfinished: Vec<&State> = st.iter().filter(|s| !s.done && !s.held).collect();
        unfinished.extend(st.iter().filter(|s| s.held));
        let mut intents: Vec<IntentLeft> = unfinished
            .iter()
            .skip(a.skip)
            .take(LEFT_MAX)
            .map(|s| IntentLeft {
                id: s.rec.meta.id.clone(),
                title: clip(&s.rec.meta.title),
                state: if s.held {
                    "held"
                } else if s.started {
                    "doing"
                } else {
                    "todo"
                }
                .into(),
                status: if g.statuses.custom {
                    s.status.unwrap_or("").to_string()
                } else {
                    String::new()
                },
                moved: crate::moves::moved_of(s.rec).map(|(from, event, at)| MovedIn {
                    from,
                    event,
                    commit: if is_sha(&at) { at } else { String::new() },
                }),
                acs: if s.acs.is_empty() {
                    String::new()
                } else {
                    format!("{}/{}", s.acs.len() - s.missing.len(), s.acs.len())
                },
                uncommitted: s.uncommitted.clone(),
                missing: s.missing.iter().take(10).cloned().collect(),
                parts: if s.deps.is_empty() {
                    String::new()
                } else {
                    let d = s
                        .deps
                        .iter()
                        .filter(|d| done_of.get(*d).copied().unwrap_or(false))
                        .count();
                    format!("{d}/{}", s.deps.len())
                },
                waits: s
                    .deps
                    .iter()
                    .filter(|d| !done_of.get(*d).copied().unwrap_or(false))
                    .map(|d| d.to_string())
                    .collect(),
            })
            .collect();
        // A move made in a commit (verify's) names no commit: the one that
        // added its record does.
        let need: Vec<(usize, &str)> = intents
            .iter()
            .enumerate()
            .filter(|(_, i)| i.moved.as_ref().is_some_and(|m| m.commit.is_empty()))
            .filter_map(|(k, i)| {
                st.iter()
                    .find(|s| s.rec.meta.id == i.id)
                    .map(|s| (k, s.rec.path.as_str()))
            })
            .collect();
        let paths: Vec<&str> = need.iter().map(|(_, p)| *p).collect();
        let added = added_in(root, &paths);
        for (k, p) in need {
            if let (Some(c), Some(m)) = (added.get(p), intents[k].moved.as_mut()) {
                m.commit = c.clone();
            }
        }
        let total = unfinished.len();
        let shown = intents.len();
        Left {
            intents,
            more: total.saturating_sub(a.skip + shown),
            total,
            page: crate::ops::page_note(a.skip, shown, total),
            done: done_n,
            held: held_n,
            slice: slice.filter(|s| s.stranded || s.to_run() > 0 || !s.verifying.is_empty()),
            signals,
            missing: missing_release_files(root),
            import: import.map(str::to_string),
        }
    });
    Progress {
        next,
        left,
        table,
        stopped,
        git: g.git,
        hidden: !hidden.is_empty(),
    }
}

/// One part of a goal to build next.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Part {
    pub id: String,
    pub title: String,
    pub body: String,
    /// `<id>#acN` checks no tracked test cites yet.
    pub missing: Vec<String>,
}

/// A goal's progress, for a goal run.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GoalView {
    pub done: bool,
    /// The intent to build next: a part, or the goal itself once its parts
    /// are done and its own checks are not. None when done or stuck.
    pub next: Option<Part>,
    /// Intents under the goal (itself included) and how many are done.
    pub of: usize,
    pub done_n: usize,
    /// Why git gave no answer, when it gave none: progress is unknown.
    pub git: Option<String>,
    /// Unfinished intents under the goal that are on hold.
    pub held: usize,
}

/// Progress of `goal` and everything it depends on, transitively. None
/// when `goal` is not an active intent.
pub fn goal_view(root: &Path, records: &[Record], goal: &str) -> Option<GoalView> {
    goal_view_skipping(root, records, goal, &[])
}

/// [`goal_view`] whose `next` passes over the intents in `skip` (parts a
/// goal run found blocked); intents that depend on them are not ready.
pub fn goal_view_skipping(
    root: &Path,
    records: &[Record],
    goal: &str,
    skip: &[String],
) -> Option<GoalView> {
    goal_with_slices(root, records, goal, skip, &[])
}

/// Goal evaluation for a checkout with unfinished local tasks.
pub fn goal_with_slices(
    root: &Path,
    records: &[Record],
    goal: &str,
    skip: &[String],
    slices: &[OpenSlice],
) -> Option<GoalView> {
    let g = graph_at(root, records, false, &[], View::Work { msg: "" }, slices);
    if !g.ids.contains(goal) {
        return None;
    }
    let by_id: HashMap<&str, &State> = g.st.iter().map(|s| (s.rec.meta.id.as_str(), s)).collect();
    let mut under: HashSet<&str> = HashSet::new();
    let mut stack = vec![goal];
    while let Some(id) = stack.pop() {
        if under.insert(id) {
            if let Some(s) = by_id.get(id) {
                stack.extend(s.deps.iter().copied());
            }
        }
    }
    let next = g
        .pick(|s| {
            let id = s.rec.meta.id.as_str();
            under.contains(id) && !skip.iter().any(|k| k == id)
        })
        .map(|s| Part {
            id: s.rec.meta.id.clone(),
            title: s.rec.meta.title.clone(),
            body: s.rec.body.clone(),
            missing: s
                .missing
                .iter()
                .map(|ac| format!("{}#{ac}", s.rec.meta.id))
                .collect(),
        });
    Some(GoalView {
        done: g.is_done(goal),
        next,
        of: under.len(),
        done_n: under.iter().filter(|id| g.is_done(id)).count(),
        git: g.git.map(|e| e.to_string()),
        held: under
            .iter()
            .filter(|id| by_id.get(*id).is_some_and(|s| s.held))
            .count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acs_parse() {
        let b = "Why.\nOut of scope: x\nac1: a\n- ac2: b\n  AC3: c\nacx: no\nac: no\n";
        // Lowercase only, as tests cite them (`#ac3`).
        assert_eq!(acs_of(b), vec!["ac1", "ac2"]);
    }

    #[test]
    fn citations_parse() {
        let mut s = HashSet::new();
        citations(
            "// int-abc123#ac1 and int-zzzzzz#ac12, int-abc#ac1, int-abc123#acx, int-abcdeé#ac1 int-abcdef😀",
            &mut s,
        );
        let mut v: Vec<_> = s.into_iter().collect();
        v.sort();
        assert_eq!(v, vec!["int-abc123#ac1", "int-zzzzzz#ac12"]);
    }

    #[test]
    fn secrets_are_not_echoed() {
        assert!(
            location("src/a.rs", "3", "// TODO: rotate the API_KEY here").contains("line hidden")
        );
        assert!(location(".env.local", "1", "TODO=1").contains("line hidden"));
        assert!(location("config/secrets.yml", "1", "# TODO").contains("line hidden"));
        assert_eq!(
            location("src/a.rs", "3", "// TODO: \u{1b}[31mx"),
            "src/a.rs:3: // TODO:  [31mx"
        );
    }

    #[test]
    fn dates() {
        assert!(is_date("2026-11-28"));
        assert!(!is_date("") && !is_date("2026-1-28") && !is_date("--all"));
    }

    #[test]
    fn classify_lines() {
        assert_eq!(classify("a.rs", "    // TODO: x"), Some("marker"));
        assert_eq!(classify("a.rs", "let todos = 1;"), None);
        assert_eq!(classify("a.rs", "unimplemented!()"), Some("marker"));
        assert_eq!(classify("a.rs", "#[ignore]"), Some("skipped-test"));
        assert_eq!(
            classify("a.js", "  it.skip('x', () => {})"),
            Some("skipped-test")
        );
        assert_eq!(classify("a.js", "  xit('x')"), Some("skipped-test"));
        assert_eq!(classify("a.js", "  exit(1)"), None);
        // int-3naq4k#ac1: Iterator::skip, and prose about markers or skipped tests.
        assert_eq!(classify("a.rs", "xs.iter().skip(1)"), None);
        assert_eq!(classify("a.ts", "describe.skip('x')"), Some("skipped-test"));
        assert_eq!(classify("CHANGELOG.md", "- Fix a TODO in the parser"), None);
        assert_eq!(classify("README", "TODO: write this"), None);
        assert_eq!(classify("doc/rg.1", "XXX"), None);
        assert_eq!(classify("docs/ref/testing.txt", "@unittest.skip"), None);
        assert_eq!(classify("ROADMAP.md", "- [ ] ship it"), Some("unchecked"));
        assert_eq!(classify("a.rs", "- [ ] not markdown"), None);
        assert_eq!(
            classify(".github/pull_request_template.md", "- [ ] x"),
            None
        );
    }

    fn git_in(root: &Path, args: &[&str]) {
        let o = std::process::Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=T"])
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }

    fn intent(id: &str, links: &str, body: &str) -> Record {
        let text = format!(
            "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"t\"\ncreated = \"2026-01-01\"\nlinks = [{links}]\n+++\n{body}\n"
        );
        let (meta, body) = crate::record::parse(&text).unwrap();
        Record {
            meta,
            body,
            path: format!(".ktesio/intents/{id}.md"),
            newer: Vec::new(),
        }
    }

    /// A temp repo that is removed when dropped, also when a test fails.
    struct Tmp(std::path::PathBuf);

    impl std::ops::Deref for Tmp {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn facts_repo(name: &str) -> (Tmp, Vec<Record>) {
        let root = std::env::temp_dir().join(format!("ktesio-facts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let root = Tmp(root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        git_in(&root, &["init", "-q"]);
        std::fs::write(root.join("src/a.rs"), "// int-aaaaaa#ac1\n").unwrap();
        git_in(&root, &["add", "-A"]);
        git_in(&root, &["commit", "-qm", "one"]);
        let recs = vec![
            intent("int-aaaaaa", "", "Why.\nac1: x\nac2: y"),
            intent("int-bbbbbb", "\"depends_on:int-aaaaaa\"", "No checks."),
        ];
        (root, recs)
    }

    // int-qn0s8w#ac1: a repo with no `on` reads the same as before: the
    // work-tree facts agree with `done_and_built` and `goal_view`.
    #[test]
    fn facts_leave_a_repo_without_moves_alone() {
        let (root, recs) = facts_repo("plain");
        let f = facts(&root, &recs, View::Work { msg: "" });
        let (done, built_set) = done_and_built(&root, &recs);
        for r in &recs {
            let id = r.meta.id.as_str();
            assert_eq!(f[id].built, built_set.contains(id), "{id}");
            assert_eq!(f[id].built, done.contains(id), "{id}");
        }
        assert!(!f["int-aaaaaa"].built && !f["int-bbbbbb"].built);
        let g = goal_view(&root, &recs, "int-bbbbbb").unwrap();
        assert_eq!(g.next.unwrap().id, "int-aaaaaa");
    }

    #[test]
    fn facts_at_a_revision() {
        let (root, recs) = facts_repo("rev");
        git_in(&root, &["rev-parse", "HEAD"]);
        std::fs::write(root.join("src/b.rs"), "// int-aaaaaa#ac2\n").unwrap();
        git_in(&root, &["add", "-A"]);
        git_in(
            &root,
            &["commit", "-qm", "two\n\nKtesio-Intent: int-aaaaaa"],
        );
        let at = |rev: &str| facts(&root, &recs, View::Rev(rev));
        let one = at("HEAD~1");
        assert_eq!(one["int-aaaaaa"], Facts::default());
        assert_eq!(one["int-bbbbbb"], Facts::default());
        let two = at("HEAD");
        assert_eq!(
            two["int-aaaaaa"],
            Facts {
                committed: true,
                cited: true,
                built: true,
                deps_done: false,
            }
        );
        // Depends on a finished intent and has no checks: built by the rule.
        assert_eq!(
            two["int-bbbbbb"],
            Facts {
                committed: false,
                cited: false,
                built: true,
                deps_done: true,
            }
        );
        // The work tree has not moved from HEAD.
        assert_eq!(facts(&root, &recs, View::Work { msg: "" }), two);
    }

    #[test]
    fn facts_at_the_work_tree_with_pending_trailers() {
        let (root, recs) = facts_repo("work");
        let none = facts(&root, &recs, View::Work { msg: "" });
        assert_eq!(none["int-aaaaaa"], Facts::default());
        // The commit about to be made carries the intent and cites ac2.
        let msg = "feat: x\n\nKtesio-Intent: int-aaaaaa\nKtesio-Checks: int-aaaaaa#ac2\n";
        let pend = facts(&root, &recs, View::Work { msg });
        assert!(pend["int-aaaaaa"].committed && pend["int-aaaaaa"].cited);
        assert!(pend["int-aaaaaa"].built && pend["int-bbbbbb"].deps_done);
        // A tracked file edited and not committed counts, as it does today.
        std::fs::write(root.join("src/a.rs"), "// int-aaaaaa#ac1 int-aaaaaa#ac2\n").unwrap();
        let edited = facts(&root, &recs, View::Work { msg: "" });
        assert!(edited["int-aaaaaa"].cited && !edited["int-aaaaaa"].committed);
    }

    /// int-ax39nt#ac3: citations at a revision and in the index, read
    /// through the scan cache, are those one `git grep` for `#ac` finds.
    #[test]
    fn cached_revision_citations_equal_a_plain_grep() {
        let (root, _) = facts_repo("cited");
        std::fs::create_dir_all(root.join(".ktesio")).unwrap();
        std::fs::write(
            root.join("src/b.rs"),
            "// TODO int-aaaaaa#ac2 int-bbbbbb#ac10\n",
        )
        .unwrap();
        std::fs::write(root.join(".claude.md"), "int-aaaaaa#ac3\n").unwrap();
        git_in(&root, &["add", "-A"]);
        git_in(&root, &["commit", "-qm", "two"]);
        std::fs::write(root.join("src/c.rs"), "// int-aaaaaa#ac4\n").unwrap();
        git_in(&root, &["add", "-A"]);
        // As scans ran before the cache: one grep for `#ac` alone.
        let plain = |target: &str| {
            let ex: Vec<String> = View::CITATION_EXCLUDES
                .iter()
                .map(|s| format!(":(exclude){s}"))
                .collect();
            let o = std::process::Command::new("git")
                .args([
                    "-C",
                    root.to_str().unwrap(),
                    "grep",
                    "-z",
                    "-n",
                    "-I",
                    "-F",
                    "-e",
                    CITE,
                ])
                .args([target, "--", "."])
                .args(&ex)
                .output()
                .unwrap();
            let mut cited = HashSet::new();
            for l in String::from_utf8_lossy(&o.stdout).lines() {
                citations(l.splitn(3, '\0').nth(2).unwrap(), &mut cited);
            }
            cited
        };
        // Cold, then with the work tree's scan cached.
        for _ in 0..2 {
            for rev in ["HEAD", "HEAD~1"] {
                assert_eq!(scan_rev(&root, rev).unwrap().0, plain(rev), "{rev}");
            }
            let staged = scan_staged(&root).unwrap().0;
            assert_eq!(staged, plain("--cached"));
            assert!(staged.contains("int-aaaaaa#ac4") && staged.contains("int-bbbbbb#ac10"));
            assert!(scan(&root, true, &[]).is_ok());
        }
    }
}
