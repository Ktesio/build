//! `ktb import --from bmad|speckit`: turn another framework's documents
//! into Ktesio Build records. Specs, PRDs, epics and stories become intents with
//! acceptance checks; architecture, ADRs, research and the constitution
//! become decisions; answered clarifications become decisions and open
//! ones questions; API contracts become contracts. Every check is kept: a
//! document with more than one record holds is split into part intents.
//! A dropped document arrives superseded by one `history` decision. Every
//! record keeps a `source` (`path#hash`, the file's real path in the repo),
//! so a re-import skips what it has
//! and supersedes what changed. Cleanup removes the framework's scaffolding
//! and its rules block, after listing what still mentions them. Rust only:
//! no model tokens.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ktesio_model::{
    Error, Kind, MOVED_BY_KTB, Record, RecordArgs, Repo, Result, closed_mark, given_up,
    resolved_label, resolved_line, title_given_up,
};
use serde::Serialize;
use xxhash_rust::xxh3::xxh3_64;

const BODY_MAX: usize = 1_800;
/// An intent body over this is split into part intents: a record holds
/// 8 KB, and a pack should not spend a tier's budget on one intent.
const SPLIT_AT: usize = 6_000;

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub kind: Kind,
    pub title: String,
    pub source: String,
    /// `new`, `same` (already imported) or `changed` (supersedes `old`).
    pub state: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub old: String,
    #[serde(skip)]
    body: String,
    #[serde(skip)]
    tags: Vec<String>,
    /// Source locations of items this one fully supersedes: an ADR's
    /// older ADRs, a dropped document's records.
    #[serde(skip)]
    replaces: Vec<String>,
    /// Source locations of the part intents this one depends on.
    #[serde(skip)]
    parts: Vec<String>,
    /// Source locations of the intents this one `touches`: a deferred
    /// entry's spec or story.
    #[serde(skip)]
    touches: Vec<String>,
    /// Ids of history records this one ends: its document is live again.
    #[serde(skip)]
    revives: Vec<String>,
    /// Ids of part intents the old record depended on that the document no
    /// longer has: this rewrite supersedes them.
    #[serde(skip)]
    retires: Vec<String>,
    /// Source locations whose record this one takes over when it is new:
    /// a story's section in an epics file, once the story has a file.
    #[serde(skip)]
    was: Vec<String>,
    /// The location an older import keyed this ledger entry by, when its
    /// record there (live, or given up) is this entry's: the record this
    /// one rewrites or keeps.
    #[serde(skip)]
    legacy: String,
    /// For a story read from its own file, the epics-file section it stands
    /// in for (`path@heading`) and that section's lines; their digest
    /// follows the hash in `source` after a `.`.
    #[serde(skip)]
    section: String,
    #[serde(skip)]
    section_lines: Vec<String>,
    /// Lines of that section this one does not hold, nor a check of the
    /// record it takes over.
    #[serde(skip)]
    unheld: Vec<String>,
    /// What a `changed` item changes in the record it supersedes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes: Option<Changes>,
}

impl Item {
    fn new(kind: Kind, title: String, body: String, source: String, tags: Vec<String>) -> Item {
        Item {
            kind,
            title,
            source,
            state: "new",
            id: String::new(),
            old: String::new(),
            body,
            tags,
            replaces: Vec::new(),
            parts: Vec::new(),
            touches: Vec::new(),
            revives: Vec::new(),
            retires: Vec::new(),
            was: Vec::new(),
            legacy: String::new(),
            section: String::new(),
            section_lines: Vec::new(),
            unheld: Vec::new(),
            changes: None,
        }
    }
}

/// How a rewrite differs from the record it supersedes. A link is an id,
/// or the `path@key` of a record not written yet; a part that is itself
/// rewritten is no change here (its own item says what changes). Checks
/// and text are compared without `acN:` and `(line N)`. Each list holds at
/// most [`CHANGES_MAX`]; `more` counts what was left out, by list.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Changes {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub title: bool,
    /// The text outside the checks.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub body: bool,
    /// Only line numbers moved: the document shifted.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lines: bool,
    /// Only `acN` numbers (and maybe lines) moved: the same checks in the
    /// same order, as when an older import numbered each part from `ac1`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub numbers: bool,
    /// The old record's `path@key`, when the document moved.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub moved: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links_added: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links_removed: Vec<String>,
    /// Linked records that are rewritten too: the link moves to the new one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub relinked: Vec<String>,
    /// History records this rewrite ends: the document is live again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub revives: Vec<String>,
    /// Part intents the document no longer has: this rewrite supersedes them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub retires: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks_added: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks_removed: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags_added: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags_removed: Vec<String>,
    /// The epics-file section (`path@heading`) of a story read from its own
    /// file whose text changed: no record holds that text.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub section: String,
    /// When a story's file takes over its record: the lines of its
    /// epics-file section its own record does not hold (nor the old
    /// record's checks), which the import leaves in that file alone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub text_dropped: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub more: BTreeMap<&'static str, usize>,
}

const CHANGES_MAX: usize = 5;

impl Changes {
    /// One line for the text output: `links +a -b; checks +2 -1; title`.
    pub fn say(&self) -> String {
        let mut v = Vec::new();
        let n = |k: &str, l: &[String]| l.len() + self.more.get(k).copied().unwrap_or(0);
        let list = |k: &str, sign: &str, l: &[String]| -> Vec<String> {
            let mut w: Vec<String> = l.iter().map(|x| format!("{sign}{x}")).collect();
            if let Some(m) = self.more.get(k) {
                w.push(format!("{sign}{m} more"));
            }
            w
        };
        let pm = |a: &str, add: &[String], r: &str, rm: &[String]| {
            let mut w = list(a, "+", add);
            w.extend(list(r, "-", rm));
            w.join(" ")
        };
        if !self.moved.is_empty() {
            v.push(format!("moved from {}", self.moved));
        }
        if !self.links_added.is_empty() || !self.links_removed.is_empty() {
            v.push(format!(
                "links {}",
                pm(
                    "links_added",
                    &self.links_added,
                    "links_removed",
                    &self.links_removed
                )
            ));
        }
        if !self.relinked.is_empty() {
            v.push(format!(
                "relinked {}",
                list("relinked", "", &self.relinked).join(" ")
            ));
        }
        if !self.revives.is_empty() {
            v.push(format!(
                "revives {}",
                list("revives", "", &self.revives).join(" ")
            ));
        }
        if !self.retires.is_empty() {
            v.push(format!(
                "retires {}",
                list("retires", "", &self.retires).join(" ")
            ));
        }
        if !self.checks_added.is_empty() || !self.checks_removed.is_empty() {
            v.push(format!(
                "checks +{} -{}",
                n("checks_added", &self.checks_added),
                n("checks_removed", &self.checks_removed)
            ));
        }
        if !self.tags_added.is_empty() || !self.tags_removed.is_empty() {
            v.push(format!(
                "tags {}",
                pm(
                    "tags_added",
                    &self.tags_added,
                    "tags_removed",
                    &self.tags_removed
                )
            ));
        }
        if !self.section.is_empty() {
            v.push(format!("epics section {}", self.section));
        }
        if self.title {
            v.push("title".into());
        }
        if self.body {
            v.push("text".into());
        } else if self.numbers {
            v.push("check numbers".into());
        } else if self.lines {
            v.push("line numbers".into());
        }
        if v.is_empty() {
            "source hash only".into()
        } else {
            v.join("; ")
        }
    }

    /// The checks the rewrite drops, one line each for the text output:
    /// what a citation of the old record's `acN` may still name.
    pub fn dropped(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .checks_removed
            .iter()
            .map(|t| format!("drops check: {t}"))
            .collect();
        if let Some(m) = self.more.get("checks_removed") {
            v.push(format!("drops {m} more"));
        }
        v.extend(
            self.text_dropped
                .iter()
                .map(|t| format!("drops epics text: {t}")),
        );
        v
    }
}

#[derive(Debug, Default, Serialize)]
pub struct ImportOut {
    pub from: String,
    pub dry_run: bool,
    pub items: Vec<Item>,
    pub counts: BTreeMap<String, usize>,
    /// Items by what they came from: story, epic, adr, change-proposal, ...
    pub by_type: BTreeMap<String, usize>,
    /// Document folders read: from the framework's config, else its
    /// default folders and the folders earlier imports read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// Symlinks the documents were read through, as `name -> real path`.
    /// Records name the real path, unless it is outside the repo.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    /// How the build tracker (BMAD sprint-status.yaml) matched story files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracker: Option<Tracker>,
    /// Files in story folders that are not stories (reviews, runbooks, evidence).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    /// Records an earlier import made from files now skipped, or from a
    /// section its file no longer has; supersede or drop them by hand.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stale: Vec<String>,
    /// Documents whose lines moved, by text added or removed that no record
    /// holds (a dated note, say): their records stay as they are.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines_moved: Vec<String>,
    /// Documents whose new or changed records name them by path alone: no
    /// `--source-ref` commit nor `HEAD` holds the text read (uncommitted,
    /// edited, or outside git), so no `at <commit>` pins it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unpinned: Vec<String>,
    /// Links its records would leave out, as `place rel:place`: the
    /// document linked to is neither imported now nor held by a live record.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unlinked: Vec<String>,
    /// Records left `same` whose status tag is not the one their document
    /// gives, as when a restatement kept the importer's `source`: nothing
    /// is rewritten, so restate the record or fix the document.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub state_drift: Vec<StateDrift>,
    /// Stories of an epics file, and deferred-work entries, an intent
    /// written by hand already stands for: not imported; a story's epic
    /// depends on that intent.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub matched: Vec<Matched>,
    /// Dated status lines of a deferred-work ledger that no entry holds
    /// (one before a section's first entry), as `path:line: text`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub orphans: Vec<String>,
    /// Framework scaffolding (agents, commands, templates); removed only with --cleanup.
    pub scaffolding: Vec<String>,
    /// Framework folders cleanup leaves alone: your customisations and files
    /// the framework did not install.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// Agent rule files (AGENTS.md, CLAUDE.md) that hold the framework's own
    /// workflow block. --cleanup removes the block, and the Ktesio Build
    /// block stops deferring to it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules_block: Vec<String>,
    /// Rule files whose framework block has no end marker. Cleanup leaves
    /// it; delete it by hand, then run `ktb init`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules_open: Vec<String>,
    /// Scaffolding paths that tracked files outside them still mention (a
    /// package.json script, a CI step): cleanup breaks those. Listed on a
    /// dry run and when cleanup runs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<Mention>,
    pub removed: bool,
    /// HEAD is behind its upstream: the documents may be old.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind: Option<crate::upstream::Behind>,
    /// The newer ktb `.ktesio/installed` names: it may import otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub newer: Option<String>,
    /// Checks too long for one record, cut with their line.
    #[serde(skip_serializing_if = "is_zero")]
    pub checks_cut: usize,
    /// In a repo with `[[status]]`: source words no status names. Their
    /// records get no status tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statuses: Option<StatusReport>,
}

/// What import did with the repo's `[[status]]`.
#[derive(Debug, Serialize)]
pub struct StatusReport {
    /// The statuses a first BMAD import took from sprint-status.yaml's
    /// `Story Status` legend, in its order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub adopted: Vec<Adopted>,
    /// A real import wrote `adopted` to `ktesio.toml`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub written: bool,
    /// With `adopted`: the ktb version `ktesio.toml` now needs; an older one
    /// refuses the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_ktb: Option<String>,
    /// Legend names the status model refuses, left out of `adopted`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
    /// Why adoption fell back, was refused or was skipped.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unmatched: Vec<Unmatched>,
}

impl StatusReport {
    /// Whether it says anything: a part or a note.
    fn any(&self) -> bool {
        !(self.adopted.is_empty()
            && !self.written
            && self.left_out.is_empty()
            && self.notes.is_empty()
            && self.unmatched.is_empty())
    }
}

/// One status taken from BMAD's legend, with its flags.
#[derive(Debug, Serialize)]
pub struct Adopted {
    pub name: String,
    pub description: String,
    pub done: bool,
    pub active: bool,
    pub next: bool,
}

/// A source status word no `[[status]]` name or alias matches.
#[derive(Debug, Serialize)]
pub struct Unmatched {
    pub word: String,
    pub count: usize,
    pub files: Vec<String>,
}

/// Why an import by this ktb may differ from one by ktb `v`, newer.
pub fn newer_say(v: &str) -> String {
    format!(
        "ktb {v} last set this repo up, newer than this ktb ({}), and may import otherwise",
        ktesio_model::VERSION
    )
}

#[derive(Debug, Serialize)]
pub struct Mention {
    pub path: String,
    /// Up to 8 files, code and config before Markdown.
    pub files: Vec<String>,
    /// Those of `files` that name it only in comments (a `#` line in a
    /// `.gitignore`): cleanup breaks nothing there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub more: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Default, Serialize)]
pub struct Tracker {
    pub file: String,
    pub matched: usize,
    /// Tracker keys with no story file or epic.
    pub keys_without_file: Vec<String>,
    /// Imported story files the tracker does not list.
    pub files_without_key: Vec<String>,
    /// Stories the tracker has not marked done that a merge commit on
    /// HEAD names: the tracker may be behind the code.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<Merged>,
    /// Documents whose own status says another state than their tracker
    /// row: the document's word is the one imported. And documents whose
    /// records hold a state a person set by hand that the document does
    /// not give: that state is kept (`kept: "hand"`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<StatusConflict>,
}

/// A document's own status and its tracker row's, when they name
/// different states, or a state set by hand on its records that the
/// document does not give.
#[derive(Debug, Serialize)]
pub struct StatusConflict {
    pub file: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub file_status: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tracker: String,
    /// The side whose state the records hold: `file`, `hand`, or `ktb` (a
    /// move ktb wrote).
    pub kept: &'static str,
    /// The state set by hand or by a ktb move that is kept (the field keeps
    /// its name), and the records holding it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hand: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Merged {
    pub key: String,
    pub status: String,
    /// `<short sha> <subject>` of the newest merge that names it.
    pub commit: String,
}

/// Tracker stories not marked done (or dropped) that a merge on HEAD
/// names and no later revert took back: a squash merge whose subject ends
/// `(N-M) (#398)` or is scoped `type(N-M):` and ends with a pull request
/// number, or a merged branch with an `N-M-...` part (`Merge pull request
/// #398 from me/21-5-ps`, `Merge branch '21-5-ps'`, `Merge remote-tracking
/// branch 'origin/21-5-ps'`, `Merged in 21-5-ps (pull request #12)`). One
/// `git log` of subjects since the tracker file was first committed, at
/// most [`MERGE_LOG`] of them, and only when such a story exists.
fn merged_open(
    root: &Path,
    tracker: &BTreeMap<String, String>,
    file: &str,
    statuses: &ktesio_model::Statuses,
) -> Vec<Merged> {
    // `21-5` of `21-5-hekma-ps`.
    let number = |k: &str| -> Option<String> {
        let mut it = k.splitn(3, '-');
        let (a, b) = (it.next()?, it.next()?);
        let num = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit());
        (num(a) && num(b) && it.next().is_some()).then(|| format!("{a}-{b}"))
    };
    let open: Vec<(&String, &String, String)> = tracker
        .iter()
        .filter(|(_, v)| {
            state_word(statuses, v)
                .is_some_and(|n| n != "dropped" && statuses.get(&n).is_some_and(|s| !s.done))
        })
        .filter_map(|(k, v)| Some((k, v, number(k)?)))
        .collect();
    if open.is_empty() {
        return Vec::new();
    }
    // An older plan in the same history may have used the same numbers.
    // Best effort: no history, no hint.
    let since = ktesio_model::git(root, &["log", "--format=%H", "--diff-filter=A", "--", file])
        .ok()
        .and_then(|l| l.lines().last().map(|h| format!("{h}..HEAD")));
    let cap = format!("-n{MERGE_LOG}");
    let mut args = vec!["log", "--format=%h %s", cap.as_str()];
    args.extend(since.as_deref());
    let Ok(log) = ktesio_model::git(root, &args) else {
        return Vec::new();
    };
    // The story numbers a squash subject names: its last group before the
    // pull request number, or its conventional scope.
    let squash = |t: &str| -> Vec<String> {
        let Some((rest, n)) = t
            .trim_end()
            .strip_suffix(')')
            .and_then(|r| r.rsplit_once("(#"))
        else {
            return Vec::new();
        };
        if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()) {
            return Vec::new();
        }
        let last = rest
            .trim_end()
            .strip_suffix(')')
            .and_then(|r| r.rsplit_once('('))
            .map(|x| x.1);
        let scope = t
            .split_once(':')
            .and_then(|(head, _)| head.strip_suffix(')'))
            .and_then(|h| h.split_once('('))
            .map(|x| x.1);
        last.into_iter()
            .chain(scope)
            .filter_map(|x| number(&format!("{x}-")))
            .collect()
    };
    // The story numbers a merge subject names.
    let named = |subject: &str| -> Vec<String> {
        let branch = subject
            .strip_prefix("Merge pull request #")
            .and_then(|r| r.split_once(" from "))
            .map(|x| x.1.trim())
            .or_else(|| {
                ["Merge branch '", "Merge remote-tracking branch '"]
                    .iter()
                    .find_map(|p| subject.strip_prefix(p))
                    .and_then(|r| r.split_once('\''))
                    .map(|x| x.0)
            })
            .or_else(|| {
                subject
                    .strip_prefix("Merged in ")
                    .and_then(|r| r.split_once(' '))
                    .map(|x| x.0)
            });
        match branch {
            Some(b) => b.split('/').filter_map(number).take(1).collect(),
            None => squash(subject),
        }
    };
    let mut first: BTreeMap<String, String> = BTreeMap::new();
    let mut reverted = std::collections::BTreeSet::new();
    // Newest first: a revert hides the merges before it.
    for l in log.lines() {
        let Some((_, subject)) = l.split_once(' ') else {
            continue;
        };
        if let Some(inner) = subject.strip_prefix("Revert \"") {
            let inner = inner.rsplit_once('"').map_or(inner, |x| x.0);
            reverted.extend(named(inner));
            continue;
        }
        for n in named(subject) {
            if !reverted.contains(&n) {
                first.entry(n).or_insert_with(|| l.to_string());
            }
        }
    }
    open.into_iter()
        .filter_map(|(k, v, n)| {
            first.get(&n).map(|c| Merged {
                key: k.clone(),
                status: v.clone(),
                commit: c.clone(),
            })
        })
        .collect()
}

/// The most commit subjects the tracker cross-check reads.
const MERGE_LOG: usize = 20_000;

#[derive(Clone)]
struct Section {
    level: usize,
    head: String,
    body: Vec<String>,
    /// 1-based file line of the heading (front matter lines for the preamble);
    /// body line `i` is at `line + 1 + i`.
    line: usize,
}

/// A parsed Markdown file: front matter scalars and heading sections.
#[derive(Clone)]
struct Doc {
    fm: BTreeMap<String, String>,
    secs: Vec<Section>,
}

impl Doc {
    fn parse(text: &str) -> Doc {
        let (fm, rest, skip) = front_matter(text);
        Doc {
            fm,
            secs: sections(rest, skip),
        }
    }

    /// `status` from front matter, a `Status:` line before the first H2, or a
    /// `## Status` section.
    fn status(&self) -> Option<String> {
        if let Some(s) = self.fm.get("status") {
            return Some(s.clone());
        }
        for s in self.secs.iter().take_while(|s| s.level < 2) {
            for l in &s.body {
                let t = clean(l.trim());
                if let Some(v) = t
                    .strip_prefix("Status:")
                    .or_else(|| t.strip_prefix("Status "))
                {
                    let v = v.trim().trim_matches(['`', '*', '_']).trim();
                    if !v.is_empty() {
                        return Some(v.to_string());
                    }
                }
            }
        }
        self.secs
            .iter()
            .find(|s| s.head.eq_ignore_ascii_case("status"))
            .map(|s| para(&s.body))
            .filter(|p| !p.is_empty())
    }
}

/// Leading `---` YAML front matter: top-level `key: value` scalars only (lists
/// and nested maps are skipped). Returns them, the rest of the text and the
/// number of lines the block took.
fn front_matter(text: &str) -> (BTreeMap<String, String>, &str, usize) {
    let mut m = BTreeMap::new();
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (m, text, 0);
    };
    // A leading `---` is also a Markdown rule: front matter must open
    // with a `key:` line.
    let first = rest.lines().next().unwrap_or("");
    let key_line = first.split_once(':').is_some_and(|(k, _)| {
        !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || "_-".contains(c))
    });
    if !key_line {
        return (m, text, 0);
    }
    let mut off = text.len() - rest.len();
    for (n, l) in rest.split_inclusive('\n').enumerate() {
        off += l.len();
        let t = l.trim_end();
        if t == "---" || t == "..." {
            return (m, &text[off..], n + 2);
        }
        if l.starts_with([' ', '\t', '-', '#']) {
            continue;
        }
        if let Some((k, v)) = t.split_once(':') {
            let v = scalar(v);
            if !v.is_empty() {
                m.insert(k.trim().to_ascii_lowercase(), v);
            }
        }
    }
    (BTreeMap::new(), text, 0)
}

/// A YAML or TOML scalar without quotes or a trailing ` #` comment.
fn scalar(v: &str) -> String {
    let v = v.trim();
    match v.chars().next() {
        Some(q @ ('"' | '\'')) => {
            let mut out = String::new();
            let mut it = v[1..].chars().peekable();
            while let Some(c) = it.next() {
                if c == q {
                    // YAML escapes a single quote by doubling it.
                    if q == '\'' && it.peek() == Some(&'\'') {
                        it.next();
                        out.push(c);
                        continue;
                    }
                    break;
                }
                if c == '\\' && q == '"' {
                    if let Some(n) = it.next() {
                        out.push(n);
                    }
                    continue;
                }
                out.push(c);
            }
            out.trim().to_string()
        }
        _ => v.split(" #").next().unwrap_or("").trim().to_string(),
    }
}

/// Where a line sits against a code fence.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fenced {
    Out,
    /// The line that opens or closes a fence.
    Edge,
    In,
}

/// An open code fence, as CommonMark has it: three or more backticks or
/// tildes, closed only by a line of the same character at least as long
/// with nothing after it. A backtick line inside a `~~~` block, or the
/// other way round, is content.
#[derive(Default)]
struct Fence(Option<(char, usize)>);

impl Fence {
    fn line(&mut self, l: &str) -> Fenced {
        let t = l.trim_start();
        let run = |c: char| t.chars().take_while(|&x| x == c).count();
        match self.0 {
            Some((c, n)) => {
                let k = run(c);
                if k >= n && t[k..].trim().is_empty() {
                    self.0 = None;
                    Fenced::Edge
                } else {
                    Fenced::In
                }
            }
            None => {
                for c in ['`', '~'] {
                    let k = run(c);
                    if k >= 3 && !(c == '`' && t[k..].contains('`')) {
                        self.0 = Some((c, k));
                        return Fenced::Edge;
                    }
                }
                Fenced::Out
            }
        }
    }
}

fn sections(text: &str, skip: usize) -> Vec<Section> {
    let mut v = vec![Section {
        level: 0,
        head: String::new(),
        body: vec![],
        line: skip,
    }];
    let mut fence = Fence::default();
    for (i, l) in text.lines().enumerate() {
        let out = fence.line(l) == Fenced::Out;
        let hashes = l.chars().take_while(|c| *c == '#').count();
        if out && (1..=6).contains(&hashes) && l[hashes..].starts_with(' ') {
            v.push(Section {
                level: hashes,
                head: heading(&l[hashes..]),
                body: vec![],
                line: skip + i + 1,
            });
        } else {
            v.last_mut().expect("non-empty").body.push(l.to_string());
        }
    }
    v
}

/// A heading's text without markup or a trailing `*(mandatory)*` note.
fn heading(s: &str) -> String {
    let h = clean(s);
    match h.rfind(" *(") {
        Some(i) if h.ends_with(")*") => h[..i].trim().to_string(),
        _ => h,
    }
}

fn clean(s: &str) -> String {
    s.replace("**", "")
        .replace('`', "")
        .trim()
        .trim_end_matches(':')
        .trim()
        .to_string()
}

fn strip_prefix_ci<'a>(s: &'a str, prefixes: &[&str]) -> &'a str {
    for p in prefixes {
        if s.len() >= p.len() && s.is_char_boundary(p.len()) && s[..p.len()].eq_ignore_ascii_case(p)
        {
            return s[p.len()..].trim_start_matches([':', ' ', '-', '—']).trim();
        }
    }
    s
}

/// The H1, else the front matter `title`, else `fallback`.
fn title_of(doc: &Doc, fallback: &str) -> String {
    let h = doc
        .secs
        .iter()
        .find(|s| s.level == 1)
        .map(|s| s.head.as_str())
        .or(doc.fm.get("title").map(String::as_str))
        .unwrap_or(fallback);
    let t = strip_prefix_ci(
        h,
        &[
            "Feature Specification",
            "Implementation Plan",
            "Product Requirements Document",
            "PRD",
            "Story",
            "Epic",
        ],
    );
    let t = if t.is_empty() { fallback } else { t };
    clip(t, 110)
}

fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.len() <= n {
        return s.to_string();
    }
    let mut e = n - 3;
    while !s.is_char_boundary(e) {
        e -= 1;
    }
    format!("{}...", &s[..e])
}

/// `- x`, `* x`, `+ x` or `1. x` at the start of `l`: the item text.
fn marker(l: &str) -> Option<&str> {
    l.strip_prefix("- ")
        .or_else(|| l.strip_prefix("* "))
        .or_else(|| l.strip_prefix("+ "))
        .or_else(|| {
            let d = l.chars().take_while(char::is_ascii_digit).count();
            (d > 0)
                .then(|| {
                    l[d..]
                        .strip_prefix(". ")
                        .or_else(|| l[d..].strip_prefix(") "))
                })
                .flatten()
        })
}

fn unbox(t: &str) -> &str {
    t.trim_start_matches("[ ] ")
        .trim_start_matches("[x] ")
        .trim_start_matches("[X] ")
}

/// `**Label:**` or `**Label**:` alone on a line: a bold pseudo-heading.
fn pseudo(l: &str) -> Option<&str> {
    let (label, after) = l.trim().strip_prefix("**")?.split_once("**")?;
    let label = label.trim().trim_end_matches(':').trim();
    // `**AC2 — title.**` opens a check, it is not a label.
    (matches!(after.trim(), "" | ":")
        && !label.is_empty()
        && label.len() <= 80
        && ac_label(label).is_none())
    .then_some(label)
}

/// A deferred-work section's entries: list entries and bold-led
/// paragraphs, in document order, as `(text, body index, paragraph)`. The
/// preamble's bold lines are notes, not entries.
fn ledger_entries(s: &Section) -> Vec<(String, usize, bool)> {
    let mut entries: Vec<(String, usize, bool)> = items(&s.body)
        .into_iter()
        .map(|(t, i)| (t, i, false))
        .collect();
    if s.level >= 2 {
        entries.extend(
            bold_paragraphs(&s.body)
                .into_iter()
                .map(|(t, i)| (t, i, true)),
        );
    }
    entries.sort_by_key(|e| e.1);
    entries
}

/// Words that open a status line about a ledger entry rather than a new
/// entry: `RESOLVED 2026-11-16 …`.
const STATUS_WORDS: &[&str] = &[
    "RESOLVED",
    "CLOSED",
    "LANDED",
    "APPLIED",
    "DONE",
    "FIXED",
    "MERGED",
    "SHIPPED",
    "BUILT",
    "DEPLOYED",
    "SETTLED",
    "UPDATED",
    "CORRECTED",
    "AMENDED",
    "REOPENED",
    "CHARTERED",
    "MOVED",
    "SUPERSEDED",
    "DROPPED",
];

/// Whether `t` opens with a dated status: one of [`STATUS_WORDS`] (or, when
/// `any`, any capitalised word) and an ISO date, after `**`, `_` or `~~`.
fn status_line(t: &str, any: bool) -> bool {
    let t = t.trim().trim_start_matches(['*', '_', '~', '>', ' ']);
    let w = t.bytes().take_while(u8::is_ascii_alphabetic).count();
    let word = &t[..w];
    let ok = if any {
        w >= 3 && word.starts_with(|c: char| c.is_ascii_uppercase())
    } else {
        STATUS_WORDS.contains(&word) || word == "Resolved"
    };
    // `RESOLVED 2026-…`, or the word alone in bold: `**RESOLVED** 2026-…`.
    let d = t[w..]
        .trim_start_matches(['*', '_'])
        .strip_prefix(' ')
        .unwrap_or("")
        .as_bytes();
    ok && d.len() >= 10
        && d[..10].iter().enumerate().all(|(i, c)| {
            matches!(i, 4 | 7) == (*c == b'-') && (matches!(i, 4 | 7) || c.is_ascii_digit())
        })
}

/// A ledger section's entries as records: each [`ledger_entries`] entry,
/// with the lines after it that belong to it across blank lines, split
/// when it groups several items. Then the body indices of dated status
/// lines no entry holds.
fn ledger_units(s: &Section) -> (Vec<Unit>, Vec<usize>) {
    let lines = &s.body;
    let mut entries = ledger_entries(s);
    // A bold paragraph that is a status line of the entry before it is
    // that entry's, not one of its own.
    let first = entries.first().map_or(0, |e| e.1);
    entries.retain(|e| !(e.2 && e.1 > first && status_line(&lines[e.1], false)));
    let starts: std::collections::BTreeSet<usize> = entries.iter().map(|e| e.1).collect();
    let next_start = |i: usize| starts.range(i + 1..).next().copied().unwrap_or(lines.len());
    let fenced = {
        let mut f = Fence::default();
        lines
            .iter()
            .map(|l| f.line(l.trim()) != Fenced::Out)
            .collect::<Vec<bool>>()
    };
    // Paragraphs: (first line, end), outside fences; an entry opens one.
    let mut paras: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim().is_empty() || fenced[i] {
            i += 1;
            continue;
        }
        let end = (i + 1..lines.len())
            .find(|&j| lines[j].trim().is_empty() || fenced[j] || starts.contains(&j))
            .unwrap_or(lines.len());
        paras.push((i, end));
        i = end;
    }
    let mut orphans = Vec::new();
    let mut tails: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    // Where each of those lines lies in the body.
    let mut tail_at: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
    // The entry each paragraph after the first entry follows, and whether
    // only indented lines lie between them.
    for &(a, b) in &paras {
        let Some(&owner) = starts.range(..=a).next_back() else {
            if status_line(&lines[a], false) {
                orphans.push(a);
            }
            continue;
        };
        // In the entry's own block: its first paragraph.
        if paras
            .iter()
            .any(|&(x, y)| x <= owner && owner < y && a == x)
        {
            continue;
        }
        let is_item = entries.iter().any(|e| e.1 == owner && !e.2);
        let indented = lines[a].starts_with([' ', '\t']);
        // Indented lines under a list entry continue it, as Markdown reads
        // a loose list; unbroken by a line at the margin since.
        let unbroken = (owner..a).all(|j| {
            lines[j].trim().is_empty()
                || lines[j].starts_with([' ', '\t'])
                || paras
                    .iter()
                    .any(|&(x, y)| x <= owner && owner < y && x <= j && j < y)
        });
        let text: Vec<&str> = lines[a..b].iter().map(|l| l.trim()).collect();
        if (is_item && indented && unbroken) || status_line(&lines[a], indented) {
            tails.entry(owner).or_default().push(clean(&text.join(" ")));
            tail_at.entry(owner).or_default().push((a, b));
        } else if status_line(&lines[a], false) {
            orphans.push(a);
        }
    }
    let mut out = Vec::new();
    for (text, i, para) in entries {
        let end = (i + 1..next_start(i))
            .find(|&j| lines[j].trim().is_empty() || fenced[j])
            .unwrap_or(next_start(i));
        let tail = tails.remove(&i).unwrap_or_default();
        // A `resolved:` line among them, read as in the entry.
        let tail_resolved = tail_at
            .remove(&i)
            .unwrap_or_default()
            .into_iter()
            .any(|(a, b)| resolved_in(lines, a..b));
        out.extend(entry_units(
            lines,
            i,
            end,
            para,
            &text,
            &tail,
            tail_resolved,
        ));
    }
    (out, orphans)
}

/// One record of a ledger section: an entry, or one item of an entry that
/// groups several.
struct Unit {
    text: String,
    /// Body index of its first line.
    at: usize,
    para: bool,
    key: String,
    /// Its [`entry_identity`].
    head: String,
    /// The entry's first item, or the whole entry: the one an older
    /// import's record of the entry is read against.
    first: bool,
    /// For the first item of a split entry: the whole entry's text, which
    /// an older import keyed and hashed.
    whole: Option<String>,
    /// It holds a `resolved:` line ([`resolved_in`]).
    resolved: bool,
}

/// The records of the ledger entry at body index `i` (its first paragraph
/// ends at `end`; `text` is that paragraph read, `tail` the lines after it
/// that are its own): one, or one per item when it groups several. Items
/// are, for a list entry that is a bold label alone, its nested bullets at
/// the shallowest depth, each with its lines; else its `summary:` lines,
/// when it has two or more, each with the lines up to the next. The
/// entry's tail goes with its last item; the first item keeps the entry's
/// key.
fn entry_units(
    lines: &[String],
    i: usize,
    end: usize,
    para: bool,
    text: &str,
    tail: &[String],
    tail_resolved: bool,
) -> Vec<Unit> {
    let own = |l: &str| {
        let t = l.trim();
        unbox(marker(t).unwrap_or(t)).to_string()
    };
    let join = |r: std::ops::Range<usize>| -> String {
        let v: Vec<String> = lines[r].iter().map(|l| own(l)).collect();
        clean(&v.join(" "))
    };
    let with_tail = |t: String| {
        if tail.is_empty() {
            t
        } else {
            format!("{t}\n{}", tail.join("\n"))
        }
    };
    let summaries: Vec<usize> = (i..end)
        .filter(|&j| own(&lines[j]).starts_with("summary:"))
        .collect();
    // A bold label alone, `**Review follow-ups:**`.
    let label = pseudo(&own(&lines[i])).map(plain).unwrap_or_default();
    let nested: Vec<usize> = if !para && !label.is_empty() {
        let indent = |j: usize| lines[j].len() - lines[j].trim_start().len();
        let all: Vec<usize> = (i + 1..end)
            .filter(|&j| lines[j].starts_with([' ', '\t']) && marker(lines[j].trim()).is_some())
            .collect();
        let top = all.iter().map(|&j| indent(j)).min().unwrap_or(0);
        all.into_iter().filter(|&j| indent(j) == top).collect()
    } else {
        Vec::new()
    };
    let whole = || {
        vec![Unit {
            text: with_tail(text.to_string()),
            at: i,
            para,
            key: entry_key(lines, i, para),
            head: entry_identity(lines, i).chars().take(200).collect(),
            first: true,
            whole: None,
            resolved: resolved_in(lines, i..end) || tail_resolved,
        }]
    };
    // Bullets first: each may hold its own `source_spec:` and `summary:`.
    let (cuts, label) = if nested.len() >= 2 {
        (nested, Some(label.trim_end_matches(':').to_string()))
    } else if summaries.len() >= 2 {
        (summaries, None)
    } else {
        return whole();
    };
    let lead = (summaries_head(lines, i, cuts[0]), label);
    let mut v = Vec::new();
    for (k, &a) in cuts.iter().enumerate() {
        let b = cuts.get(k + 1).copied().unwrap_or(end);
        let body = join(a..b);
        let t = match &lead {
            (_, Some(l)) => format!("{l}: {body}"),
            (h, None) if !h.is_empty() => format!("{h} {body}"),
            _ => body,
        };
        let t = if k + 1 == cuts.len() { with_tail(t) } else { t };
        let opening = match &lead {
            (h, None) if h.starts_with("source_spec:") => {
                let s = own(&lines[a]);
                let s = s.strip_prefix("summary:").unwrap_or(&s);
                let s = plain(s);
                let s = sentence(&s).trim_end_matches(['.', ',', ';', ':', ' ']);
                format!("{}\n{s}", plain(h))
            }
            _ => entry_opening(lines, a),
        };
        let (key, head) = if k == 0 {
            (
                entry_key(lines, i, para),
                entry_identity(lines, i).chars().take(200).collect(),
            )
        } else {
            (
                key_of(&opening, para),
                opening.to_lowercase().chars().take(200).collect(),
            )
        };
        v.push(Unit {
            text: t,
            at: if k == 0 { i } else { a },
            para,
            key,
            head,
            first: k == 0,
            whole: (k == 0).then(|| text.to_string()),
            // Lines after a blank line are the last item's, as its status
            // lines are.
            resolved: resolved_in(lines, a..b) || (k + 1 == cuts.len() && tail_resolved),
        });
    }
    v
}

/// Whether lines `r` of a ledger section hold a `resolved:` line
/// ([`resolved_line`]), each read with the lines that carry it on: up to a
/// blank line, a list marker or another `key:` label.
fn resolved_in(lines: &[String], r: std::ops::Range<usize>) -> bool {
    let label = |l: &str| {
        let w = l
            .bytes()
            .take_while(|c| c.is_ascii_lowercase() || matches!(c, b'_' | b'-'))
            .count();
        w > 0 && l[w..].starts_with(':')
    };
    r.clone().filter(|&j| resolved_label(&lines[j])).any(|j| {
        let on = lines[j + 1..r.end]
            .iter()
            .map(|l| l.trim())
            .take_while(|l| !l.is_empty() && marker(l).is_none() && !label(l));
        let line: Vec<&str> = std::iter::once(lines[j].trim()).chain(on).collect();
        resolved_line(&line.join(" "))
    })
}

/// The lines of a grouped entry before its first item, read as one line:
/// its `source_spec:` and the like.
fn summaries_head(lines: &[String], i: usize, first: usize) -> String {
    let v: Vec<String> = lines[i..first]
        .iter()
        .map(|l| {
            let t = l.trim();
            unbox(marker(t).unwrap_or(t)).to_string()
        })
        .collect();
    clean(&v.join(" "))
}

/// The source key imports up to 0.0.18 gave a ledger entry: its first 37
/// characters, so entries that open alike shared it and `~n` told them
/// apart by position. Read only to find the records they wrote.
fn legacy_key(it: &str, para: bool) -> String {
    let it = it.replace("~~", "");
    if para {
        format!("p/{}", clip(&it, 40))
    } else {
        clip(&it, 40)
    }
}

/// What names the ledger entry at body index `i`, whatever is added to it
/// later: the first sentence of its first line, or a `source_spec:` line
/// whole with the first sentence of the entry's `summary:` line, compared
/// loosely and without a closing stop, so striking it out, ticking its
/// box, or adding a status line after it or on the same line after a full
/// stop leaves it as it was. Lines are joined by a newline; the last one
/// says what the entry is.
fn entry_identity(lines: &[String], i: usize) -> String {
    entry_opening(lines, i).to_lowercase()
}

/// [`entry_identity`] with its case kept.
fn entry_opening(lines: &[String], i: usize) -> String {
    let opening = |s: &str| {
        let l = plain(s);
        sentence(&l)
            .trim_end_matches(['.', ',', ';', ':', ' '])
            .to_string()
    };
    let first = lines[i].trim();
    let first = unbox(marker(first).unwrap_or(first));
    if !first.starts_with("source_spec:") {
        return opening(first);
    }
    let summary = lines[i + 1..]
        .iter()
        .map(|l| l.trim())
        .take_while(|l| !l.is_empty() && marker(l).is_none())
        .find_map(|l| l.strip_prefix("summary:"))
        .map_or(String::new(), opening);
    format!("{}\n{summary}", plain(first))
}

/// A ledger entry's source key: the start of what its [`entry_identity`]
/// says it is, then a hash of that identity, so an entry keeps its key
/// wherever it moves in the ledger, whatever is inserted before it and
/// whatever is added after its opening. Only entries of one identity share
/// a key, and `~n` tells those apart. Paragraphs are keyed apart from list
/// entries (`p/`).
fn entry_key(lines: &[String], i: usize, para: bool) -> String {
    key_of(&entry_opening(lines, i), para)
}

/// [`entry_key`] from an entry's opening.
fn key_of(opening: &str, para: bool) -> String {
    let h = xxh3_64(opening.to_lowercase().as_bytes()) as u32;
    let p = if para { "p/" } else { "" };
    let what = opening.lines().last().unwrap_or("");
    format!("{p}{} {h:08x}", clip(what, 44))
}

/// A ledger entry's lead: the `summary:` of a `source_spec: … summary: …`
/// entry, else its text.
fn entry_lead(it: &str) -> &str {
    it.split_once("summary:").map_or(it, |x| x.1.trim())
}

/// How much of a ledger entry a record keeps whole; a longer one keeps its
/// head and its tail, where status lines are added.
const ENTRY_MAX: usize = BODY_MAX;

/// How many bytes of dated status lines from between its head and its tail
/// a long entry's record keeps at most, the latest first: with the head and
/// tail, well inside a record's 8 KB.
const STATUS_MAX: usize = 4_000;

/// A ledger entry's text for its record: whole up to [`ENTRY_MAX`], else
/// its head, every dated status line between ([`status_starts`], each up
/// to the next), and its tail, with a note of what was left out.
fn entry_text(it: &str, src: &str) -> String {
    let it = it.trim();
    if it.len() <= ENTRY_MAX {
        return it.to_string();
    }
    let mut h = 1_200;
    while !it.is_char_boundary(h) {
        h -= 1;
    }
    let mut t = it.len() - 500;
    while !it.is_char_boundary(t) {
        t += 1;
    }
    let starts = status_starts(it);
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut room = STATUS_MAX;
    for (k, &s) in starts.iter().enumerate().rev() {
        let e = starts.get(k + 1).copied().unwrap_or(it.len());
        let (a, b) = (s.max(h), e.min(t));
        if a >= b {
            continue;
        }
        if b - a > room {
            continue;
        }
        room -= b - a;
        spans.push((a, b));
    }
    spans.reverse();
    let mut kept = vec![(0, h)];
    kept.extend(spans);
    kept.push((t, it.len()));
    let mut out = String::new();
    let mut left = 0;
    let mut end = 0;
    for (a, b) in kept {
        if a > end {
            out = format!("{} […] {}", out.trim_end(), it[a..b].trim_start());
            left += a - end;
        } else {
            out.push_str(&it[a..b]);
        }
        end = b;
    }
    format!("{out}\n({left} bytes left out here; the whole entry is in {src})")
}

/// Where a dated status line opens in a ledger entry: a capitalised word
/// and an ISO date (`UPDATED 2026-11-12`, `**BUILT 2026-09-01 in …`) at
/// the start of a line or a sentence.
fn status_starts(t: &str) -> Vec<usize> {
    let date = |s: &str| {
        let b = s.as_bytes();
        b.len() >= 10
            && b[..10].iter().enumerate().all(|(i, c)| {
                matches!(i, 4 | 7) == (*c == b'-') && (matches!(i, 4 | 7) || c.is_ascii_digit())
            })
    };
    let mut v = Vec::new();
    for (i, c) in t.char_indices() {
        if !c.is_ascii_uppercase() {
            continue;
        }
        let before = t[..i].trim_end_matches([' ', '\t', '*', '_']);
        // A line's start, or a sentence's after its stop and a space.
        let line = before.is_empty() || before.ends_with('\n');
        let sentence = before.ends_with(['.', '!', '?']) && before.len() < i;
        if !line && !sentence {
            continue;
        }
        let word = t[i..].bytes().take_while(u8::is_ascii_alphabetic).count();
        if word >= 3 && t[i + word..].strip_prefix(' ').is_some_and(date) {
            v.push(i);
        }
    }
    v
}

/// Whether `text` names the file `path` as a whole path: not as the end
/// of a longer one, nor the start of one.
fn names_path(text: &str, path: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '/' | '-' | '_' | '.');
    text.match_indices(path).any(|(i, m)| {
        !text[..i].ends_with(part)
            && !text[i + m.len()..]
                .starts_with(|c: char| c.is_alphanumeric() || c == '-' || c == '_' || c == '/')
    })
}

/// Text compared loosely: no emphasis or code marks, one space between
/// words, lower case.
fn loose(s: &str) -> String {
    plain(s).to_lowercase()
}

/// Text without emphasis or code marks, one space between words.
fn plain(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|c| !matches!(c, '`' | '*' | '~'))
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What tells a ledger entry at body index `i` apart: its bold lead and
/// its first line, compared loosely, each kept only when it is at least
/// four words and 20 characters long.
fn entry_texts(lines: &[String], i: usize) -> Vec<String> {
    let first = lines[i].trim();
    let first = unbox(marker(first).unwrap_or(first));
    let block: Vec<&str> = lines[i..]
        .iter()
        .map(|l| l.trim())
        .take_while(|l| !l.is_empty())
        .collect();
    let joined = block.join(" ");
    let joined = unbox(marker(&joined).unwrap_or(&joined));
    let lead = joined
        .trim_start_matches("~~")
        .strip_prefix("**")
        .and_then(|r| r.split_once("**"))
        .map(|x| x.0);
    let mut v: Vec<String> = Vec::new();
    for t in lead
        .into_iter()
        .chain([first])
        .map(|t| loose(t).trim_end_matches(['.', ',', ';', ':']).to_string())
    {
        if t.len() >= 20 && t.split_whitespace().count() >= 4 && !v.contains(&t) {
            v.push(t);
        }
    }
    v
}

/// Top-level list items, markdown stripped, with their wrapped and nested
/// lines joined on: `(text, body index)`.
fn items(lines: &[String]) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = Vec::new();
    let mut open = false;
    for (i, l) in lines.iter().enumerate() {
        if let Some(t) = marker(l) {
            v.push((unbox(t).to_string(), i));
            open = true;
            continue;
        }
        let t = l.trim();
        if !open {
            continue;
        }
        if t.is_empty()
            || t.starts_with("```")
            || t.starts_with("~~~")
            || t.starts_with('|')
            || pseudo(t).is_some()
        {
            open = false;
        } else if let Some((last, _)) = v.last_mut() {
            last.push(' ');
            last.push_str(unbox(marker(t).unwrap_or(t)));
        }
    }
    v.into_iter()
        .filter_map(|(t, i)| {
            let t = clean(&t);
            (!t.is_empty()).then_some((t, i))
        })
        .collect()
}

/// Top-level paragraphs that open with bold text, such as `**N2 — the
/// handler glue.** It is ...` (or `~~**...**~~` when struck out): a ledger
/// entry written without a list marker. Not entries: a bold line alone, a
/// `**Label:** short value` line, a paragraph that holds a list or ends
/// with `:` before one (`**MEDIUM — follow-ups:**` then `- ...`; the list
/// items are entries of their own) or whose bold lead names the list on
/// its next non-blank line by a range (`**NITS — N1..N6**` before
/// `- **N1** …`), rules (`***`) and fenced text.
/// `(text, body index)`.
fn bold_paragraphs(lines: &[String]) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut fence = Fence::default();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        let unfenced = fence.line(t) == Fenced::Out;
        let bold = t.strip_prefix("~~").unwrap_or(t);
        let starts = unfenced
            && !lines[i].starts_with([' ', '\t'])
            && bold
                .strip_prefix("**")
                .is_some_and(|r| r.chars().next().is_some_and(|c| c != '*' && c != ' '))
            && (i == 0 || lines[i - 1].trim().is_empty());
        if !starts {
            i += 1;
            continue;
        }
        let end = lines[i..]
            .iter()
            .position(|l| l.trim().is_empty())
            .map_or(lines.len(), |n| i + n);
        let block = &lines[i..end];
        let text: Vec<&str> = block.iter().map(|l| l.trim()).collect();
        let text = clean(&text.join(" "));
        let next = lines[end..].iter().find(|l| !l.trim().is_empty());
        // A column-0 list in it, or a `:` that opens the list after it, or
        // a bold lead that names the items of the list after it by a range.
        let lead = bold
            .strip_prefix("**")
            .and_then(|r| r.split_once("**"))
            .map_or("", |x| x.0);
        let heads_list = block[1..].iter().any(|l| marker(l).is_some())
            || text.ends_with(':') && next.is_some_and(|l| marker(l).is_some())
            || next
                .and_then(|l| marker(l))
                .is_some_and(|item| range_lead(lead, item));
        let alone = block.len() == 1 && pseudo(t).is_some();
        // `**Last updated:** 2026-11-29`: a label and its value.
        let value = bold
            .strip_prefix("**")
            .and_then(|r| r.split_once("**"))
            .is_some_and(|(label, rest)| {
                block.len() == 1
                    && label.trim_end().ends_with(':')
                    && rest.split_whitespace().count() <= 3
            });
        if !heads_list && !alone && !value && !text.is_empty() {
            out.push((text, i));
        }
        i = end;
    }
    out
}

/// Whether `lead` names a range of labels (`N1..N6`, `R2–R5`, `N-1..N-6`,
/// `N1..6`) and `item`, the first item of the list after it, opens with
/// the first of them (`**N1** — …`): the lead only introduces that list.
fn range_lead(lead: &str, item: &str) -> bool {
    // `N1` or `N-1`: its letters, and whether the rest is a number.
    let label = |s: &str| -> Option<String> {
        let p: String = s.chars().take_while(char::is_ascii_alphabetic).collect();
        let d = s[p.len()..].strip_prefix('-').unwrap_or(&s[p.len()..]);
        (!p.is_empty() && !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).then_some(p)
    };
    let item = unbox(item).trim_start_matches(['*', '_', '`', '~', ' ']);
    lead.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']'))
        .map(|w| w.trim_matches(|c: char| matches!(c, '.' | ':' | '`' | '"' | '\'' | '*' | '_')))
        .filter_map(|w| {
            ["..", "–", "—", "--", "-", "‑", "−"]
                .iter()
                .filter_map(|sep| w.split_once(sep))
                .find(|(a, _)| label(a).is_some())
        })
        .any(|(a, b)| {
            let Some(pa) = label(a) else {
                return false;
            };
            let same = label(b).is_some_and(|pb| pb == pa)
                || !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit());
            same && item
                .strip_prefix(a)
                .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric()))
        })
}

/// Blank-line separated paragraphs (list markers stripped), skipping quotes,
/// tables, fences, HTML and pseudo-headings: `(text, body index)`.
fn paragraphs(lines: &[String]) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = Vec::new();
    let mut cur: Option<(String, usize)> = None;
    let mut fence = Fence::default();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        let f = fence.line(t);
        if f == Fenced::Edge {
            continue;
        }
        let skip =
            f == Fenced::In || t.starts_with(['>', '|', '<']) || pseudo(t).is_some() || t == "---";
        if t.is_empty() || skip {
            v.extend(cur.take());
            continue;
        }
        let t = unbox(marker(t).unwrap_or(t));
        match &mut cur {
            Some((p, _)) => {
                p.push(' ');
                p.push_str(t);
            }
            None => cur = Some((t.to_string(), i)),
        }
    }
    v.extend(cur);
    v.into_iter()
        .map(|(p, i)| (clean(&p), i))
        .filter(|(p, _)| !p.is_empty())
        .collect()
}

fn para(lines: &[String]) -> String {
    let text: Vec<&str> = lines
        .iter()
        .map(|l| l.trim())
        .skip_while(|l| l.is_empty() || l.starts_with('<'))
        .take_while(|l| !l.is_empty())
        .filter(|l| {
            !l.starts_with('>')
                && !l.starts_with('<')
                && !l.starts_with("**Feature Branch")
                && !l.starts_with("**Created")
                && !l.starts_with("**Status")
                && !l.starts_with("Status:")
        })
        .collect();
    let p = clean(&text.join(" "));
    let p = p
        .strip_prefix("Input: User description:")
        .map(|s| s.trim().trim_matches('"').to_string())
        .unwrap_or(p);
    clip(&p, 600)
}

const AC_HEADS: &[&str] = &[
    "acceptance",
    "criteria",
    "functional requirements",
    "success",
    "outcomes",
];
/// A check longer than this is cut, with its line: only one that one
/// record could not hold. Shorter ones are kept whole, and a document's
/// checks move into more parts instead (see [`SPLIT_AT`]).
const AC_MAX: usize = 4_000;

fn ac_like(h: &str) -> bool {
    let h = h.to_ascii_lowercase();
    AC_HEADS.iter().any(|k| h.contains(k))
        // `Cross-Cutting NFRs`, `NFR`: a word, so `infrared` is not one.
        || h.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| w == "nfr" || w == "nfrs")
}

/// An acceptance id that opens a heading, line or paragraph.
struct AcId<'a> {
    /// `ac2b` of `AC2b`, `ac3` of `AC 3`: lower case, no space or dash.
    key: String,
    /// The source number, kept as `ac<n>`; `None` for a lettered id.
    num: Option<u32>,
    /// The text after the id.
    rest: &'a str,
}

/// `AC1 — text`, `AC 2: text`, `AC-3 text`, and a lettered `AC2b — text`
/// or `AC11a — text`: the id and the text after it. `AC4's owners` and
/// `AC1 is buildable` (a verb such as `is`, `has`, `must` or `wants` after
/// the id) are text that names one.
fn ac_label(h: &str) -> Option<AcId<'_>> {
    if h.len() < 3 || !h.is_char_boundary(2) || !h[..2].eq_ignore_ascii_case("ac") {
        return None;
    }
    let rest = h[2..].trim_start_matches([' ', '-', '#']);
    let d = rest.chars().take_while(char::is_ascii_digit).count();
    let n: u32 = rest[..d].parse().ok()?;
    // One lower-case letter right after the number: `AC2b`, not `AC2bis`.
    let letter = rest[d..].starts_with(|c: char| c.is_ascii_lowercase())
        && !rest[d + 1..].starts_with(|c: char| c.is_ascii_alphanumeric());
    let end = d + usize::from(letter);
    let key = format!("ac{n}{}", &rest[d..end]);
    let num = (!letter).then_some(n);
    let rest = &rest[end..];
    // A verb after the id makes a sentence about the AC.
    let verb = rest.starts_with(' ')
        && rest.split_whitespace().next().is_some_and(|w| {
            [
                "is", "are", "was", "were", "has", "have", "had", "must", "should", "will", "can",
                "wants", "needs",
            ]
            .contains(&w)
        });
    let prose = rest.starts_with(['\'', '’']) || verb;
    (!prose && !rest.starts_with(|c: char| c.is_ascii_alphanumeric())).then(|| AcId {
        key,
        num,
        rest: rest
            .trim_start_matches([' ', ':', '-', '—', '–', '.', ')'])
            .trim(),
    })
}

/// A line that opens with a dated bold label, `**ADDED 2026-08-17** by …`
/// or `**Amended 2026-09-01:** …`: where a criterion came from, not what it
/// requires.
fn provenance(l: &str) -> bool {
    let Some((label, _)) = l.trim().strip_prefix("**").and_then(|r| r.split_once("**")) else {
        return false;
    };
    let mut w = label.trim().trim_end_matches([':', '.']).split_whitespace();
    let date = |d: &str| {
        let b = d.as_bytes();
        b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    };
    matches!(
        (w.next(), w.next(), w.next()),
        (Some(word), Some(d), None) if word.chars().all(|c| c.is_ascii_alphabetic()) && date(d)
    )
}

/// Paragraph `p`, cleaned, without the dated bold label its first line
/// `raw` opens with when the requirement follows it in the same paragraph:
/// `**AMENDED 2026-08-17 (review, BLOCKER):** The writer …` is `The writer
/// …`, and so is `**DECIDED 2026-08-18 (owner). AMENDED later.** The
/// writer …`. The label is a word and an ISO date, then anything up to the
/// bold's end. A label of the word and date alone is [`provenance`]'s.
fn undated(raw: &str, p: &str) -> String {
    let t = raw.trim();
    let t = unbox(marker(t).unwrap_or(t));
    let label = t
        .strip_prefix("**")
        .and_then(|r| r.split_once("**"))
        .map(|x| x.0)
        .filter(|label| {
            let mut w = label.split_whitespace();
            let word = w.next().unwrap_or("");
            let date = w.next().unwrap_or("");
            let d = date.trim_end_matches([':', '.', ',', ';']).as_bytes();
            // `(see **FR-2**)` would end the bold early: leave it.
            label.matches('(').count() == label.matches(')').count()
                && word.len() >= 3
                && word.chars().all(|c| c.is_ascii_alphabetic())
                && word.starts_with(|c: char| c.is_ascii_uppercase())
                && d.len() == 10
                && d.iter().enumerate().all(|(i, c)| {
                    matches!(i, 4 | 7) == (*c == b'-') && (matches!(i, 4 | 7) || c.is_ascii_digit())
                })
        });
    let rest = label
        .map(clean)
        .and_then(|l| p.strip_prefix(l.as_str()))
        .map(|r| r.trim_start_matches([':', '.', ',', ';', ' ', '—', '–']));
    rest.unwrap_or(p).to_string()
}

/// A check an older import wrote with a dated label after its heading,
/// `Title — AMENDED 2026-08-17 (gate): The writer …`, as it reads without
/// the label: `Title — The writer …`. The label is taken to end at its
/// first `: ` or `. `.
fn undated_text(t: &str) -> Option<String> {
    let (head, rest) = t.split_once(" — ")?;
    let w = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let dated = w >= 3
        && rest.starts_with(|c: char| c.is_ascii_uppercase())
        && status_date(rest[w..].strip_prefix(' ')?);
    if !dated {
        return None;
    }
    let end = [": ", ". "].iter().filter_map(|s| rest.find(s)).min()?;
    let after = rest[end + 2..].trim();
    (!after.is_empty()).then(|| format!("{head} — {after}"))
}

/// Whether `s` opens with an ISO date, `2026-08-17`.
fn status_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[..10].iter().enumerate().all(|(i, c)| {
            matches!(i, 4 | 7) == (*c == b'-') && (matches!(i, 4 | 7) || c.is_ascii_digit())
        })
}

/// An acceptance title the story itself withdraws: struck through
/// (`~~…~~`), opening with the word `Superseded` or `Withdrawn`, or opening
/// with a bracketed note that says so, such as `(superseded framing, kept
/// for the record)`. A title that only mentions superseded records later on
/// is a criterion like any other.
fn withdrawn(title: &str) -> bool {
    let t = title.trim();
    let lower = t.to_ascii_lowercase();
    let word = |w: &str| {
        lower
            .strip_prefix(w)
            .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric()))
    };
    let note = [('(', ')'), ('[', ']')].iter().any(|&(open, close)| {
        lower
            .strip_prefix(open)
            .and_then(|r| r.split_once(close))
            .is_some_and(|(n, _)| {
                ["superseded", "withdrawn", "kept for the record"]
                    .iter()
                    .any(|k| n.contains(k))
            })
    });
    (t.len() > 4 && t.starts_with("~~") && t.ends_with("~~"))
        || word("superseded")
        || word("withdrawn")
        || note
}

/// A check from a line or paragraph that opens with an acceptance id and
/// has text after it: `AC3: x` is `x`, numbered 3; a lettered id stays in
/// the text (`AC4b (PR 2b) — x`) and takes no number. `(text, source
/// number, id key)`.
fn ac_text(t: &str) -> Option<(String, Option<u32>, String)> {
    let a = ac_label(t).filter(|a| !a.rest.is_empty())?;
    Some(match a.num {
        Some(n) => (a.rest.to_string(), Some(n), a.key),
        None => (t.to_string(), None, a.key),
    })
}

/// Paragraphs and list items whose bold label is an acceptance id alone,
/// `**AC11a** — Given …` or `- **AC12.** …`, outside code fences, with the
/// Given/When/Then paragraphs after a paragraph joined on. `**AC1 is
/// buildable**` is a bold sentence, not a label. `(text, body index,
/// source number, id key)`.
fn bold_acs(lines: &[String]) -> Vec<(String, usize, Option<u32>, String)> {
    let mut fence = Fence::default();
    let plain: Vec<String> = lines
        .iter()
        .map(|l| match fence.line(l.trim()) {
            Fenced::Out => l.clone(),
            _ => String::new(),
        })
        .collect();
    let labelled = |raw: &str| {
        let raw = raw.trim();
        let raw = unbox(marker(raw).unwrap_or(raw));
        raw.strip_prefix("**")
            .and_then(|r| r.split_once("**"))
            .is_some_and(|(label, after)| {
                let label = label.trim().trim_end_matches(['.', ':']).trim_end();
                ac_label(label).is_some_and(|a| a.rest.is_empty())
                    && !after
                        .trim_start_matches([' ', ':', '.', '-', '—', '–'])
                        .is_empty()
            })
    };
    let mut out = Vec::new();
    for (t, i) in items(&plain) {
        if labelled(&plain[i])
            && let Some((text, num, key)) = ac_text(&t)
        {
            out.push((text, i, num, key));
        }
    }
    let mut last: Option<usize> = None;
    for (p, i) in paragraphs(&plain) {
        let l = p.to_ascii_lowercase();
        let step = ["given", "when", "then", "and "]
            .iter()
            .any(|k| l.starts_with(k));
        if marker(plain[i].trim()).is_some() {
            last = None;
        } else if labelled(&plain[i])
            && let Some((text, num, key)) = ac_text(&p)
        {
            out.push((text, i, num, key));
            last = Some(out.len() - 1);
        } else if let Some(n) = last.filter(|_| step) {
            out[n].0.push(' ');
            out[n].0.push_str(&p);
        } else {
            last = None;
        }
    }
    out.sort_by_key(|x| x.1);
    out
}

/// A heading that opens with a requirement id: `FR-1: Login`, `NFR 3`,
/// `REQ-004`, `SC-2`.
fn req_like(h: &str) -> bool {
    ["NFR", "FR", "REQ", "SC", "BR", "TR", "UR"]
        .iter()
        .filter_map(|p| h.strip_prefix(p))
        .any(|rest| {
            let rest = rest.trim_start_matches([' ', '-', '#']);
            let d = rest.chars().take_while(char::is_ascii_digit).count();
            d > 0 && !rest[d..].starts_with(|c: char| c.is_ascii_alphabetic())
        })
}

/// The id a requirement heading opens with: `FR-1` of `FR-1: Login`,
/// `FR-1.2` of `FR-1.2: Partial refunds`.
fn req_id(h: &str) -> &str {
    let start = h
        .char_indices()
        .skip_while(|(_, c)| c.is_ascii_alphabetic())
        .find(|(_, c)| !matches!(c, ' ' | '-' | '#'))
        .map_or(h.len(), |(i, _)| i);
    let run = h[start..]
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(h.len(), |i| start + i);
    h[..run].trim_end_matches('.').trim()
}

/// A bold label under a requirement whose bullets are its own rules, not
/// notes about it (`**Consequences (testable):**`, `**Behaviour:**`).
fn req_label(l: &str) -> bool {
    let l = l.to_ascii_lowercase();
    [
        "consequence",
        "testable",
        "behavio",
        "rule",
        "must",
        "require",
        "constraint",
        "guarantee",
    ]
    .iter()
    .any(|k| l.contains(k))
}

/// A quoted note that amends the requirement: `*(Amended 2026-10-30.)*`,
/// `*Amended 2026-10-30.*`, `Amendment: ...`.
fn amendment(t: &str) -> bool {
    let w: String = t
        .trim_start_matches(['*', '_', '(', ' '])
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect::<String>()
        .to_ascii_lowercase();
    w == "amended" || w == "amendment"
}

/// A requirement body's top-level bullets (sub-bullets joined on) and its
/// quoted amendment notes (`> *(Amended 2026-10-30.)* ...`), in document
/// order, outside code fences: `(text, body index)`.
fn req_items(lines: &[String]) -> Vec<(String, usize)> {
    // Fenced lines and quote lines are blanked for the bullets: a quote
    // ends a bullet, so a note right under one is not joined on.
    let mut plain: Vec<String> = Vec::with_capacity(lines.len());
    let mut quotes: Vec<(String, usize)> = Vec::new();
    let (mut fence, mut open) = (Fence::default(), false);
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        let fenced = fence.line(t) != Fenced::Out;
        let q = (!fenced)
            .then(|| t.strip_prefix('>'))
            .flatten()
            .map(str::trim);
        plain.push(if fenced || q.is_some() {
            String::new()
        } else {
            l.clone()
        });
        let Some(q) = q else {
            open = false;
            continue;
        };
        // A new dated note starts its own check.
        match quotes.last_mut() {
            Some((t, _)) if open && !amendment(q) => {
                t.push(' ');
                t.push_str(q);
            }
            _ => quotes.push((q.to_string(), i)),
        }
        open = true;
    }
    let mut v: Vec<(String, usize)> = quotes
        .into_iter()
        .filter(|(t, _)| amendment(t))
        .map(|(t, i)| {
            // `*(Amended X.)*` and `*Amended X.*` lose their emphasis.
            let mut t = t.trim().to_string();
            if let Some(m) = t.chars().next().filter(|c| matches!(c, '*' | '_'))
                && let Some(end) = t[1..].find(m)
            {
                t.replace_range(end + 1..end + 2, "");
                t.remove(0);
            }
            (format!("Amendment: {}", clean(&t)), i)
        })
        .collect();
    v.extend(items(&plain));
    v.sort_by_key(|x| x.1);
    v
}

/// One acceptance check found in a document.
struct Check {
    text: String,
    /// File line it starts on.
    line: usize,
    /// Its line is named in the check (a requirement's bullet or note).
    cite: bool,
    /// The number of a source `AC<n>` id, kept as `ac<n>`.
    num: Option<u32>,
    /// The key of the source id it opens with (`ac2b`), numbered or not.
    label: Option<String>,
    /// Index of the section it is grouped under when the document is split:
    /// its requirement heading, else the section that lists it.
    unit: usize,
}

/// A story file's acceptance heading or label: `Acceptance Criteria`, alone
/// or with a note after a dash, colon, comma or bracket, or `Acceptance`
/// alone. Not `Tasks & Acceptance`, `Acceptance Criteria Review` or
/// `Acceptance — read before starting`.
fn story_ac(h: &str) -> bool {
    let h = h
        .trim_start_matches(|c: char| !c.is_alphabetic())
        .trim_end_matches([':', '.', ' '])
        .to_lowercase();
    let rest = ["acceptance criteria", "acceptance criterion"]
        .iter()
        .find_map(|p| h.strip_prefix(p));
    h == "acceptance"
        || rest.is_some_and(|r| {
            r.is_empty()
                || r.trim_start()
                    .starts_with(['—', '–', '-', ':', ',', '(', '['])
        })
}

/// Acceptance checks in document order: `AC1 …` sub-headings (heading plus
/// its Given/When/Then), `FR-1 …` requirement headings (heading plus its
/// first paragraph), and list items (or `Given …` paragraphs) under
/// acceptance-like headings or bold labels such as `**Acceptance Scenarios**:`.
/// In a `story` file that has a [`story_ac`] heading or label, only those
/// count, with the `AC1 …` and `FR-1 …` headings under such a heading.
fn checks(secs: &[Section], story: bool) -> Vec<Check> {
    let story = story
        && secs
            .iter()
            .any(|s| story_ac(&s.head) || s.body.iter().any(|l| pseudo(l).is_some_and(story_ac)));
    let acceptance = |h: &str| if story { story_ac(h) } else { ac_like(h) };
    // Under a story's acceptance heading: the section or a parent.
    let under: Vec<bool> = (0..secs.len())
        .map(|si| {
            let mut level = secs[si].level;
            story_ac(&secs[si].head)
                || (0..si).rev().any(|j| {
                    let parent = secs[j].level < level;
                    if parent {
                        level = secs[j].level;
                    }
                    parent && story_ac(&secs[j].head)
                })
        })
        .collect();
    let counts = |si: usize| !story || under[si];
    // An `Acceptance Criteria` sub-section groups under the feature it
    // belongs to, so parts are named after features, not after the list.
    let group = |mut u: usize| {
        while ac_like(&secs[u].head) {
            match (0..u).rev().find(|&j| secs[j].level < secs[u].level) {
                Some(j) if secs[j].level >= 2 => u = j,
                _ => break,
            }
        }
        u
    };
    let mut out: Vec<Check> = Vec::new();
    // The requirement heading in scope: (section index, level).
    let mut req: Option<(usize, usize)> = None;
    for (si, s) in secs.iter().enumerate() {
        let at = |i: usize| s.line + 1 + i;
        if req.is_some_and(|(_, level)| s.level <= level) {
            req = None;
        }
        // A heading's statement: its first paragraph that is not a dated
        // provenance note, without a dated label that opens it.
        let first = |body: &[String]| {
            paragraphs(body)
                .into_iter()
                .filter(|p| !provenance(&body[p.1]))
                .map(|p| undated(&body[p.1], &p.0))
                .find(|p| !p.is_empty())
                .unwrap_or_default()
        };
        if let Some(a) = ac_label(&s.head).filter(|_| counts(si)) {
            // A criterion the story withdraws is history, not a check.
            if withdrawn(a.rest) {
                continue;
            }
            let p = first(&s.body);
            let text = match (a.num, a.rest.is_empty(), p.is_empty()) {
                (_, _, true) => s.head.clone(),
                (Some(_), true, false) => p,
                (Some(_), false, false) => format!("{} — {p}", a.rest),
                // `AC2b — title`: a lettered id stays in the text.
                (None, _, false) => format!("{} — {p}", s.head),
            };
            // `### AC1` headings group under the section that holds them.
            let unit = req.map(|r| r.0).unwrap_or_else(|| {
                group(
                    (0..si)
                        .rev()
                        .find(|&j| secs[j].level < s.level)
                        .unwrap_or(si),
                )
            });
            out.push(Check {
                text,
                line: s.line,
                cite: false,
                num: a.num,
                label: Some(a.key),
                unit,
            });
            continue;
        }
        if req_like(&s.head) && counts(si) {
            req = Some((si, s.level));
            // Its statement: the first paragraph before its bullets, which
            // are checks of their own.
            let cut = s
                .body
                .iter()
                .position(|l| marker(l).is_some())
                .unwrap_or(s.body.len());
            let p = first(&s.body[..cut]);
            out.push(Check {
                text: if p.is_empty() {
                    s.head.clone()
                } else {
                    format!("{} — {p}", s.head)
                },
                line: s.line,
                cite: false,
                num: None,
                label: None,
                unit: si,
            });
        }
        let unit = req.map_or_else(|| group(si), |r| r.0);
        // Blocks split at bold labels; the labelled acceptance blocks win.
        let mut blocks: Vec<(Option<&str>, usize, usize)> = vec![(None, 0, s.body.len())];
        for (i, l) in s.body.iter().enumerate() {
            if let Some(label) = pseudo(l) {
                blocks.last_mut().expect("non-empty").2 = i;
                blocks.push((Some(label), i + 1, s.body.len()));
            }
        }
        let picked: Vec<(usize, usize)> = blocks
            .iter()
            .filter(|b| b.0.is_some_and(acceptance))
            .map(|b| (b.1, b.2))
            .collect();
        // A requirement's own bullets and amendment notes, outside its
        // acceptance blocks: each a check that names the requirement.
        let mut own = false;
        if req.is_some_and(|r| r.0 == si) {
            let id = req_id(&s.head);
            let mine = |b: &&(Option<&str>, usize, usize)| match b.0 {
                None => true,
                Some(l) => !ac_like(l) && req_label(l),
            };
            for b in blocks.iter().filter(mine) {
                let n = out.len();
                out.extend(
                    req_items(&s.body[b.1..b.2])
                        .into_iter()
                        .map(|(t, i)| Check {
                            text: format!("{id}: {t}"),
                            line: at(b.1 + i),
                            cite: true,
                            num: None,
                            label: None,
                            unit,
                        }),
                );
                own |= out.len() > n;
            }
        }
        let picked = if !picked.is_empty() {
            picked
        } else if acceptance(&s.head) && !own {
            vec![(0, s.body.len())]
        } else {
            continue;
        };
        for (a, b) in picked {
            let lines = &s.body[a..b];
            // List items that carry their own `AC<n>` ids are one check
            // each; a tight list is a single paragraph otherwise.
            let it: Vec<_> = items(lines)
                .into_iter()
                .map(|(t, i)| match ac_text(&t) {
                    Some((text, num, key)) => (text, i, num, Some(key)),
                    None => (t, i, None, None),
                })
                .collect();
            let (ps, ids) = ac_paragraphs(lines);
            let found = if it.iter().any(|x| x.3.is_some()) || !(ids || it.is_empty()) {
                it
            } else {
                ps
            };
            out.extend(found.into_iter().map(|(text, i, num, label)| Check {
                text,
                line: at(a + i),
                cite: false,
                num,
                label,
                unit,
            }));
        }
    }
    // A story's criteria written outside its acceptance section, by a bold
    // label that is an id alone (`**AC11a** — Given …`), when the section
    // names its criteria by id: each an id it does not hold already.
    if story && out.iter().any(|c| c.label.is_some()) {
        let mut have: std::collections::HashSet<String> =
            out.iter().filter_map(|c| c.label.clone()).collect();
        for (si, s) in secs.iter().enumerate().filter(|(si, _)| !under[*si]) {
            for (text, i, num, key) in bold_acs(&s.body) {
                if !have.insert(key.clone()) {
                    continue;
                }
                let line = s.line + 1 + i;
                let at = out.iter().position(|c| c.line > line).unwrap_or(out.len());
                out.insert(
                    at,
                    Check {
                        text,
                        line,
                        cite: false,
                        num,
                        label: Some(key),
                        unit: group(si),
                    },
                );
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|c| seen.insert(c.text.clone()));
    out
}

/// A paragraph or list check: `(text, body index, source number, id key)`.
type Found = (String, usize, Option<u32>, Option<String>);

/// Paragraph checks: `AC1 — title. Given …` paragraphs, with the
/// Given/When/Then paragraphs that follow joined on, and bare `Given …`
/// paragraphs: `(text, body index, source number)`.
fn ac_paragraphs(lines: &[String]) -> (Vec<Found>, bool) {
    let mut out: Vec<Found> = Vec::new();
    let mut open = false;
    let mut ids = false;
    for (p, i) in paragraphs(lines) {
        let l = p.to_ascii_lowercase();
        let gwt = ["given", "when", "then", "and "]
            .iter()
            .any(|k| l.starts_with(k));
        if let Some((text, num, key)) = ac_text(&p) {
            out.push((text, i, num, Some(key)));
            open = true;
            ids = true;
        } else if gwt && open {
            let last = &mut out.last_mut().expect("open").0;
            last.push(' ');
            last.push_str(&p);
        } else if l.starts_with("given") {
            out.push((p, i, None, None));
            open = false;
        } else {
            open = false;
        }
    }
    (out, ids)
}

/// The checks of the live record a rewrite supersedes, its parts' with
/// them: each check's number by its text and by the lettered id it opens
/// with (`AC2b — …`), and every number it holds.
#[derive(Default)]
struct Prior {
    by_text: std::collections::HashMap<String, u32>,
    by_label: std::collections::HashMap<String, u32>,
    used: std::collections::HashSet<u32>,
    /// Checks an older import cut (`...`), by the start it kept.
    cut: Vec<(String, u32)>,
}

impl Prior {
    fn add(&mut self, body: &str) {
        for l in body.lines().map(str::trim) {
            let (Some(t), Some(n)) = (
                check_text(l),
                l.strip_prefix("ac")
                    .and_then(|r| r.split_once(':'))
                    .and_then(|(n, _)| n.parse::<u32>().ok()),
            ) else {
                continue;
            };
            self.used.insert(n);
            self.by_text.entry(loose(t)).or_insert(n);
            // As imports up to 0.0.20 wrote it: a dated label after the
            // heading, which [`undated`] now leaves out.
            if let Some(u) = undated_text(t) {
                self.by_text.entry(loose(&u)).or_insert(n);
            }
            // Imports up to 0.0.16 cut a check at 240 bytes, keeping 234 to 237.
            if let Some(head) = t
                .strip_suffix("...")
                .filter(|h| (230..=237).contains(&h.len()))
            {
                self.cut.push((loose(head), n));
            }
            if let Some(a) = ac_label(t).filter(|a| a.num.is_none()) {
                self.by_label.entry(a.key).or_insert(n);
            }
        }
    }
}

/// `acN: text` lines. A check whose text (loosely, without `(line N)`) is
/// one of `prior`'s keeps that check's number, then a lettered one keeps
/// the number of `prior`'s check that opens with its id; a source `AC<n>`
/// keeps its number, so `AC0` stays `ac0` (the first use of a number
/// wins); the rest take the next number from 1 that is free and that
/// `prior` never held.
fn check_lines(cs: &[&Check], prior: Option<&Prior>) -> Vec<String> {
    let texts: Vec<String> = cs
        .iter()
        .map(|c| {
            if c.text.len() > AC_MAX {
                format!("{} (line {})", clip(&c.text, AC_MAX), c.line)
            } else if c.cite {
                format!("{} (line {})", c.text, c.line)
            } else {
                c.text.clone()
            }
        })
        .collect();
    let mut used = std::collections::HashSet::new();
    let mut ids: Vec<Option<u32>> = texts
        .iter()
        .map(|t| {
            let l = loose(unline(t));
            prior
                .and_then(|p| {
                    p.by_text.get(&l).copied().or_else(|| {
                        // A check an older import cut keeps its number.
                        p.cut
                            .iter()
                            .find(|(h, n)| l.starts_with(h) && !used.contains(n))
                            .map(|c| c.1)
                    })
                })
                .filter(|n| used.insert(*n))
        })
        .collect();
    for (id, c) in ids.iter_mut().zip(cs) {
        if id.is_none() && c.num.is_none() {
            *id = prior
                .zip(c.label.as_ref())
                .and_then(|(p, l)| p.by_label.get(l).copied())
                .filter(|n| used.insert(*n));
        }
    }
    for (id, c) in ids.iter_mut().zip(cs) {
        if id.is_none() {
            *id = c.num.filter(|n| used.insert(*n));
        }
    }
    let mut next = 1;
    for id in ids.iter_mut().filter(|id| id.is_none()) {
        while prior.is_some_and(|p| p.used.contains(&next)) || !used.insert(next) {
            next += 1;
        }
        *id = Some(next);
    }
    texts
        .iter()
        .zip(ids)
        .map(|(a, id)| format!("ac{}: {a}\n", id.unwrap_or(0)))
        .collect()
}

/// An intent from a spec-like document (a BMAD story file when `story`):
/// summary plus every `acN:` check. When that passes [`SPLIT_AT`] the
/// checks move to parts, one per section that holds them (`(section
/// heading, body)`, a long section in several), numbered as one list, and
/// the returned body keeps the summary. `prior` is the live record this
/// one would rewrite: see [`check_lines`].
fn intent_body(
    doc: &Doc,
    title: &str,
    src: &str,
    status: Option<&str>,
    story: bool,
    prior: Option<&Prior>,
) -> (String, Vec<(String, String)>) {
    let secs = &doc.secs;
    let summary = secs
        .iter()
        .find(|s| {
            let h = s.head.to_ascii_lowercase();
            // An H1 such as `Story X: title` is the title, not the summary.
            s.level > 1
                && [
                    "summary",
                    "overview",
                    "goal",
                    "intent",
                    "story",
                    "user scenarios",
                    "description",
                    "introduction",
                ]
                .iter()
                .any(|k| h.contains(k))
        })
        .map(|s| para(&s.body))
        .filter(|p| !p.is_empty())
        .or_else(|| secs.iter().map(|s| para(&s.body)).find(|p| !p.is_empty()))
        .unwrap_or_default();
    let acs = checks(secs, story);
    // One numbering for the document, so no two parts share an `acN`.
    let lines = check_lines(&acs.iter().collect::<Vec<_>>(), prior);
    let tail = |b: &mut String, src: &str| {
        if let Some(st) = status {
            b.push_str(&format!("\nStatus: {st}"));
        }
        b.push_str(&format!("\nFull text: {src}"));
    };
    let mut b = summary.clone();
    if !acs.is_empty() {
        b.push_str("\n\nAcceptance checks:\n");
        b.extend(lines.iter().cloned());
    }
    tail(&mut b, src);
    if b.len() <= SPLIT_AT {
        return (b, Vec::new());
    }
    // Checks by section, in document order.
    let mut units: Vec<(usize, Vec<(&String, &Check)>)> = Vec::new();
    for (l, c) in lines.iter().zip(&acs) {
        match units.iter_mut().find(|u| u.0 == c.unit) {
            Some(u) => u.1.push((l, c)),
            None => units.push((c.unit, vec![(l, c)])),
        }
    }
    let mut parts = Vec::new();
    for (unit, cs) in units {
        let head = &secs[unit].head;
        // (lines, file line of the first check)
        let mut chunks: Vec<(String, usize)> = Vec::new();
        for (l, c) in cs {
            match chunks.last_mut() {
                Some(last) if last.0.len() + l.len() <= SPLIT_AT - 400 => last.0.push_str(l),
                _ => chunks.push((l.clone(), c.line)),
            }
        }
        let many = chunks.len() > 1;
        for (k, (lines, line)) in chunks.into_iter().enumerate() {
            let head = match (head.is_empty(), many) {
                (true, _) => format!("checks {}", parts.len() + 1),
                (false, true) => format!("{head} ({})", k + 1),
                (false, false) => head.clone(),
            };
            let mut body = format!("Part of: {title}\n\nAcceptance checks:\n{lines}");
            tail(&mut body, &format!("{src} (line {line})"));
            parts.push((head, body));
        }
    }
    let mut b = summary;
    b.push_str(&format!(
        "\n\nSplit into {} parts with {} acceptance checks; each part is an intent this one depends on.\n",
        parts.len(),
        acs.len()
    ));
    tail(&mut b, src);
    (b, parts)
}

/// The status a source word names. In a repo with `[[status]]`: a defined
/// name or alias, read from the word's opening (`Ready for Dev - see #12`
/// names `ready-for-dev`), longest opening first, and a shorter opening
/// only when a separator follows it (` - `, `(`, `:`, `,`, `#`), not another
/// plain word (`Done pending QA`, `Done?` and `done-ish` are not `done`);
/// none when no status names it. Without `[[status]]` (and for a dropped
/// mark): [`norm_status`].
fn state_word(statuses: &ktesio_model::Statuses, raw: &str) -> Option<String> {
    let norm = norm_status(raw);
    if !statuses.custom || norm == Some("dropped") {
        return norm.map(str::to_string);
    }
    let (text, words) = lead_parts(raw);
    (1..=words.len())
        .rev()
        .filter(|&n| opening_ends(&text[words[n - 1].1..]))
        .find_map(|n| {
            let w: Vec<&str> = words[..n].iter().map(|x| x.0.as_str()).collect();
            statuses.resolve(&w.join(" "))
        })
        .map(|s| s.name.clone())
}

/// Whether `follow`, the text after a status opening, is empty or starts
/// with a separator rather than another plain word.
fn opening_ends(follow: &str) -> bool {
    let t = follow.trim_start();
    let Some(c) = t.chars().next() else {
        return true;
    };
    let rest = &t[c.len_utf8()..];
    match c {
        ':' | ',' | '#' | '(' | ';' | ')' | ']' | '\u{2014}' | '\u{2013}' => true,
        '-' => {
            follow.starts_with(char::is_whitespace) && rest.is_empty()
                || follow.starts_with(char::is_whitespace) && rest.starts_with(char::is_whitespace)
        }
        '.' => rest.is_empty() || rest.starts_with(char::is_whitespace),
        _ => false,
    }
}

/// A status value without its leading symbols and closing marks, and the
/// words it opens with (lower case, at most six), each with where it ends
/// in that text; the opening stops at the first other mark.
fn lead_parts(raw: &str) -> (String, Vec<(String, usize)>) {
    let text = raw
        .trim()
        .trim_end_matches(['`', '*', '\'', '"', '_', ' '])
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_string();
    let end = text
        .char_indices()
        .find(|(_, c)| !(c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')))
        .map_or(text.len(), |x| x.0);
    let mut words: Vec<(String, usize)> = Vec::new();
    let mut at: Option<usize> = None;
    for (i, c) in text[..end].char_indices().chain([(end, ' ')]) {
        match (c.is_alphanumeric(), at) {
            (true, None) => at = Some(i),
            (false, Some(from)) => {
                words.push((text[from..i].to_lowercase(), i));
                at = None;
            }
            _ => {}
        }
    }
    words.truncate(6);
    (text, words)
}

/// The words a status value opens with, up to the first other mark, after
/// any leading symbols.
fn lead_words(raw: &str) -> Vec<String> {
    lead_parts(raw).1.into_iter().map(|w| w.0).collect()
}

/// `done`, `in-progress`, `on-hold`, `open` or `dropped` from a framework's
/// status word. `status` reads the first three from the tag (done, doing,
/// held); a dropped document arrives as history.
fn norm_status(raw: &str) -> Option<&'static str> {
    let s = raw
        .trim()
        .trim_matches(['`', '*', '\'', '"', '_'])
        .to_ascii_lowercase();
    let any = |ks: &[&str]| ks.iter().any(|k| s.starts_with(k));
    if ktesio_model::status_dropped(&s) {
        Some("dropped")
    } else if any(&[
        "done",
        "complete",
        "closed",
        "merged",
        "shipped",
        "released",
        "implemented",
        "delivered",
    ]) {
        Some("done")
    } else if any(&[
        "review",
        "in-review",
        "in review",
        "in-progress",
        "in progress",
        "in_progress",
        "wip",
        "started",
        "active",
        "implementing",
        "doing",
    ]) {
        Some("in-progress")
    } else if any(&[
        "hold", "on-hold", "on hold", "on_hold", "blocked", "paused", "parked",
    ]) {
        Some("on-hold")
    } else if any(&[
        "backlog",
        "ready",
        "todo",
        "to-do",
        "to do",
        "draft",
        "planned",
        "proposed",
        "open",
        "new",
        "not started",
        "not-started",
        "pending",
        "approved",
        "accepted",
    ]) {
        Some("open")
    } else {
        None
    }
}

/// A `status-<word>` tag from a decision's status line, e.g. `status-accepted`.
fn status_tag(raw: &str) -> Option<String> {
    let w: String = raw
        .trim()
        .trim_matches(['`', '*', '\'', '"', '_'])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect::<String>()
        .to_ascii_lowercase();
    (!w.is_empty()).then(|| format!("status-{w}"))
}

fn section_body(text: &str, src: &str) -> String {
    let t = text.trim();
    if t.len() > BODY_MAX {
        format!("{}\n\nFull text: {src}", clip(t, BODY_MAX))
    } else {
        format!("{t}\n\nSource: {src}")
    }
}

/// A section's body with its sub-sections folded in under their headings.
fn folded(secs: &[Section], i: usize) -> String {
    let mut t = secs[i].body.join("\n");
    for c in secs[i + 1..].iter().take_while(|c| c.level > secs[i].level) {
        t.push_str(&format!(
            "\n\n{} {}\n{}",
            "#".repeat(c.level),
            c.head,
            c.body.join("\n")
        ));
    }
    t
}

/// Reads like a story: a `Story …` heading, acceptance criteria or `AC1` headings.
fn story_like(doc: &Doc) -> bool {
    doc.secs.iter().any(|s| {
        let h = s.head.to_ascii_lowercase();
        h.starts_with("story") || h.contains("acceptance") || ac_label(&s.head).is_some()
    })
}

/// The first sentence of `s`, for a title.
fn sentence(s: &str) -> &str {
    // Skip a short lead such as `Phase 1 — ` before looking for the end.
    let end = [". ", " — ", "; "]
        .iter()
        .filter_map(|p| s.match_indices(p).map(|m| m.0).find(|&i| i >= 24))
        .min()
        .unwrap_or(s.len());
    s[..end].trim()
}

/// `ADR 0001`, `0002 and ADR-0003`, `[ADR 4](0004-x.md)`: the numbers, or
/// `None` when other words qualify them ("ADR 0001 only for X").
fn adr_refs(s: &str) -> Option<Vec<u32>> {
    let mut t = s.to_string();
    while let Some(i) = t.find("](") {
        let end = t[i..].find(')').map_or(t.len(), |e| i + e + 1);
        t.replace_range(i + 1..end, "");
    }
    let mut nums = Vec::new();
    for tok in t.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '&' | '/')) {
        let w = tok
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .to_ascii_lowercase();
        if matches!(w.as_str(), "" | "adr" | "adrs" | "and") {
            continue;
        }
        let n = w.trim_start_matches("adr").trim_start_matches('-');
        match n.parse::<u32>() {
            Ok(n) => nums.push(n),
            Err(_) => return None,
        }
    }
    (!nums.is_empty()).then_some(nums)
}

/// The leading number of an ADR file name: `0004-retire-x` -> 4.
fn adr_number(p: &Path) -> Option<u32> {
    let stem = p.file_stem()?.to_str()?.to_ascii_lowercase();
    let stem = stem
        .trim_start_matches("adr")
        .trim_start_matches(['-', '_']);
    let d: String = stem.chars().take_while(char::is_ascii_digit).collect();
    d.parse().ok()
}

struct Ctx<'a> {
    root: &'a Path,
    /// `root` with symlinks resolved: what a file's real path is cut from.
    real_root: PathBuf,
    /// Symlinks read through, as `name -> real path`.
    links: std::collections::BTreeSet<String>,
    out: Vec<Item>,
    /// Files already read (canonical), so a symlinked or twice-listed file
    /// is imported once.
    seen: std::collections::HashSet<PathBuf>,
    /// Source locations used so far, to keep `path@key` unique.
    locs: BTreeMap<String, usize>,
    /// Newest modification time of the files read, seconds since the epoch.
    newest: u64,
    /// BMAD sprint-status.yaml `development_status`: key -> status.
    tracker: BTreeMap<String, String>,
    tracker_file: String,
    /// The repo's statuses: source words map to their names and aliases.
    statuses: ktesio_model::Statuses,
    /// A first BMAD import may take the tracker's legend as the statuses.
    may_adopt: bool,
    /// The statuses it took, to write to `ktesio.toml`.
    adopted: Vec<ktesio_model::Status>,
    /// Legend names the status model refuses.
    left_out: Vec<String>,
    /// What to tell about adoption: a fallback, a refusal, a skip.
    adopt_notes: Vec<String>,
    /// Why adoption does not apply here, when `--no-statuses` is not why.
    skip_adopt: String,
    /// Source words no status names: word -> (times read, files).
    unmatched: BTreeMap<String, (usize, std::collections::BTreeSet<String>)>,
    used_keys: std::collections::BTreeSet<String>,
    untracked: Vec<String>,
    /// Documents whose own status and tracker row disagree.
    conflicts: Vec<StatusConflict>,
    /// Each spec-like document's own status word and its tracker row's.
    words: std::collections::HashMap<String, (String, String)>,
    skipped: Vec<String>,
    kept: Vec<String>,
    folders: Vec<String>,
    /// What each spec-like document's intent was made from, by location:
    /// the document, its title and status, and whether it is a story file.
    /// A story file that takes over another record numbers its checks again
    /// against that record's.
    made_from: std::collections::HashMap<String, (Doc, String, Option<String>, bool)>,
    /// ADRs that say they are superseded: (path, by number).
    superseded_by: Vec<(String, u32)>,
    /// Epics read from an epics file, written once the story files are read.
    epics: Vec<Epic>,
    /// Live intents with no `source` (written by hand), which may stand
    /// for a story of an epics file: see [`Ctx::hand_story`].
    hand: Vec<Hand>,
    /// Source locations (`path@key`) of live imported records.
    live_locs: std::collections::BTreeSet<String>,
    /// The section digest of each, when its `source` has one.
    live_digests: BTreeMap<String, String>,
    /// Stories a hand-written intent stands for.
    matched: Vec<Matched>,
    /// The checks of each live imported intent (its parts' with them), by
    /// source location: what a rewrite keeps the numbers of.
    priors: std::collections::HashMap<String, Prior>,
    /// Records of ledger entries and their history decisions, live or
    /// not: what an entry keyed the old way is found by.
    ledger: Vec<LedgerRec>,
    /// Deferred-work ledgers, read once every spec and story is.
    ledgers: Vec<PathBuf>,
    /// Dated status lines no ledger entry holds, as `path:line: text`.
    orphans: Vec<String>,
}

/// A record an import wrote for a deferred-work entry (or the history
/// decision over one): its location, that location's key without `~n`,
/// its hash, and whether it is live.
struct LedgerRec {
    id: String,
    loc: String,
    path: String,
    key: String,
    hash: String,
    live: bool,
    /// Superseded by a history decision: the entry was given up.
    dropped: bool,
    body: String,
    supersedes: Vec<String>,
}

/// A deferred-work entry as [`Ctx::deferred`] reads it: where it is, what
/// its record says, and how imports up to 0.0.18 keyed and hashed it.
struct Entry {
    /// Section index and body index.
    sec: usize,
    at: usize,
    title: String,
    mark: Option<String>,
    word: &'static str,
    key: String,
    body: String,
    /// The whole entry as hashed: every byte of it counts.
    hashed: String,
    /// Not cut by the old 600-byte limit, so its old hash proves it unchanged.
    whole: bool,
    /// Its [`entry_identity`], up to 200 characters.
    head: String,
    old_key: String,
    old_body: String,
    old_hash: String,
    /// Index in [`Ctx::ledger`] of the record an older import wrote for it.
    old: Option<usize>,
    /// The location of the spec or story intent it was deferred from.
    touch: Option<String>,
    /// `old_hash` joined by `touch`: the hash of a record an older import
    /// keyed, once rewritten to link its spec.
    touched: Option<String>,
}

/// A live intent written by hand: its id, the story number its title opens
/// with, its `ref`, whether it is tagged `status-dropped`, and its body.
struct Hand {
    id: String,
    title: String,
    num: Option<String>,
    tracker: String,
    dropped: bool,
    body: String,
}

/// A record whose status tags (`record`) are not the ones its document
/// gives (`document`), space-separated.
#[derive(Debug, Serialize)]
pub struct StateDrift {
    pub id: String,
    pub source: String,
    pub record: String,
    pub document: String,
    /// `hand`: a state a person set, or `ktb`: one a move ktb wrote, which
    /// the import keeps (listed here when no tracker was read).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<&'static str>,
}

/// The tag of a record whose state a person set: `record --state` writes
/// it on an imported intent, and an import that keeps the state keeps it.
pub const BY_HAND: &str = "state-by-hand";

#[derive(Debug, Serialize)]
pub struct Matched {
    /// `path@heading` of the story section or document part, or
    /// `path@key` of the deferred entry.
    pub story: String,
    pub id: String,
}

/// An epic section and the stories written inside it.
struct Epic {
    doc: Doc,
    title: String,
    src: String,
    key: String,
    status: Option<String>,
    tags: Vec<String>,
    stories: Vec<StorySec>,
}

/// A `### Story N.M: title` section of an epics file.
struct StorySec {
    /// `1-2-` (`1-2a-` for `1.2a`): the number its tracker key and story
    /// file start with.
    num: String,
    head: String,
    /// File line of the heading.
    line: usize,
    /// The body with its sub-sections, one entry per file line after the heading.
    lines: Vec<String>,
}

impl<'a> Ctx<'a> {
    fn new(root: &'a Path) -> Self {
        Ctx {
            root,
            real_root: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            links: Default::default(),
            out: Vec::new(),
            seen: Default::default(),
            locs: BTreeMap::new(),
            newest: 0,
            tracker: BTreeMap::new(),
            tracker_file: String::new(),
            statuses: ktesio_model::Statuses::try_load(root).unwrap_or_default(),
            may_adopt: false,
            adopted: Vec::new(),
            left_out: Vec::new(),
            adopt_notes: Vec::new(),
            skip_adopt: String::new(),
            unmatched: BTreeMap::new(),
            used_keys: Default::default(),
            untracked: Vec::new(),
            conflicts: Vec::new(),
            words: Default::default(),
            skipped: Vec::new(),
            kept: Vec::new(),
            folders: Vec::new(),
            made_from: Default::default(),
            superseded_by: Vec::new(),
            epics: Vec::new(),
            hand: Vec::new(),
            live_locs: Default::default(),
            live_digests: BTreeMap::new(),
            matched: Vec::new(),
            priors: Default::default(),
            ledger: Vec::new(),
            ledgers: Vec::new(),
            orphans: Vec::new(),
        }
    }

    /// Note the live records an import or a drift check reads against:
    /// sourced ones by location, hand-written intents for [`Self::hand_story`].
    /// The status tag word a source word gives ([`state_word`]); in a repo
    /// with `[[status]]`, a word no status names gives none and is counted
    /// in `unmatched`, with the file that held it.
    fn tag_state(&mut self, raw: &str, file: &str) -> Option<String> {
        let w = state_word(&self.statuses, raw);
        if w.is_none() && self.statuses.custom {
            let mut lead = lead_words(raw).join("-");
            if lead.is_empty() {
                lead = clip(raw.trim(), 40);
            }
            if !lead.is_empty() {
                let e = self.unmatched.entry(lead).or_default();
                e.0 += 1;
                e.1.insert(file.to_string());
            }
        }
        w
    }

    /// The status tag word for one of ktb's own words (`open`,
    /// `in-progress`, `done`, `dropped`, as a deferred-work entry carries
    /// them): in a repo with `[[status]]` the first status of that kind (done;
    /// active; neither, and not held), none when none fits, and never an
    /// unmatched word; `dropped` stays history.
    fn tag_ktb_word(&mut self, word: &str, file: &str) -> Option<String> {
        if !self.statuses.custom {
            return self.tag_state(word, file);
        }
        let list = &self.statuses.list;
        match word {
            "dropped" => return Some("dropped".to_string()),
            "done" => list.iter().find(|s| s.done),
            "in-progress" => list.iter().find(|s| s.active && !s.done),
            "open" => list.iter().find(|s| !s.done && !s.active && s.next),
            _ => return self.tag_state(word, file),
        }
        .map(|s| s.name.clone())
    }

    fn knowing(mut self, records: &[Record]) -> Self {
        let gone: std::collections::BTreeSet<&str> = records
            .iter()
            .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
            .collect();
        let heads = ktesio_model::heads(records);
        let by_id: BTreeMap<&str, &Record> =
            records.iter().map(|r| (r.meta.id.as_str(), r)).collect();
        // Any history record, by hand too: only matches an entry to its old
        // record. Which records a later import may revive is `import`'s
        // `dropped_ids`, the importer's own history records alone.
        let dropped: std::collections::BTreeSet<&str> = records
            .iter()
            .filter(|r| r.meta.tags.iter().any(|t| t == "history"))
            .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
            .collect();
        for r in records {
            let tags = &r.meta.tags;
            let (l, hash) = r
                .meta
                .source
                .rsplit_once('#')
                .unwrap_or((&r.meta.source, ""));
            let Some((path, key)) = l.split_once('@') else {
                continue;
            };
            let entry = tags.iter().any(|t| t == "deferred")
                || tags.iter().any(|t| t == "history") && key.starts_with("dropped/");
            if !entry {
                continue;
            }
            let key = match key.rsplit_once('~') {
                Some((k, n)) if n.parse::<usize>().is_ok() => k,
                _ => key,
            };
            self.ledger.push(LedgerRec {
                id: r.meta.id.clone(),
                loc: l.to_string(),
                path: path.to_string(),
                key: key.to_string(),
                hash: hash.to_string(),
                live: !gone.contains(r.meta.id.as_str()),
                dropped: dropped.contains(r.meta.id.as_str()),
                body: r.body.clone(),
                supersedes: r.meta.supersedes.clone(),
            });
        }
        for r in records
            .iter()
            .filter(|r| !gone.contains(r.meta.id.as_str()))
        {
            let tags = &r.meta.tags;
            if !r.meta.source.is_empty() {
                self.live_locs.insert(loc(&r.meta.source).to_string());
                if let Some(d) = section_digest(&r.meta.source).1 {
                    self.live_digests
                        .insert(loc(&r.meta.source).to_string(), d.to_string());
                }
                if r.meta.kind == Kind::Intent && !tags.iter().any(|t| t == "part") {
                    let mut p = Prior::default();
                    p.add(&r.body);
                    for l in &r.meta.links {
                        let l = ktesio_model::follow(l, &heads);
                        if let Some(part) = l
                            .strip_prefix("depends_on:")
                            .and_then(|id| by_id.get(id))
                            .filter(|p| p.meta.tags.iter().any(|t| t == "part"))
                        {
                            p.add(&part.body);
                        }
                    }
                    self.priors.insert(loc(&r.meta.source).to_string(), p);
                }
            } else if r.meta.kind == Kind::Intent
                && !tags.iter().any(|t| t == "part" || t == "history")
            {
                self.hand.push(Hand {
                    id: r.meta.id.clone(),
                    title: r.meta.title.clone(),
                    num: story_num(&r.meta.title),
                    tracker: r.meta.tracker.trim().to_string(),
                    dropped: tags.iter().any(|t| t == "status-dropped"),
                    body: r.body.clone(),
                });
            }
        }
        self
    }

    /// The path a record names: the file's real path under the repo, so a
    /// document read through a symlink is recorded where git holds it. A
    /// file whose real path is outside the repo keeps the name it was read by.
    fn rel(&self, p: &Path) -> String {
        let real = std::fs::canonicalize(p).ok();
        real.as_deref()
            .and_then(|r| r.strip_prefix(&self.real_root).ok())
            .unwrap_or_else(|| p.strip_prefix(self.root).unwrap_or(p))
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// Note the symlink `p` was read through, if any: the first part of
    /// its name that is a link, and where that leads.
    fn note_link(&mut self, p: &Path) {
        let Ok(named) = p.strip_prefix(self.root) else {
            return;
        };
        let mut at = self.root.to_path_buf();
        for part in named.components() {
            at.push(part);
            if !std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            let name = at
                .strip_prefix(self.root)
                .unwrap_or(&at)
                .to_string_lossy()
                .replace('\\', "/");
            let to = match std::fs::canonicalize(&at) {
                Ok(real) => match real.strip_prefix(&self.real_root) {
                    Ok(r) => r.to_string_lossy().replace('\\', "/"),
                    // Outside the repo there is no path to record: the
                    // records keep the link's name, and the reply says so.
                    Err(_) => format!("{} (outside the repo)", real.display()),
                },
                Err(_) => return,
            };
            self.links.insert(format!("{name} -> {to}"));
            return;
        }
    }

    fn unsee(&mut self, p: &Path) {
        let key = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        self.seen.remove(&key);
    }

    /// The file's text, once per file.
    fn read(&mut self, p: &Path) -> Option<String> {
        let key = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if !self.seen.insert(key) {
            return None;
        }
        let text = std::fs::read_to_string(p).ok()?;
        self.note_link(p);
        if let Some(t) = std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        {
            self.newest = self.newest.max(t.as_secs());
        }
        Some(text)
    }

    fn push(
        &mut self,
        kind: Kind,
        title: String,
        body: String,
        src_path: &str,
        key: &str,
        tags: &[&str],
    ) {
        self.push_tags(
            kind,
            title,
            body,
            src_path,
            key,
            tags.iter().map(|s| s.to_string()).collect(),
        );
    }

    fn push_tags(
        &mut self,
        kind: Kind,
        title: String,
        body: String,
        src_path: &str,
        key: &str,
        tags: Vec<String>,
    ) {
        self.push_keyed(kind, title, body, src_path, key, tags, "", None);
    }

    /// `deps_key` joins the hash, so a record that rests on others (a split
    /// intent on its parts, a history record on what it supersedes) changes
    /// when they do. `hashed`, when given, is hashed in place of `body`.
    #[allow(clippy::too_many_arguments)]
    fn push_keyed(
        &mut self,
        kind: Kind,
        title: String,
        body: String,
        src_path: &str,
        key: &str,
        tags: Vec<String>,
        deps_key: &str,
        hashed: Option<&str>,
    ) {
        if title.trim().is_empty() || body.trim().is_empty() {
            return;
        }
        let read = hashed.unwrap_or(&body);
        let h = if deps_key.is_empty() {
            xxh3_64(format!("{key}\0{read}").as_bytes())
        } else {
            xxh3_64(format!("{key}\0{read}\0{deps_key}").as_bytes())
        };
        // `path` alone when one record per file, `path@key` for sections;
        // a repeated key gets `~2`, `~3`, ... in document order.
        let mut at = if key.is_empty() {
            src_path.to_string()
        } else {
            format!("{src_path}@{}", clip(key, 60))
        };
        let n = self.locs.entry(at.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            at = format!("{at}~{n}");
        }
        self.out.push(Item::new(
            kind,
            title,
            body,
            format!("{at}#{:08x}", h as u32),
            tags,
        ));
    }

    /// The intent for a spec-like document, and its part intents when the
    /// checks do not fit one record.
    fn intent(
        &mut self,
        doc: &Doc,
        title: String,
        src: &str,
        key: &str,
        status: Option<&str>,
        tags: Vec<String>,
    ) {
        self.intent_on(doc, title, src, key, status, tags, &[]);
    }

    /// [`Self::intent`] that also depends on the items at `deps` (source
    /// locations): an epic on its stories. The set of them joins the hash.
    #[allow(clippy::too_many_arguments)]
    fn intent_on(
        &mut self,
        doc: &Doc,
        title: String,
        src: &str,
        key: &str,
        status: Option<&str>,
        tags: Vec<String>,
        deps: &[String],
    ) {
        // A story file (an epics file's stories are read apart).
        let story = tags.iter().any(|t| t == "story");
        let at = if key.is_empty() {
            src.to_string()
        } else {
            format!("{src}@{}", clip(key, 60))
        };
        let prior = self.priors.get(&at);
        let (body, parts) = intent_body(doc, &title, src, status, story, prior);
        // The hash reads the document as a first import numbers it, so a
        // record restated by hand stays `same` until its document changes.
        let first = prior.map(|_| intent_body(doc, &title, src, status, story, None));
        let first_parts = first
            .as_ref()
            .map(|f| &f.1)
            .filter(|f| f.len() == parts.len() && f.iter().zip(&parts).all(|(a, b)| a.0 == b.0));
        let mut locs = Vec::new();
        for (k, (head, part)) in parts.iter().enumerate() {
            // The heading leads, so the 60 bytes a key keeps tell parts apart.
            let pkey = format!("{head}/{}", clip(key, 20));
            let at = format!("{src}@{}", clip(&pkey, 60));
            let hands = if story {
                Vec::new()
            } else {
                self.hand_part(src, &title, head, &at)
            };
            if !hands.is_empty() {
                for (id, dropped) in hands {
                    let dep = format!("id:{id}");
                    if !dropped && !locs.contains(&dep) {
                        locs.push(dep);
                    }
                    self.matched.push(Matched {
                        story: format!("{src}@{head}"),
                        id,
                    });
                }
                continue;
            }
            let mut t = tags.clone();
            t.push("part".into());
            let n = self.out.len();
            self.push_keyed(
                Kind::Intent,
                clip(&format!("{title}: {head}"), 110),
                part.clone(),
                src,
                &pkey,
                t,
                "",
                first_parts.map(|f| f[k].1.as_str()),
            );
            locs.extend(self.out[n..].iter().map(|i| i.source.clone()));
        }
        let mut deps_key = locs.join("\n");
        if !deps.is_empty() {
            deps_key.push_str(&format!("\n{}", deps.join("\n")));
        }
        let n = self.out.len();
        let hashed = first.as_ref();
        self.push_keyed(
            Kind::Intent,
            title,
            body,
            src,
            key,
            tags,
            &deps_key,
            hashed.map(|f| f.0.as_str()),
        );
        if let Some(it) = self.out[n..].first_mut() {
            it.parts = locs.iter().map(|s| loc(s).to_string()).collect();
            it.parts.extend(deps.iter().cloned());
        }
    }

    /// One intent for a spec, PRD or story.
    fn spec_like(&mut self, p: &Path, tag: &str) {
        if let Some(text) = self.read(p) {
            self.spec_doc(p, &text, &[tag], None);
        }
    }

    /// A spec-like document on its own: its records, and the history
    /// record over them when it is marked dropped.
    fn spec_doc(&mut self, p: &Path, text: &str, tags: &[&str], status: Option<String>) {
        let start = self.out.len();
        if let Some((title, st)) = self.spec_text(p, text, tags, status, true) {
            self.history(start, &self.rel(p), "dropped", &title, &st);
        }
    }

    /// A dropped document's records arrive superseded: one decision tagged
    /// `history` replaces everything pushed since `start`, so recall, packs
    /// and `status` treat them as the past.
    fn history(&mut self, start: usize, src: &str, key: &str, title: &str, status: &str) {
        let locs: Vec<String> = self.out[start..]
            .iter()
            .map(|i| loc(&i.source).to_string())
            .collect();
        if locs.is_empty() {
            return;
        }
        let tag = self.out[start].tags.first().cloned().unwrap_or_default();
        let n = self.out.len();
        self.push_keyed(
            Kind::Decision,
            clip(&format!("Dropped: {title}"), 110),
            format!(
                "{title} is marked {} in {src}. Its {} imported records (the intent, its decisions, contracts and questions) are history: this record supersedes them.\n\nSource: {src}",
                clip(status, 80),
                locs.len()
            ),
            src,
            key,
            vec![tag, "history".into()],
            &locs.join("\n"),
            None,
        );
        if let Some(it) = self.out[n..].first_mut() {
            it.replaces = locs;
        }
    }

    /// `status` is the tracker's; with `own_wins` the file's own (front
    /// matter, a Status: line) wins over it. Returns the title and status
    /// of a document marked dropped.
    fn spec_text(
        &mut self,
        p: &Path,
        text: &str,
        tags: &[&str],
        status: Option<String>,
        own_wins: bool,
    ) -> Option<(String, String)> {
        let src = self.rel(p);
        let doc = Doc::parse(text);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("spec");
        let fallback = p
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|s| s.to_str())
            .filter(|_| stem == "spec")
            .unwrap_or(stem);
        self.words.insert(
            src.clone(),
            (
                doc.status().map(|s| clip(&s, 40)).unwrap_or_default(),
                status.clone().unwrap_or_default(),
            ),
        );
        let status = if own_wins {
            // The file's own word wins; one the tracker's row contradicts
            // is named, so a stale one can be fixed by hand.
            if let (Some(own), Some(row)) = (doc.status(), status.as_deref())
                && let (Some(a), Some(b)) = (
                    state_word(&self.statuses, &own),
                    state_word(&self.statuses, row),
                )
                && a != b
            {
                self.conflicts.push(StatusConflict {
                    file: src.clone(),
                    file_status: clip(&own, 40),
                    tracker: row.to_string(),
                    kept: "file",
                    hand: String::new(),
                    ids: Vec::new(),
                });
            }
            doc.status().or(status)
        } else {
            status.or_else(|| doc.status())
        };
        let first = tags.first().copied().unwrap_or("import").to_string();
        let mut tags: Vec<String> = tags.iter().map(|s| s.to_string()).collect();
        if let Some(t) = doc.fm.get("type").and_then(|t| status_tag(t)) {
            tags.push(t.replacen("status-", "type-", 1));
        }
        if let Some(n) = status.as_deref().and_then(|s| self.tag_state(s, &src)) {
            tags.push(format!("status-{n}"));
        }
        let title = title_of(&doc, fallback);
        let story = tags.iter().any(|t| t == "story");
        self.made_from.insert(
            src.clone(),
            (doc.clone(), title.clone(), status.clone(), story),
        );
        self.intent(&doc, title.clone(), &src, "", status.as_deref(), tags);
        self.clarifications(&doc.secs, text, &src, &first);
        status
            .filter(|s| norm_status(s) == Some("dropped"))
            .map(|s| (title, s))
    }

    /// A BMAD spec or PRD; quick-flow specs (`spec-11-1-…`) can be tracked
    /// under the key without `spec-`.
    fn bmad_spec(&mut self, p: &Path) {
        let Some(text) = self.read(p) else {
            return;
        };
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let key = self.file_key(p, stem.strip_prefix("spec-").unwrap_or(stem), false);
        let status = key.as_ref().and_then(|k| self.tracker.get(k)).cloned();
        if let Some(k) = key {
            self.used_keys.insert(k);
        }
        self.spec_doc(p, &text, &["bmad"], status);
    }

    /// A BMAD story file. With a tracker, its key gives the status; a file
    /// that is neither tracked nor reads like a story (a review matrix, a
    /// runbook, evidence) is skipped.
    fn story(&mut self, p: &Path) {
        let Some(text) = self.read(p) else {
            return;
        };
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let named = stem.to_ascii_lowercase().starts_with("story");
        let like = named || story_like(&Doc::parse(&text));
        let key = self.file_key(p, stem, like);
        let status = key.as_ref().and_then(|k| self.tracker.get(k)).cloned();
        if status.is_none() && !like {
            self.skipped.push(self.rel(p));
            return;
        }
        if let Some(k) = key {
            self.used_keys.insert(k);
        } else if !self.tracker.is_empty() {
            self.untracked.push(self.rel(p));
        }
        self.spec_doc(p, &text, &["bmad", "story"], status);
    }

    /// The tracker key for a story named `stem`: the same name, else the
    /// longest key BMAD cut at 64 characters that starts it, else the one
    /// key that starts with `stem` (a quick-flow spec named by a shorter
    /// slug), else, for a file that reads like a story, the one key with
    /// its `N-M-` number (a slug spelled another way). A companion such as
    /// `1-1-findings.md` or `1-2-logout-review.md` takes no key.
    fn tracker_key(&self, stem: &str, story: bool) -> Option<String> {
        if self.tracker.contains_key(stem) {
            return Some(stem.to_string());
        }
        let n = story_number(stem)?;
        let keys: Vec<&String> = self
            .tracker
            .keys()
            .filter(|k| story_number(k).is_some_and(|m| m == n))
            .collect();
        if let Some(k) = keys
            .iter()
            .filter(|k| k.len() >= KEY_CUT && stem.starts_with(k.as_str()))
            .max_by_key(|k| k.len())
        {
            return Some(k.to_string());
        }
        let longer: Vec<&&String> = keys
            .iter()
            .filter(|k| k.starts_with(stem) && k[stem.len()..].starts_with('-'))
            .collect();
        match (&longer[..], &keys[..]) {
            ([one], _) => Some(one.to_string()),
            (_, [one]) if story => Some(one.to_string()),
            _ => None,
        }
    }

    /// [`Self::tracker_key`] for the file `p`, unless the key found is
    /// another file's own name beside it.
    fn file_key(&self, p: &Path, stem: &str, story: bool) -> Option<String> {
        self.tracker_key(stem, story)
            .filter(|k| k == stem || !p.with_file_name(format!("{k}.md")).exists())
    }

    fn clarifications(&mut self, secs: &[Section], text: &str, src: &str, tag: &str) {
        for (i, s) in secs.iter().enumerate() {
            if !s.head.to_ascii_lowercase().starts_with("clarification") {
                continue;
            }
            // SpecKit nests answers under `### Session <date>`.
            let sub = secs[i + 1..].iter().take_while(|c| c.level > s.level);
            for b in std::iter::once(s).chain(sub) {
                for (it, _) in items(&b.body) {
                    let it = it.trim_start_matches("Q:").trim();
                    if let Some((q, a)) = it.split_once("→ A:").or_else(|| it.split_once("-> A:"))
                    {
                        let title = clip(&format!("{} {}", q.trim(), a.trim()), 110);
                        self.push(
                            Kind::Decision,
                            title,
                            format!("Q: {}\nA: {}\n\nSource: {src}", q.trim(), a.trim()),
                            src,
                            q.trim(),
                            &[tag, "clarification"],
                        );
                    }
                }
            }
        }
        // Open markers: [NEEDS CLARIFICATION: ...]
        let mut rest = text;
        while let Some(i) = rest.find("[NEEDS CLARIFICATION") {
            let after = &rest[i..];
            let end = after.find(']').unwrap_or(after.len());
            let q = after[..end]
                .trim_start_matches("[NEEDS CLARIFICATION")
                .trim_start_matches([':', ' '])
                .trim();
            if !q.is_empty() {
                self.push(
                    Kind::Question,
                    clip(q, 110),
                    format!("{q}\n\nSource: {src}"),
                    src,
                    q,
                    &[tag],
                );
            }
            rest = &after[end.min(after.len())..];
            if end == after.len() {
                break;
            }
        }
    }

    /// Each H2 (or H3 under a single H2) becomes a decision, with deeper
    /// sections folded in. An H2 with H3s becomes one decision per H3, plus
    /// one for its own text when it has some.
    fn decisions_by_section(&mut self, p: &Path, prefix: &str, tag: &str) {
        let Some(text) = self.read(p) else {
            return;
        };
        let src = self.rel(p);
        let secs = Doc::parse(&text).secs;
        let level = if secs.iter().filter(|s| s.level == 2).count() <= 1 {
            3
        } else {
            2
        };
        let skip = |h: &str| {
            let h = h.to_ascii_lowercase();
            [
                "table of contents",
                "change log",
                "changelog",
                "introduction",
                "overview",
                "next steps",
            ]
            .iter()
            .any(|k| h.contains(k))
        };
        let lines = |b: &[String]| b.iter().filter(|l| !l.trim().is_empty()).count();
        let title = |h: &str| {
            if prefix.is_empty() {
                clip(h, 110)
            } else {
                clip(&format!("{prefix}: {h}"), 110)
            }
        };
        for i in (0..secs.len()).filter(|&i| secs[i].level == level) {
            let s = &secs[i];
            if skip(&s.head) {
                continue;
            }
            let kids: Vec<usize> = (i + 1..secs.len())
                .take_while(|&j| secs[j].level > level)
                .filter(|&j| secs[j].level == level + 1)
                .collect();
            if kids.is_empty() {
                let body = folded(&secs, i);
                if lines(&body.lines().map(str::to_string).collect::<Vec<_>>()) >= 2 {
                    self.push(
                        Kind::Decision,
                        title(&s.head),
                        section_body(&body, &src),
                        &src,
                        &s.head,
                        &[tag],
                    );
                }
                continue;
            }
            if lines(&s.body) >= 2 {
                self.push(
                    Kind::Decision,
                    title(&s.head),
                    section_body(&s.body.join("\n"), &src),
                    &src,
                    &s.head,
                    &[tag],
                );
            }
            for j in kids {
                let c = &secs[j];
                let body = folded(&secs, j);
                if skip(&c.head) || body.lines().filter(|l| !l.trim().is_empty()).count() < 2 {
                    continue;
                }
                self.push(
                    Kind::Decision,
                    title(&c.head),
                    section_body(&body, &src),
                    &src,
                    &format!("{}/{}", s.head, c.head),
                    &[tag],
                );
            }
        }
    }

    fn whole_decision(&mut self, p: &Path, tag: &str) {
        let Some(text) = self.read(p) else {
            return;
        };
        let src = self.rel(p);
        let doc = Doc::parse(&text);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("decision");
        let body = clip(text.trim(), BODY_MAX);
        let status = doc.status();
        let mut tags = vec![tag.to_string()];
        tags.extend(status.as_deref().and_then(status_tag));
        self.push_tags(
            Kind::Decision,
            title_of(&doc, stem),
            format!("{body}\n\nSource: {src}"),
            &src,
            "",
            tags,
        );
        if tag != "adr" {
            return;
        }
        // Full supersession only: `Status: Superseded by ADR 0004`, or a
        // `Supersedes: ADR 0002` line with nothing qualifying it.
        let dir = p.parent().unwrap_or(self.root).to_path_buf();
        if let Some(by) = status.as_deref().and_then(|st| {
            let l = st.to_ascii_lowercase();
            l.find("superseded by")
                .and_then(|i| adr_refs(&st[i + "superseded by".len()..]))
        }) {
            for n in by {
                self.superseded_by.push((src.clone(), n));
            }
        }
        let line = doc.fm.get("supersedes").cloned().or_else(|| {
            doc.secs
                .iter()
                .take_while(|s| s.level < 2)
                .flat_map(|s| &s.body)
                .map(|l| clean(l.trim()))
                .find_map(|l| l.strip_prefix("Supersedes:").map(str::to_string))
        });
        if let Some(nums) = line.as_deref().and_then(adr_refs) {
            let olds: Vec<String> = md_files(&dir)
                .iter()
                .filter(|f| adr_number(f).is_some_and(|n| nums.contains(&n)) && *f != p)
                .map(|f| self.rel(f))
                .collect();
            if let Some(it) = self.out.last_mut() {
                it.replaces.extend(olds);
            }
        }
    }

    /// Turn `Superseded by N` lines into links on ADR N, once all are read.
    fn link_adrs(&mut self) {
        for (old, n) in std::mem::take(&mut self.superseded_by) {
            let dir = Path::new(&old)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            if let Some(it) = self.out.iter_mut().find(|i| {
                let loc = i.source.split('#').next().unwrap_or("");
                i.tags.iter().any(|t| t == "adr")
                    && Path::new(loc).parent() == Some(dir.as_path())
                    && adr_number(Path::new(loc)) == Some(n)
                    && loc != old
            }) && !it.replaces.contains(&old)
            {
                it.replaces.push(old);
            }
        }
    }

    /// A sprint change proposal or course correction: one decision from its
    /// summary, approach, decisions, rulings and approval sections.
    fn change(&mut self, p: &Path, tag: &str) {
        let Some(text) = self.read(p) else {
            return;
        };
        let src = self.rel(p);
        let doc = Doc::parse(&text);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("change");
        let t = title_of(&doc, stem);
        let t = strip_prefix_ci(&t, &["Sprint Change Proposal", "Course Correction"]);
        let label = if tag == "course-correction" {
            "Course correction"
        } else {
            "Change proposal"
        };
        let mut body = String::new();
        let status = doc.status();
        if let Some(st) = &status {
            body.push_str(&format!("Status: {st}\n"));
        }
        for (i, s) in doc.secs.iter().enumerate() {
            let h = s.head.to_ascii_lowercase();
            let keep = [
                "summary",
                "approach",
                "decision",
                "ruling",
                "approval",
                "resolution",
            ]
            .iter()
            .any(|k| h.contains(k));
            if s.level >= 2 && keep && !body.contains(&format!("## {}\n", s.head)) {
                body.push_str(&format!(
                    "\n## {}\n{}\n",
                    s.head,
                    folded(&doc.secs, i).trim()
                ));
            }
        }
        if body.lines().count() < 3 {
            body = text.trim().to_string();
        }
        let mut tags = vec!["bmad".to_string(), tag.to_string()];
        tags.extend(status.as_deref().and_then(status_tag));
        self.push_tags(
            Kind::Decision,
            clip(&format!("{label}: {t}"), 110),
            section_body(&body, &src),
            &src,
            "",
            tags,
        );
    }

    /// The deferred-work ledger: each entry an intent tagged `deferred`,
    /// done when struck through, marked closed ([`closed_mark`]) or given a
    /// `resolved:` line ([`resolved_line`]), and
    /// history when its title marks it given up or moved elsewhere. An
    /// entry a live intent written by hand already stands for
    /// ([`Self::hand_entries`]) is left to it and listed in `matched`.
    fn deferred(&mut self, p: &Path) {
        let Some(text) = self.read(p) else {
            return;
        };
        let src = self.rel(p);
        let doc = Doc::parse(&text);
        let mut entries: Vec<Entry> = Vec::new();
        for (n, s) in doc.secs.iter().enumerate() {
            let (units, orphans) = ledger_units(s);
            self.orphans.extend(
                orphans
                    .into_iter()
                    .map(|i| format!("{src}:{}: {}", s.line + 1 + i, clip(&plain(&s.body[i]), 80))),
            );
            for u in units {
                let (it, i, para) = (u.text, u.at, u.para);
                let closed = it.starts_with("~~") || closed_mark(&it) || u.resolved;
                let it = it.replace("~~", "");
                // A `## Deferred from: …` section says its label itself.
                let said = s
                    .head
                    .get(..14)
                    .is_some_and(|h| h.eq_ignore_ascii_case("deferred from:"));
                let (from, from_old) = match (s.head.is_empty(), said) {
                    (true, _) => (String::new(), String::new()),
                    (false, true) => (
                        format!("\n{}", s.head),
                        format!("\nDeferred from: {}", s.head),
                    ),
                    (false, false) => {
                        let f = format!("\nDeferred from: {}", s.head);
                        (f.clone(), f)
                    }
                };
                // Ledger entries written as `source_spec: … summary: …`
                // are titled by their summary.
                let lead = entry_lead(&it);
                let title = clip(&format!("Deferred: {}", sentence(lead)), 110);
                // Its title's own mark (`SUPERSEDED …`, `MOVED to …`) wins
                // over a done marker, as a story heading's does, by the rule
                // `check` reads titles with.
                let mark = title_given_up(&title);
                let word = if mark.is_some() {
                    "dropped"
                } else if closed {
                    "done"
                } else {
                    "open"
                };
                let key = u.key;
                let tail = format!("Status: {word}\nSource: {src}");
                // As imports up to 0.0.18 wrote it: cut at 600 bytes, hashed
                // after the cut. Only an entry's first item had such a record,
                // of the whole entry.
                let split = u.whole.is_some();
                let read = u.whole.map_or_else(|| it.clone(), |w| w.replace("~~", ""));
                let old_key = if u.first {
                    legacy_key(&read, para)
                } else {
                    String::new()
                };
                let old_body = format!("{}\n{from_old}\n{tail}", clip(&read, 600));
                let old_hash = xxh3_64(format!("{old_key}\0{old_body}").as_bytes()) as u32;
                let touch = self.spec_of(&it, &s.head);
                let touched = touch.as_ref().map(|l| {
                    format!(
                        "{:08x}",
                        xxh3_64(format!("{old_hash:08x}\0{l}").as_bytes()) as u32
                    )
                });
                entries.push(Entry {
                    sec: n,
                    at: i,
                    body: format!("{}\n{from}\n{tail}", entry_text(&it, &src)),
                    hashed: format!("{it}\n{from}\n{tail}"),
                    whole: !split && clip(&it, 600) == it.trim(),
                    head: u.head,
                    title,
                    mark,
                    word,
                    key,
                    old_key,
                    old_body,
                    old_hash: format!("{old_hash:08x}"),
                    old: None,
                    touch,
                    touched,
                });
            }
        }
        self.find_legacy(&src, &mut entries);
        let held: std::collections::BTreeSet<(usize, usize)> = entries
            .iter()
            .filter(|e| e.old.is_some())
            .map(|e| (e.sec, e.at))
            .collect();
        let hands = self.hand_entries(&src, &doc, &held);
        for e in entries {
            let mut tags = vec!["bmad".to_string(), "deferred".to_string()];
            tags.extend(
                self.tag_ktb_word(e.word, &src)
                    .map(|w| format!("status-{w}")),
            );
            if let Some(id) = hands[e.sec].get(&e.at) {
                self.matched.push(Matched {
                    story: format!("{src}@{}", clip(&e.key, 60)),
                    id: id.clone(),
                });
                continue;
            }
            let start = self.out.len();
            // An entry an older import wrote and that reads as it did then
            // keeps that record's location and hash: it stays `same`, unless
            // it now links its spec.
            // An entry that now links its spec is rewritten there once, its
            // hash joined by the link's.
            let hash = e.touched.as_ref().unwrap_or(&e.old_hash).clone();
            let kept = e.old.as_ref().filter(|_| e.whole).and_then(|n| {
                let r = &self.ledger[*n];
                (r.hash == e.old_hash || r.hash == hash).then(|| r.loc.clone())
            });
            let key = match &kept {
                Some(at) => {
                    let mut it = Item::new(
                        Kind::Intent,
                        e.title.clone(),
                        e.old_body.clone(),
                        format!("{at}#{hash}"),
                        tags,
                    );
                    it.touches.extend(e.touch.clone());
                    self.out.push(it);
                    e.old_key.clone()
                }
                None => {
                    // The spec it touches joins the hash.
                    let n = self.out.len();
                    self.push_keyed(
                        Kind::Intent,
                        e.title.clone(),
                        e.body.clone(),
                        &src,
                        &e.key,
                        tags,
                        e.touch.as_deref().unwrap_or(""),
                        Some(&e.hashed),
                    );
                    if let Some(it) = self.out.get_mut(n) {
                        it.touches.extend(e.touch.clone());
                    }
                    // Live, or superseded by its own history decision: the
                    // import reads a given-up entry's record there too.
                    if let Some(r) = e
                        .old
                        .map(|n| &self.ledger[n])
                        .filter(|r| r.live || r.dropped)
                        && let Some(it) = self.out.last_mut()
                    {
                        it.legacy = r.loc.clone();
                    }
                    e.key.clone()
                }
            };
            let Some(m) = e.mark else {
                continue;
            };
            let n = self.out.len();
            self.history(start, &src, &format!("dropped/{key}"), &e.title, &m);
            // Its history decision: the old one where the entry kept its
            // record and the decision reads as it did, else a rewrite of it.
            let old = e.old.map(|o| self.ledger[o].id.clone());
            let Some(h) = self.out.get_mut(n) else {
                continue;
            };
            let hash = h.source.rsplit_once('#').map_or("", |x| x.1).to_string();
            let prev = self.ledger.iter().find(|r| {
                r.path == src
                    && r.key.starts_with("dropped/")
                    && old.as_ref().is_some_and(|o| r.supersedes.contains(o))
            });
            match prev {
                Some(r) if kept.is_some() && r.hash == hash => {
                    h.source = format!("{}#{hash}", r.loc);
                }
                Some(r) if r.live => h.legacy = r.loc.clone(),
                _ => {}
            }
        }
    }

    /// The location of the spec, story or PRD intent a ledger entry came
    /// from: the document its `source_spec:` names by path, else the one
    /// document its section heading names, by file name (`spec-x`,
    /// `6-8a-spend-guard.md`) or by story number (`HACR-12.2`). Only a
    /// document read as one live intent counts; two candidates name none.
    fn spec_of(&self, text: &str, head: &str) -> Option<String> {
        let docs: Vec<(&str, bool)> = self
            .out
            .iter()
            .filter(|i| {
                i.kind == Kind::Intent
                    && !loc(&i.source).contains('@')
                    && !i.tags.iter().any(|t| {
                        matches!(
                            t.as_str(),
                            "part" | "deferred" | "history" | "status-dropped"
                        )
                    })
            })
            .map(|i| (loc(&i.source), i.tags.iter().any(|t| t == "story")))
            .collect();
        let stem = |d: &str| {
            Path::new(d)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string()
        };
        if let Some((_, rest)) = text.split_once("source_spec:") {
            let v = rest.trim_start().trim_start_matches('`');
            let v = v
                .split(|c: char| c == '`' || c.is_whitespace())
                .next()
                .unwrap_or("")
                .trim_start_matches("./")
                .trim_end_matches([',', ';', ':', ')']);
            // A closing stop after the path: `x.md.`.
            let v = v
                .strip_suffix('.')
                .filter(|p| p.ends_with(".md"))
                .unwrap_or(v);
            if v.ends_with(".md") {
                return docs.iter().find(|d| d.0 == v).map(|d| d.0.to_string());
            }
        }
        if head.is_empty() {
            return None;
        }
        let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/');
        let numbers: std::collections::BTreeSet<String> = head
            .char_indices()
            .filter(|&(k, c)| c.is_ascii_alphanumeric() && !head[..k].ends_with(part))
            .filter_map(|(k, _)| story_num(&head[k..]))
            .collect();
        let hits: std::collections::BTreeSet<&str> = docs
            .iter()
            .filter(|(d, story)| {
                let s = stem(d);
                (s.len() >= 8 && s.contains('-') && names_path(head, &s))
                    || (*story && file_number(&s).is_some_and(|n| numbers.contains(&n)))
            })
            .map(|d| d.0)
            .collect();
        match hits.into_iter().collect::<Vec<_>>()[..] {
            [one] => Some(one.to_string()),
            _ => None,
        }
    }

    /// The record an older import wrote for each ledger entry of `src`,
    /// claimed once: first the one whose hash the entry gives as those
    /// imports hashed it, then, for an entry that changed since, the one
    /// record under its old key, live or given up, whose text holds the
    /// entry's opening.
    fn find_legacy(&self, src: &str, entries: &mut [Entry]) {
        let mut claimed = std::collections::BTreeSet::new();
        for e in entries.iter_mut() {
            e.old = self.ledger.iter().position(|r| {
                (r.live || r.dropped)
                    && r.path == src
                    && r.key == e.old_key
                    && (r.hash == e.old_hash || e.touched.as_ref() == Some(&r.hash))
                    && !claimed.contains(&r.id)
            });
            if let Some(n) = e.old {
                claimed.insert(self.ledger[n].id.clone());
            }
        }
        let open: Vec<Vec<usize>> = entries
            .iter()
            .map(|e| {
                if e.old.is_some() || e.head.is_empty() {
                    return Vec::new();
                }
                (0..self.ledger.len())
                    .filter(|&n| {
                        let r = &self.ledger[n];
                        let body = loose(&r.body);
                        (r.live || r.dropped)
                            && r.path == src
                            && r.key == e.old_key
                            && !claimed.contains(&r.id)
                            && e.head.lines().all(|l| body.contains(l))
                    })
                    .collect()
            })
            .collect();
        for (k, e) in entries.iter_mut().enumerate() {
            if let [n] = open[k][..]
                && open.iter().filter(|o| o.contains(&n)).count() == 1
            {
                e.old = Some(n);
            }
        }
    }

    /// `_bmad/custom/*.toml`: one decision per table, so review rules and
    /// workflow overrides survive the move.
    fn custom(&mut self, p: &Path) {
        let Some(text) = self.read(p) else {
            return;
        };
        let src = self.rel(p);
        let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("custom");
        let mut chunks: Vec<(String, Vec<&str>)> = vec![(String::new(), vec![])];
        for l in text.lines() {
            if l.starts_with('[') {
                chunks.push((l.trim_matches(['[', ']', ' ']).to_string(), vec![l]));
            } else {
                chunks.last_mut().expect("non-empty").1.push(l);
            }
        }
        for (table, lines) in chunks {
            let real = lines
                .iter()
                .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                .count();
            if real == 0 || (table.is_empty() && real < 2) {
                continue;
            }
            let title = if table.is_empty() {
                format!("BMAD customisation {name}")
            } else {
                format!("BMAD customisation {name}: {table}")
            };
            self.push(
                Kind::Decision,
                clip(&title, 110),
                section_body(&lines.join("\n"), &src),
                &src,
                &table,
                &["bmad", "bmad-custom"],
            );
        }
    }

    fn contract(&mut self, p: &Path, tag: &str) {
        let Some(text) = self.read(p) else {
            return;
        };
        let src = self.rel(p);
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("contract");
        self.push(
            Kind::Contract,
            format!("API contract {name}"),
            format!("{}\n\nSource: {src}", clip(text.trim(), BODY_MAX)),
            &src,
            "",
            &[tag, "public-api"],
        );
    }

    /// `## Epic N: title` sections in one file, one intent each, written by
    /// [`Self::epic_stories`] with the `### Story N.M` sections inside them.
    /// Returns how many epics the file has.
    fn epics_file(&mut self, p: &Path) -> usize {
        let Some(text) = self.read(p) else {
            return 0;
        };
        let src = self.rel(p);
        let doc = Doc::parse(&text);
        let secs = &doc.secs;
        let mut found = 0;
        for (i, s) in secs.iter().enumerate() {
            // `## Epic 3: …` is an epic; `## Epic List` and the like are not.
            let head = s.head.to_ascii_lowercase();
            let is_epic = head.strip_prefix("epic").is_some_and(|rest| {
                rest.trim_start()
                    .starts_with(|ch: char| ch.is_ascii_digit())
            });
            if !(s.level == 2 && is_epic) {
                continue;
            }
            let copy = |x: &Section, level| Section {
                level,
                head: x.head.clone(),
                body: x.body.clone(),
                line: x.line,
            };
            // Story sections, and what is under them, leave the epic's text.
            let mut kept = vec![copy(s, 1)];
            let mut stories: Vec<StorySec> = Vec::new();
            let mut under: Option<usize> = None;
            for x in secs[i + 1..].iter().take_while(|x| x.level > 2) {
                if under.is_some_and(|l| x.level > l) {
                    if let Some(st) = stories.last_mut() {
                        st.lines.push(format!("{} {}", "#".repeat(x.level), x.head));
                        st.lines.extend(x.body.iter().cloned());
                    }
                    continue;
                }
                under = None;
                if let Some(num) = story_head(&x.head) {
                    under = Some(x.level);
                    stories.push(StorySec {
                        num,
                        head: x.head.clone(),
                        line: x.line,
                        lines: x.body.clone(),
                    });
                } else if !x.head.to_ascii_lowercase().starts_with("story") {
                    kept.push(copy(x, x.level));
                }
            }
            let sub = Doc {
                fm: BTreeMap::new(),
                secs: kept,
            };
            let n: String = head["epic".len()..]
                .trim_start()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let key = format!("epic-{}", n.trim_start_matches('0'));
            let status = self.tracker.get(&key).cloned();
            let mut tags = vec!["bmad".to_string(), "epic".to_string()];
            if status
                .as_deref()
                .is_some_and(|s| state_word(&self.statuses, s).is_some())
            {
                self.used_keys.insert(key);
            }
            if let Some(st) = status.as_deref().and_then(|s| self.tag_state(s, &src)) {
                tags.push(format!("status-{st}"));
            }
            found += 1;
            self.epics.push(Epic {
                title: title_of(&sub, &s.head),
                doc: sub,
                src: src.clone(),
                key: s.head.clone(),
                status,
                tags,
                stories,
            });
        }
        found
    }

    /// Write the epics `epics_file` read, once every story file is read:
    /// each depends on its stories. A story with a file of its own (or a
    /// quick-flow spec, `spec-N-M-...`) is that file's intent; any other
    /// becomes an intent from its section. A dropped story arrives as
    /// history and its epic does not wait on it.
    fn epic_stories(&mut self) {
        // The epics files each story number is written in, once per story.
        let mut written: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in &self.epics {
            for st in &e.stories {
                written
                    .entry(st.num.clone())
                    .or_default()
                    .push(e.src.clone());
            }
        }
        // Story files that took over a record, each once.
        let mut taken_over = std::collections::BTreeSet::new();
        for e in std::mem::take(&mut self.epics) {
            let mut deps = Vec::new();
            // The digests of its stories' sections that no record reads:
            // those read from their own file, and those an intent written
            // by hand stands for.
            let mut digests: Vec<String> = Vec::new();
            let mut hand_digests: Vec<String> = Vec::new();
            for st in &e.stories {
                let stem = |i: &Item| -> String {
                    Path::new(loc(&i.source))
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string()
                };
                // By its number, or by its name or tracker key when the
                // file's name reads as a longer number (`1-2-3-step-wizard`
                // for `Story 1.2: 3-step wizard`).
                let names = [Some(Self::section_name(st)), self.section_key(st)];
                let files: Vec<usize> = (0..self.out.len())
                    .filter(|&n| {
                        let i = &self.out[n];
                        let s = stem(i);
                        let s = s.strip_prefix("spec-").unwrap_or(&s);
                        i.kind == Kind::Intent
                            && !loc(&i.source).contains('@')
                            && !i.tags.iter().any(|t| t == "part" || t == "history")
                            && (file_number(s).is_some_and(|n| n == st.num)
                                || names.iter().flatten().any(|k| k == s))
                    })
                    .collect();
                if files.is_empty() {
                    let at = written.get(&st.num).map_or(&[][..], Vec::as_slice);
                    if let Some((id, dropped)) = self.hand_story(&e.src, st, at) {
                        if let Some(k) = self.section_key(st) {
                            self.used_keys.insert(k);
                        }
                        // No record reads its section: its epic's does.
                        hand_digests.push(section_hash(st).0);
                        // `id:` names a record, not a source location.
                        if !dropped {
                            deps.push(format!("id:{id}"));
                        }
                        self.matched.push(Matched {
                            story: format!("{}@{}", e.src, st.head),
                            id,
                        });
                    } else {
                        deps.extend(self.story_section(&e, st));
                    }
                    continue;
                }
                // The story's file was found by its number: its key has a
                // file, and it takes over the record its section had. Of
                // several (a story and its review), the ones named after
                // the key.
                let key = self.section_key(st);
                let named: Vec<usize> = files
                    .iter()
                    .copied()
                    .filter(|&n| {
                        let s = stem(&self.out[n]);
                        let s = s.strip_prefix("spec-").unwrap_or(&s);
                        key.as_ref().is_some_and(|k| {
                            s == k || k.len() >= KEY_CUT && s.starts_with(k.as_str())
                        })
                    })
                    .collect();
                let files = if named.is_empty() { files } else { named };
                // A file with no status of its own takes the key's, and
                // its hash with it, so a later change reaches the record.
                let status = key.as_ref().and_then(|k| self.tracker.get(k)).cloned();
                let found = key.is_some();
                if let Some(k) = key {
                    self.used_keys.insert(k);
                }
                let section = format!("{}@{}", e.src, clip(&st.head, 60));
                // One file with no record yet takes over the record its story
                // had: its section's, or the live intent written by hand
                // that stood for it, and numbers its checks against that
                // record's, as a rewrite of its own record would.
                if let [n] = files[..]
                    && !self.live_locs.contains(loc(&self.out[n].source))
                    && taken_over.insert(n)
                {
                    let at = written.get(&st.num).map_or(&[][..], Vec::as_slice);
                    let hand = self
                        .hand_story(&e.src, st, at)
                        .filter(|h| !h.1)
                        .and_then(|h| self.hand.iter().find(|x| x.id == h.0));
                    if let Some(h) = hand {
                        self.out[n].was.push(format!("id:{}", h.id));
                    }
                    let hand_prior = hand.map(|h| {
                        let mut p = Prior::default();
                        p.add(&h.body);
                        p
                    });
                    if let Some(prior) = hand_prior.as_ref().or(self.priors.get(&section)) {
                        renumber(&mut self.out, &self.made_from, n, prior);
                    }
                }
                // Read once, and only when a file still lacks a status tag
                // (the others already counted their word).
                let word = status
                    .as_deref()
                    .filter(|_| {
                        files
                            .iter()
                            .any(|&n| !self.out[n].tags.iter().any(|x| x.starts_with("status-")))
                    })
                    .and_then(|v| self.tag_state(v, &e.src));
                for n in files {
                    let it = &mut self.out[n];
                    if !it.was.contains(&section) {
                        it.was.push(section.clone());
                    }
                    if let Some(v) = &status
                        && let Some(t) = &word
                        && !it.tags.iter().any(|x| x.starts_with("status-"))
                    {
                        it.tags.push(format!("status-{t}"));
                        it.body.push_str(&format!("\nStatus: {v}"));
                        let (l, h) = it.source.rsplit_once('#').unwrap_or((&it.source, ""));
                        let h = xxh3_64(format!("{h}\0{v}").as_bytes()) as u32;
                        it.source = format!("{l}#{h:08x}");
                    }
                    // Its section's text, which no other record reads; a
                    // story two epics files write takes both sections.
                    let (d, lines) = section_hash(st);
                    digests.push(d.clone());
                    let (base, had) = section_digest(&it.source);
                    let (base, had) = (base.to_string(), had.map(str::to_string));
                    it.source = match had {
                        None => format!("{base}.{d}"),
                        Some(h) => {
                            let both = xxh3_64(format!("{h} {d}").as_bytes()) as u32;
                            format!("{base}.{both:08x}")
                        }
                    };
                    if it.section.is_empty() {
                        it.section = section.clone();
                    }
                    it.section_lines.extend(lines);
                    let l = loc(&it.source).to_string();
                    if found {
                        self.untracked.retain(|f| *f != l);
                    }
                    // A story its own file drops is not waited on.
                    if !it.tags.iter().any(|t| t == "status-dropped") {
                        deps.push(l);
                    }
                }
            }
            self.intent_on(
                &e.doc,
                e.title.clone(),
                &e.src,
                &e.key,
                e.status.as_deref(),
                e.tags.clone(),
                &deps,
            );
            // Its source then changes with theirs, in the same `.digest`;
            // the hand-matched stories' digest follows an `h`, which a
            // record written before it lacks ([`digests_agree`]).
            if let Some(it) = self.out.last_mut().filter(|i| {
                !(digests.is_empty() && hand_digests.is_empty())
                    && i.tags.iter().any(|t| t == "epic")
            }) {
                let join = |files: &[String], hand: &[String]| -> String {
                    let one = |ds: &[String]| match ds {
                        [] => String::new(),
                        _ => format!("{:08x}", xxh3_64(ds.join(" ").as_bytes()) as u32),
                    };
                    match hand {
                        [] => one(files),
                        _ => format!("{}h{}", one(files), one(hand)),
                    }
                };
                // Sorted, so stories in another order are no change. A
                // record from before that keeps the order it was read in.
                let mut d = join(&digests, &hand_digests);
                let was = self.live_digests.get(loc(&it.source));
                if !was.is_some_and(|w| digests_agree(w, &d)) {
                    digests.sort();
                    hand_digests.sort();
                    d = join(&digests, &hand_digests);
                }
                it.source = format!("{}.{d}", it.source);
                it.section = format!("{}@{}", e.src, clip(&e.key, 60));
            }
        }
    }

    /// The tracker key of a story section: by its number and the slug of
    /// its title (`Story 1.2: Sign out` -> `1-2-sign-out`).
    fn section_key(&self, st: &StorySec) -> Option<String> {
        self.tracker_key(&Self::section_name(st), true)
    }

    /// The name BMAD gives a story section's key and file: its number and
    /// the slug of its title (`Story 1.2: Sign out` -> `1-2-sign-out`).
    fn section_name(st: &StorySec) -> String {
        let title = st
            .head
            .split_once(|c: char| c.is_ascii_digit())
            .map_or("", |x| x.1)
            .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        // The letter of a lettered number (`8.1a`) is not the title's.
        let n = st
            .num
            .trim_end_matches('-')
            .rsplit('-')
            .next()
            .unwrap_or("");
        let suffix = n.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let title = title
            .get(suffix..)
            .unwrap_or(title)
            .trim_start_matches([':', ' ', '—', '–', '-']);
        let mut slug = String::new();
        for c in title.to_ascii_lowercase().chars() {
            if c.is_ascii_alphanumeric() {
                slug.push(c);
            } else if !slug.ends_with('-') && !slug.is_empty() {
                slug.push('-');
            }
        }
        format!("{}{}", st.num, slug.trim_end_matches('-'))
    }

    /// For each section of the deferred-work ledger `src`, the entries (by
    /// body index) a live intent written by hand already stands for: one
    /// whose `ref` or body names `src`, and whose title or body holds the
    /// entry's bold lead or its first line ([`entry_texts`]). An entry two
    /// intents stand for, or one of two entries an intent stands for, is
    /// imported as before, as is one an earlier import's record still holds
    /// (`held`, by section and body index, for records keyed the old way).
    fn hand_entries(
        &self,
        src: &str,
        doc: &Doc,
        held: &std::collections::BTreeSet<(usize, usize)>,
    ) -> Vec<BTreeMap<usize, String>> {
        let mut out = vec![BTreeMap::new(); doc.secs.len()];
        let named: Vec<(&Hand, String)> = self
            .hand
            .iter()
            .filter(|h| {
                let r = h.tracker.split(['#', '@']).next().unwrap_or("");
                r.trim().trim_start_matches("./") == src || names_path(&h.body, src)
            })
            .map(|h| (h, loose(&format!("{}\n{}", h.title, h.body))))
            .collect();
        if named.is_empty() {
            return out;
        }
        // An entry whose location another entry shares (`~2`) is never
        // matched, so leaving one out shifts no other entry's location.
        let entries: Vec<(usize, usize, String)> = doc
            .secs
            .iter()
            .enumerate()
            .flat_map(|(n, s)| {
                ledger_entries(s).into_iter().map(move |(_, i, para)| {
                    let key = entry_key(&s.body, i, para);
                    (n, i, format!("{src}@{}", clip(&key, 60)))
                })
            })
            .collect();
        let mut found: Vec<(usize, usize, &str)> = Vec::new();
        for &(n, i, ref at) in &entries {
            if self.live_locs.contains(at)
                || held.contains(&(n, i))
                || entries.iter().filter(|e| &e.2 == at).count() > 1
            {
                continue;
            }
            let texts = entry_texts(&doc.secs[n].body, i);
            let mut hits = named
                .iter()
                .filter(|(_, t)| texts.iter().any(|x| t.contains(x.as_str())));
            if let (Some((h, _)), None) = (hits.next(), hits.next()) {
                found.push((n, i, h.id.as_str()));
            }
        }
        for &(n, i, id) in &found {
            if found.iter().filter(|f| f.2 == id).count() == 1 {
                out[n].insert(i, id.to_string());
            }
        }
        out
    }

    /// The hand-written intent that stands for a story section of `src`
    /// with no file of its own, when exactly one does: its id, and whether
    /// it is dropped. None while an earlier import's record of the section
    /// is live. `at` lists the epics files that write the story's number.
    ///
    /// A story `N.M` is matched by a title that opens with that number
    /// (`N.M:`, `Story N.M`, `KEY-N.M:`) and shares a word with the
    /// story's title, and no `ref` against it, or by a
    /// `ref` that names it (`src#Story N.M`, `KEY-N.M`, its tracker key).
    /// A title or `ref` naming another number, or a `ref` naming another
    /// file, rules a record out. Unless the `ref` names `src`, the number
    /// must be written in no other epics file; in `src` it must be written
    /// once.
    fn hand_story(&self, src: &str, st: &StorySec, at: &[String]) -> Option<(String, bool)> {
        if self.hand.is_empty() || at.iter().filter(|f| *f == src).count() != 1 {
            return None;
        }
        if self
            .live_locs
            .contains(&format!("{src}@{}", clip(&st.head, 60)))
        {
            return None;
        }
        let n = st.num.as_str();
        let only_here = at.iter().all(|f| f == src);
        let heading = words(&st.head);
        let mut found = self.hand.iter().filter(|h| {
            if h.num.as_deref().is_some_and(|m| m != n) {
                return false;
            }
            // By its title: the number, and a word of the story's title.
            let titled = || h.num.is_some() && !heading.is_disjoint(&words(&h.title));
            let r = h.tracker.as_str();
            let (path, anchor) = r.split_once(['#', '@']).unwrap_or((r, ""));
            let path = path.trim().trim_start_matches("./");
            if path.contains('/') || path.ends_with(".md") {
                // A ref to a file: this one, and this story if it says one.
                path == src
                    && match story_num(anchor) {
                        Some(m) => m == n,
                        None => titled(),
                    }
            } else {
                let named = story_num(r).or_else(|| file_number(r));
                match named {
                    Some(m) => m == n && only_here,
                    None => titled() && only_here,
                }
            }
        });
        let h = found.next()?;
        found.next().is_none().then(|| (h.id.clone(), h.dropped))
    }

    /// The live intents recorded by hand that stand for part `head` of the
    /// document `src` titled `title`, as (id, dropped): their `ref` names
    /// `src` and their title, after the document's title, opens with the
    /// requirement id the heading opens with (`FR-12`), or, for a heading
    /// with no id, holds none and names the same kind of section
    /// (non-functional requirements, success measures). None when an
    /// imported record is live at `at`.
    fn hand_part(&self, src: &str, title: &str, head: &str, at: &str) -> Vec<(String, bool)> {
        if self.hand.is_empty() || self.live_locs.contains(at) {
            return Vec::new();
        }
        let id = part_id(head);
        let kind = if id.is_none() {
            match section_kind(head) {
                Some(k) => Some(k),
                None => return Vec::new(),
            }
        } else {
            None
        };
        self.hand
            .iter()
            .filter(|h| {
                let r = h.tracker.split(['#', '@']).next().unwrap_or("");
                if r.trim().trim_start_matches("./") != src {
                    return false;
                }
                let t = h.title.strip_prefix(title).unwrap_or(&h.title);
                let t = t.trim_start_matches([' ', '—', '–', '-', ':']);
                match id {
                    Some(id) => part_id(t) == Some(id),
                    None => {
                        !t.split([' ', ':', ',', '(', ')', '/'])
                            .any(|w| part_id(w).is_some())
                            && section_kind(t) == kind
                    }
                }
            })
            .map(|h| (h.id.clone(), h.dropped))
            .collect()
    }

    /// The intent for a story written only in an epics file, split into
    /// parts like any intent past [`SPLIT_AT`]; its location, unless it is
    /// dropped.
    fn story_section(&mut self, e: &Epic, st: &StorySec) -> Option<String> {
        let key = self.section_key(st);
        // The story's own mark wins over its tracker key, as a document's
        // own status does.
        let own = story_mark(&st.head, &st.lines).map(|m| m.replace('’', "'"));
        // Every mark it gives itself means dropped, `MOVED to 4.1` too.
        let dropped = own.is_some();
        let status = own.or_else(|| key.as_ref().and_then(|k| self.tracker.get(k)).cloned());
        if let Some(k) = key {
            self.used_keys.insert(k);
        }
        let title = clip(strip_prefix_ci(&st.head, &["Story"]), 110);
        let mut tags = vec!["bmad".to_string(), "story".to_string()];
        let norm = if dropped {
            Some("dropped".to_string())
        } else {
            status.as_deref().and_then(|s| self.tag_state(s, &e.src))
        };
        if let Some(n) = &norm {
            tags.push(format!("status-{n}"));
        }
        let summary = paragraphs(&st.lines)
            .into_iter()
            .map(|p| p.0)
            .find(|p| !p.starts_with("Given ") && !p.starts_with('#'))
            .map(|p| clip(&p, 600))
            .unwrap_or_default();
        let tail = |b: &mut String, line: usize| {
            if let Some(s) = &status {
                b.push_str(&format!("\nStatus: {s}"));
            }
            b.push_str(&format!("\nFull text: {} (line {line})", e.src));
        };
        // Checks in chunks that fit a record, numbered from ac1 in each.
        let mut chunks: Vec<(Vec<String>, usize)> = Vec::new();
        let mut size = 0;
        for (t, i) in story_checks(&st.lines) {
            let c = format!("{} (line {})", clip(&t, AC_MAX), st.line + 1 + i);
            match chunks.last_mut() {
                Some(last) if size + c.len() <= SPLIT_AT - 1_000 => {
                    size += c.len() + 8;
                    last.0.push(c);
                }
                _ => {
                    size = c.len() + 8;
                    chunks.push((vec![c], st.line + 1 + i));
                }
            }
        }
        let checks = |cs: &[String]| -> String {
            cs.iter()
                .enumerate()
                .map(|(n, c)| format!("ac{}: {c}\n", n + 1))
                .collect()
        };
        let start = self.out.len();
        let mut b = format!("{summary}\n\nPart of: {}\n", e.key);
        let mut parts = Vec::new();
        if chunks.len() > 1 {
            let total: usize = chunks.iter().map(|c| c.0.len()).sum();
            for (k, (cs, line)) in chunks.iter().enumerate() {
                let mut body = format!("Part of: {title}\n\nAcceptance checks:\n{}", checks(cs));
                tail(&mut body, *line);
                let mut t = tags.clone();
                t.push("part".into());
                self.push_tags(
                    Kind::Intent,
                    clip(&format!("{title}: checks {}", k + 1), 110),
                    body,
                    &e.src,
                    &format!("checks {}/{}", k + 1, clip(&st.head, 40)),
                    t,
                );
                parts.extend(self.out[start..].last().map(|i| i.source.clone()));
            }
            b.push_str(&format!(
                "\nSplit into {} parts with {total} acceptance checks; each part is an intent this one depends on.\n",
                parts.len()
            ));
        } else if let Some((cs, _)) = chunks.first() {
            b.push_str(&format!("\nAcceptance checks:\n{}", checks(cs)));
        }
        tail(&mut b, st.line);
        let n = self.out.len();
        self.push_keyed(
            Kind::Intent,
            title.clone(),
            b,
            &e.src,
            &st.head,
            tags,
            &parts.join("\n"),
            None,
        );
        let l = self.out.get(n).map(|i| loc(&i.source).to_string());
        if let Some(it) = self.out.get_mut(n) {
            it.parts = parts.iter().map(|s| loc(s).to_string()).collect();
        }
        if norm.as_deref() == Some("dropped") {
            let k = format!("dropped/{}", st.head);
            self.history(start, &e.src, &k, &title, status.as_deref().unwrap_or(""));
            return None;
        }
        l
    }
}

/// Number the checks of the story file intent `out[n]` (and its parts)
/// against `prior`, the record it takes over. Its hash is left as a first
/// import gives it. When the parts would split otherwise than they did,
/// nothing changes: a part's body never lands on another part.
fn renumber(
    out: &mut [Item],
    made_from: &std::collections::HashMap<String, (Doc, String, Option<String>, bool)>,
    n: usize,
    prior: &Prior,
) {
    let src = loc(&out[n].source).to_string();
    let Some((doc, title, status, story)) = made_from.get(&src) else {
        return;
    };
    let (body, parts) = intent_body(doc, title, &src, status.as_deref(), *story, Some(prior));
    if parts.len() != out[n].parts.len() {
        return;
    }
    let mut at = Vec::new();
    for ((head, _), l) in parts.iter().zip(&out[n].parts) {
        // Where `intent_on` puts a part of a document keyed by its path.
        let want = format!("{src}@{}", clip(&format!("{head}/"), 60));
        let same = l == &want || l.strip_prefix(&want).is_some_and(|r| r.starts_with('~'));
        match out.iter().position(|i| loc(&i.source) == l) {
            Some(m) if same => at.push(m),
            _ => return,
        }
    }
    for (m, (_, b)) in at.into_iter().zip(parts) {
        out[m].body = b;
    }
    out[n].body = body;
}

/// What a story section says of itself when it was given up: its heading's
/// mark ([`title_given_up`]), or a `Status:`, `Resolution:` or `Resolved`
/// line in its text before any sub-heading that says a status as one.
fn story_mark(head: &str, lines: &[String]) -> Option<String> {
    if let Some(m) = title_given_up(head) {
        return Some(m);
    }
    let mut fence = Fence::default();
    for l in lines {
        let t = l.trim();
        if fence.line(t) != Fenced::Out {
            continue;
        }
        if t.starts_with('#') {
            break;
        }
        let t = clean(t.trim_start_matches(['-', '*', '>', ' ']));
        let after = |p: &str| {
            t.get(..p.len())
                .filter(|x| x.eq_ignore_ascii_case(p))
                .map(|_| t[p.len()..].trim_matches(['*', '_', ' ']))
        };
        let v = after("Status:")
            .or_else(|| after("Resolution:"))
            .or_else(|| {
                after("Resolved")
                    .map(|v| v.trim_start_matches(':').trim())
                    .map(|v| v.strip_prefix("as ").unwrap_or(v))
            });
        if let Some(v) = v.filter(|v| given_up(v)) {
            return Some(v.to_string());
        }
    }
    None
}

#[cfg(test)]
mod mark_tests {
    use super::*;

    /// int-4zv8a7#ac1, int-4zv8a7#ac3: a status said as one, not a phrase.
    #[test]
    fn a_status_is_given_up_only_when_said_as_one() {
        for s in [
            "dropped",
            "superseded by 9.5",
            "won’t do",
            "'Rejected'",
            "not pursued; Option A",
        ] {
            assert!(given_up(s), "{s}");
        }
        for s in [
            "Cancellation and refunds",
            "Cancelled by the customer",
            "cancel",
        ] {
            assert!(!given_up(s), "{s}");
        }
        let h = |s: &str| story_mark(s, &[]);
        assert_eq!(
            h("Story 8.8: Points [won’t do]").as_deref(),
            Some("won’t do")
        );
        assert_eq!(h("Story 8.9: Pay — RETIRED").as_deref(), Some("RETIRED"));
        assert_eq!(h("Story 8.6: ORDER CANCELLED email"), None);
    }
}

fn md_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    v.sort();
    v
}

fn dirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    v.sort();
    v
}

/// A SpecKit feature's build state from its tasks.md checkboxes:
/// `done (tasks.md 30/30)`, `in-progress (…)` or `open (…)`.
fn tasks_status(text: &str) -> Option<String> {
    let (mut done, mut open) = (0, 0);
    for l in text.lines() {
        let t = l.trim_start();
        let t = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .unwrap_or("");
        if t.starts_with("[x]") || t.starts_with("[X]") {
            done += 1;
        } else if t.starts_with("[ ]") {
            open += 1;
        }
    }
    let word = match (done, open) {
        (0, 0) => return None,
        (_, 0) => "done",
        (0, _) => "open",
        _ => "in-progress",
    };
    Some(format!("{word} (tasks.md {done}/{})", done + open))
}

/// SpecKit command names from before the `speckit.` prefix.
const SPECKIT_OLD: &[&str] = &[
    "specify",
    "plan",
    "tasks",
    "clarify",
    "analyze",
    "implement",
    "constitution",
    "checklist",
];

fn speckit(c: &mut Ctx) -> Vec<String> {
    let root = c.root.to_path_buf();
    let constitution = root.join(".specify/memory/constitution.md");
    if constitution.is_file() {
        c.decisions_by_section(&constitution, "Principle", "constitution");
    }
    for f in dirs(&root.join("specs")) {
        let spec = f.join("spec.md");
        let start = c.out.len();
        let mut dropped = None;
        if let Some(text) = c.read(&spec) {
            // A superseded or finished spec says so; otherwise tasks.md
            // tells how far the build got (the template's `Draft` stays).
            let own = Doc::parse(&text).status();
            let tasks = std::fs::read_to_string(f.join("tasks.md"))
                .ok()
                .and_then(|t| tasks_status(&t));
            let status = match own.as_deref().and_then(norm_status) {
                Some("done" | "dropped") => own,
                _ => tasks.or(own),
            };
            dropped = c.spec_text(&spec, &text, &["speckit"], status, false);
        }
        let plan = f.join("plan.md");
        if plan.is_file() {
            let feature = f
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("plan")
                .to_string();
            c.decisions_by_section(&plan, &format!("Plan {feature}"), "speckit");
        }
        for name in ["research.md", "data-model.md"] {
            let p = f.join(name);
            if p.is_file() {
                c.decisions_by_section(&p, "", "speckit");
            }
        }
        let contracts = f.join("contracts");
        for p in std::fs::read_dir(&contracts)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
        {
            c.contract(&p, "speckit");
        }
        // A dropped feature takes its plan, research and contracts with it.
        if let Some((title, st)) = dropped {
            c.history(start, &c.rel(&spec), "dropped", &title, &st);
        }
    }
    for p in adr_files(&root) {
        c.whole_decision(&p, "adr");
    }
    c.link_adrs();
    // Everything under .specify/ but memory/ is SpecKit's tooling.
    let mut scaffold: Vec<String> = std::fs::read_dir(root.join(".specify"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n != "memory")
        .map(|n| format!(".specify/{n}"))
        .collect();
    for d in AGENT_DIRS {
        for e in std::fs::read_dir(root.join(d))
            .into_iter()
            .flatten()
            .flatten()
        {
            let n = e.file_name().to_string_lossy().to_string();
            let stem = n.split('.').next().unwrap_or("");
            let old = SPECKIT_OLD.contains(&stem)
                && std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains(".specify/"));
            if n.starts_with("speckit") || old {
                scaffold.push(format!("{d}/{n}"));
            }
        }
    }
    scaffold.sort();
    scaffold
}

/// BMAD's document folders, from its own config: v6 `_bmad/bmm/config.yaml`,
/// 6.12+ `_bmad/config.toml`, `_bmad/core/config.yaml`, v4
/// `.bmad-core/core-config.yaml`. Falls back to `_bmad-output/` when no
/// config names one; `bmad` then adds the folders live `bmad` records came
/// from (`known_folders`).
#[derive(Debug, Default)]
pub struct BmadFolders {
    pub planning: Vec<PathBuf>,
    pub implementation: Vec<PathBuf>,
    pub output: Vec<PathBuf>,
    pub from_config: bool,
}

pub fn bmad_folders(root: &Path) -> BmadFolders {
    let mut vals: BTreeMap<&str, String> = BTreeMap::new();
    const KEYS: &[&str] = &[
        "output_folder",
        "planning_artifacts",
        "implementation_artifacts",
        "devStoryLocation",
    ];
    for cfg in [
        "_bmad/bmm/config.yaml",
        "_bmad/config.toml",
        "_bmad/core/config.yaml",
        ".bmad-core/core-config.yaml",
    ] {
        let Ok(text) = std::fs::read_to_string(root.join(cfg)) else {
            continue;
        };
        for l in text.lines() {
            let t = l.trim();
            for k in KEYS {
                if vals.contains_key(k) {
                    continue;
                }
                if let Some(v) = t.strip_prefix(k).and_then(|r| {
                    let r = r.trim_start();
                    r.strip_prefix(':').or_else(|| r.strip_prefix('='))
                }) {
                    let v = scalar(v);
                    if !v.is_empty() {
                        vals.insert(k, v);
                    }
                }
            }
        }
    }
    let out = vals.get("output_folder").cloned();
    let resolve = |v: &str| -> PathBuf {
        let v = v.replace("{project-root}", "");
        let v = match &out {
            Some(o) => v.replace("{output_folder}", &o.replace("{project-root}", "")),
            None => v,
        };
        root.join(v.trim_start_matches(['/', '\\']))
    };
    let mut f = BmadFolders {
        from_config: !vals.is_empty(),
        ..Default::default()
    };
    let keep = |p: PathBuf, v: &mut Vec<PathBuf>| {
        if p.is_dir() && !v.contains(&p) {
            v.push(p);
        }
    };
    if let Some(v) = vals.get("planning_artifacts") {
        keep(resolve(v), &mut f.planning);
    }
    for k in ["implementation_artifacts", "devStoryLocation"] {
        if let Some(v) = vals.get(k) {
            keep(resolve(v), &mut f.implementation);
        }
    }
    if let Some(v) = &out {
        keep(resolve(v), &mut f.output);
    }
    if f.planning.is_empty() && f.implementation.is_empty() && f.output.is_empty() {
        f.from_config = false;
        keep(
            root.join("_bmad-output/planning-artifacts"),
            &mut f.planning,
        );
        keep(
            root.join("_bmad-output/implementation-artifacts"),
            &mut f.implementation,
        );
        keep(root.join("_bmad-output"), &mut f.output);
    }
    f
}

/// The folders live `bmad` records were imported from. A file under
/// `prds|architecture|briefs/<name>/` gives its planning folder; a file in
/// a folder named `prd`, `architecture`, `epics`, `stories`, `adr` or
/// `decisions` gives the folder above it as a document folder; a story
/// elsewhere gives its own folder as a story folder; anything else its own
/// folder as a document folder. The repo root is never one of them.
fn known_folders(root: &Path) -> BmadFolders {
    let mut f = BmadFolders::default();
    let Ok((records, _)) = Repo::new(root.to_path_buf()).load(&[Kind::Intent, Kind::Decision])
    else {
        return f;
    };
    let gone: std::collections::BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let live = records
        .iter()
        .filter(|r| !r.meta.source.is_empty() && !gone.contains(r.meta.id.as_str()));
    let name = |p: &Path| {
        p.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    for r in live {
        let has = |t: &str| r.meta.tags.iter().any(|x| x == t);
        if !has("bmad") || has("bmad-custom") {
            continue;
        }
        let Some(path) = relative_source(root, source_path(&r.meta.source)) else {
            continue;
        };
        let file = root.join(path);
        let Some(dir) = file.parent().filter(|d| file.is_file() && *d != root) else {
            continue;
        };
        let up = dir.parent().unwrap_or(root);
        let (d, to) = if ["prds", "architecture", "briefs"].contains(&name(up).as_str()) {
            (up.parent().unwrap_or(root), &mut f.planning)
        } else if [
            "prd",
            "architecture",
            "epics",
            "stories",
            "adr",
            "decisions",
        ]
        .contains(&name(dir).as_str())
        {
            (up, &mut f.output)
        } else if has("story") {
            (dir, &mut f.implementation)
        } else {
            (dir, &mut f.output)
        };
        // Reading the root, or above it, would take in files BMAD never had.
        if d != root && d.starts_with(root) && !to.iter().any(|x| x == d) {
            to.push(d.to_path_buf());
        }
    }
    f
}

/// The length BMAD cuts sprint-status.yaml keys to.
const KEY_CUT: usize = 64;

/// `1-2-` of a story name such as `1-2-logout` (`1-2a-` of `1-2a-logout`,
/// `1-2-1-` of `1-2-1-logout`): its epic and story numbers.
fn story_number(stem: &str) -> Option<String> {
    let mut end = 0;
    let mut x = 0;
    for i in 0..2 {
        let d = stem[end..].chars().take_while(char::is_ascii_digit).count();
        x = if i == 1 { letter(&stem[end + d..]) } else { 0 };
        if d == 0 || !stem[end + d + x..].starts_with('-') {
            return None;
        }
        end += d + x + 1;
    }
    // A third part, `1-2-1-`, unless the second had a letter.
    let d = stem[end..].chars().take_while(char::is_ascii_digit).count();
    if x == 0 && d > 0 && stem[end + d..].starts_with('-') {
        end += d + 1;
    }
    Some(stem[..end].to_ascii_lowercase())
}

/// The length of a story number's third part (`.1` of `8.6.1`, `-1` of
/// `8-6-1-x`), separator included, at the start of `s`: digits after one
/// separator, then the number's end (in a name, `-`, `_`, `.` or the end of
/// it; in a title, anything but a digit).
fn third(s: &str, title: bool) -> usize {
    let seps: &[char] = if title { &['.'] } else { &['-', '.', '_'] };
    let Some(rest) = s.strip_prefix(seps) else {
        return 0;
    };
    let d = rest.chars().take_while(char::is_ascii_digit).count();
    let ends = match rest[d..].chars().next() {
        None => true,
        Some(c) if title => !c.is_ascii_digit(),
        Some(c) => matches!(c, '-' | '.' | '_'),
    };
    if d > 0 && ends { d + 1 } else { 0 }
}

/// The length of the letter that ends a lettered story number (`a` of
/// `8.1a`): one ASCII letter with no letter or digit after it.
fn letter(s: &str) -> usize {
    let mut c = s.chars();
    match (c.next(), c.next()) {
        (Some(l), next) if l.is_ascii_alphabetic() => {
            usize::from(!next.is_some_and(|n| n.is_ascii_alphanumeric()))
        }
        _ => 0,
    }
}

/// `1-2-` for a `Story 1.2: title` heading, `1-2a-` for `Story 1.2a`,
/// `1-2-1-` for `Story 1.2.1` (and `1-2ab-` for `Story 1.2ab`, a number no
/// file or title has).
fn story_head(h: &str) -> Option<String> {
    let l = h.to_ascii_lowercase();
    let rest = l.strip_prefix("story")?.trim_start();
    let (a, rest) = rest.split_once('.')?;
    let mut d = rest.chars().take_while(char::is_ascii_digit).count();
    let (a, b) = (a.parse::<u32>().ok()?, rest[..d].parse::<u32>().ok()?);
    let p = third(&rest[d..], true);
    let b = match p {
        0 => b.to_string(),
        _ => format!("{b}-{}", rest[d + 1..d + p].parse::<u32>().ok()?),
    };
    d += p;
    let x = rest[d..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect::<String>();
    Some(format!("{a}-{b}{x}-"))
}

/// The words of a title that can tell two stories apart: three letters or
/// more, lowercased, `story` and a few small words left out.
fn words(t: &str) -> std::collections::BTreeSet<String> {
    t.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && w.chars().any(char::is_alphabetic))
        .map(str::to_lowercase)
        .filter(|w| !["story", "the", "and", "for", "with", "from", "into"].contains(&w.as_str()))
        .collect()
}

/// The requirement id `h` opens with: `FR-12` in `FR-12: Export`, `NFR-3`
/// in `NFR-3 Speed`, `FR-3.1`, `FR-2b`. Upper-case letters, a hyphen, a
/// number (dotted or not) and at most one lower-case letter.
fn part_id(h: &str) -> Option<&str> {
    let t = h.trim_start();
    let end = t
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '.'))
        .unwrap_or(t.len());
    let id = t[..end].trim_end_matches('.');
    let (pre, num) = id.split_once('-')?;
    let num = num
        .strip_suffix(|c: char| c.is_ascii_lowercase())
        .unwrap_or(num);
    let ok = !pre.is_empty()
        && pre.bytes().all(|b| b.is_ascii_uppercase())
        && !num.is_empty()
        && num
            .split('.')
            .all(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
    ok.then_some(id)
}

/// The kind of section a heading or title names: `nfr` for NFRs or
/// non-functional requirements, `success` for success metrics, measures
/// or criteria.
fn section_kind(t: &str) -> Option<&'static str> {
    let l = t.to_lowercase();
    let words: Vec<&str> = l.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |w: &str| words.contains(&w);
    if has("nfr")
        || has("nfrs")
        || has("nonfunctional")
        || l.contains("non-functional")
        || l.contains("non functional")
    {
        Some("nfr")
    } else if has("success")
        && words.iter().any(|w| {
            w.starts_with("metric") || w.starts_with("measure") || w.starts_with("criteri")
        })
    {
        Some("success")
    } else {
        None
    }
}

/// `10-2-` for a title or anchor that opens with a story number:
/// `10.2: …`, `Story 10.2 …`, `HACR-10.2: …`, `### Story 10.2`; `10-2a-`
/// for `10.2a`, `10-2-1-` for `10.2.1`. The number must end there: `10.21`,
/// `10.2.1`, `10.2a` and `10.2-3` are not 10.2.
fn story_num(s: &str) -> Option<String> {
    let mut s = s.trim_start_matches(['#', ' ']);
    if s.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("story")) && s[5..].starts_with(' ') {
        s = s[5..].trim_start();
    }
    // A tracker key: `HACR-`, `PAY2-`; not `Node-` or `Phase-`.
    if s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        let k = s
            .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit()))
            .unwrap_or(s.len());
        s = s[k..].strip_prefix('-')?;
    }
    let a = s.chars().take_while(char::is_ascii_digit).count();
    let rest = s[a..].strip_prefix('.')?;
    let b = rest.chars().take_while(char::is_ascii_digit).count();
    let p = if b == 0 { 0 } else { third(&rest[b..], true) };
    let x = letter(&rest[b + p..]);
    let end = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    if a == 0 || b == 0 || rest[b + p + x..].starts_with(end) {
        return None;
    }
    let (a, m) = (s[..a].parse::<u32>().ok()?, rest[..b].parse::<u32>().ok()?);
    let m = match p {
        0 => m.to_string(),
        _ => format!("{m}-{}", rest[b + 1..b + p].parse::<u32>().ok()?),
    };
    Some(format!(
        "{a}-{m}{}-",
        rest[b + p..b + p + x].to_ascii_lowercase()
    ))
}

#[cfg(test)]
#[test]
fn a_story_number_opens_the_title_and_ends_there() {
    for t in [
        "10.2: x",
        "Story 10.2 x",
        "HACR-10.2: x",
        "### Story 10.2",
        "10.2",
    ] {
        assert_eq!(story_num(t).as_deref(), Some("10-2-"), "{t}");
    }
    let misses = [
        "10.21: x",
        "110.2: x",
        "10.2.1 x",
        "10.2a",
        "10.2-3",
        "v10.2",
        "Epic 10.2",
        "Release 10.2",
        "x 10.2",
        "10-2-x",
        "HACR 10.2",
        "Node-10.2: x",
        "Phase-10.2",
    ];
    for t in misses {
        assert_ne!(story_num(t).as_deref(), Some("10-2-"), "{t}");
    }
    assert_eq!(story_num("HACR-8.1a: x").as_deref(), Some("8-1a-"));
    assert_eq!(story_head("Story 8.1A: x").as_deref(), Some("8-1a-"));
    assert_eq!(file_number("8-1a-the-fence").as_deref(), Some("8-1a-"));
    assert_eq!(story_number("8-1a-the-fence").as_deref(), Some("8-1a-"));
    assert_eq!(story_number("8-1A-the-fence").as_deref(), Some("8-1a-"));
    assert_eq!(story_num("10.2a").as_deref(), Some("10-2a-"));
    for (h, n) in [("Story 8.1ab: x", "8-1ab-"), ("Story 8.1a2: x", "8-1a2-")] {
        assert_eq!(story_head(h).as_deref(), Some(n), "{h}");
    }
    for f in ["8-1ab-x", "8-1a2-x"] {
        assert_eq!(file_number(f), None, "{f}");
        assert_eq!(story_number(f), None, "{f}");
    }
    for t in ["HACR-8.1ab: x", "8.1a2", "8.1a.1", "8.1a-2"] {
        assert_eq!(story_num(t), None, "{t}");
    }
    for (t, n) in [
        ("HACR-8.6.1: x", "8-6-1-"),
        ("8.61: x", "8-61-"),
        ("8.6.1", "8-6-1-"),
    ] {
        assert_eq!(story_num(t).as_deref(), Some(n), "{t}");
    }
    for t in ["8.6.1.2", "8.6.1-2", "8.6.", "8.6.x", "8.6.12"] {
        assert_ne!(story_num(t).as_deref(), Some("8-6-1-"), "{t}");
    }
    assert_eq!(story_head("Story 8.6.1: x").as_deref(), Some("8-6-1-"));
    assert_eq!(story_head("Story 8.6: x").as_deref(), Some("8-6-"));
    for (f, n) in [
        ("spec-8-17-1-the-room", Some("8-17-1-")),
        ("8-17-mount", Some("8-17-")),
        ("1-2-3d-printing", Some("1-2-")),
        ("1.2.story", Some("1-2-")),
        ("8-1a-2-x", Some("8-1a-")),
    ] {
        assert_eq!(file_number(f).as_deref(), n, "{f}");
    }
    assert_eq!(story_number("8-17-1-the-room").as_deref(), Some("8-17-1-"));
    assert_eq!(story_number("8-17-mount").as_deref(), Some("8-17-"));
    assert_eq!(story_number("8-1a-2-x").as_deref(), Some("8-1a-"));
}

/// `1-2-` for a story file's stem: `1-2-logout`, `spec-1-2-logout`,
/// `story-1.2`, `1.2.story`; `1-2a-` for `1-2a-logout`, `1-2-1-` for
/// `1-2-1-logout`.
fn file_number(stem: &str) -> Option<String> {
    let s = stem.to_ascii_lowercase();
    let s = s
        .strip_prefix("spec-")
        .or_else(|| s.strip_prefix("story-"))
        .or_else(|| s.strip_prefix("story"))
        .unwrap_or(&s);
    let a = s.chars().take_while(char::is_ascii_digit).count();
    let rest = s[a..].strip_prefix(['-', '.', '_'])?;
    let b = rest.chars().take_while(char::is_ascii_digit).count();
    let x = letter(&rest[b..]);
    let p = if b == 0 || x > 0 {
        0
    } else {
        third(&rest[b..], false)
    };
    if a == 0 || b == 0 || rest[b + x + p..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let (a, m) = (s[..a].parse::<u32>().ok()?, rest[..b].parse::<u32>().ok()?);
    let m = match p {
        0 => m.to_string(),
        _ => format!("{m}-{}", rest[b + 1..b + p].parse::<u32>().ok()?),
    };
    Some(format!("{a}-{m}{}-", &rest[b..b + x]))
}

/// The checks of a story written in an epics file, from its acceptance
/// block (an acceptance label or heading, to the next label or heading)
/// when it has one, else from its own text before any sub-heading, in the
/// form they are written in: one per `**Given**` block (its When/Then/And
/// lines joined on); else one per top-level or numbered bullet (sub-bullets
/// joined on); else one per paragraph. `(text, line index)`.
fn story_checks(lines: &[String]) -> Vec<(String, usize)> {
    let head = |t: &str| t.starts_with('#');
    // A label that starts notes ends the acceptance block; a scenario
    // label (`**Happy path:**`) does not.
    let label = |t: &str| {
        head(t)
            || pseudo(t).is_some_and(|l| {
                let l = l.to_ascii_lowercase();
                [
                    "note",
                    "technical",
                    "prerequisite",
                    "depend",
                    "dev ",
                    "implementation",
                    "design",
                    "reference",
                    "scope",
                    "definition of done",
                    "context",
                    "task",
                    "risk",
                    "question",
                ]
                .iter()
                .any(|k| l.contains(k))
            })
    };
    // Headings and labels count only outside fences.
    let mut fence = Fence::default();
    let shown: Vec<&str> = lines
        .iter()
        .map(|l| match fence.line(l) {
            Fenced::Out => l.trim(),
            _ => "",
        })
        .collect();
    let start = shown
        .iter()
        .position(|t| pseudo(t).is_some_and(ac_like) || head(t) && ac_like(t));
    let (a, b) = match start {
        Some(a) => (
            a + 1,
            shown[a + 1..]
                .iter()
                .position(|t| label(t))
                .map_or(lines.len(), |e| a + 1 + e),
        ),
        None => (0, shown.iter().position(|t| head(t)).unwrap_or(lines.len())),
    };
    // Lines outside the scope are blanked, so indices stay file lines.
    let scope: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if (a..b).contains(&i) {
                l.clone()
            } else {
                String::new()
            }
        })
        .collect();
    let mut given: Vec<(String, usize)> = Vec::new();
    let (mut open, mut gap, mut fence) = (false, false, Fence::default());
    for (i, l) in scope.iter().enumerate() {
        let t = l.trim();
        match fence.line(t) {
            Fenced::Edge => {
                open = false;
                continue;
            }
            Fenced::In => continue,
            Fenced::Out => {}
        }
        let c = clean(t);
        // When/Then/And after a blank line still belong to the Given.
        let step = ["When ", "Then ", "And ", "But "]
            .iter()
            .any(|k| c.starts_with(k));
        if marker(t).is_none() && c.starts_with("Given ") {
            given.push((c, i));
            (open, gap) = (true, false);
        } else if t.is_empty() {
            gap = true;
        } else if t.starts_with(['|', '>']) || pseudo(t).is_some() || gap && !step {
            open = false;
        } else if open && let Some((g, _)) = given.last_mut() {
            g.push(' ');
            g.push_str(&c);
            gap = false;
        }
    }
    if !given.is_empty() {
        return given;
    }
    let it = items(&scope);
    if !it.is_empty() {
        return it;
    }
    paragraphs(&scope)
}

/// `development_status:` from BMAD's sprint-status.yaml: key -> status.
fn dev_status(text: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let mut on = false;
    for l in text.lines() {
        if !on {
            on = l.trim_end() == "development_status:";
            continue;
        }
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if !l.starts_with([' ', '\t']) {
            break;
        }
        if let Some((k, v)) = t.split_once(':') {
            let v = scalar(v);
            if !v.is_empty() {
                m.insert(k.trim().trim_matches(['"', '\'']).to_string(), v);
            }
        }
    }
    m
}

/// BMAD's documented story statuses, with the descriptions its
/// sprint-status.yaml template gives, for a tracker without the legend.
const BMAD_STORY_STATUSES: &[(&str, &str)] = &[
    ("backlog", "Story only exists in the epic file"),
    ("ready-for-dev", "Story file created in the stories folder"),
    (
        "in-progress",
        "Developer actively working on implementation",
    ),
    ("review", "Ready for code review"),
    ("done", "Story completed"),
];

/// Most statuses a legend may hold before it is taken for noise.
const LEGEND_MAX: usize = 16;

/// A name the status model accepts: a-z, 0-9 and single inner dashes, and
/// not a word that marks a dropped record.
fn legend_name_ok(n: &str) -> bool {
    !n.is_empty()
        && n.chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        && !n.starts_with('-')
        && !n.ends_with('-')
        && !n.contains("--")
        && !ktesio_model::status_dropped(n)
}

/// What [`story_legend`] found.
struct Legend {
    list: Vec<ktesio_model::Status>,
    /// Names the legend lists that no `[[status]]` may carry.
    left_out: Vec<String>,
    /// Why the list is not the legend as written.
    notes: Vec<String>,
}

fn documented_five() -> Vec<(String, String)> {
    BMAD_STORY_STATUSES
        .iter()
        .map(|(n, d)| (n.to_string(), d.to_string()))
        .collect()
}

/// The statuses of the `Story Status:` list in sprint-status.yaml's
/// `STATUS DEFINITIONS` comment block, in file order, or BMAD's documented
/// five. Flags go by name: `in-progress` is active, `review` is never next,
/// `done` is done. A name the status model refuses is left out; a list over
/// [`LEGEND_MAX`] is BMAD's five.
fn story_legend(text: &str) -> Legend {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut on = false;
    for l in text.lines() {
        let Some(c) = l.trim_start().strip_prefix('#') else {
            if on {
                break;
            }
            continue;
        };
        let c = c.trim();
        if !on {
            on = c.to_ascii_lowercase().ends_with("story status:");
            continue;
        }
        if c.is_empty() {
            if found.is_empty() && left_out.is_empty() {
                continue;
            }
            break;
        }
        let Some(item) = c.strip_prefix('-') else {
            break;
        };
        let (name, desc) = item.split_once(':').unwrap_or((item, ""));
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        if legend_name_ok(&name) {
            if !found.iter().any(|(n, _)| *n == name) {
                found.push((name, desc.trim().to_string()));
            }
        } else if !left_out.contains(&name) {
            left_out.push(name);
        }
    }
    if !left_out.is_empty() {
        notes.push(format!(
            "legend names left out of the statuses (a name needs a-z, 0-9 and inner dashes, and not a dropped word): {}",
            left_out.join(", ")
        ));
    }
    if found.len() > LEGEND_MAX {
        notes.push(format!(
            "the legend lists {} statuses (more than {LEGEND_MAX}): BMAD's documented five used instead",
            found.len()
        ));
        found = documented_five();
    }
    if found.is_empty() {
        found = documented_five();
    }
    let list: Vec<ktesio_model::Status> = found
        .into_iter()
        .map(|(name, description)| ktesio_model::Status {
            done: name == "done",
            active: name == "in-progress",
            next: name != "review",
            label: String::new(),
            aliases: Vec::new(),
            on: Vec::new(),
            name,
            description,
        })
        .collect();
    if !list.iter().any(|s| s.done) {
        notes.push("no status in the list is done = true: nothing marks a record finished".into());
    }
    Legend {
        list,
        left_out,
        notes,
    }
}

/// A tracker row for a story (`1-2-name`), not an epic or a retrospective.
fn story_key(k: &str) -> bool {
    let mut p = k.splitn(3, '-');
    let digits =
        |x: Option<&str>| x.is_some_and(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()));
    digits(p.next()) && digits(p.next()) && p.next().is_some_and(|r| !r.is_empty())
}

/// `[[status]]` tables for `list`, appended to the repo's `ktesio.toml`:
/// the text before them stays as it was, byte for byte.
fn append_statuses(root: &Path, list: &[ktesio_model::Status]) -> Result<()> {
    let p = root.join(ktesio_model::CONFIG_FILE);
    // Only a missing file counts as empty: an unreadable one is kept.
    let mut text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(Error::env(format!("{}: {e}", p.display()))),
    };
    if !text.is_empty() {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push('\n');
    }
    text.push_str("# Statuses taken from BMAD's sprint-status.yaml by `ktb import`.\n");
    for s in list {
        text.push_str(&format!("[[status]]\nname = {}\n", toml_str(&s.name)));
        if !s.description.is_empty() {
            text.push_str(&format!("description = {}\n", toml_str(&s.description)));
        }
        if s.done {
            text.push_str("done = true\n");
        }
        if s.active {
            text.push_str("active = true\n");
        }
        if !s.next {
            text.push_str("next = false\n");
        }
    }
    Ok(ktesio_model::write_in_repo(
        root,
        ktesio_model::CONFIG_FILE,
        text.as_bytes(),
    )?)
}

/// A TOML basic string.
fn toml_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if c.is_control() => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

const ADR_DIRS: &[&str] = &[
    "adr",
    "adrs",
    "decisions",
    "decision-records",
    "architecture-decisions",
];
const WALK_SKIP: &[&str] = &[
    "node_modules",
    "target",
    "vendor",
    "dist",
    "build",
    "_bmad",
    "_bmad-output",
    "superseded",
    "archive",
];

/// ADR files (`NNNN-*.md`, `adr-*.md`) in any folder named like an ADR
/// folder, skipping dot folders, dependencies, build output and archives.
/// Symlinks are not followed.
fn adr_files(root: &Path) -> Vec<PathBuf> {
    fn walk(d: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > 6 {
            return;
        }
        let mut es: Vec<_> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        es.sort_by_key(|e| e.file_name());
        for e in es {
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with('.') || WALK_SKIP.contains(&name.as_str()) {
                continue;
            }
            let p = e.path();
            if ADR_DIRS.contains(&name.as_str()) {
                out.extend(md_files(&p).into_iter().filter(|f| adr_number(f).is_some()));
            }
            walk(&p, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

/// Whether `_bmad/custom/` holds only what BMAD writes there: `.gitignore`
/// and `.toml` files with nothing but comments and blank lines.
fn custom_stock(d: &Path) -> bool {
    std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .all(|e| {
            let p = e.path();
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            // A link is the person's: never followed, never stock.
            let Ok(ft) = e.file_type() else {
                return false;
            };
            if ft.is_symlink() {
                return false;
            }
            if ft.is_dir() {
                return custom_stock(&p);
            }
            n == ".gitignore"
                || n.ends_with(".toml")
                    && std::fs::read_to_string(&p).is_ok_and(|t| {
                        t.lines().all(|l| {
                            let l = l.trim();
                            l.is_empty() || l.starts_with('#')
                        })
                    })
        })
}

/// What cleanup may remove under `_bmad/`, and what it keeps: `custom/`
/// unless it holds only BMAD's commented template, and any folder holding
/// files BMAD's install manifest does not list (archives, notes). Without
/// a manifest, folders with Markdown that are not BMAD modules are kept.
fn bmad_scaffold(root: &Path) -> (Vec<String>, Vec<String>) {
    let b = root.join("_bmad");
    if !b.is_dir() {
        return (vec![], vec![]);
    }
    let manifest: std::collections::HashSet<String> =
        std::fs::read_to_string(b.join("_config/files-manifest.csv"))
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter_map(|l| l.split(',').nth(3))
            .map(|p| p.trim().trim_matches('"').to_string())
            .collect();
    fn files(d: &Path, base: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, base, out);
            } else {
                out.push(
                    p.strip_prefix(base)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    const MODULES: &[&str] = &["core", "bmm", "bmb", "cis", "tea", "gds"];
    const CONFIG: &[&str] = &[
        "config.yaml",
        "config.user.yaml",
        "config.toml",
        "manifest.yaml",
    ];
    let (mut scaffold, mut kept) = (vec![], vec![]);
    let mut es: Vec<_> = std::fs::read_dir(&b)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    es.sort_by_key(|e| e.file_name());
    for e in es {
        let name = e.file_name().to_string_lossy().to_string();
        let rel = format!("_bmad/{name}");
        let p = e.path();
        // Only what BMAD installed is scaffolding: `_config`, the files the
        // manifest lists, BMAD's own config files, and the module folders
        // when there is no manifest to check them against. Anything else
        // the person added is kept.
        let ok = if name == "custom" {
            custom_stock(&p)
        } else if name == "_config" {
            true
        } else if !p.is_dir() {
            manifest.contains(&name) || CONFIG.contains(&name.as_str())
        } else if manifest.is_empty() {
            MODULES.contains(&name.as_str())
        } else {
            let mut fs = vec![];
            files(&p, &b, &mut fs);
            fs.iter().all(|f| {
                manifest.contains(f) || f.rsplit('/').next().is_some_and(|n| CONFIG.contains(&n))
            })
        };
        if ok {
            scaffold.push(rel);
        } else {
            kept.push(rel);
        }
    }
    if kept.is_empty() {
        scaffold = vec!["_bmad".into()];
    }
    (scaffold, kept)
}

fn bmad(c: &mut Ctx) -> Vec<String> {
    let root = c.root.to_path_buf();
    let mut f = bmad_folders(&root);
    if !f.from_config {
        // The config is gone (cleanup removes it): read what was read before.
        let known = known_folders(&root);
        for (from, to) in [
            (known.planning, &mut f.planning),
            (known.implementation, &mut f.implementation),
            (known.output, &mut f.output),
        ] {
            for d in from {
                // `docs/` is read below either way.
                if d.is_dir() && d != root.join("docs") && !to.contains(&d) {
                    to.push(d);
                }
            }
        }
    }
    for d in f.output.iter().chain(&f.planning).chain(&f.implementation) {
        let r = c.rel(d);
        if !c.folders.contains(&r) {
            c.folders.push(r);
        }
    }
    if let Some((p, text)) = f
        .implementation
        .iter()
        .chain(&f.output)
        .chain(&f.planning)
        .map(|d| d.join("sprint-status.yaml"))
        .find_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t)))
    {
        c.tracker = dev_status(&text);
        c.tracker_file = c.rel(&p);
        let stories = c.tracker.keys().any(|k| story_key(k));
        if c.may_adopt && !c.statuses.custom && stories {
            let g = story_legend(&text);
            c.adopt_notes.extend(g.notes);
            c.left_out = g.left_out;
            match ktesio_model::validate_statuses(&g.list) {
                Ok(()) => {
                    c.statuses = ktesio_model::Statuses {
                        list: g.list.clone(),
                        custom: true,
                    };
                    c.adopted = g.list;
                }
                Err(e) => c.adopt_notes.push(format!(
                    "the legend's statuses would not load ({e}): not written, the built-in four stay"
                )),
            }
        } else if !c.statuses.custom && stories && !c.skip_adopt.is_empty() {
            let why = std::mem::take(&mut c.skip_adopt);
            c.adopt_notes.push(why);
        }
    }
    // v4 keeps docs/; v6 writes the configured output folders.
    let mut docs: Vec<PathBuf> = vec![root.join("docs")];
    for d in f.output.iter().chain(&f.planning).chain(&f.implementation) {
        if !docs.contains(d) {
            docs.push(d.clone());
        }
    }
    let lower = |p: &Path| {
        p.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let changes = |c: &mut Ctx, p: &Path| -> bool {
        let n = lower(p);
        if n.starts_with("sprint-change-proposal") {
            c.change(p, "change-proposal");
        } else if n.starts_with("course-correction") {
            c.change(p, "course-correction");
        } else if n.starts_with("deferred-work") {
            // Read last: an entry links the spec it came from.
            c.ledgers.push(p.to_path_buf());
        } else {
            return false;
        }
        true
    };
    for d in &docs {
        let stories = f.implementation.contains(d);
        for p in md_files(d) {
            let n = lower(&p);
            if changes(c, &p) {
            } else if n.starts_with("prd") || n.contains("product-brief") || n.starts_with("spec") {
                c.bmad_spec(&p);
            } else if n.starts_with("architecture") || n.contains("tech-spec") {
                c.decisions_by_section(&p, "Architecture", "bmad");
            } else if n.starts_with("epics") {
                c.epics_file(&p);
            } else if n.starts_with("story")
                || stories && n.chars().next().is_some_and(|ch| ch.is_ascii_digit())
            {
                c.story(&p);
            }
        }
        for (sub, what) in [
            ("prd", "prd"),
            ("architecture", "arch"),
            ("epics", "epic"),
            ("stories", "story"),
            ("adr", "adr"),
            ("decisions", "adr"),
        ] {
            for p in md_files(&d.join(sub)) {
                match what {
                    "arch" => c.decisions_by_section(&p, "Architecture", "bmad"),
                    "adr" => c.whole_decision(&p, "adr"),
                    "epic" => {
                        if c.epics_file(&p) == 0 {
                            c.unsee(&p);
                            c.spec_like(&p, "bmad");
                        }
                    }
                    "story" => c.story(&p),
                    _ => c.spec_like(&p, "bmad"),
                }
            }
        }
        // Course corrections and proposals kept in folders of their own
        // (`pivot/`, `change-proposals/`), not in archives.
        if d != &root.join("docs") {
            for sd in dirs(d) {
                let n = lower(&sd);
                if !n.starts_with("superseded") && !n.starts_with("archive") {
                    for p in md_files(&sd) {
                        changes(c, &p);
                    }
                }
            }
        }
    }
    // BMAD 6.12+ keeps each planning artifact in a folder of its own:
    // planning-artifacts/{architecture,prds,briefs}/<name>/<main file>. Only
    // the main file is read, not its reviews, addenda or memlog.
    for planning in &f.planning {
        for (sub, mains) in [
            (
                "architecture",
                &["architecture-spine.md", "architecture.md"][..],
            ),
            ("prds", &["prd.md"][..]),
            ("briefs", &["brief.md"][..]),
        ] {
            for d in dirs(&planning.join(sub)) {
                for p in md_files(&d) {
                    if !mains.contains(&lower(&p).as_str()) {
                        continue;
                    }
                    if sub == "architecture" {
                        c.decisions_by_section(&p, "Architecture", "bmad");
                    } else {
                        c.spec_like(&p, "bmad");
                    }
                }
            }
        }
    }
    c.epic_stories();
    for p in std::mem::take(&mut c.ledgers) {
        c.deferred(&p);
    }
    for p in adr_files(&root) {
        c.whole_decision(&p, "adr");
    }
    c.link_adrs();
    for p in std::fs::read_dir(root.join("_bmad/custom"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = lower(p);
            n.ends_with(".toml") && !n.ends_with(".user.toml")
        })
        .collect::<std::collections::BTreeSet<_>>()
    {
        c.custom(&p);
    }
    let (mut scaffold, kept) = bmad_scaffold(&root);
    c.kept = kept;
    scaffold.extend(
        [".bmad-core", "bmad", "web-bundles"]
            .iter()
            .filter(|p| root.join(p).is_dir())
            .map(|s| s.to_string()),
    );
    for d in AGENT_DIRS {
        for e in std::fs::read_dir(root.join(d))
            .into_iter()
            .flatten()
            .flatten()
        {
            let n = e.file_name().to_string_lossy().to_string();
            if n.to_ascii_lowercase().starts_with("bmad") {
                scaffold.push(format!("{d}/{n}"));
            }
        }
    }
    scaffold.sort();
    scaffold
}

/// Where hosts keep skills, commands, prompts and rules a framework installs.
const AGENT_DIRS: &[&str] = &[
    ".claude/commands",
    ".claude/skills",
    ".claude/agents",
    ".agents/skills",
    ".agents/commands",
    ".github/prompts",
    ".github/agents",
    ".github/chatmodes",
    ".codex/prompts",
    ".cursor/commands",
    ".cursor/rules",
    ".gemini/commands",
    ".windsurf/workflows",
    ".opencode/command",
    ".opencode/commands",
    ".qwen/commands",
    ".roo/commands",
    ".kilocode/workflows",
    ".augment/commands",
    ".amazonq/prompts",
];

/// Frameworks with documents here: every one found, so a repo with both
/// can be asked which is live.
pub fn detect(root: &Path) -> Vec<&'static str> {
    let mut v = Vec::new();
    if [".bmad-core", "_bmad", "_bmad-output", "bmad"]
        .iter()
        .any(|d| root.join(d).is_dir())
    {
        v.push("bmad");
    }
    if root.join(".specify").is_dir()
        || dirs(&root.join("specs"))
            .iter()
            .any(|d| d.join("spec.md").is_file())
    {
        v.push("speckit");
    }
    v
}

/// The error for a repo with more than one framework: each one's counts and
/// newest document, so the person can tell which is live.
pub fn ambiguous(root: &Path, found: &[&str]) -> String {
    let parts: Vec<String> = found
        .iter()
        .map(|f| {
            let mut c = Ctx::new(root);
            if *f == "bmad" {
                bmad(&mut c);
            } else {
                speckit(&mut c);
            }
            let mut n: BTreeMap<&str, usize> = BTreeMap::new();
            for it in &c.out {
                *n.entry(it.kind.as_str()).or_insert(0) += 1;
            }
            let counts: Vec<String> = n.iter().map(|(k, v)| format!("{v} {k}")).collect();
            let newest = if c.newest > 0 {
                format!(", newest {}", ktesio_model::date(c.newest))
            } else {
                String::new()
            };
            format!(
                "{} ({}{newest})",
                if *f == "bmad" { "BMAD" } else { "SpecKit" },
                if counts.is_empty() {
                    "no documents".to_string()
                } else {
                    counts.join(", ")
                }
            )
        })
        .collect();
    format!(
        "found {}; pass --from {} to pick the one in use",
        parts.join(" and "),
        found.join(" or --from ")
    )
}

/// Whether `text` names the path `p`: not as part of a longer name, and a
/// top-level folder (`_bmad`) only with a slash after it.
fn mentions(text: &str, p: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let top = !p.contains('/');
    text.match_indices(p).any(|(i, _)| {
        let after = text[i + p.len()..].chars().next();
        !text[..i].chars().next_back().is_some_and(word)
            && if top {
                after == Some('/')
            } else {
                !after.is_some_and(word)
            }
    })
}

/// Tracked files that still mention a path cleanup removes, by path: one
/// `git grep` for all of them, then an exact match per file. Files inside
/// the scaffolding, the imported document folders, `.ktesio/`, Ktesio
/// Build's own installed skills and the framework's rules block do not
/// count. None outside a git repo.
fn references(
    root: &Path,
    from: &str,
    scaffolding: &[String],
    docs: &[String],
) -> Result<Vec<Mention>> {
    if scaffolding.is_empty() || !ktesio_model::in_git(root) {
        return Ok(Vec::new());
    }
    let mut args: Vec<String> = ["grep", "-l", "-z", "-I", "-F"].map(String::from).to_vec();
    for p in scaffolding {
        args.push("-e".into());
        args.push(if p.contains('/') {
            p.clone()
        } else {
            format!("{p}/")
        });
    }
    args.extend(["--".into(), ".".into(), ":(exclude).ktesio".into()]);
    args.extend(
        scaffolding
            .iter()
            .chain(docs)
            .map(|p| format!(":(exclude){p}")),
    );
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(out) = ktesio_model::git_find(root, &args)? else {
        return Ok(Vec::new());
    };
    // (file, whether every line naming the path is a comment)
    let mut hits: Vec<Vec<(String, bool)>> = vec![Vec::new(); scaffolding.len()];
    for f in out.split('\0').filter(|f| !f.is_empty()) {
        // Ktesio Build's own skills and agents name the frameworks.
        if AGENT_DIRS
            .iter()
            .any(|d| f.strip_prefix(d).is_some_and(|r| r.starts_with("/ktb-")))
        {
            continue;
        }
        let Ok(mut text) = std::fs::read_to_string(root.join(f)) else {
            continue;
        };
        // The framework's own block goes with cleanup.
        if let Some(t) = RULE_FILES
            .contains(&f)
            .then(|| without_block(&text, from))
            .flatten()
        {
            text = t;
        }
        for (p, h) in scaffolding.iter().zip(&mut hits) {
            if mentions(&text, p) {
                let comment = text
                    .lines()
                    .filter(|l| mentions(l, p))
                    .all(|l| comment_line(f, l));
                h.push((f.to_string(), comment));
            }
        }
    }
    Ok(scaffolding
        .iter()
        .zip(hits)
        .filter(|(_, files)| !files.is_empty())
        .map(|(p, mut files)| {
            // Real uses first, then code and config before Markdown.
            files.sort_by_key(|(f, c)| (*c, f.ends_with(".md"), f.clone()));
            let more = files.len().saturating_sub(8);
            files.truncate(8);
            Mention {
                path: p.clone(),
                comments: files.iter().filter(|f| f.1).map(|f| f.0.clone()).collect(),
                files: files.into_iter().map(|f| f.0).collect(),
                more,
            }
        })
        .collect())
}

/// A comment line in `file`, by its kind: `#` in shell, Python, YAML,
/// TOML, ignore files and the like (not `#!` or `#include`), `//`, `/*`
/// and `*` in C-like code (not `//go:` or `/// <reference`), `--` in SQL
/// and Lua, `;` in INI, `<!--` in Markdown and HTML. Anything else, or a
/// file of another kind, is a real use.
fn comment_line(file: &str, line: &str) -> bool {
    let t = line.trim_start();
    let name = file.rsplit('/').next().unwrap_or(file).to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |x| x.1);
    let hash = [
        "sh",
        "bash",
        "zsh",
        "fish",
        "py",
        "rb",
        "pl",
        "r",
        "yml",
        "yaml",
        "toml",
        "cfg",
        "ini",
        "conf",
        "mk",
        "tf",
        "nix",
        "cmake",
        "ps1",
        "properties",
        "env",
    ]
    .contains(&ext)
        || name.ends_with("ignore")
        || name.starts_with(".env")
        || [
            "makefile",
            "dockerfile",
            ".gitattributes",
            ".editorconfig",
            "procfile",
        ]
        .contains(&name.as_str());
    let clike = [
        "rs", "c", "h", "cc", "cpp", "hpp", "js", "jsx", "ts", "tsx", "mjs", "cjs", "go", "java",
        "kt", "swift", "cs", "scala", "dart", "css", "scss", "less", "jsonc", "php", "groovy",
    ]
    .contains(&ext);
    let markup = ["md", "mdx", "markdown", "html", "htm", "xml", "svg", "vue"].contains(&ext);
    (hash && t.starts_with('#') && !t.starts_with("#!") && !t.starts_with("#include"))
        || (clike
            && (t.starts_with("/*")
                || t.starts_with('*') && !t.starts_with("*/")
                || t.starts_with("//")
                    && !t.starts_with("//go:")
                    && !t.replace(' ', "").starts_with("///<reference")))
        || (["sql", "lua", "hs"].contains(&ext) && t.starts_with("--"))
        || (ext == "ini" && t.starts_with(';'))
        || (markup && t.starts_with("<!--"))
}

/// `text` without the framework's own workflow blocks, each from its start
/// marker to its end marker (`<!-- bmad:context -->`, `<!-- SPECKIT START
/// -->`). `None` when it has no complete block. An end marker pairs with
/// the nearest start before it, so a marker quoted in prose, or a stray
/// end, never widens the cut.
fn without_block(text: &str, from: &str) -> Option<String> {
    let (a, b) = if from == "bmad" {
        ("<!-- bmad:context -->", "<!-- /bmad:context -->")
    } else {
        ("<!-- speckit start -->", "<!-- speckit end -->")
    };
    // ASCII lowercase keeps byte offsets.
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut pos = 0;
    let mut cut = false;
    while let Some(e) = lower[pos..].find(b).map(|i| pos + i + b.len()) {
        let Some(s) = lower[pos..e].rfind(a).map(|i| pos + i) else {
            out.push_str(&text[pos..e]);
            pos = e;
            continue;
        };
        cut = true;
        out.push_str(&text[pos..s]);
        // The rest of the marker's line goes too, and the blank lines after
        // it when one already ends what is kept.
        let rest = text[e..].trim_start_matches([' ', '\t']);
        let rest = rest
            .strip_prefix("\r\n")
            .or_else(|| rest.strip_prefix('\n'))
            .unwrap_or(rest);
        let rest = if out.is_empty() || out.ends_with("\n\n") {
            rest.trim_start_matches(['\r', '\n'])
        } else {
            rest
        };
        pos = text.len() - rest.len();
    }
    out.push_str(&text[pos..]);
    cut.then_some(out)
}

const RULE_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

/// The rule files holding the framework's block, and those whose block has
/// no end marker (left alone: where it stops is the person's call). With
/// `remove`, each complete block is cut out and the managed Ktesio Build
/// block rewritten, so it stops deferring without a second `ktb init`.
fn rules_block(root: &Path, from: &str, remove: bool) -> Result<(Vec<String>, Vec<String>)> {
    let start = if from == "bmad" {
        "<!-- bmad:context -->"
    } else {
        "<!-- speckit start -->"
    };
    let (mut found, mut open): (Vec<String>, Vec<String>) = Default::default();
    let mut seen = Vec::new();
    for f in RULE_FILES {
        let p = root.join(f);
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        // CLAUDE.md may be a link to AGENTS.md.
        let real = std::fs::canonicalize(&p).ok();
        if seen.contains(&real) {
            continue;
        }
        seen.push(real);
        let new = without_block(&text, from);
        if new
            .as_deref()
            .unwrap_or(&text)
            .to_ascii_lowercase()
            .contains(start)
        {
            open.push(f.to_string());
        }
        let Some(new) = new else {
            continue;
        };
        found.push(f.to_string());
        if remove {
            ktesio_model::write_in_repo(root, f, new.as_bytes())?;
        }
    }
    if remove && !found.is_empty() {
        let body = ktesio_hosts::rules_for(root);
        for f in RULE_FILES {
            // One that leaves the repo is left alone, as `ktb init` does.
            if ktesio_model::link_out(root, f).is_none()
                && matches!(ktesio_hosts::block_current(root, f, &body), Ok(Some(false)))
            {
                let p = root.join(f);
                let text = std::fs::read_to_string(&p)
                    .map_err(|e| Error::env(format!("{}: {e}", p.display())))?;
                let text = ktesio_hosts::with_block(&text, &body);
                ktesio_model::write_in_repo(root, f, text.as_bytes())?;
            }
        }
    }
    Ok((found, open))
}

/// Groups for `by_type`, most specific first.
const GROUPS: &[&str] = &[
    "history",
    "part",
    "epic",
    "story",
    "deferred",
    "change-proposal",
    "course-correction",
    "bmad-custom",
    "adr",
    "clarification",
    "constitution",
    "public-api",
];

/// `path@key~n` without the hash.
fn loc(source: &str) -> &str {
    source.rsplit_once('#').map_or(source, |x| x.0)
}

/// A body's `Source:` or `Full text:` line as its label, the document it
/// names (with any ` at <commit>`) and what follows (` (line N)`).
fn pointer(l: &str) -> Option<(&str, &str, &str)> {
    let label = ["Source: ", "Full text: "]
        .into_iter()
        .find(|p| l.starts_with(p))?;
    let rest = &l[label.len()..];
    let (path, tail) = rest
        .find(" (line ")
        .map_or((rest, ""), |i| rest.split_at(i));
    (!path.is_empty()).then_some((label, path, tail))
}

/// `path at <commit>` (12 hex digits, as [`pins`] gives) read as `path`,
/// with the commit.
fn pinned(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once(" at ") {
        Some((p, c)) if c.len() == 12 && c.bytes().all(|b| b.is_ascii_hexdigit()) => (p, Some(c)),
        _ => (path, None),
    }
}

/// The repo-relative document and section key, without the source hash.
fn source_parts(source: &str) -> (&str, &str) {
    let l = loc(source);
    l.split_once('@').unwrap_or((l, ""))
}

/// The document a `source` names: its path, without `@key` or `#hash`.
fn source_path(source: &str) -> &str {
    source_parts(source).0
}

/// Records can come from another OS. Normalize both separators and reject
/// roots, drive prefixes and escapes before joining a source to the repo.
fn relative_source(root: &Path, path: &str) -> Option<PathBuf> {
    if path.starts_with(['/', '\\']) {
        return None;
    }
    let mut rel = PathBuf::new();
    let mut depth = 0usize;
    let mut has_parent = false;
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => {
                depth = depth.checked_sub(1)?;
                has_parent = true;
            }
            _ if matches!(part.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic()) => {
                return None;
            }
            _ => depth += 1,
        }
        rel.push(part);
    }
    if !has_parent {
        return (depth > 0).then_some(rel);
    }

    // A link's `..` names the parent of its target. Check each step so a
    // path cannot leave the repo and re-enter it through a later component.
    let root = root.canonicalize().ok()?;
    let mut dir = root.clone();
    for part in rel.parent()?.components() {
        dir = dir.join(part).canonicalize().ok()?;
        if !dir.starts_with(&root) || !dir.is_dir() {
            return None;
        }
    }
    // Only the file itself may be missing for a move. A dangling link
    // or an unreadable directory is not evidence that the file moved.
    let file = dir.join(rel.file_name()?);
    let real = match file.symlink_metadata() {
        Ok(_) => file.canonicalize().ok()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => file,
        Err(_) => return None,
    };
    let path = real.strip_prefix(root).ok()?;
    (!path.as_os_str().is_empty()).then(|| path.to_path_buf())
}

/// `body` with each pointer line that names `path`, the record's own
/// document, followed by ` at <commit>` from `pins`. A line the
/// document's own text gave is left alone.
fn pin(body: &str, path: &str, pins: &BTreeMap<String, String>) -> String {
    let Some(c) = pins.get(path) else {
        return body.to_string();
    };
    map_pointers(body, |p| (p == path).then(|| format!("{p} at {c}")))
}

/// `body` with its pointer lines to `path`, its own document, not pinned:
/// a pin is no part of the text a record is compared by.
fn unpin(body: &str, path: &str) -> String {
    if path.is_empty() || !body.contains(" at ") {
        return body.to_string();
    }
    map_pointers(body, |p| match pinned(p) {
        (p, Some(_)) if p == path => Some(p.to_string()),
        _ => None,
    })
}

fn map_pointers(body: &str, f: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(body.len() + 32);
    for (n, l) in body.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        match pointer(l).and_then(|(label, path, tail)| Some((label, f(path)?, tail))) {
            Some((label, path, tail)) => {
                out.push_str(label);
                out.push_str(&path);
                out.push_str(tail);
            }
            None => out.push_str(l),
        }
    }
    out
}

/// Each `--source-ref` as the commit it names.
fn source_refs(root: &Path, refs: &[String]) -> Result<Vec<String>> {
    refs.iter()
        .map(|r| {
            if r.starts_with('-') {
                return Err(Error::usage(format!("--source-ref {r}: not a commit")));
            }
            ktesio_model::git_find(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{r}^{{commit}}"),
                ],
            )?
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::usage(format!("--source-ref {r}: no such commit here")))
        })
        .collect()
}

/// The commit, as 12 hex digits, that pins each document of `paths` (in
/// the repo): the first of `commits`, then `HEAD`, whose file holds the
/// text the import read. A document none holds, and any outside git, has
/// none.
fn pins(
    root: &Path,
    paths: &std::collections::BTreeSet<String>,
    commits: &[String],
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if paths.is_empty() {
        return out;
    }
    let mut commits = commits.to_vec();
    if let Ok(h) = ktesio_model::git(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]) {
        commits.push(h.trim().to_string());
    }
    let files: Vec<&str> = paths.iter().map(String::as_str).collect();
    // The blob each file would be, one path a line on stdin: no limit on
    // how many.
    let blobs = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["hash-object", "--stdin-paths"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()
        .and_then(|mut c| {
            let mut stdin = c.stdin.take()?;
            let list: String = files.iter().map(|f| format!("{f}\n")).collect();
            // Read while writing: a long list fills the pipe both ways.
            let writer = std::thread::spawn(move || {
                use std::io::Write;
                let _ = stdin.write_all(list.as_bytes());
            });
            let o = c.wait_with_output().ok()?;
            let _ = writer.join();
            o.status
                .success()
                .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
        });
    let Some(blobs) = blobs else {
        return out;
    };
    let read: BTreeMap<&str, &str> = files.iter().copied().zip(blobs.lines()).collect();
    for c in commits.iter().filter(|c| c.len() >= 12) {
        // The whole tree under this folder, read once per commit.
        let Ok(tree) = ktesio_model::git(root, &["ls-tree", "-r", "-z", c.as_str()]) else {
            continue;
        };
        for e in tree.split('\0') {
            // `<mode> <type> <blob>\t<path>`
            let Some((meta, path)) = e.split_once('\t') else {
                continue;
            };
            if meta
                .split(' ')
                .nth(2)
                .is_some_and(|b| read.get(path) == Some(&b))
            {
                out.entry(path.to_string())
                    .or_insert_with(|| c[..12].to_string());
            }
        }
    }
    out
}

/// Whether `it` would be written as the live record `r` already reads:
/// kind, title and body (a title too long to fit cut by `fit_title`, as
/// import writes it, since `record` refuses one), tags and links (its
/// parts' ids, from `id_of`; any other link differs),
/// with nothing more to supersede. The `paths` and `ref` a new record takes
/// from `r` are the same by construction; only the hash in `source` and the
/// `(line N)` the body names may differ, and those alone say nothing new. A
/// link of `r` to an older version of a record reads as one to its live
/// head (`heads`).
fn same_record(
    it: &Item,
    r: &Record,
    heads: &Heads,
    id_of: impl Fn(&str) -> Option<String>,
) -> bool {
    use std::collections::BTreeSet;
    let (title, rest) = ktesio_model::fit_title(&it.title);
    let body = if rest.is_empty() {
        it.body.trim().to_string()
    } else {
        format!("{rest}\n\n{}", it.body.trim())
    };
    // A `(line N)` that moved says nothing new either: the document shifted.
    if r.meta.kind != it.kind
        || section_moved(&r.meta.source, &it.source)
        || r.meta.title != title
        || unlined(&r.body) != unlined(&body)
        || !it.revives.is_empty()
        || !it.retires.is_empty()
        || !it.replaces.is_empty()
        || r.meta.tags.iter().collect::<BTreeSet<_>>() != it.tags.iter().collect()
    {
        return false;
    }
    let mut links = BTreeSet::new();
    for (rel, ls) in [("depends_on", &it.parts), ("touches", &it.touches)] {
        for l in ls {
            let Some(id) = id_of(l) else {
                return false;
            };
            links.insert(format!("{rel}:{id}"));
        }
    }
    links == live_links(r, heads)
}

/// The `status-*` tags of `tags`, sorted and space-separated.
fn status_of(tags: &[String]) -> String {
    let mut s: Vec<&str> = tags
        .iter()
        .filter(|t| t.starts_with("status-"))
        .map(String::as_str)
        .collect();
    s.sort();
    s.join(" ")
}

/// Whether two sources name one place in one document, wherever its file
/// was: the same file name and key.
fn same_document(a: &str, b: &str) -> bool {
    let (a, b) = (loc(a), loc(b));
    let part = |l: &str| {
        let (path, key) = l.split_once('@').unwrap_or((l, ""));
        let name = path.rsplit('/').next().unwrap_or(path);
        (name.to_string(), key.to_string())
    };
    a == b || part(a) == part(b)
}

/// Whether a person or a ktb move set the state of `r`, an imported record:
/// it is tagged [`BY_HAND`] or [`MOVED_BY_KTB`], or it supersedes a record at
/// the same `source`, hash and all, with another status (`record --state`
/// before the tag; the import never writes a record at the source it
/// supersedes). Then the status tags its document gave before that (empty:
/// none): those of the newest record up its line, in that document, that
/// neither mark covers, which the import wrote from the document; `None`
/// when the line ends at a tagged record, so nobody knows.
fn by_hand(r: &Record, by_id: &BTreeMap<&str, &Record>) -> Option<Option<String>> {
    let mut cur = r;
    let mut hand = false;
    for _ in 0..64 {
        let tagged = cur
            .meta
            .tags
            .iter()
            .any(|t| t == BY_HAND || t == MOVED_BY_KTB);
        let prior = cur
            .meta
            .supersedes
            .iter()
            .filter_map(|id| by_id.get(id.as_str()))
            .find(|p| {
                p.meta.kind == cur.meta.kind
                    && !p.meta.source.is_empty()
                    && same_document(&p.meta.source, &cur.meta.source)
            });
        match prior {
            Some(p) if tagged || p.meta.source == cur.meta.source => {
                hand |= tagged || status_of(&p.meta.tags) != status_of(&cur.meta.tags);
                cur = p;
            }
            None if tagged => return Some(None),
            _ => break,
        }
    }
    hand.then(|| Some(status_of(&cur.meta.tags)))
}

/// A state a person set on an imported intent stays while its document
/// still gives the state it gave before ([`by_hand`]): a rewrite keeps it
/// (status tags, status lines and [`BY_HAND`]) and carries the rest. A new
/// word in the document wins. Returns, for each kept state the document
/// does not give, the item, that state, the record's status tags and the
/// document's. A story's file that takes over its epics section's record
/// takes the file's word; a document that only moved keeps the state.
fn keep_by_hand(
    items: &mut [Item],
    by_id: &BTreeMap<&str, &Record>,
    gone: &std::collections::BTreeSet<&str>,
) -> Vec<(usize, String, String, String, &'static str)> {
    let mut kept = Vec::new();
    for (n, it) in items.iter_mut().enumerate() {
        let id = match it.state {
            "same" => &it.id,
            "changed" => &it.old,
            _ => continue,
        };
        // At the item's place, the place an older import keyed it by, or the
        // one the document had before it moved.
        let Some(r) = by_id.get(id.as_str()).filter(|r| {
            r.meta.kind == Kind::Intent
                && !gone.contains(r.meta.id.as_str())
                && !r.meta.source.is_empty()
                && (loc(&r.meta.source) == it.legacy || same_document(&r.meta.source, &it.source))
        }) else {
            continue;
        };
        let (hand, now) = (status_of(&r.meta.tags), status_of(&it.tags));
        if hand.is_empty() || hand == now {
            continue;
        }
        match by_hand(r, by_id) {
            Some(Some(then)) if then == now => {}
            Some(None) => {}
            _ => continue,
        }
        // A move ktb wrote keeps its own marks; any other state is by hand.
        // Its state is the status its `Moved:` line moved to.
        let move_line = ktesio_model::moved_of(r)
            .and_then(|_| r.body.lines().rev().find(|l| !l.trim().is_empty()))
            .and_then(ktesio_model::moved_line)
            .map(|(from, to, event, at)| {
                let at = if at.is_empty() {
                    String::new()
                } else {
                    format!(" ({at})")
                };
                (
                    to.to_string(),
                    format!("Moved: {from} -> {to} on {event}{at}"),
                )
            });
        let moved = move_line.is_some();
        let state = match &move_line {
            Some((to, _)) => to.clone(),
            None => hand
                .split(' ')
                .next()
                .unwrap_or("")
                .trim_start_matches("status-")
                .to_string(),
        };
        if it.state == "changed" {
            let mark = if moved { MOVED_BY_KTB } else { BY_HAND };
            it.tags
                .retain(|t| !t.starts_with("status-") && t != BY_HAND && t != MOVED_BY_KTB);
            it.tags
                .extend(hand.split(' ').map(str::to_string).chain([mark.into()]));
            it.body = ktesio_model::set_status(&it.body, &state).0;
            if let Some((_, line)) = move_line {
                if !it.body.ends_with('\n') {
                    it.body.push('\n');
                }
                it.body.push_str(&line);
                it.body.push('\n');
            }
        }
        // A document that gives no state does not disagree.
        if !now.is_empty() {
            kept.push((n, state, hand, now, if moved { "ktb" } else { "hand" }));
        }
    }
    kept
}

/// Superseded id -> its live head ([`ktesio_model::heads`]).
type Heads = std::collections::HashMap<String, String>;

/// `r`'s links, each to a superseded record read as one to its live head:
/// a link written before a part was restated still names that part.
fn live_links(r: &Record, heads: &Heads) -> std::collections::BTreeSet<String> {
    r.meta.links.iter().map(|l| live_link(l, heads)).collect()
}

/// `rel:id` with `id` read as its live head.
fn live_link(l: &str, heads: &Heads) -> String {
    ktesio_model::follow(l, heads)
}

/// A `source` without the digest of its story's epics-file section, and
/// that digest (`path#hash.digest`).
fn section_digest(source: &str) -> (&str, Option<&str>) {
    match source.rsplit_once('#').and_then(|(_, h)| h.split_once('.')) {
        Some((_, d)) => (&source[..source.len() - d.len() - 1], Some(d)),
        None => (source, None),
    }
}

/// A story section's digest (its heading and trimmed lines), and those lines.
fn section_hash(st: &StorySec) -> (String, Vec<String>) {
    let lines: Vec<String> = st
        .lines
        .iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let d = xxh3_64(format!("{}\n{}", st.head, lines.join("\n")).as_bytes());
    (format!("{:08x}", d as u32), lines)
}

/// Whether two section digests say the same: equal, or an epic's alike
/// but for the `h` part (its hand-matched stories') one of them lacks.
fn digests_agree(a: &str, b: &str) -> bool {
    let split = |d: &str| match d.split_once('h') {
        Some((f, h)) => (f.to_string(), Some(h.to_string())),
        None => (d.to_string(), None),
    };
    let ((af, ah), (bf, bh)) = (split(a), split(b));
    af == bf && (ah.is_none() || bh.is_none() || ah == bh)
}

/// Whether a record's `source` is the item's: the same, or alike but for
/// a section digest one of them lacks (a record written before digests,
/// a story no epics file writes any more), or part of one ([`digests_agree`]).
fn same_source(record: &str, item: &str) -> bool {
    let ((r, rd), (i, id)) = (section_digest(record), section_digest(item));
    record == item
        || (r == i
            && match (rd, id) {
                (Some(a), Some(b)) => digests_agree(a, b),
                _ => true,
            })
}

/// Whether both name a section digest and they differ: the story's
/// epics-file text changed.
fn section_moved(record: &str, item: &str) -> bool {
    matches!(
        (section_digest(record).1, section_digest(item).1),
        (Some(a), Some(b)) if !digests_agree(a, b)
    )
}

/// The body a record of `it` gets: a title too long to fit opens it.
fn written_body(it: &Item) -> String {
    let (_, rest) = ktesio_model::fit_title(&it.title);
    if rest.is_empty() {
        it.body.trim().to_string()
    } else {
        format!("{rest}\n\n{}", it.body.trim())
    }
}

/// `b` trimmed, each line without a closing ` (line N)`.
fn unlined(b: &str) -> String {
    b.trim().lines().map(unline).collect::<Vec<_>>().join("\n")
}

/// `l` without a closing ` (line N)`.
fn unline(l: &str) -> &str {
    let l = l.trim_end();
    match l.rsplit_once(" (line ") {
        Some((head, tail))
            if tail
                .strip_suffix(')')
                .is_some_and(|d| d.parse::<u32>().is_ok()) =>
        {
            head
        }
        _ => l,
    }
}

/// A check line's text without its `acN:` and `(line N)`, or `None` for
/// any other line.
fn check_text(l: &str) -> Option<&str> {
    let l = l.trim();
    let rest = l.strip_prefix("ac")?;
    let (n, t) = rest.split_once(':')?;
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(unline(t.trim()))
}

/// Fill each `changed` item's [`Changes`] against the record it
/// supersedes, before anything is written, so a dry run and the import
/// report the same. Links resolve as the write resolves them.
fn describe_changes(
    items: &mut [Item],
    records: &[Record],
    by_loc: &BTreeMap<&str, &Record>,
    heads: &Heads,
) {
    use std::collections::BTreeSet;
    let by_id: BTreeMap<&str, &Record> = records.iter().map(|r| (r.meta.id.as_str(), r)).collect();
    // An item's id as the old record's links name it: kept, or the record
    // it rewrites; `None` for one not written yet.
    let now: BTreeMap<String, Option<String>> = items
        .iter()
        .map(|i| {
            let id = if i.state == "same" {
                head_of(&i.id, heads)
            } else {
                i.old.clone()
            };
            (loc(&i.source).to_string(), (!id.is_empty()).then_some(id))
        })
        .collect();
    let rewritten: BTreeSet<String> = items
        .iter()
        .filter(|i| i.state == "changed")
        .map(|i| i.old.clone())
        .collect();
    // As the write links: a part of this import, else a live record; a
    // part that is neither is left out (`--only`). A part rewritten over a
    // record that is not its live one (a dropped one) is named by place.
    let link = |l: &String| -> Option<String> {
        if let Some(id) = l.strip_prefix("id:") {
            return Some(id.to_string());
        }
        match now.get(l.as_str()) {
            Some(Some(id))
                if !rewritten.contains(id)
                    || by_loc.get(l.as_str()).is_some_and(|r| r.meta.id == *id) =>
            {
                Some(id.clone())
            }
            Some(_) => Some(l.clone()),
            None => by_loc.get(l.as_str()).map(|r| head_of(&r.meta.id, heads)),
        }
    };
    // Each part's body by place, for a document whose checks move into or
    // out of parts (an epic's stories are links, not parts).
    let bodies: BTreeMap<String, String> = items
        .iter()
        .filter(|i| i.tags.iter().any(|t| t == "part"))
        .map(|i| (loc(&i.source).to_string(), written_body(i)))
        .collect();
    for it in items.iter_mut().filter(|i| i.state == "changed") {
        let Some(r) = by_id.get(it.old.as_str()) else {
            continue;
        };
        let mut c = Changes::default();
        let new: BTreeSet<String> = it
            .parts
            .iter()
            .filter_map(link)
            .map(|l| format!("depends_on:{l}"))
            .chain(
                it.touches
                    .iter()
                    .filter_map(link)
                    .map(|l| format!("touches:{l}")),
            )
            // A rewrite of an intent written by hand keeps its links.
            .chain(
                r.meta
                    .source
                    .is_empty()
                    .then(|| live_links(r, heads))
                    .into_iter()
                    .flatten(),
            )
            .collect();
        let old: BTreeSet<String> = live_links(r, heads);
        let short = |l: &String| l.strip_prefix("depends_on:").unwrap_or(l).to_string();
        c.links_added = new.difference(&old).map(short).collect();
        // A removed link is named as the record wrote it.
        c.links_removed = r
            .meta
            .links
            .iter()
            .filter(|l| !new.contains(&live_link(l, heads)))
            .map(short)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        c.relinked = new
            .intersection(&old)
            .filter(|l| rewritten.contains(l.split_once(':').map_or(l.as_str(), |x| x.1)))
            .map(short)
            .collect();
        c.revives = it.revives.clone();
        c.retires = it.retires.clone();
        if section_moved(&r.meta.source, &it.source) {
            c.section = it.section.clone();
        }
        c.text_dropped = std::mem::take(&mut it.unheld);
        if loc(&r.meta.source) != loc(&it.source) {
            c.moved = loc(&r.meta.source).to_string();
        }
        let body = written_body(it);
        let checks = |b: &str| -> BTreeSet<String> {
            b.lines()
                .filter_map(check_text)
                .map(str::to_string)
                .collect()
        };
        let (mut nc, mut oc) = (checks(&body), checks(&r.body));
        // A head whose checks moved into or out of parts compares the whole
        // document's: its parts' checks join its own, on either side.
        if !nc.is_empty() || !oc.is_empty() {
            for l in &it.parts {
                nc.extend(bodies.get(l).map(|b| checks(b)).unwrap_or_default());
            }
            for l in &r.meta.links {
                let l = live_link(l, heads);
                if let Some(p) = l
                    .strip_prefix("depends_on:")
                    .and_then(|id| by_id.get(id))
                    .filter(|p| p.meta.tags.iter().any(|t| t == "part"))
                {
                    oc.extend(checks(&p.body));
                }
            }
        }
        c.checks_added = nc.difference(&oc).map(|t| clip(t, 100)).collect();
        c.checks_removed = oc.difference(&nc).map(|t| clip(t, 100)).collect();
        let text = |b: &str| -> String {
            b.lines()
                .filter(|l| check_text(l).is_none())
                .map(unline)
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string()
        };
        c.body = text(&body) != text(&r.body);
        c.title = ktesio_model::fit_title(&it.title).0 != r.meta.title;
        let nt: BTreeSet<&String> = it.tags.iter().collect();
        let ot: BTreeSet<&String> = r.meta.tags.iter().collect();
        c.tags_added = nt.difference(&ot).map(|t| t.to_string()).collect();
        c.tags_removed = ot.difference(&nt).map(|t| t.to_string()).collect();
        // A difference the lists can't show (check order, a repeated
        // check) is the text's; else only check or line numbers moved.
        if !c.body && nc == oc && body.trim() != r.body.trim() {
            let unlined = |b: &str| b.lines().map(unline).collect::<Vec<_>>().join("\n");
            let unnumbered = |b: &str| {
                b.lines()
                    .map(|l| check_text(l).unwrap_or_else(|| unline(l)))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            if unlined(&body).trim() == unlined(&r.body).trim() {
                c.lines = true;
            } else if unnumbered(&body).trim() == unnumbered(&r.body).trim() {
                c.numbers = true;
            } else {
                c.body = true;
            }
        }
        for (k, v) in [
            ("links_added", &mut c.links_added),
            ("links_removed", &mut c.links_removed),
            ("relinked", &mut c.relinked),
            ("revives", &mut c.revives),
            ("retires", &mut c.retires),
            ("checks_added", &mut c.checks_added),
            ("checks_removed", &mut c.checks_removed),
            ("tags_added", &mut c.tags_added),
            ("tags_removed", &mut c.tags_removed),
        ] {
            if v.len() > CHANGES_MAX {
                c.more.insert(k, v.len() - CHANGES_MAX);
                v.truncate(CHANGES_MAX);
            }
        }
        it.changes = Some(c);
    }
}

/// Live records with a `source`, by the place it names. Two branches that
/// each import a document leave two records there: the one of the kind
/// this import reads there, whose `source` is what it reads, else one whose
/// state was set by hand, else the newest (created, then id, the record
/// [`ktesio_model::heads`] follows), stands for the place; the other
/// imported ones are listed by place, for the record written there next to
/// supersede.
type Places<'a> = (
    BTreeMap<&'a str, &'a Record>,
    BTreeMap<&'a str, Vec<&'a Record>>,
);

fn places<'a>(live: &[&'a Record], items: &[Item]) -> Places<'a> {
    let mut read: BTreeMap<&str, (&str, Kind)> = BTreeMap::new();
    for i in items {
        read.entry(loc(&i.source)).or_insert((&i.source, i.kind));
    }
    let mut all: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
    for r in live {
        all.entry(loc(&r.meta.source)).or_default().push(*r);
    }
    let (mut by_loc, mut forks) = (BTreeMap::new(), BTreeMap::new());
    for (l, v) in all {
        let rank = |r: &&Record| {
            let it = read.get(l);
            (
                it.is_some_and(|(_, k)| *k == r.meta.kind),
                it.is_some_and(|(s, _)| same_source(&r.meta.source, s)),
                r.meta.tags.iter().any(|t| t == BY_HAND),
                r.meta.created.clone(),
                r.meta.id.clone(),
            )
        };
        let pick = v.iter().max_by_key(|r| rank(r)).copied();
        let Some(pick) = pick else {
            continue;
        };
        by_loc.insert(l, pick);
        let imported = |r: &Record| r.meta.source.contains('#');
        let others: Vec<&Record> = v
            .into_iter()
            .filter(|r| r.meta.id != pick.meta.id && imported(r))
            .collect();
        if imported(pick) && !others.is_empty() {
            forks.insert(l, others);
        }
    }
    (by_loc, forks)
}

/// The ids of the records at place `l` other than `r`, of kind `kind`
/// ([`places`]).
fn forked(forks: &BTreeMap<&str, Vec<&Record>>, l: &str, r: &Record, kind: Kind) -> Vec<String> {
    forks
        .get(l)
        .into_iter()
        .flatten()
        .filter(|f| f.meta.id != r.meta.id && f.meta.kind == kind)
        .map(|f| f.meta.id.clone())
        .collect()
}

/// `id`, or the live record it now stands for.
fn head_of(id: &str, heads: &Heads) -> String {
    heads.get(id).cloned().unwrap_or_else(|| id.to_string())
}

/// The order to write `items` in: each after the items at the places it
/// depends on, touches or replaces, so every link names a record already
/// written; else (a loop) as listed.
fn write_order(items: &[Item]) -> Vec<usize> {
    let at: BTreeMap<&str, usize> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.state != "same")
        .map(|(n, i)| (loc(&i.source), n))
        .collect();
    let needs = |n: usize| -> Vec<usize> {
        let i = &items[n];
        i.parts
            .iter()
            .chain(&i.touches)
            .chain(&i.replaces)
            .filter_map(|l| at.get(l.as_str()).copied())
            .filter(|&m| m != n)
            .collect()
    };
    let mut done = vec![false; items.len()];
    let mut out = Vec::with_capacity(items.len());
    loop {
        let before = out.len();
        for n in 0..items.len() {
            if !done[n] && needs(n).iter().all(|&m| done[m]) {
                done[n] = true;
                out.push(n);
            }
        }
        if out.len() == items.len() {
            return out;
        }
        if out.len() == before {
            out.extend((0..items.len()).filter(|&n| !done[n]));
            return out;
        }
    }
}

/// The links a write would leave out, as `place rel:place`: a part or a
/// touched document that is neither imported now nor held by a live
/// record. A dry run lists what the write does.
fn unlinked(items: &[Item], by_loc: &BTreeMap<&str, &Record>) -> Vec<String> {
    let now: std::collections::BTreeSet<&str> = items.iter().map(|i| loc(&i.source)).collect();
    let mut out = Vec::new();
    for it in items.iter().filter(|i| i.state != "same") {
        for (rel, ls) in [("depends_on", &it.parts), ("touches", &it.touches)] {
            for l in ls {
                if !l.starts_with("id:")
                    && !now.contains(l.as_str())
                    && !by_loc.contains_key(l.as_str())
                {
                    out.push(format!("{} {rel}:{l}", loc(&it.source)));
                }
            }
        }
    }
    out
}

/// Turn each `changed` item whose rewrite would differ from its live
/// record only in the hash ([`same_record`]) into `same`, again until none
/// turns, as an epic reads its stories' ids: a link to a story that is
/// itself rewritten is a difference.
fn keep_same(items: &mut [Item], by_loc: &BTreeMap<&str, &Record>, heads: &Heads) {
    loop {
        let same: BTreeMap<&str, &str> = items
            .iter()
            .filter(|i| i.state == "same")
            .map(|i| (loc(&i.source), i.id.as_str()))
            .collect();
        let now: std::collections::BTreeSet<&str> = items.iter().map(|i| loc(&i.source)).collect();
        let id_of = |l: &str| -> Option<String> {
            if let Some(id) = l.strip_prefix("id:") {
                return Some(id.to_string());
            }
            if let Some(id) = same.get(l) {
                return Some(head_of(id, heads));
            }
            // A record this import leaves alone (`--only`).
            (!now.contains(l))
                .then(|| by_loc.get(l).map(|r| r.meta.id.clone()))
                .flatten()
        };
        let turns: Vec<usize> = (0..items.len())
            .filter(|&n| {
                let it = &items[n];
                it.state == "changed"
                    && by_loc
                        .get(loc(&it.source))
                        .is_some_and(|r| r.meta.id == it.old && same_record(it, r, heads, id_of))
            })
            .collect();
        if turns.is_empty() {
            return;
        }
        for n in turns {
            let it = &mut items[n];
            it.state = "same";
            it.id = std::mem::take(&mut it.old);
        }
    }
}

/// What [`compare`] found, for the import to write from.
struct Compared<'a> {
    /// Live records with a `source`, and the one that stands for each place.
    live: Vec<&'a Record>,
    by_loc: BTreeMap<&'a str, &'a Record>,
    by_id: BTreeMap<&'a str, &'a Record>,
    /// Superseded ids.
    gone: std::collections::BTreeSet<&'a str>,
    /// Records an item keeps or rewrites.
    taken: std::collections::BTreeSet<String>,
    heads: Heads,
    /// States kept as set by hand ([`keep_by_hand`]).
    kept: Vec<(usize, String, String, String, &'static str)>,
}

/// Compare the `items` read from the documents with `records`: each item's
/// `state`, the record it keeps (`id`) or rewrites (`old`), and what else
/// its rewrite supersedes. The one rule of what is the same, what is carried
/// and what is settled: [`import_with`] writes what it says and [`drift`]
/// reports from it, so the two can't differ.
fn compare<'a>(root: &Path, records: &'a [Record], items: &mut Vec<Item>) -> Compared<'a> {
    let gone: std::collections::BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let live: Vec<&Record> = records
        .iter()
        .filter(|r| !r.meta.source.is_empty() && !gone.contains(r.meta.id.as_str()))
        .collect();
    let (by_loc, forks) = places(&live, items);
    // Only the importer's own history records (they have a `source`) say
    // "dropped": one written by hand settles what it supersedes.
    let dropped_ids: std::collections::BTreeSet<&str> = records
        .iter()
        .filter(|r| !r.meta.source.is_empty() && r.meta.tags.iter().any(|t| t == "history"))
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    // What a history record superseded, or any record written by hand.
    let retired_ids: std::collections::BTreeSet<&str> = records
        .iter()
        .filter(|r| r.meta.source.is_empty() || r.meta.tags.iter().any(|t| t == "history"))
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    // A document whose records were all superseded by another document (an
    // ADR replaced by a later one) stays settled: it is never revived. A
    // part its own document's rewrite retired is not: a later split that
    // needs that section again writes a new part.
    let settled: BTreeMap<&str, &Record> = records
        .iter()
        .filter(|r| !r.meta.source.is_empty() && !by_loc.contains_key(loc(&r.meta.source)))
        .filter(|r| {
            !r.meta.tags.iter().any(|t| t == "part") || retired_ids.contains(r.meta.id.as_str())
        })
        .map(|r| (loc(&r.meta.source), r))
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    items.retain(|i| seen.insert(i.source.clone()));
    // Unless it was only dropped (a history record superseded it) and the
    // document is live again: then it is imported anew.
    let was_dropped: BTreeMap<&str, &Record> = records
        .iter()
        .filter(|r| dropped_ids.contains(r.meta.id.as_str()))
        .map(|r| (loc(&r.meta.source), r))
        .collect();
    // With the location an older import keyed each one by (`legacy`).
    let mut dropped_now: std::collections::BTreeSet<String> = items
        .iter()
        .filter(|i| i.tags.iter().any(|t| t == "history"))
        .flat_map(|i| i.replaces.iter().cloned())
        .collect();
    for it in items.iter().filter(|i| !i.legacy.is_empty()) {
        if dropped_now.contains(loc(&it.source)) {
            dropped_now.insert(it.legacy.clone());
        }
    }
    let mut taken = std::collections::BTreeSet::new();
    for it in items.iter_mut() {
        let at = |l: &str| settled.contains_key(l) || by_loc.contains_key(l);
        let l = if at(loc(&it.source)) || it.legacy.is_empty() {
            loc(&it.source).to_string()
        } else {
            it.legacy.clone()
        };
        let l = l.as_str();
        if let Some(r) = by_loc.get(l) {
            taken.insert(r.meta.id.clone());
            if same_source(&r.meta.source, &it.source) {
                it.state = "same";
                it.id = r.meta.id.clone();
            } else {
                it.state = "changed";
                it.old = r.meta.id.clone();
            }
            // The other records at its place (two branches each imported
            // it): its rewrite supersedes them too.
            for f in forked(&forks, l, r, it.kind) {
                if taken.insert(f.clone()) {
                    it.retires.push(f);
                }
            }
            if it.state == "same" && !it.retires.is_empty() {
                it.state = "changed";
                it.old = std::mem::take(&mut it.id);
            }
        } else if let Some(r) = settled.get(l) {
            if let Some(d) = was_dropped.get(l).filter(|_| !dropped_now.contains(l)) {
                it.state = "changed";
                it.old = d.meta.id.clone();
            } else if it.replaces.iter().any(|l| by_loc.contains_key(l.as_str())) {
                // Dropped again after a revival: its history record ended
                // with that revival, so a new one is written.
                it.state = "changed";
                it.old = r.meta.id.clone();
            } else {
                it.state = "same";
                it.id = r.meta.id.clone();
            }
        }
    }
    // A deferred entry marked given up whose live record is closed already
    // gets no dropped copy: a done record keeps no history record over it
    // either, a dropped one gets only that.
    let mut done = None;
    let mut closed_locs = std::collections::BTreeSet::new();
    // Not over other records at its place: its rewrite retires them.
    for it in items
        .iter_mut()
        .filter(|i| i.state == "changed" && i.retires.is_empty())
    {
        let Some(r) = by_loc
            .get(loc(&it.source))
            .or_else(|| by_loc.get(it.legacy.as_str()))
        else {
            continue;
        };
        let Some(how) = closed_already(it, r, &mut done, root, records) else {
            continue;
        };
        it.state = "same";
        it.id = r.meta.id.clone();
        it.old.clear();
        if how == "done" {
            closed_locs.insert(loc(&it.source).to_string());
        }
    }
    items.retain(|i| {
        i.state == "same"
            || !i.tags.iter().any(|t| t == "history")
            || i.replaces.is_empty()
            || !i.replaces.iter().all(|l| closed_locs.contains(l))
    });
    // A story that has a file now takes over the record its section had.
    // Its parts go with it; a section that was dropped is revived by the
    // file, so its history record ends too (the revive loop below).
    let by_id: BTreeMap<&str, &Record> = records.iter().map(|r| (r.meta.id.as_str(), r)).collect();
    let heads = ktesio_model::heads(records);
    // The text of each part this import writes, by place: a story file's
    // record holds its parts' text too.
    let part_text: BTreeMap<String, String> = items
        .iter()
        .filter(|i| i.tags.iter().any(|t| t == "part"))
        .map(|i| (loc(&i.source).to_string(), i.body.clone()))
        .collect();
    for it in items.iter_mut().filter(|i| i.state == "new") {
        // A location, or `id:` an intent written by hand the story had.
        let live = it
            .was
            .iter()
            .filter_map(|l| match l.strip_prefix("id:") {
                Some(id) if !gone.contains(id) => by_id.get(id),
                Some(_) => None,
                None => by_loc.get(l.as_str()),
            })
            .find(|r| !taken.contains(&r.meta.id));
        let r = live.or_else(|| it.was.iter().find_map(|l| was_dropped.get(l.as_str())));
        let Some(r) = r else {
            continue;
        };
        taken.insert(r.meta.id.clone());
        it.state = "changed";
        it.old = r.meta.id.clone();
        // Its epics-file section's lines that its own record (and its
        // parts) will not hold, whatever wrote the record it takes over:
        // only that record's checks count, as `describe_changes` lists
        // them as kept or removed (its parts' too, when either side has
        // checks). Prose that record held goes with it. A label such as
        // `**Acceptance Criteria:**` says nothing.
        let mine: Vec<&str> = std::iter::once(it.body.as_str())
            .chain(
                it.parts
                    .iter()
                    .filter_map(|l| part_text.get(l).map(String::as_str)),
            )
            .collect();
        let mut checks: Vec<&str> = r.body.lines().filter_map(check_text).collect();
        if !checks.is_empty() || it.body.lines().any(|l| check_text(l).is_some()) {
            for l in &r.meta.links {
                let l = live_link(l, &heads);
                if let Some(p) = l
                    .strip_prefix("depends_on:")
                    .and_then(|id| by_id.get(id))
                    .filter(|p| p.meta.tags.iter().any(|t| t == "part"))
                {
                    checks.extend(p.body.lines().filter_map(check_text));
                }
            }
        }
        let held = loose(&format!("{}\n{}", mine.join("\n"), checks.join("\n")));
        it.unheld = it
            .section_lines
            .iter()
            .filter(|l| {
                let t = loose(l.trim_start_matches(['>', '-', '*', '#', ' ']));
                let label = t.ends_with(':') && t.split(' ').count() <= 3;
                t.len() >= 12 && !label && !held.contains(&t)
            })
            .map(|l| clip(l, 100))
            .collect();
        for id in r
            .meta
            .links
            .iter()
            .filter_map(|l| l.strip_prefix("depends_on:"))
        {
            if by_id
                .get(id)
                .is_some_and(|p| p.meta.tags.iter().any(|t| t == "part"))
                && !gone.contains(id)
                && taken.insert(id.to_string())
            {
                it.revives.push(id.to_string());
            }
        }
    }
    // A file that moved (a renamed output folder, a removed symlink) keeps
    // its records: match an old source whose path is gone, or is the same
    // file, by file name and section key, nearest path first. A match on
    // the file name alone (`spec.md` in another feature folder) also needs
    // the same title, or a document beside it that moved between the same two
    // folders (a plan's titles name its feature folder). A document whose old
    // record was already superseded stays settled under its new path too: it
    // is not imported again.
    let folder = |p: &Path| p.parent().map(Path::to_path_buf);
    let mut folders = std::collections::BTreeSet::new();
    for it in items.iter_mut().filter(|i| i.state == "new") {
        let (ip, ik) = source_parts(&it.source);
        let ip = Path::new(ip);
        let iname = ip.file_name();
        let canon = std::fs::canonicalize(root.join(ip)).ok();
        // How much of its path an old record shares with this item, when it
        // may be the same document.
        let shared = |r: &Record| -> Option<usize> {
            if r.meta.kind != it.kind {
                return None;
            }
            let (rp, rk) = source_parts(&r.meta.source);
            if rk != ik {
                return None;
            }
            let rp = relative_source(root, rp)?;
            if rp.file_name() != iname {
                return None;
            }
            let old = root.join(&rp);
            if old.exists() && std::fs::canonicalize(&old).ok() != canon {
                return None;
            }
            let common = rp
                .components()
                .rev()
                .zip(ip.components().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let known = common >= 2
                || r.meta.title == it.title
                || folders.contains(&(folder(&rp), folder(ip)));
            known.then_some(common)
        };
        let mut best: Option<(usize, &Record)> = None;
        let mut tie = false;
        for r in &live {
            if taken.contains(&r.meta.id) {
                continue;
            }
            let Some(common) = shared(r) else {
                continue;
            };
            match best {
                Some((n, _)) if n == common => tie = true,
                Some((n, _)) if n > common => {}
                _ => {
                    best = Some((common, r));
                    tie = false;
                }
            }
        }
        let settled_as = || {
            records.iter().find(|r| {
                !r.meta.source.is_empty()
                    && gone.contains(r.meta.id.as_str())
                    && (!r.meta.tags.iter().any(|t| t == "part")
                        || retired_ids.contains(r.meta.id.as_str()))
                    && shared(r).is_some()
            })
        };
        if let (Some((_, r)), false) = (best, tie) {
            // Only a whole-document match (not one shared section heading or
            // clarification) is evidence that the folder itself moved.
            if ik.is_empty()
                && let Some(rp) = relative_source(root, source_path(&r.meta.source))
            {
                folders.insert((folder(&rp), folder(ip)));
            }
            taken.insert(r.meta.id.clone());
            it.state = "changed";
            it.old = r.meta.id.clone();
        } else if let (None, Some(r)) = (best, settled_as()) {
            it.state = "same";
            it.id = r.meta.id.clone();
        }
    }
    // A history record whose document is live again is superseded by the
    // document's new intent, so nothing active still calls it dropped.
    for r in &live {
        let l = loc(&r.meta.source);
        let path = l.split('@').next().unwrap_or("");
        if r.meta.tags.iter().any(|t| t == "history")
            && !taken.contains(&r.meta.id)
            && l != path
            && !items.iter().any(|i| loc(&i.source) == l)
            && let Some(it) = {
                let hit = |i: &Item| {
                    i.state != "same"
                        && (loc(&i.source) == path || r.meta.supersedes.contains(&i.old))
                };
                let part = |i: &Item| i.tags.iter().any(|t| t == "part");
                let at = items
                    .iter()
                    .position(|i| hit(i) && !part(i))
                    .or_else(|| items.iter().position(hit));
                at.map(|n| &mut items[n])
            }
        {
            it.revives.push(r.meta.id.clone());
            taken.insert(r.meta.id.clone());
        }
    }
    // A rewrite supersedes the parts its old record depended on that the
    // document no longer has, as when its checks now fit one record.
    // A part another live record (with a source or not) depends on is
    // left to `stale`.
    let produced: std::collections::BTreeSet<String> =
        items.iter().map(|i| loc(&i.source).to_string()).collect();
    let mut needed_by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for r in records
        .iter()
        .filter(|r| !gone.contains(r.meta.id.as_str()))
    {
        for id in r
            .meta
            .links
            .iter()
            .filter_map(|l| l.strip_prefix("depends_on:"))
        {
            needed_by.entry(id).or_default().push(r.meta.id.as_str());
        }
    }
    for it in items.iter_mut().filter(|i| i.state == "changed") {
        let Some(r) = by_id.get(it.old.as_str()) else {
            continue;
        };
        let path = loc(&r.meta.source).split('@').next().unwrap_or("");
        for id in r
            .meta
            .links
            .iter()
            .filter_map(|l| l.strip_prefix("depends_on:"))
        {
            if let Some(p) = by_id.get(id)
                && p.meta.tags.iter().any(|t| t == "part")
                && loc(&p.meta.source).split('@').next() == Some(path)
                && !produced.contains(loc(&p.meta.source))
                && !gone.contains(id)
                && needed_by
                    .get(id)
                    .is_none_or(|v| v.iter().all(|d| *d == r.meta.id))
                && taken.insert(id.to_string())
            {
                it.retires.push(id.to_string());
            }
        }
    }
    // A document whose record an intent recorded by hand superseded stays
    // `same`; when it has new parts, that live intent is restated to depend
    // on them, keeping all else it holds.
    let mut restated: Vec<Item> = Vec::new();
    for it in items
        .iter()
        .filter(|i| i.state == "same" && gone.contains(i.id.as_str()))
    {
        let fresh: Vec<String> = it
            .parts
            .iter()
            .filter(|l| {
                items
                    .iter()
                    .any(|p| p.state == "new" && loc(&p.source) == *l)
            })
            .cloned()
            .collect();
        let Some(h) = heads.get(&it.id).and_then(|h| by_id.get(h.as_str())) else {
            continue;
        };
        let dropped = h.meta.tags.iter().any(|t| {
            t == "history"
                || t.strip_prefix("status-")
                    .is_some_and(ktesio_model::status_dropped)
        });
        if fresh.is_empty() || h.meta.kind != Kind::Intent || !h.meta.source.is_empty() || dropped {
            continue;
        }
        // Two documents under one head: one restatement takes both.
        if let Some(r) = restated.iter_mut().find(|r| r.old == h.meta.id) {
            r.parts.extend(fresh);
            continue;
        }
        if !taken.insert(h.meta.id.clone()) {
            continue;
        }
        restated.push(Item {
            kind: Kind::Intent,
            title: h.meta.title.clone(),
            source: String::new(),
            state: "changed",
            id: String::new(),
            old: h.meta.id.clone(),
            body: h.body.clone(),
            tags: h.meta.tags.clone(),
            replaces: Vec::new(),
            parts: fresh,
            touches: Vec::new(),
            revives: Vec::new(),
            retires: Vec::new(),
            was: Vec::new(),
            legacy: String::new(),
            section: String::new(),
            section_lines: Vec::new(),
            unheld: Vec::new(),
            changes: None,
        });
    }
    // Any other settled document stays as it is: the parts a new cut
    // gives it, and a history record over records already past, are not
    // written. Its epic's new stories are.
    let restated_parts: std::collections::BTreeSet<String> =
        restated.iter().flat_map(|r| r.parts.clone()).collect();
    items.extend(restated);
    let unwritten: std::collections::BTreeSet<String> = items
        .iter()
        .filter(|i| i.state == "same" && gone.contains(i.id.as_str()))
        .flat_map(|i| i.parts.iter())
        .filter(|l| !restated_parts.contains(*l))
        .cloned()
        .collect();
    items.retain(|i| {
        !(i.state == "new"
            && i.tags.iter().any(|t| t == "part")
            && unwritten.contains(loc(&i.source)))
    });
    // Past: superseded, and what stands for it now is no live intent that
    // is still pursued (one restated by hand is dropped with its document;
    // a done one keeps no history record over it, as `closed_already`).
    let history_new = items
        .iter()
        .any(|i| i.state == "new" && i.tags.iter().any(|t| t == "history"));
    let finished = if history_new {
        done.get_or_insert_with(|| ktesio_model::done_intents(root, records))
            .clone()
    } else {
        Default::default()
    };
    let past_id = |id: &str| {
        gone.contains(id)
            && heads
                .get(id)
                .and_then(|h| by_id.get(h.as_str()))
                .is_none_or(|h| {
                    h.meta.kind != Kind::Intent
                        || finished.contains(&h.meta.id)
                        || h.meta.tags.iter().any(|t| {
                            t == "history"
                                || t == "status-done"
                                || t.strip_prefix("status-")
                                    .is_some_and(ktesio_model::status_dropped)
                        })
                })
    };
    let settled_at = |l: &str| {
        !l.starts_with("id:")
            && !by_loc.contains_key(l)
            && items
                .iter()
                .find(|i| loc(&i.source) == l)
                .is_none_or(|i| i.state == "same" && past_id(&i.id))
    };
    let past: std::collections::BTreeSet<String> = items
        .iter()
        .filter(|i| {
            i.state == "new"
                && i.tags.iter().any(|t| t == "history")
                && !i.replaces.is_empty()
                && i.replaces.iter().all(|l| settled_at(l))
        })
        .map(|i| i.source.clone())
        .collect();
    items.retain(|i| !past.contains(&i.source));
    let kept = keep_by_hand(items, &by_id, &gone);
    // A record whose rewrite would differ from the live one only in its
    // hash (a copy kept by hand after its links were changed) stays: it is
    // `same`.
    keep_same(items, &by_loc, &heads);
    Compared {
        live,
        by_loc,
        by_id,
        gone,
        taken,
        heads,
        kept,
    }
}

/// Import the documents of `from`; with `only` (files or folders), only
/// those under it.
/// Each written record's document is pinned to the first of `refs`
/// (`--source-ref`), then `HEAD`, that holds the text read.
#[cfg(test)]
pub fn import(
    repo: &Repo,
    from: &str,
    dry_run: bool,
    cleanup: bool,
    only: &[String],
    refs: &[String],
) -> Result<ImportOut> {
    import_with(repo, from, dry_run, cleanup, only, refs, true)
}

/// [`import`]; `adopt` false (`--no-statuses`) keeps a first BMAD import
/// from taking sprint-status.yaml's story statuses as the repo's `[[status]]`.
pub fn import_with(
    repo: &Repo,
    from: &str,
    dry_run: bool,
    cleanup: bool,
    only: &[String],
    refs: &[String],
    adopt: bool,
) -> Result<ImportOut> {
    // A table that does not read is an error, not the built-in four.
    let own = ktesio_model::Statuses::try_load(&repo.root)?;
    let commits = source_refs(&repo.root, refs)?;
    let (mut records, _) = repo.load(&Kind::ALL)?;
    // Records are compared without their pins, which no hash reads.
    for r in &mut records {
        r.body = unpin(&r.body, source_path(&r.meta.source));
    }
    let mut c = Ctx::new(&repo.root).knowing(&records);
    // A first BMAD import, in a repo with no statuses of its own, takes the
    // tracker's `Story Status` legend as them; a table already there is
    // matched against and left as written.
    c.may_adopt = adopt
        && from == "bmad"
        && !own.custom
        && only.is_empty()
        && !records.iter().any(|r| !r.meta.source.is_empty());
    if adopt && from == "bmad" && !own.custom {
        if !only.is_empty() {
            c.skip_adopt = "statuses not taken from sprint-status.yaml: --only imports part of the documents, so the built-in four stay".into();
        } else if records.iter().any(|r| !r.meta.source.is_empty()) {
            c.skip_adopt = "statuses not taken from sprint-status.yaml: records were already imported here, so the built-in four stay".into();
        }
    }
    c.statuses = own;
    let scaffolding = match from {
        "speckit" => speckit(&mut c),
        "bmad" => bmad(&mut c),
        _ => return Err(Error::usage("--from takes bmad or speckit")),
    };
    let mut items = std::mem::take(&mut c.out);
    let statuses = c.statuses.clone();
    let unmatched = std::mem::take(&mut c.unmatched);
    let adopted = std::mem::take(&mut c.adopted);
    let left_out = std::mem::take(&mut c.left_out);
    let adopt_notes = std::mem::take(&mut c.adopt_notes);
    let mut wrote_statuses = false;
    if items.is_empty() {
        return Err(Error::usage(format!(
            "found no {from} documents to import here"
        )));
    }
    if !only.is_empty() {
        if cleanup {
            return Err(Error::usage(
                "--cleanup removes the scaffolding of every document: run it without --only",
            ));
        }
        let under = |p: &str, o: &str| {
            o.is_empty() || p == o || p.strip_prefix(o).is_some_and(|r| r.starts_with('/'))
        };
        let mut wants = Vec::new();
        for o in only {
            // As records name it: the real path under the repo.
            let w = c.rel(&repo.root.join(o.trim()));
            let w = w.trim_start_matches("./").trim_end_matches('/').to_string();
            if !items.iter().any(|i| under(source_path(&i.source), &w)) {
                return Err(Error::usage(format!(
                    "--only {o}: no {from} document to import there"
                )));
            }
            wants.push(w);
        }
        let keep = |l: &str| {
            let p = l.split('@').next().unwrap_or("");
            wants.iter().any(|w| under(p, w))
        };
        items.retain(|i| keep(loc(&i.source)));
        c.skipped.retain(|p| keep(p));
        c.matched.retain(|m| keep(&m.story));
        c.orphans
            .retain(|o| keep(o.split_once(':').map_or(o.as_str(), |x| x.0)));
        // A link to a document left out that has no record yet would be
        // missing: another hash, so a full import writes the record again.
        let kept: std::collections::BTreeSet<String> =
            items.iter().map(|i| loc(&i.source).to_string()).collect();
        for it in &mut items {
            let missing =
                it.parts.iter().chain(&it.touches).any(|l| {
                    !l.starts_with("id:") && !kept.contains(l) && !c.live_locs.contains(l)
                });
            if missing && let Some((l, h)) = it.source.rsplit_once('#') {
                let h = xxh3_64(format!("{h}\0partial").as_bytes()) as u32;
                it.source = format!("{l}#{h:08x}");
            }
        }
    }
    let found = compare(&repo.root, &records, &mut items);
    let Compared {
        live,
        by_loc,
        by_id,
        gone,
        taken,
        heads,
        kept: by_hand_kept,
    } = found;
    describe_changes(&mut items, &records, &by_loc, &heads);
    // Documents whose lines moved under records that stay as they are: text
    // was added or removed that no record holds.
    let mut lines_moved: Vec<String> = Vec::new();
    for it in items.iter().filter(|i| i.state == "same") {
        let path = loc(&it.source).split('@').next().unwrap_or("");
        let body = written_body(it);
        // The live record at its place, not one a later record replaced.
        if by_loc
            .get(loc(&it.source))
            .filter(|r| r.meta.id == it.id)
            .is_some_and(|r| r.body.trim() != body.trim() && unlined(&r.body) == unlined(&body))
            && !lines_moved.iter().any(|p| p == path)
        {
            lines_moved.push(path.to_string());
        }
    }
    // Live records left `same` whose status is not the one their document
    // gives, other than a state kept as set by hand: a restatement that
    // kept the importer's `source` and hash after the document said more.
    let mut state_drift: Vec<StateDrift> = items
        .iter()
        .enumerate()
        .filter(|(n, i)| {
            i.state == "same"
                && !status_of(&i.tags).is_empty()
                && !by_hand_kept.iter().any(|k| k.0 == *n)
        })
        .filter_map(|(_, it)| {
            let r = by_loc.get(loc(&it.source)).filter(|r| r.meta.id == it.id)?;
            (status_of(&r.meta.tags) != status_of(&it.tags)).then(|| StateDrift {
                id: it.id.clone(),
                source: loc(&it.source).to_string(),
                record: status_of(&r.meta.tags),
                document: status_of(&it.tags),
                kept: None,
            })
        })
        .collect();
    // The documents the records to write point at, each pinned to the
    // commit that holds the text read, when one does.
    let pointed: std::collections::BTreeSet<String> = items
        .iter()
        .filter(|i| i.state != "same")
        .map(|i| (source_path(&i.source), &i.body))
        .filter(|(p, b)| !p.is_empty() && b.lines().filter_map(pointer).any(|l| l.1 == *p))
        .map(|(p, _)| p.to_string())
        .filter(|p| repo.root.join(p).is_file())
        .collect();
    let unlinked = unlinked(&items, &by_loc);
    let pins = pins(&repo.root, &pointed, &commits);
    let unpinned: Vec<String> = pointed
        .into_iter()
        .filter(|p| !pins.contains_key(p))
        .collect();
    if !dry_run {
        if !repo.root.join(ktesio_model::KTESIO_DIR).is_dir() {
            return Err(Error::env("no .ktesio/ folder; run `ktb init` first"));
        }
        // Before anything is written: a document that changed restates its
        // record.
        let old: Vec<String> = items
            .iter()
            .filter(|i| i.state != "same" && !i.old.is_empty())
            .map(|i| i.old.clone())
            .collect();
        repo.refuse_rewrite(&old)?;
        // Before any record, so a failed import leaves no tag the config
        // does not name.
        if !adopted.is_empty() {
            append_statuses(&repo.root, &adopted)?;
            wrote_statuses = true;
        }
        // Parts are written before the intent that depends on them, what a
        // record touches before it, and superseded records before the one
        // that replaces them.
        let mut ids: BTreeMap<String, String> = items
            .iter()
            .filter(|i| i.state == "same")
            .map(|i| (loc(&i.source).to_string(), head_of(&i.id, &heads)))
            .collect();
        for i in write_order(&items) {
            if items[i].state == "same" {
                continue;
            }
            let it = &items[i];
            let id_of = |l: &String| {
                if let Some(id) = l.strip_prefix("id:") {
                    return Some(id.to_string());
                }
                ids.get(l.as_str())
                    .cloned()
                    .or_else(|| by_loc.get(l.as_str()).map(|r| head_of(&r.meta.id, &heads)))
            };
            let mut supersedes: Vec<String> = it.revives.clone();
            supersedes.extend(it.retires.iter().cloned());
            if !it.old.is_empty() {
                supersedes.push(it.old.clone());
            }
            for l in &it.replaces {
                if let Some(id) = id_of(l)
                    && !supersedes.contains(&id)
                    && !gone.contains(id.as_str())
                {
                    supersedes.push(id);
                }
            }
            // A rewrite of an intent written by hand (no `source`), restated
            // or taken over by a story's file, keeps its links and subject.
            let hand = by_id
                .get(it.old.as_str())
                .filter(|h| h.meta.source.is_empty());
            let mut links = hand.map(|h| h.meta.links.clone()).unwrap_or_default();
            for id in it.parts.iter().filter_map(id_of) {
                let l = format!("depends_on:{id}");
                if !links.contains(&l) {
                    links.push(l);
                }
            }
            for id in it.touches.iter().filter_map(id_of) {
                let l = format!("touches:{id}");
                if !links.contains(&l) {
                    links.push(l);
                }
            }
            // `record` refuses a title that does not fit; a document's
            // heading is cut instead, and its rest opens the body.
            let (title, rest) = ktesio_model::fit_title(&it.title);
            let body = pin(&it.body, source_path(&it.source), &pins);
            let body = if rest.is_empty() {
                body
            } else {
                format!("{rest}\n\n{}", body.trim())
            };
            let r = ktesio_model::record(
                repo,
                RecordArgs {
                    kind: it.kind,
                    title,
                    body,
                    links,
                    supersedes,
                    tags: it.tags.clone(),
                    source: it.source.clone(),
                    subject: hand.map(|h| h.meta.subject.clone()).unwrap_or_default(),
                    ..Default::default()
                },
            )?;
            ids.insert(loc(&it.source).to_string(), r.id.clone());
            items[i].id = r.id;
        }
    }
    // States kept as set by hand: with the tracker's conflicts, one entry
    // per document and state, else as state drift.
    for (n, state, hand, doc, by) in by_hand_kept {
        let it = &items[n];
        let id = if it.id.is_empty() { &it.old } else { &it.id };
        let file = source_path(&it.source).to_string();
        if c.tracker_file.is_empty() {
            state_drift.push(StateDrift {
                id: id.clone(),
                source: loc(&it.source).to_string(),
                record: hand,
                document: doc,
                kept: Some(by),
            });
            continue;
        }
        let at = c.conflicts.iter().position(|x| {
            x.file == file && (x.hand.is_empty() || (x.hand == state && x.kept == by))
        });
        let at = at.unwrap_or_else(|| {
            let (own, row) = c.words.get(&file).cloned().unwrap_or_default();
            // A document read with no words of its own (an epics section):
            // the state it gives.
            let own = if own.is_empty() && row.is_empty() {
                doc.split(' ')
                    .next()
                    .unwrap_or("")
                    .trim_start_matches("status-")
                    .to_string()
            } else {
                own
            };
            c.conflicts.push(StatusConflict {
                file: file.clone(),
                file_status: own,
                tracker: row,
                kept: by,
                hand: String::new(),
                ids: Vec::new(),
            });
            c.conflicts.len() - 1
        });
        let x = &mut c.conflicts[at];
        x.kept = by;
        x.hand = state;
        x.ids.push(id.clone());
    }
    let checks_cut = items.iter().map(|i| cut_checks(&i.body)).sum();
    let mut counts = BTreeMap::new();
    let mut by_type = BTreeMap::new();
    for it in &items {
        *counts
            .entry(format!("{}:{}", it.kind.as_str(), it.state))
            .or_insert(0) += 1;
        let g = GROUPS
            .iter()
            .find(|g| it.tags.iter().any(|t| t == *g))
            .copied()
            .unwrap_or(it.kind.as_str());
        *by_type.entry(g.to_string()).or_insert(0) += 1;
    }
    let tracker = (!c.tracker_file.is_empty()).then(|| Tracker {
        file: c.tracker_file.clone(),
        matched: c.used_keys.len(),
        keys_without_file: c
            .tracker
            .iter()
            .filter(|(k, v)| {
                !c.used_keys.contains(*k)
                    && !k.ends_with("-retrospective")
                    && state_word(&statuses, v).is_some()
            })
            .map(|(k, _)| k.clone())
            .collect(),
        files_without_key: std::mem::take(&mut c.untracked),
        merged: merged_open(&repo.root, &c.tracker, &c.tracker_file, &statuses),
        conflicts: std::mem::take(&mut c.conflicts),
    });
    // Both skipped files and items already name the real path under the repo.
    let skipped: std::collections::BTreeSet<&str> = c.skipped.iter().map(String::as_str).collect();
    let now_locs: std::collections::BTreeSet<_> =
        items.iter().map(|i| source_parts(&i.source)).collect();
    let now_paths: std::collections::BTreeSet<_> = now_locs.iter().map(|&(path, _)| path).collect();
    let stale: Vec<String> = live
        .iter()
        .filter(|r| !taken.contains(&r.meta.id))
        .filter(|r| {
            let (path, key) = source_parts(&r.meta.source);
            // An older record may name a link or spell the path differently.
            let real;
            let path = if skipped.contains(path) || now_paths.contains(path) {
                path
            } else {
                let Some(rel) = relative_source(&repo.root, path) else {
                    return false;
                };
                real = c.rel(&repo.root.join(rel));
                &real
            };
            skipped.contains(path) || (now_paths.contains(path) && !now_locs.contains(&(path, key)))
        })
        .map(|r| r.meta.id.clone())
        .collect();
    // What cleanup breaks, before anything is removed.
    let references = if dry_run || cleanup {
        let mut docs = c.folders.clone();
        if from == "speckit" {
            docs.extend(["specs".to_string(), ".specify/memory".to_string()]);
        }
        references(&repo.root, from, &scaffolding, &docs)?
    } else {
        Vec::new()
    };
    let mut removed = false;
    if cleanup && !dry_run {
        // Before anything is removed: a block that can't be cut out.
        for f in rules_block(&repo.root, from, false)?.0 {
            ktesio_model::stays_in_repo(&repo.root, &f)?;
        }
    }
    if cleanup && !dry_run && !scaffolding.is_empty() {
        for s in &scaffolding {
            let p = repo.root.join(s);
            if p.is_dir() {
                std::fs::remove_dir_all(&p)?;
            } else {
                std::fs::remove_file(&p)?;
            }
        }
        removed = true;
    }
    let (rules_block, rules_open) = rules_block(&repo.root, from, cleanup && !dry_run)?;
    removed |= cleanup && !dry_run && !rules_block.is_empty();
    Ok(ImportOut {
        from: from.into(),
        dry_run,
        items,
        counts,
        by_type,
        folders: std::mem::take(&mut c.folders),
        links: std::mem::take(&mut c.links).into_iter().collect(),
        tracker,
        skipped: std::mem::take(&mut c.skipped),
        stale,
        lines_moved,
        unpinned,
        unlinked,
        state_drift,
        matched: std::mem::take(&mut c.matched),
        orphans: std::mem::take(&mut c.orphans),
        scaffolding,
        kept: std::mem::take(&mut c.kept),
        rules_block,
        rules_open,
        references,
        removed,
        behind: None,
        newer: None,
        checks_cut,
        statuses: (statuses.custom || !adopt_notes.is_empty())
            .then_some(StatusReport {
                needs_ktb: (!adopted.is_empty()).then(|| env!("CARGO_PKG_VERSION").to_string()),
                left_out,
                notes: adopt_notes,
                adopted: adopted
                    .iter()
                    .map(|s| Adopted {
                        name: s.name.clone(),
                        description: s.description.clone(),
                        done: s.done,
                        active: s.active,
                        next: s.next,
                    })
                    .collect(),
                written: wrote_statuses,
                unmatched: unmatched
                    .into_iter()
                    .map(|(word, (count, files))| Unmatched {
                        word,
                        count,
                        files: files.into_iter().collect(),
                    })
                    .collect(),
            })
            .filter(StatusReport::any),
    })
}

/// The checks in `body` cut at [`AC_MAX`].
fn cut_checks(body: &str) -> usize {
    body.lines()
        .filter_map(check_text)
        .filter(|t| t.len() + 6 >= AC_MAX && t.ends_with("..."))
        .count()
}

/// How the live record `r` of `it`, a deferred entry its title marks given
/// up, is closed already: `done` (as `status` counts it, computed into
/// `done` once, or tagged `history`), which needs nothing more, or
/// `dropped` (its status tag), which needs only the history record over it.
fn closed_already(
    it: &Item,
    r: &Record,
    done: &mut Option<std::collections::HashSet<String>>,
    root: &Path,
    records: &[Record],
) -> Option<&'static str> {
    let has = |tags: &[String], t: &str| tags.iter().any(|x| x == t);
    if it.kind != Kind::Intent
        || r.meta.kind != Kind::Intent
        || !has(&it.tags, "deferred")
        || !has(&it.tags, "status-dropped")
    {
        return None;
    }
    let tags = &r.meta.tags;
    if has(tags, "history")
        || has(tags, "status-done")
        || done
            .get_or_insert_with(|| ktesio_model::done_intents(root, records))
            .contains(&r.meta.id)
    {
        return Some("done");
    }
    tags.iter()
        .any(|t| {
            t.strip_prefix("status-")
                .is_some_and(ktesio_model::status_dropped)
        })
        .then_some("dropped")
}

/// Documents whose live imported records no longer match them: the
/// documents are read again and compared as an import compares them
/// ([`compare`]); one it would rewrite at its own location (`path@key`) is
/// reported. Only the frameworks
/// whose records are here are read (with only ADR records, the ones
/// `detect` finds). A document or section that is gone or moved is not
/// reported, nor is a dropped document made live again: `import` handles
/// those.
pub fn drift(repo: &Repo, records: &[Record]) -> Vec<ktesio_model::SourceDrift> {
    // Compared without their pins, as `import` compares them.
    let records: Vec<Record> = records
        .iter()
        .map(|r| {
            let mut r = r.clone();
            r.body = unpin(&r.body, source_path(&r.meta.source));
            r
        })
        .collect();
    let records = &records[..];
    let gone: std::collections::BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let live: Vec<&Record> = records
        .iter()
        .filter(|r| !r.meta.source.is_empty() && !gone.contains(r.meta.id.as_str()))
        .collect();
    if live.is_empty() {
        return Vec::new();
    }
    let has = |tags: &[&str]| {
        live.iter()
            .any(|r| r.meta.tags.iter().any(|t| tags.contains(&t.as_str())))
    };
    let mut froms: Vec<&'static str> = Vec::new();
    if has(&["speckit", "constitution"]) {
        froms.push("speckit");
    }
    if has(&["bmad"]) {
        froms.push("bmad");
    }
    if froms.is_empty() {
        // No record an importer wrote: nothing to read the tree for.
        if !has(&["adr"]) {
            return Vec::new();
        }
        // Only ADRs were imported: either importer reads those.
        froms = detect(&repo.root);
        if froms.is_empty() {
            froms.push("bmad");
        }
    }
    let mut out: BTreeMap<String, ktesio_model::SourceDrift> = BTreeMap::new();
    for from in froms {
        let mut c = Ctx::new(&repo.root).knowing(records);
        match from {
            "speckit" => speckit(&mut c),
            _ => bmad(&mut c),
        };
        let mut items = std::mem::take(&mut c.out);
        let found = compare(&repo.root, records, &mut items);
        for it in items.iter().filter(|i| i.state == "changed") {
            // Rewritten at its own place, or the one an older import keyed
            // it by; a moved or revived document has its record elsewhere.
            let l = [loc(&it.source), it.legacy.as_str()]
                .into_iter()
                .find(|l| found.by_loc.get(l).is_some_and(|r| r.meta.id == it.old));
            let Some(l) = l else {
                continue;
            };
            let path = l.split('@').next().unwrap_or(l).to_string();
            let d = out
                .entry(path.clone())
                .or_insert_with(|| ktesio_model::SourceDrift {
                    path,
                    ids: Vec::new(),
                    from: Vec::new(),
                });
            if !d.ids.contains(&it.old) {
                d.ids.push(it.old.clone());
            }
            if !d.from.contains(&from) {
                d.from.push(from);
            }
        }
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-rm0p4w#ac4: a dated status opens a line, indented or not, or a
    /// sentence; a date in brackets, after a lower-case word or with no
    /// space after the stop does not.
    #[test]
    fn dated_status_lines_open_lines_and_sentences() {
        let t = "Lead.\nUPDATED 2026-09-03 a. RULED 2026-09-04 b (2026-09-05) of 2026-09-06.\n  **BUILT 2026-09-07 c.**x.SEEN 2026-09-08 Ab 2026-09-09";
        let at: Vec<&str> = status_starts(t).iter().map(|&i| &t[i..i + 4]).collect();
        assert_eq!(at, ["UPDA", "RULE", "BUIL"]);
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kt-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn acs(body: &str) -> Vec<&str> {
        body.lines()
            .filter_map(|l| l.split_once(": ").filter(|(k, _)| k.starts_with("ac")))
            .map(|(_, v)| v)
            .collect()
    }

    /// int-0sv1ab#ac1: no cap on checks, `### FR-n` headings are checks,
    /// and a source `AC<n>` keeps its number.
    #[test]
    fn every_check_is_kept_with_its_source_number() {
        let mut prd = String::from(
            "# PRD: Ledger\n\n## Overview\n\nA ledger.\n\n## Functional Requirements\n\n### FR-1: Login\n\nUsers can log in.\n\n**Acceptance Criteria:**\n\n- Given a user, they log in\n\n### FR-2: Logout\n\n### NFR-1 Speed\n\nFast.\n\n## Success Criteria\n\n",
        );
        for i in 0..30 {
            prd.push_str(&format!("- SC-{i:03}: outcome {i}\n"));
        }
        let b = intent_body(&Doc::parse(&prd), "T", "prd.md", None, false, None).0;
        let a = acs(&b);
        assert_eq!(a.len(), 34, "{b}");
        assert_eq!(
            &a[..4],
            [
                "FR-1: Login — Users can log in.",
                "Given a user, they log in",
                "FR-2: Logout",
                "NFR-1 Speed — Fast."
            ]
        );
        assert!(b.contains("ac34: SC-029: outcome 29\n"), "{b}");
        assert!(!b.contains("more in"), "{b}");

        let story = "# Story 1.1: X\n\n## Acceptance Criteria\n\n### AC0 — Setup\n\nGiven nothing.\n\n### AC1 — Run\n\nGiven setup.\n\n### AC3 — Later\n\nGiven a gap.\n";
        let b = intent_body(&Doc::parse(story), "T", "s.md", None, false, None).0;
        assert!(b.contains("ac0: Setup — Given nothing.\n"), "{b}");
        assert!(b.contains("ac1: Run — Given setup.\n"), "{b}");
        assert!(b.contains("ac3: Later — Given a gap.\n"), "{b}");
        assert_eq!(ktesio_model::acs_of(&b), ["ac0", "ac1", "ac3"]);

        // A tight list of `AC<n>` items is one check each; unnumbered ones
        // take the free numbers.
        let list = "# S\n\n## Acceptance Criteria\n\n- AC7: seven\n- first\n- AC1: one\n- AC5: five\n- AC5: five again\n- last\n";
        let b = intent_body(&Doc::parse(list), "T", "s.md", None, false, None).0;
        assert!(
            b.contains("ac7: seven\nac2: first\nac1: one\nac5: five\nac3: five again\nac4: last\n"),
            "{b}"
        );
    }

    /// int-15zrzw#ac7: an epic whose section digest an older ktb joined in
    /// the stories' order, not sorted, stays `same`.
    #[test]
    fn an_epic_digest_in_story_order_stays_same() {
        let digest = |source: &str| section_digest(source).1.unwrap().to_string();
        let mut unsorted = 0;
        for order in [["1.1: Join", "1.2: Leave"], ["1.2: Leave", "1.1: Join"]] {
            let root = tmp("digest-order");
            let _rm = Rm(root.clone());
            std::fs::create_dir_all(root.join(".ktesio")).unwrap();
            let mut epics = String::from("# Shed\n\n## Epic 1: Members\n\nPeople join.\n");
            for s in order {
                epics.push_str(&format!("\n### Story {s}\n\n- as {s} says\n"));
                let file = format!("{}.md", s.replace(['.', ' '], "-").replace(':', ""));
                write(
                    &root,
                    &format!("_bmad-output/implementation-artifacts/{file}"),
                    &format!("# Story {s}\n\n## Acceptance Criteria\n\n- it works\n"),
                );
            }
            write(&root, "_bmad-output/planning-artifacts/epics.md", &epics);
            let repo = Repo::new(root.clone());
            let out = import(&repo, "bmad", false, false, &[], &[]).unwrap();
            let of = |t: &str| out.items.iter().find(|i| i.title == t).unwrap();
            let joined = order.map(|s| digest(&of(s).source)).join(" ");
            let old = format!("{:08x}", xxh3_64(joined.as_bytes()) as u32);
            let epic = of("1: Members");
            let new = digest(&epic.source);
            unsorted += usize::from(old != new);
            let p = root.join(format!(".ktesio/intents/{}.md", epic.id));
            let text = std::fs::read_to_string(&p).unwrap();
            std::fs::write(&p, text.replace(&new, &old)).unwrap();
            let again = import(&repo, "bmad", true, false, &[], &[]).unwrap();
            assert!(again.items.iter().all(|i| i.state == "same"), "{order:?}");
        }
        assert_eq!(unsorted, 1);
    }

    /// int-0sv1ab#ac2: checks that do not fit one record become part
    /// intents, one per section, and the parent depends on them.
    #[test]
    fn a_large_prd_is_split_into_parts() {
        let root = tmp("split");
        let _rm = Rm(root.clone());
        std::fs::create_dir_all(root.join(".ktesio")).unwrap();
        let line =
            "the system must keep doing this one thing for every user, every time ".repeat(3);
        let mut prd = String::from(
            "# PRD: Ledger\n\n## Overview\n\nA ledger.\n\n## Functional Requirements\n\n",
        );
        for i in 1..=30 {
            prd.push_str(&format!("### FR-{i}: Rule {i}\n\n{line}\n\n"));
        }
        prd.push_str("## Success Criteria\n\n");
        for i in 0..40 {
            prd.push_str(&format!("- AC{i}: outcome {i} {line}\n"));
        }
        write(&root, "_bmad-output/planning-artifacts/prd.md", &prd);
        let repo = Repo::new(root.clone());
        let out = import(&repo, "bmad", false, false, &[], &[]).unwrap();
        let parts: Vec<&Item> = out
            .items
            .iter()
            .filter(|i| i.tags.iter().any(|t| t == "part"))
            .collect();
        // One per FR heading, and the 40 list items in two records.
        assert_eq!(parts.len(), 32, "{:?}", out.by_type);
        assert_eq!(out.by_type["part"], 32);
        assert_eq!(parts[0].title, "Ledger: FR-1: Rule 1");
        assert!(
            parts[0].body.starts_with("Part of: Ledger\n"),
            "{}",
            parts[0].body
        );
        // int-nt921w#ac3: numbered once for the document, after the 40
        // source numbers the success criteria hold.
        assert!(parts[0].body.contains("ac40: FR-1: Rule 1 — the system"));
        assert_eq!(parts[30].title, "Ledger: Success Criteria (1)");
        assert_eq!(parts[31].title, "Ledger: Success Criteria (2)");
        // Source numbers survive the split.
        let last = ktesio_model::acs_of(&parts[31].body);
        assert_eq!(last.last().map(String::as_str), Some("ac39"));
        assert!(last.len() < 40 && !last.contains(&"ac0".to_string()));
        let (recs, bad) = repo.load(&Kind::ALL).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
        assert!(recs.iter().all(|r| r.body.len() <= 8 * 1024));
        let parent = recs.iter().find(|r| r.meta.title == "Ledger").unwrap();
        assert_eq!(parent.meta.links.len(), 32, "{:?}", parent.meta.links);
        assert!(
            parent
                .body
                .contains("Split into 32 parts with 70 acceptance checks")
        );
        assert!(ktesio_model::acs_of(&parent.body).is_empty());
        for l in &parent.meta.links {
            let id = l.strip_prefix("depends_on:").unwrap();
            assert!(recs.iter().any(|r| r.meta.id == id), "{l}");
        }
        // Nothing changes on a second run; one edited requirement
        // supersedes its part and the parent that links it.
        let again = import(&repo, "bmad", false, false, &[], &[]).unwrap();
        assert!(
            again.items.iter().all(|i| i.state == "same"),
            "{:?}",
            again.counts
        );
        write(
            &root,
            "_bmad-output/planning-artifacts/prd.md",
            &prd.replace("### FR-7: Rule 7", "### FR-7: Rule seven"),
        );
        let third = import(&repo, "bmad", false, false, &[], &[]).unwrap();
        assert_eq!(third.counts["intent:new"], 1, "{:?}", third.counts);
        assert_eq!(third.counts["intent:changed"], 1, "{:?}", third.counts);
        assert_eq!(third.counts["intent:same"], 31, "{:?}", third.counts);
        // The part whose heading changed is no longer in the document:
        // int-nt921w#ac6, the rewritten intent supersedes it.
        assert!(third.stale.is_empty(), "{:?}", third.stale);
        let head = third.items.iter().find(|i| i.state == "changed").unwrap();
        assert_eq!(head.changes.as_ref().unwrap().retires.len(), 1);
    }

    /// int-0sv1ab#ac3: a dropped spec's intent, plan, clarifications and
    /// contracts arrive superseded by one history decision.
    #[test]
    fn dropped_spec_arrives_as_history() {
        let root = tmp("dropped");
        let _rm = Rm(root.clone());
        std::fs::create_dir_all(root.join(".ktesio")).unwrap();
        let old = "# Feature Specification: Old sync\n\n**Status**: Superseded\n\n## Summary\n\nPoll every minute.\n\n## Clarifications\n\n- Q: Which store? → A: Mongo\n";
        write(&root, "specs/001-old/spec.md", old);
        write(
            &root,
            "specs/001-old/plan.md",
            "# Implementation Plan: Old sync\n\n## Summary\n\nUse Mongo.\nPoll it.\n\n## Technical Context\n\nLanguage: Go\nStorage: Mongo\n",
        );
        write(
            &root,
            "specs/001-old/contracts/api.yaml",
            "openapi: 3.0.0\n",
        );
        write(
            &root,
            "specs/002-new/spec.md",
            "# Feature Specification: New sync\n\n**Status**: Draft\n\n## Summary\n\nPush on change.\n\n## Clarifications\n\n- Q: Which store? → A: Postgres\n",
        );
        let repo = Repo::new(root.clone());
        let out = import(&repo, "speckit", false, false, &[], &[]).unwrap();
        assert_eq!(out.by_type["history"], 1, "{:?}", out.by_type);
        let (recs, _) = repo.load(&Kind::ALL).unwrap();
        let gone: std::collections::BTreeSet<&str> = recs
            .iter()
            .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
            .collect();
        let mut active: Vec<&str> = recs
            .iter()
            .filter(|r| !gone.contains(r.meta.id.as_str()))
            .map(|r| r.meta.title.as_str())
            .collect();
        active.sort();
        assert_eq!(
            active,
            ["Dropped: Old sync", "New sync", "Which store? Postgres"]
        );
        let h = recs
            .iter()
            .find(|r| r.meta.title == "Dropped: Old sync")
            .unwrap();
        assert_eq!(h.meta.kind, Kind::Decision);
        assert_eq!(h.meta.tags, ["speckit", "history"]);
        // The intent, the clarification, two plan sections and the contract.
        assert_eq!(h.meta.supersedes.len(), 5, "{:?}", h.meta.supersedes);
        assert!(
            h.body
                .contains("is marked Superseded in specs/001-old/spec.md")
        );
        // A second run leaves it all settled.
        let again = import(&repo, "speckit", false, false, &[], &[]).unwrap();
        assert!(
            again.items.iter().all(|i| i.state == "same"),
            "{:?}",
            again.counts
        );
        assert!(again.stale.is_empty(), "{:?}", again.stale);
        // Picked up again, the spec is imported anew.
        write(
            &root,
            "specs/001-old/spec.md",
            &old.replace("Superseded", "Draft"),
        );
        let third = import(&repo, "speckit", false, false, &[], &[]).unwrap();
        assert_eq!(third.counts["intent:changed"], 1, "{:?}", third.counts);
        assert_eq!(third.counts["decision:changed"], 3, "{:?}", third.counts);
        assert!(third.stale.is_empty(), "{:?}", third.stale);
        let (recs, _) = repo.load(&Kind::ALL).unwrap();
        let intent = recs
            .iter()
            .find(|r| r.meta.title == "Old sync" && r.meta.tags.iter().any(|t| t == "status-open"))
            .unwrap();
        assert!(
            intent.meta.supersedes.contains(&h.meta.id),
            "the revived intent ends the history record: {:?}",
            intent.meta.supersedes
        );
        let fourth = import(&repo, "speckit", false, false, &[], &[]).unwrap();
        assert!(
            fourth.items.iter().all(|i| i.state == "same"),
            "{:?}",
            fourth.counts
        );
        assert!(fourth.stale.is_empty(), "{:?}", fourth.stale);
        // Edited and dropped again, then picked up again: each turn is
        // followed, whichever earlier version of the intent is found first.
        write(
            &root,
            "specs/001-old/spec.md",
            &old.replace("every minute", "every hour"),
        );
        let fifth = import(&repo, "speckit", false, false, &[], &[]).unwrap();
        assert_eq!(fifth.counts["intent:changed"], 1, "{:?}", fifth.counts);
        assert_eq!(fifth.counts["decision:changed"], 1, "{:?}", fifth.counts);
        let (recs, _) = repo.load(&Kind::ALL).unwrap();
        let gone: std::collections::BTreeSet<&str> = recs
            .iter()
            .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
            .collect();
        let mut active: Vec<&str> = recs
            .iter()
            .filter(|r| !gone.contains(r.meta.id.as_str()))
            .map(|r| r.meta.title.as_str())
            .collect();
        active.sort();
        assert_eq!(
            active,
            ["Dropped: Old sync", "New sync", "Which store? Postgres"]
        );
        write(
            &root,
            "specs/001-old/spec.md",
            &old.replace("every minute", "every hour")
                .replace("Superseded", "Draft"),
        );
        let sixth = import(&repo, "speckit", false, false, &[], &[]).unwrap();
        assert_eq!(sixth.counts["intent:changed"], 1, "{:?}", sixth.counts);
        let seventh = import(&repo, "speckit", false, false, &[], &[]).unwrap();
        assert!(
            seventh.items.iter().all(|i| i.state == "same"),
            "{:?}",
            seventh.counts
        );
        let (recs, _) = repo.load(&Kind::ALL).unwrap();
        let gone: std::collections::BTreeSet<&str> = recs
            .iter()
            .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
            .collect();
        assert!(
            !recs
                .iter()
                .any(|r| !gone.contains(r.meta.id.as_str()) && r.meta.title == "Dropped: Old sync"),
            "no active record still calls it dropped"
        );
    }

    /// int-0sv1ab#ac2: parts are named after the feature a criteria list
    /// sits under, not after the list.
    #[test]
    fn parts_group_under_their_feature() {
        let line =
            "the system must keep doing this one thing for every user, every time ".repeat(3);
        let mut prd = String::from("# PRD: Shop\n\n## Overview\n\nA shop.\n\n## Features\n\n");
        for f in ["Cart", "Checkout", "Refunds"] {
            prd.push_str(&format!(
                "### {f}\n\nAbout {f}.\n\n#### Acceptance Criteria\n\n"
            ));
            for i in 1..=10 {
                prd.push_str(&format!("- {f} {i}: {line}\n"));
            }
            prd.push('\n');
        }
        prd.push_str("## Success Criteria\n\n### Measurable Outcomes\n\n- SC-001: fast\n");
        let (_, parts) = intent_body(&Doc::parse(&prd), "Shop", "prd.md", None, false, None);
        let heads: Vec<&str> = parts.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(heads, ["Cart", "Checkout", "Refunds", "Success Criteria"]);
    }

    /// int-0sv1ab#ac4: only complete blocks are cut, each from the nearest
    /// start before its end.
    #[test]
    fn framework_blocks_are_cut_exactly() {
        let b = |s: &str| without_block(s, "bmad");
        assert_eq!(b("# R\n\nNo block.\n"), None);
        assert_eq!(b("<!-- bmad:context -->\nno end\n"), None);
        assert_eq!(
            b("# R\n\n<!-- bmad:context -->\nx\n<!-- /bmad:context -->\n\n## Mine\n").as_deref(),
            Some("# R\n\n## Mine\n")
        );
        // Two blocks, a stray end marker between them, CRLF line ends.
        assert_eq!(
            b("A\r\n<!-- bmad:context -->\r\nx\r\n<!-- /bmad:context -->\r\nB\r\n<!-- /bmad:context -->\r\n<!-- bmad:context -->\r\ny\r\n<!-- /bmad:context -->\r\nC\r\n").as_deref(),
            Some("A\r\nB\r\n<!-- /bmad:context -->\r\nC\r\n")
        );
        // A start marker quoted in prose does not widen the cut.
        assert_eq!(
            b("See `<!-- bmad:context -->` below.\n\nKeep.\n\n<!-- bmad:context -->\nx\n<!-- /bmad:context -->\n").as_deref(),
            Some("See `<!-- bmad:context -->` below.\n\nKeep.\n\n")
        );
        assert_eq!(
            without_block(
                "<!-- SPECKIT START -->\nx\n<!-- SPECKIT END -->\n# R\n",
                "speckit"
            )
            .as_deref(),
            Some("# R\n")
        );
    }

    /// int-0sv1ab#ac4: a block without an end marker is reported and left;
    /// a complete one goes, and the managed block in that file is rewritten.
    #[test]
    fn rules_block_reports_and_refreshes() {
        let root = tmp("rules-open");
        let _rm = Rm(root.clone());
        write(&root, "AGENTS.md", "# R\n\n<!-- bmad:context -->\nno end\n");
        let (found, open) = rules_block(&root, "bmad", true).unwrap();
        assert!(found.is_empty(), "{found:?}");
        assert_eq!(open, ["AGENTS.md"]);
        std::fs::remove_file(root.join("AGENTS.md")).unwrap();
        write(
            &root,
            "CLAUDE.md",
            "# R\n\n<!-- bmad:context -->\nx\n<!-- /bmad:context -->\n",
        );
        let text = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap();
        let pending = ktesio_hosts::with_block(&text, &ktesio_hosts::rules_for(&root));
        assert!(pending.contains("BMAD"), "{pending}");
        write(&root, "CLAUDE.md", &pending);
        let (found, open) = rules_block(&root, "bmad", true).unwrap();
        assert_eq!(found, ["CLAUDE.md"]);
        assert!(open.is_empty(), "{open:?}");
        let text = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap();
        assert!(!text.contains("bmad:context"), "{text}");
        assert_eq!(
            ktesio_hosts::block_current(&root, "CLAUDE.md", &ktesio_hosts::rules_for(&root))
                .unwrap(),
            Some(true),
            "{text}"
        );
    }

    /// int-c0kkth#ac2: cutting a block out through CLAUDE.md, a link to
    /// AGENTS.md, rewrites AGENTS.md in place: the link stays, and no temp
    /// file is left.
    #[cfg(unix)]
    #[test]
    fn rules_block_writes_through_a_link() {
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Gone(tmp("rules-link"));
        let root = &root.0;
        write(
            root,
            "AGENTS.md",
            "# R\n\n<!-- bmad:context -->\nx\n<!-- /bmad:context -->\n",
        );
        std::os::unix::fs::symlink("AGENTS.md", root.join("CLAUDE.md")).unwrap();
        let (found, open) = rules_block(root, "bmad", true).unwrap();
        assert_eq!(found, ["AGENTS.md"]);
        assert!(open.is_empty(), "{open:?}");
        let link = std::fs::symlink_metadata(root.join("CLAUDE.md")).unwrap();
        assert!(link.file_type().is_symlink());
        let text = std::fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(!text.contains("bmad:context"), "{text}");
        let mut names: Vec<_> = std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["AGENTS.md", "CLAUDE.md"]);
    }

    #[test]
    fn speckit_spec_to_intent() {
        let spec = "# Feature Specification: CSV export\n\n**Feature Branch**: `001-csv`\n\n## User Scenarios & Testing\n\nUsers export their ledger rows as CSV.\n\n### Acceptance Scenarios\n\n1. **Given** rows, **When** export, **Then** a CSV downloads\n2. **Given** no rows, **When** export, **Then** an empty file with headers\n\n## Clarifications\n\n- Q: Which delimiter? → A: Comma\n\nDates use [NEEDS CLARIFICATION: which timezone?]\n";
        let doc = Doc::parse(spec);
        assert_eq!(title_of(&doc, "x"), "CSV export");
        let b = intent_body(&doc, "T", "specs/001-csv/spec.md", None, false, None).0;
        assert!(
            b.starts_with("Users export their ledger rows as CSV."),
            "{b}"
        );
        assert!(
            b.contains("ac1: Given rows, When export, Then a CSV downloads"),
            "{b}"
        );
        assert!(b.contains("ac2: "));
        let root = PathBuf::from("/");
        let mut c = Ctx::new(&root);
        c.clarifications(&doc.secs, spec, "s.md", "speckit");
        let kinds: Vec<(Kind, &str)> = c.out.iter().map(|i| (i.kind, i.title.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (Kind::Decision, "Which delimiter? Comma"),
                (Kind::Question, "which timezone?")
            ]
        );
    }

    /// The current SpecKit template: bold `**Acceptance Scenarios**:` labels
    /// under each user story, outcomes under `### Measurable Outcomes`, and
    /// answers under `### Session <date>`.
    #[test]
    fn speckit_current_template() {
        let spec = "# Feature Specification: Ledger export\n\n**Feature Branch**: `002-export`\n**Created**: 2026-05-25\n**Status**: Draft\n**Input**: User description: \"Export the ledger\"\n\n## Clarifications\n\n### Session 2026-05-25\n\n- Q: Which format? → A: CSV only\n\n## User Scenarios & Testing *(mandatory)*\n\n### User Story 1 - Export rows (Priority: P1)\n\nA user exports rows.\n\n**Why this priority**: core value\n\n**Acceptance Scenarios**:\n\n1. **Given** rows, **When** export, **Then** a CSV downloads\n\n---\n\n### Edge Cases\n\n- What happens with no rows?\n\n## Requirements *(mandatory)*\n\n### Functional Requirements\n\n- **FR-001**: System MUST export CSV\n\n## Success Criteria *(mandatory)*\n\n### Measurable Outcomes\n\n- **SC-001**: Export takes under 2 s\n";
        let doc = Doc::parse(spec);
        assert_eq!(doc.status().as_deref(), Some("Draft"));
        let b = intent_body(&doc, "T", "s.md", None, false, None).0;
        assert!(b.starts_with("Export the ledger"), "{b}");
        assert_eq!(
            acs(&b),
            [
                "Given rows, When export, Then a CSV downloads",
                "FR-001: System MUST export CSV",
                "SC-001: Export takes under 2 s"
            ],
            "{b}"
        );
        assert!(
            doc.secs
                .iter()
                .any(|s| s.head == "User Scenarios & Testing"),
            "heading notes are dropped"
        );
        let root = PathBuf::from("/");
        let mut c = Ctx::new(&root);
        c.clarifications(&doc.secs, spec, "s.md", "speckit");
        assert_eq!(c.out[0].title, "Which format? CSV only");
    }

    /// A BMAD story where each AC is its own `### AC1 — …` heading with a
    /// Given/When/Then paragraph, under a `## Acceptance Criteria` that holds
    /// only a quote.
    #[test]
    fn ac_sub_headings_become_checks() {
        let story = "# Story X-6.19: Reclaim\n\n## Story\n\nAs an operator I want slots freed.\n\n## Acceptance Criteria\n\n> All ACs marked (BUILD) run offline.\n\n### AC1 — Reclaim frees the slot (BUILD)\n\n**Given** a completed container\n**When** the run reaches terminal\n**Then** the DO **disposes** it\n\n### AC2: The diagnosis is authored\n\n**Given** an open question, **When** staged, **Then** a runbook exists\n\n## Tasks / Subtasks\n\n- [ ] T1 not a check\n";
        let doc = Doc::parse(story);
        let b = intent_body(&doc, "T", "s.md", None, false, None).0;
        assert_eq!(
            acs(&b),
            [
                "Reclaim frees the slot (BUILD) — Given a completed container When the run reaches terminal Then the DO disposes it",
                "The diagnosis is authored — Given an open question, When staged, Then a runbook exists"
            ],
            "{b}"
        );
        assert!(b.starts_with("As an operator"), "{b}");
    }

    /// BMAD stories: hard-wrapped list items keep their continuation
    /// lines; a long check is kept whole.
    #[test]
    fn wrapped_list_items_are_joined() {
        let story = "# Story\n\n## Acceptance Criteria\n\n1. **Given** the tree,\n   **When** reviewed,\n   **Then** three packages are present at exact\n   pins *(AC1)*\n- Given a body, when inspected, then every element\nis enumerated in the one schema literal\n  - and nested detail stays with it\n\nNot part of an item.\n- Given a very long check, when written, then it goes on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on\n";
        let doc = Doc::parse(story);
        let b = intent_body(&doc, "T", "s.md", None, false, None).0;
        let got = acs(&b);
        assert_eq!(
            got[0],
            "Given the tree, When reviewed, Then three packages are present at exact pins *(AC1)*"
        );
        assert_eq!(
            got[1],
            "Given a body, when inspected, then every element is enumerated in the one schema literal and nested detail stays with it"
        );
        assert!(got[2].ends_with("on and on"), "{}", got[2]);
        assert_eq!(got.len(), 3, "{b}");
    }

    /// BMAD quick-flow specs: YAML front matter, `## Tasks & Acceptance`
    /// with `**Execution:**` and `**Acceptance Criteria:**` labels.
    #[test]
    fn front_matter_and_labelled_blocks() {
        let spec = "---\ntitle: 'APP-14.7: The invite gate replaces the shared password'\ntype: 'feature'\nstatus: 'in-review'\ncontext:\n  - '{project-root}/x.md'\n---\n\n<frozen-after-approval reason=\"human-owned\">\n\n## Intent\n\n**Problem:** Only a shared password keeps strangers out.\n\n## Tasks & Acceptance\n\n**Execution:**\n- [x] migration and hook\n\n**Acceptance Criteria:**\n- Given an uninvited address, when sign-up is called, then it is refused.\n- Given an invited address, when it signs up, then the account exists.\n";
        let doc = Doc::parse(spec);
        assert_eq!(doc.fm["type"], "feature");
        assert_eq!(
            title_of(&doc, "14-7-the-invite-gate"),
            "APP-14.7: The invite gate replaces the shared password"
        );
        assert_eq!(doc.status().as_deref(), Some("in-review"));
        let b = intent_body(&doc, "T", "s.md", doc.status().as_deref(), false, None).0;
        assert!(b.starts_with("Problem: Only a shared password"), "{b}");
        assert_eq!(acs(&b).len(), 2, "{b}");
        assert!(!b.contains("migration and hook"), "{b}");
        assert!(b.contains("\nStatus: in-review\n"), "{b}");
        assert_eq!(norm_status("in-review"), Some("in-progress"));
        assert_eq!(norm_status("ready-for-dev"), Some("open"));
        assert_eq!(norm_status("Superseded by ADR 0001"), Some("dropped"));
        assert_eq!(norm_status("done"), Some("done"));
        // int-3p1qdh#ac4: held work is not open work.
        for w in [
            "on-hold",
            "On Hold",
            "hold",
            "blocked",
            "paused (Q3)",
            "parked",
        ] {
            assert_eq!(norm_status(w), Some("on-hold"), "{w}");
        }
        assert_eq!(norm_status("optional"), None);
        // The front matter's line count keeps line numbers true to the file.
        let ac = doc
            .secs
            .iter()
            .find(|s| s.head == "Tasks & Acceptance")
            .unwrap();
        assert_eq!(ac.line, 15);
    }

    /// BMAD epics: `**Acceptance Criteria:**` followed by Given/When/Then
    /// paragraphs, no list.
    #[test]
    fn given_paragraphs_under_a_label() {
        let doc = Doc::parse(
            "# Story 1.1: Sign in\n\nAs a user I sign in.\n\n**Acceptance Criteria:**\n\n**Given** a user\n**When** they sign in\n**Then** they see home\n\n**Given** a bad password\n**When** they sign in\n**Then** they see an error\n",
        );
        let b = intent_body(&doc, "T", "s.md", None, false, None).0;
        assert_eq!(acs(&b).len(), 2, "{b}");
        assert!(b.contains("ac1: Given a user When they sign in Then they see home"));
    }

    /// BMAD stories: `**AC1 — title.** Given …` paragraphs, or
    /// a bold AC line with its Given/When/Then paragraph below; a numbered
    /// list of test notes in the same section is not taken.
    #[test]
    fn bold_ac_paragraphs() {
        let doc = Doc::parse(
            "# Story\n\n## Acceptance Criteria\n\n**AC1 — Manifest storage.** Given a Run, when stored,\nthen it has an ID.\n\n**AC2 — the validator accepts tools.**\n\n**Given** a request with tools\n**When** validated\n**Then** it passes\n\nNotes:\n\n1. `router.test.ts:190` changes\n",
        );
        let b = intent_body(&doc, "T", "s.md", None, false, None).0;
        assert_eq!(
            acs(&b),
            [
                "Manifest storage. Given a Run, when stored, then it has an ID.",
                "the validator accepts tools. Given a request with tools When validated Then it passes"
            ],
            "{b}"
        );
    }

    #[test]
    fn decisions_split_sub_sections_and_keys_stay_unique() {
        let root = tmp("sections");
        let _rm = Rm(root.clone());
        write(
            &root,
            "c.md",
            "# Constitution\n\n## Core Principles\n\n### I. Library first\nEvery feature starts as a library.\nTested alone.\n\n### II. Test first\nTests come first.\n\n#### Detail\nRed, green, refactor.\n\n## Governance\n\nAmendments need a PR.\nAnd a version bump.\n\n### Rationale\nOne.\nTwo.\n\n## Other\n\n### Rationale\nThree.\nFour.\n",
        );
        let mut c = Ctx::new(&root);
        c.decisions_by_section(&root.join("c.md"), "Principle", "constitution");
        let got: Vec<(&str, &str)> = c
            .out
            .iter()
            .map(|i| (i.title.as_str(), i.source.split('#').next().unwrap()))
            .collect();
        assert_eq!(
            got,
            [
                (
                    "Principle: I. Library first",
                    "c.md@Core Principles/I. Library first"
                ),
                (
                    "Principle: II. Test first",
                    "c.md@Core Principles/II. Test first"
                ),
                ("Principle: Governance", "c.md@Governance"),
                ("Principle: Rationale", "c.md@Governance/Rationale"),
                ("Principle: Rationale", "c.md@Other/Rationale"),
            ]
        );
        assert!(
            c.out[1].body.contains("#### Detail\nRed, green"),
            "deeper sections fold in"
        );
        c.push(Kind::Decision, "a".into(), "x".into(), "f.md", "k", &[]);
        c.push(Kind::Decision, "b".into(), "y".into(), "f.md", "k", &[]);
        assert!(c.out[c.out.len() - 1].source.starts_with("f.md@k~2#"));
        // A file is read once, even through a second path.
        assert!(c.read(&root.join("c.md")).is_none());
    }

    #[test]
    fn bmad_nested_planning_folders_and_epic_headings() {
        let tmp = tmp("bmad");
        let _rm = Rm(tmp.clone());
        let pa = tmp.join("_bmad-output/planning-artifacts");
        std::fs::create_dir_all(pa.join("architecture/arch-x/reviews")).unwrap();
        std::fs::create_dir_all(pa.join("prds/prd-x")).unwrap();
        std::fs::write(
            pa.join("architecture/arch-x/ARCHITECTURE-SPINE.md"),
            "# Architecture\n\n## Storage\n\nOne SQLite file.\nIt is rebuildable.\n\n## Transport\n\nStdio only.\nNo sockets.\n",
        )
        .unwrap();
        std::fs::write(
            pa.join("architecture/arch-x/reviews/review.md"),
            "# Review\n\n## Finding\n\nIgnored.\n",
        )
        .unwrap();
        std::fs::write(
            pa.join("prds/prd-x/prd.md"),
            "# PRD: Thing\n\nPeople need a thing.\n",
        )
        .unwrap();
        std::fs::write(
            pa.join("epics.md"),
            "# Epics\n\n## Epic List\n\n- one\n\n## Epic 1: First\n\nDo the first.\n\n### Story 1.1: Sign in\n\n**Acceptance Criteria:**\n\n**Given** a user\n**When** they sign in\n**Then** home\n",
        )
        .unwrap();
        let mut c = Ctx::new(&tmp);
        bmad(&mut c);
        let got: Vec<(Kind, &str)> = c.out.iter().map(|i| (i.kind, i.title.as_str())).collect();
        assert!(
            got.contains(&(Kind::Decision, "Architecture: Storage")),
            "{got:?}"
        );
        assert!(
            got.contains(&(Kind::Decision, "Architecture: Transport")),
            "{got:?}"
        );
        assert!(
            got.iter()
                .any(|(k, t)| *k == Kind::Intent && t.contains("Thing")),
            "{got:?}"
        );
        assert!(got.contains(&(Kind::Intent, "1: First")), "{got:?}");
        let epic = c.out.iter().find(|i| i.title == "1: First").unwrap();
        assert!(
            !epic.body.contains("ac1"),
            "story ACs stay with the story: {}",
            epic.body
        );
        assert!(
            !got.iter()
                .any(|(_, t)| t.contains("Finding") || *t == "List"),
            "{got:?}"
        );
    }

    /// A BMAD 6.12 repo: output in docs/_bmad from
    /// the config, a tracker, companions, ADRs elsewhere, change proposals,
    /// a deferral ledger and customisations.
    fn bmad_v6_like(root: &Path) {
        write(
            root,
            "_bmad/bmm/config.yaml",
            "planning_artifacts: \"{project-root}/docs/_bmad/planning-artifacts\"\nimplementation_artifacts: \"{project-root}/docs/_bmad/implementation-artifacts\"\noutput_folder: \"{project-root}/docs/_bmad\"\n",
        );
        write(
            root,
            "_bmad/_config/files-manifest.csv",
            "type,name,module,path,hash\n\"md\",\"x\",\"core\",\"core/x.md\",\"h\"\n\"py\",\"s\",\"scripts\",\"scripts/s.py\",\"h\"\n",
        );
        write(root, "_bmad/core/x.md", "# x\n");
        write(root, "_bmad/scripts/s.py", "print()\n");
        write(root, "_bmad/docs-archive/old-prd.md", "# Old PRD\n");
        write(
            root,
            "_bmad/custom/bmad-build.toml",
            "# Review rules for this repo.\n# Two layers always run.\n\n[workflow]\nreview = \"always\"\n\n[[workflow.review_layers]]\nname = \"edge\"\n\n[[workflow.review_layers]]\nname = \"ux\"\n",
        );
        write(
            root,
            "_bmad/custom/config.user.toml",
            "[me]\nname = \"x\"\n",
        );
        let ia = "docs/_bmad/implementation-artifacts";
        write(
            root,
            &format!("{ia}/sprint-status.yaml"),
            "# big comment\ngenerated: x\ndevelopment_status:\n  epic-1: done\n  1-1-sign-in: done\n  1-2-sign-out: review  # in review\n  1-3-missing: backlog\n  epic-1-retrospective: optional\nstory_notes:\n  1-1-sign-in: x\n",
        );
        write(
            root,
            &format!("{ia}/1-1-sign-in.md"),
            "# Story X-1.1: Sign in\n\n## Story\n\nUsers sign in.\n\n## Acceptance Criteria\n\n1. Given a user, when they sign in, then they see home\n",
        );
        write(
            root,
            &format!("{ia}/1-2-sign-out.md"),
            "---\ntitle: 'X-1.2: Sign out'\nstatus: 'done'\n---\n\n## Intent\n\nUsers sign out.\n\n## Tasks & Acceptance\n\n**Acceptance Criteria:**\n- Given a session, when they sign out, then it ends\n",
        );
        write(
            root,
            &format!("{ia}/1-4-untracked.md"),
            "# Story X-1.4: Untracked\n\n## Acceptance Criteria\n\n- Given x, then y\n",
        );
        write(
            root,
            &format!("{ia}/1-1-findings.md"),
            "# X-1.1 findings\n\n## Open findings\n\n- F-1 a finding\n",
        );
        write(
            root,
            &format!("{ia}/deferred-work.md"),
            "# Deferred Work\n\n## Deferred from: code review of 1-1 (2026-07-02)\n\n- ~~Bodies are not size-bounded in the adapter.~~\n  **CLOSED 2026-08-13** by ADR 0004.\n- Destructive confirmation uses a local dialog\n  rather than a server-minted token. The owner decides.\n",
        );
        let pa = "docs/_bmad/planning-artifacts";
        write(
            root,
            &format!("{pa}/epics.md"),
            "# Epics\n\n## Epic 1: Accounts\n\nPeople have accounts.\n",
        );
        write(
            root,
            &format!("{pa}/sprint-change-proposal-2026-11-23-pg-net.md"),
            "---\ntitle: \"Sprint Change Proposal: close pg_net\"\nstatus: \"approved\"\n---\n\n# Sprint Change Proposal: close pg_net\n\n## 1. Issue summary\n\nThe API roles reach pg_net.\n\n## 2. Impact analysis\n\nLots of detail that is not the ruling.\n\n## 3. Recommended approach\n\nClose them in a small story (R-1).\n",
        );
        write(
            root,
            &format!("{pa}/superseded/sprint-change-proposal-old.md"),
            "# Sprint Change Proposal: old\n\n## Recommended approach\n\nOld.\n",
        );
        write(
            root,
            "docs/_bmad/pivot/course-correction-surface.md",
            "# Course Correction: Surface\n\n## 3. Accepted Decisions\n\nThe surface is the web app.\nThe engine is the worker.\n",
        );
        let adrs = "docs/decision-records/adrs";
        write(
            root,
            &format!("{adrs}/0001-surface.md"),
            "# ADR 0001: Surface\n\nStatus: Superseded by ADR 0003\n\n## Context\n\nx\n",
        );
        write(
            root,
            &format!("{adrs}/0002-runtime.md"),
            "# ADR 0002: Runtime\n\nStatus: Accepted\n\nSupersedes: ADR 0001 only for runtime platform direction\n",
        );
        write(
            root,
            &format!("{adrs}/0003-surface-again.md"),
            "# ADR 0003: Surface again\n\nStatus: Accepted\n",
        );
        write(
            root,
            "node_modules/pkg/adr/0001-dep.md",
            "# ADR 0001: Dependency\n",
        );
    }

    #[test]
    fn bmad_v6_layout() {
        let root = tmp("bmad-v6");
        let _rm = Rm(root.clone());
        bmad_v6_like(&root);
        let mut c = Ctx::new(&root);
        let scaffold = bmad(&mut c);
        let by_title = |t: &str| {
            c.out.iter().find(|i| i.title == t).unwrap_or_else(|| {
                panic!(
                    "{t}: {:#?}",
                    c.out.iter().map(|i| &i.title).collect::<Vec<_>>()
                )
            })
        };
        // Gap 1: folders come from the config.
        assert_eq!(
            c.folders,
            [
                "docs/_bmad",
                "docs/_bmad/planning-artifacts",
                "docs/_bmad/implementation-artifacts"
            ]
        );
        // Gaps 5 and 6: tracker status, front matter status wins.
        let s11 = by_title("X-1.1: Sign in");
        assert!(
            s11.source
                .starts_with("docs/_bmad/implementation-artifacts/1-1-sign-in.md#")
        );
        assert!(
            s11.tags.contains(&"status-done".to_string()),
            "{:?}",
            s11.tags
        );
        assert!(s11.tags.contains(&"story".to_string()));
        let s12 = by_title("X-1.2: Sign out");
        assert!(
            s12.tags.contains(&"status-done".to_string()),
            "{:?}",
            s12.tags
        );
        assert!(s12.body.contains("ac1: Given a session"), "{}", s12.body);
        assert!(
            by_title("1: Accounts")
                .tags
                .contains(&"status-done".to_string())
        );
        assert_eq!(
            c.untracked,
            ["docs/_bmad/implementation-artifacts/1-4-untracked.md"]
        );
        assert!(c.tracker.contains_key("1-3-missing"));
        assert!(!c.used_keys.contains("1-3-missing"));
        // Gap 9: companions are skipped.
        assert_eq!(
            c.skipped,
            ["docs/_bmad/implementation-artifacts/1-1-findings.md"]
        );
        // Gap 7: ADRs found outside docs/adr, with full supersession only.
        let a1 = "docs/decision-records/adrs/0001-surface.md";
        assert_eq!(by_title("ADR 0003: Surface again").replaces, [a1]);
        assert!(by_title("ADR 0002: Runtime").replaces.is_empty());
        assert!(
            by_title("ADR 0001: Surface")
                .tags
                .contains(&"status-superseded".to_string())
        );
        assert!(!c.out.iter().any(|i| i.title.contains("Dependency")));
        // Gap 8: proposals, course corrections and deferrals.
        let cp = by_title("Change proposal: close pg_net");
        assert!(
            cp.body.contains("Close them in a small story"),
            "{}",
            cp.body
        );
        assert!(!cp.body.contains("Lots of detail"), "{}", cp.body);
        assert!(cp.tags.contains(&"status-approved".to_string()));
        assert!(
            by_title("Course correction: Surface")
                .body
                .contains("The engine is the worker.")
        );
        assert!(!c.out.iter().any(|i| i.title.contains("old")));
        let d1 = by_title("Deferred: Bodies are not size-bounded in the adapter");
        assert!(d1.tags.contains(&"status-done".to_string()));
        let d2 = by_title(
            "Deferred: Destructive confirmation uses a local dialog rather than a server-minted token",
        );
        assert!(d2.tags.contains(&"status-open".to_string()));
        assert!(
            d2.body.contains("Deferred from: code review of 1-1"),
            "{}",
            d2.body
        );
        // Gap 10: customisations imported, kept by cleanup.
        let custom: Vec<&str> = c
            .out
            .iter()
            .filter(|i| i.tags.iter().any(|t| t == "bmad-custom"))
            .map(|i| i.title.as_str())
            .collect();
        assert_eq!(
            custom,
            [
                "BMAD customisation bmad-build: workflow",
                "BMAD customisation bmad-build: workflow.review_layers",
                "BMAD customisation bmad-build: workflow.review_layers",
            ]
        );
        assert_eq!(c.kept, ["_bmad/custom", "_bmad/docs-archive"]);
        assert!(scaffold.contains(&"_bmad/core".to_string()), "{scaffold:?}");
        assert!(
            scaffold.contains(&"_bmad/scripts".to_string()),
            "{scaffold:?}"
        );
        assert!(!scaffold.contains(&"_bmad".to_string()), "{scaffold:?}");
    }

    /// A leading `---` that is a Markdown rule is not front matter.
    #[test]
    fn a_leading_rule_is_not_front_matter() {
        let doc =
            Doc::parse("---\n\n# Billing PRD\n\nWe bill: monthly.\n\n---\n## Goals\n\n- Fast\n");
        assert!(doc.fm.is_empty(), "{:?}", doc.fm);
        assert_eq!(title_of(&doc, "prd"), "Billing PRD");
        let doc = Doc::parse("---\ntitle: X\n---\n\nBody\n");
        assert_eq!(doc.fm["title"], "X");
    }

    /// A SpecKit repo laid out as the current release writes it.
    #[test]
    fn speckit_realistic_layout() {
        let root = tmp("speckit");
        let _rm = Rm(root.clone());
        write(
            &root,
            ".specify/memory/constitution.md",
            "# Ledger Constitution\n\n## Core Principles\n\n### I. Library-First\nEvery feature starts as a library.\nLibraries are self-contained.\n\n### II. Test-First (NON-NEGOTIABLE)\nTDD is mandatory.\nRed, green, refactor.\n\n## Additional Constraints\n\nRust only.\nNo network calls.\n\n## Governance\n\nThe constitution wins.\nAmendments need a PR.\n\n**Version**: 1.0.0 | **Ratified**: 2026-01-01\n",
        );
        write(&root, ".specify/scripts/bash/common.sh", "#!/bin/sh\n");
        write(
            &root,
            ".specify/templates/spec-template.md",
            "# Feature Specification: [FEATURE NAME]\n",
        );
        write(&root, ".specify/feature.json", "{}\n");
        let spec = "# Feature Specification: CSV export\n\n**Feature Branch**: `001-csv-export`\n**Created**: 2026-01-02\n**Status**: Draft\n**Input**: User description: \"Export rows as CSV\"\n\n## Clarifications\n\n### Session 2026-01-03\n\n- Q: Which delimiter? → A: Comma\n\n## User Scenarios & Testing *(mandatory)*\n\n### User Story 1 - Export rows (Priority: P1)\n\nA user exports rows.\n\n**Acceptance Scenarios**:\n\n1. **Given** rows, **When** export, **Then** a CSV downloads\n\n## Requirements *(mandatory)*\n\n### Functional Requirements\n\n- **FR-001**: System MUST write a header row\n- **FR-002**: System MUST quote fields [NEEDS CLARIFICATION: always or when needed?]\n";
        write(&root, "specs/001-csv-export/spec.md", spec);
        write(
            &root,
            "specs/001-csv-export/tasks.md",
            "# Tasks: CSV export\n\n## Phase 1\n\n- [X] T001 Create module\n- [x] T002 [P] Write test\n- [ ] T003 Wire CLI\n",
        );
        write(
            &root,
            "specs/001-csv-export/plan.md",
            "# Implementation Plan: CSV export\n\n## Summary\n\nA writer module.\nStreams rows.\n\n## Technical Context\n\n**Language/Version**: Rust 1.85\n**Storage**: none\n",
        );
        write(
            &root,
            "specs/001-csv-export/checklists/requirements.md",
            "# Checklist\n\n- [x] CHK001 No details\n",
        );
        write(
            &root,
            "specs/001-csv-export/contracts/export.yaml",
            "openapi: 3.0.0\n",
        );
        write(
            &root,
            "specs/002-old/spec.md",
            "# Feature Specification: Old\n\n**Status**: Superseded by ADR 0001\n\n## User Scenarios & Testing\n\nOld.\n",
        );
        write(&root, "specs/002-old/tasks.md", "- [ ] T001 never done\n");
        write(
            &root,
            "docs/adr/0001-csv.md",
            "# ADR 0001: CSV\n\nStatus: Accepted\n",
        );
        write(&root, ".claude/commands/speckit.plan.md", "plan\n");
        write(
            &root,
            ".claude/commands/specify.md",
            "Run .specify/scripts/bash/create.sh\n",
        );
        write(&root, ".claude/commands/plan.md", "my own plan command\n");
        write(&root, ".agents/skills/speckit-plan/SKILL.md", "x\n");
        write(&root, ".gemini/commands/speckit.specify.toml", "x\n");
        let mut c = Ctx::new(&root);
        let scaffold = speckit(&mut c);
        let titles: Vec<&str> = c.out.iter().map(|i| i.title.as_str()).collect();
        // Principles under one H2 split per H3; the other H2s stay whole.
        for t in [
            "Principle: I. Library-First",
            "Principle: II. Test-First (NON-NEGOTIABLE)",
            "Principle: Additional Constraints",
            "Principle: Governance",
            "Which delimiter? Comma",
            "always or when needed?",
            "Plan 001-csv-export: Summary",
            "ADR 0001: CSV",
            "API contract export.yaml",
        ] {
            assert!(titles.contains(&t), "{t}: {titles:?}");
        }
        let csv = c.out.iter().find(|i| i.title == "CSV export").unwrap();
        assert!(
            csv.tags.contains(&"status-in-progress".to_string()),
            "{:?}",
            csv.tags
        );
        assert!(
            csv.body.contains("Status: in-progress (tasks.md 2/3)"),
            "{}",
            csv.body
        );
        assert_eq!(acs(&csv.body).len(), 3, "{}", csv.body);
        let old = c.out.iter().find(|i| i.title == "Old").unwrap();
        assert!(
            old.tags.contains(&"status-dropped".to_string()),
            "{:?}",
            old.tags
        );
        assert!(!titles.iter().any(|t| t.contains("CHK001")));
        assert_eq!(
            scaffold,
            [
                ".agents/skills/speckit-plan",
                ".claude/commands/specify.md",
                ".claude/commands/speckit.plan.md",
                ".gemini/commands/speckit.specify.toml",
                ".specify/feature.json",
                ".specify/scripts",
                ".specify/templates",
            ]
        );
        assert_eq!(
            tasks_status("- [x] a\n- [X] b\n").as_deref(),
            Some("done (tasks.md 2/2)")
        );
    }

    #[test]
    fn adr_refs_only_full_supersession() {
        assert_eq!(adr_refs("ADR 0002 and ADR 0003"), Some(vec![2, 3]));
        assert_eq!(adr_refs("[ADR-4](0004-x.md), 5"), Some(vec![4, 5]));
        assert_eq!(
            adr_refs("ADR 0001 only for runtime platform direction"),
            None
        );
        assert_eq!(adr_number(Path::new("adr-012-x.md")), Some(12));
    }

    #[test]
    fn code_fences_hide_headings() {
        let s = sections("# A\n```\n# not a heading\n```\n## B\nx\n", 0);
        assert_eq!(
            s.iter().map(|s| s.head.as_str()).collect::<Vec<_>>(),
            ["", "A", "B"]
        );
    }
}
