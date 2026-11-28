//! `ktb import --from bmad|speckit`: turn another framework's documents
//! into Ktesio Build records. Specs, PRDs, epics and stories become intents with
//! acceptance checks; architecture, ADRs, research and the constitution
//! become decisions; answered clarifications become decisions and open
//! ones questions; API contracts become contracts. Every record keeps a
//! `source` (`path#hash`), so a re-import skips what it has and supersedes
//! what changed. Rust only: no model tokens.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ktesio_model::{Error, Kind, Record, RecordArgs, Repo, Result};
use serde::Serialize;
use xxhash_rust::xxh3::xxh3_64;

const BODY_MAX: usize = 1_800;
const ACS_MAX: usize = 20;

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
}

#[derive(Debug, Default, Serialize)]
pub struct ImportOut {
    pub from: String,
    pub dry_run: bool,
    pub items: Vec<Item>,
    pub counts: BTreeMap<String, usize>,
    /// Framework scaffolding (agents, commands, templates); removed only with --cleanup.
    pub scaffolding: Vec<String>,
    pub removed: bool,
}

struct Section {
    level: usize,
    head: String,
    body: Vec<String>,
    /// 1-based file line of the heading (front matter lines for the preamble);
    /// body line `i` is at `line + 1 + i`.
    line: usize,
}

/// A parsed Markdown file: front matter scalars and heading sections.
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

fn sections(text: &str, skip: usize) -> Vec<Section> {
    let mut v = vec![Section {
        level: 0,
        head: String::new(),
        body: vec![],
        line: skip,
    }];
    let mut fence = false;
    for (i, l) in text.lines().enumerate() {
        if l.trim_start().starts_with("```") {
            fence = !fence;
        }
        let hashes = l.chars().take_while(|c| *c == '#').count();
        if !fence && (1..=6).contains(&hashes) && l[hashes..].starts_with(' ') {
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
    (matches!(after.trim(), "" | ":") && !label.is_empty() && label.len() <= 80).then_some(label)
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
        if t.is_empty() || t.starts_with("```") || t.starts_with('|') || pseudo(t).is_some() {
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

/// Blank-line separated paragraphs (list markers stripped), skipping quotes,
/// tables, fences, HTML and pseudo-headings: `(text, body index)`.
fn paragraphs(lines: &[String]) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = Vec::new();
    let mut cur: Option<(String, usize)> = None;
    let mut fence = false;
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.starts_with("```") {
            fence = !fence;
            continue;
        }
        let skip = fence || t.starts_with(['>', '|', '<']) || pseudo(t).is_some() || t == "---";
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
const AC_MAX: usize = 240;

fn ac_like(h: &str) -> bool {
    let h = h.to_ascii_lowercase();
    AC_HEADS.iter().any(|k| h.contains(k))
}

/// `AC1 — text`, `AC 2: text`, `AC-3 text`: the text after the id.
fn ac_id(h: &str) -> Option<&str> {
    if h.len() < 3 || !h.is_char_boundary(2) || !h[..2].eq_ignore_ascii_case("ac") {
        return None;
    }
    let rest = h[2..].trim_start_matches([' ', '-', '#']);
    let d = rest.chars().take_while(char::is_ascii_digit).count();
    let rest = &rest[d..];
    (d > 0 && !rest.starts_with(|c: char| c.is_ascii_alphanumeric())).then(|| {
        rest.trim_start_matches([' ', ':', '-', '—', '–', '.', ')'])
            .trim()
    })
}

/// Acceptance checks, `(text, file line)`, in document order: `AC1 …`
/// sub-headings (heading plus its Given/When/Then), and list items (or
/// `Given …` paragraphs) under acceptance-like headings or bold labels such
/// as `**Acceptance Scenarios**:`.
fn checks(secs: &[Section]) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for s in secs {
        let at = |i: usize| s.line + 1 + i;
        if let Some(rest) = ac_id(&s.head) {
            let p = paragraphs(&s.body)
                .into_iter()
                .next()
                .map(|p| p.0)
                .unwrap_or_default();
            let t = match (rest.is_empty(), p.is_empty()) {
                (_, true) => s.head.clone(),
                (true, false) => p,
                (false, false) => format!("{rest} — {p}"),
            };
            out.push((t, s.line));
            continue;
        }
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
            .filter(|b| b.0.is_some_and(ac_like))
            .map(|b| (b.1, b.2))
            .collect();
        let picked = if !picked.is_empty() {
            picked
        } else if ac_like(&s.head) {
            vec![(0, s.body.len())]
        } else {
            continue;
        };
        for (a, b) in picked {
            let lines = &s.body[a..b];
            let mut found = items(lines);
            if found.is_empty() {
                found = paragraphs(lines)
                    .into_iter()
                    .filter(|(p, _)| p.to_ascii_lowercase().starts_with("given"))
                    .collect();
            }
            out.extend(found.into_iter().map(|(t, i)| (t, at(a + i))));
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|(t, _)| seen.insert(t.clone()));
    out
}

/// An intent from a spec-like document: summary plus `acN:` checks.
fn intent_body(doc: &Doc, src: &str, status: Option<&str>) -> String {
    let secs = &doc.secs;
    let summary = secs
        .iter()
        .find(|s| {
            let h = s.head.to_ascii_lowercase();
            [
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
    let acs = checks(secs);
    let mut b = summary;
    if !acs.is_empty() {
        b.push_str("\n\nAcceptance checks:\n");
        for (i, (a, line)) in acs.iter().take(ACS_MAX).enumerate() {
            let a = if a.len() > AC_MAX {
                format!("{} (line {line})", clip(a, AC_MAX))
            } else {
                a.clone()
            };
            b.push_str(&format!("ac{}: {a}\n", i + 1));
        }
        if acs.len() > ACS_MAX {
            b.push_str(&format!("({} more in {src})\n", acs.len() - ACS_MAX));
        }
    }
    if let Some(st) = status {
        b.push_str(&format!("\nStatus: {st}"));
    }
    b.push_str(&format!("\nFull text: {src}"));
    b
}

/// `done`, `in-progress`, `open` or `dropped` from a framework's status word.
fn norm_status(raw: &str) -> Option<&'static str> {
    let s = raw
        .trim()
        .trim_matches(['`', '*', '\'', '"', '_'])
        .to_ascii_lowercase();
    let any = |ks: &[&str]| ks.iter().any(|k| s.starts_with(k));
    if any(&[
        "superseded",
        "cancel",
        "withdrawn",
        "rejected",
        "obsolete",
        "retired",
        "dropped",
        "abandoned",
        "deprecated",
        "won't",
        "wont",
    ]) {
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
        "hold",
        "on-hold",
        "blocked",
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

struct Ctx<'a> {
    root: &'a Path,
    out: Vec<Item>,
    /// Files already read (canonical), so a symlinked or twice-listed file
    /// is imported once.
    seen: std::collections::HashSet<PathBuf>,
    /// Source locations used so far, to keep `path@key` unique.
    locs: BTreeMap<String, usize>,
    /// Newest modification time of the files read, seconds since the epoch.
    newest: u64,
}

impl<'a> Ctx<'a> {
    fn new(root: &'a Path) -> Self {
        Ctx {
            root,
            out: Vec::new(),
            seen: Default::default(),
            locs: BTreeMap::new(),
            newest: 0,
        }
    }

    fn rel(&self, p: &Path) -> String {
        p.strip_prefix(self.root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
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
        if title.trim().is_empty() || body.trim().is_empty() {
            return;
        }
        let h = xxh3_64(format!("{key}\0{body}").as_bytes());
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
        self.out.push(Item {
            kind,
            title,
            source: format!("{at}#{:08x}", h as u32),
            state: "new",
            id: String::new(),
            old: String::new(),
            body,
            tags,
        });
    }

    /// One intent for a spec, PRD or story; `status` overrides the file's own.
    fn spec_like(&mut self, p: &Path, tag: &str) {
        self.spec_with(p, tag, None);
    }

    fn spec_with(&mut self, p: &Path, tag: &str, status: Option<String>) {
        let Some(text) = self.read(p) else {
            return;
        };
        let src = self.rel(p);
        let doc = Doc::parse(&text);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("spec");
        let fallback = p
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|s| s.to_str())
            .filter(|_| stem == "spec")
            .unwrap_or(stem);
        // The file's own status (front matter, a Status: line) wins.
        let status = doc.status().or(status);
        let mut tags = vec![tag.to_string()];
        if let Some(t) = doc.fm.get("type").and_then(|t| status_tag(t)) {
            tags.push(t.replacen("status-", "type-", 1));
        }
        if let Some(n) = status.as_deref().and_then(norm_status) {
            tags.push(format!("status-{n}"));
        }
        self.push_tags(
            Kind::Intent,
            title_of(&doc, fallback),
            intent_body(&doc, &src, status.as_deref()),
            &src,
            "",
            tags,
        );
        self.clarifications(&doc.secs, &text, &src, tag);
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
        let mut tags = vec![tag.to_string()];
        tags.extend(doc.status().as_deref().and_then(status_tag));
        self.push_tags(
            Kind::Decision,
            title_of(&doc, stem),
            format!("{body}\n\nSource: {src}"),
            &src,
            "",
            tags,
        );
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

    /// `## Epic N: title` sections in one file, one intent each. Story
    /// sections inside an epic are left to the story files.
    fn epics_file(&mut self, p: &Path) -> usize {
        let Some(text) = self.read(p) else {
            return 0;
        };
        let src = self.rel(p);
        let doc = Doc::parse(&text);
        let secs = &doc.secs;
        let before = self.out.len();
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
            let sub = Doc {
                fm: BTreeMap::new(),
                secs: std::iter::once(copy(s, 1))
                    .chain(
                        secs[i + 1..]
                            .iter()
                            .take_while(|x| x.level > 2)
                            .filter(|x| !x.head.to_ascii_lowercase().starts_with("story"))
                            .map(|x| copy(x, x.level)),
                    )
                    .collect(),
            };
            self.push(
                Kind::Intent,
                title_of(&sub, &s.head),
                intent_body(&sub, &src, None),
                &src,
                &s.head,
                &["bmad", "epic"],
            );
        }
        self.out.len() - before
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

fn speckit(c: &mut Ctx) -> Vec<String> {
    let root = c.root.to_path_buf();
    let constitution = root.join(".specify/memory/constitution.md");
    if constitution.is_file() {
        c.decisions_by_section(&constitution, "Principle", "constitution");
    }
    for f in dirs(&root.join("specs")) {
        let spec = f.join("spec.md");
        if spec.is_file() {
            c.spec_like(&spec, "speckit");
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
    }
    let mut scaffold: Vec<String> = [".specify/scripts", ".specify/templates"]
        .iter()
        .filter(|p| root.join(p).exists())
        .map(|s| s.to_string())
        .collect();
    for d in [
        ".claude/commands",
        ".github/prompts",
        ".codex/prompts",
        ".cursor/commands",
    ] {
        for e in std::fs::read_dir(root.join(d))
            .into_iter()
            .flatten()
            .flatten()
        {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("speckit") {
                scaffold.push(format!("{d}/{n}"));
            }
        }
    }
    scaffold
}

fn bmad(c: &mut Ctx) -> Vec<String> {
    let root = c.root.to_path_buf();
    // v4 keeps docs/; v6 writes _bmad-output/{planning,implementation}-artifacts.
    let mut docs: Vec<PathBuf> = vec![root.join("docs")];
    for d in [
        "_bmad-output/planning-artifacts",
        "_bmad-output/implementation-artifacts",
        "_bmad-output",
    ] {
        if root.join(d).is_dir() {
            docs.push(root.join(d));
        }
    }
    for d in &docs {
        for p in md_files(d) {
            let n = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if n.starts_with("prd") || n.contains("product-brief") || n.starts_with("spec") {
                c.spec_like(&p, "bmad");
            } else if n.starts_with("architecture") || n.contains("tech-spec") {
                c.decisions_by_section(&p, "Architecture", "bmad");
            } else if n.starts_with("epics") {
                c.epics_file(&p);
            } else if n.starts_with("story")
                || n.chars().next().is_some_and(|ch| ch.is_ascii_digit())
                    && n.contains('.')
                    && d.ends_with("implementation-artifacts")
            {
                c.spec_like(&p, "bmad");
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
                    _ => c.spec_like(&p, "bmad"),
                }
            }
        }
    }
    // BMAD 6.12+ keeps each planning artifact in a folder of its own:
    // planning-artifacts/{architecture,prds,briefs}/<name>/<main file>. Only
    // the main file is read, not its reviews, addenda or memlog.
    let planning = root.join("_bmad-output/planning-artifacts");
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
                let n = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !mains.contains(&n.as_str()) {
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
    let mut scaffold: Vec<String> = [".bmad-core", "_bmad", "bmad", "web-bundles"]
        .iter()
        .filter(|p| root.join(p).is_dir())
        .map(|s| s.to_string())
        .collect();
    for d in [
        ".claude/commands",
        ".claude/skills",
        ".github/prompts",
        ".codex/prompts",
        ".cursor/rules",
    ] {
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
    scaffold
}

pub fn detect(root: &Path) -> Option<&'static str> {
    if root.join(".specify").is_dir()
        || root.join("specs").is_dir()
            && dirs(&root.join("specs"))
                .iter()
                .any(|d| d.join("spec.md").is_file())
    {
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

pub fn import(repo: &Repo, from: &str, dry_run: bool, cleanup: bool) -> Result<ImportOut> {
    let mut c = Ctx::new(&repo.root);
    let scaffolding = match from {
        "speckit" => speckit(&mut c),
        "bmad" => bmad(&mut c),
        _ => return Err(Error::usage("--from takes bmad or speckit")),
    };
    let mut items = std::mem::take(&mut c.out);
    if items.is_empty() {
        return Err(Error::usage(format!(
            "found no {from} documents to import here"
        )));
    }
    // Match against earlier imports by source location.
    let (records, _) = repo.load(&Kind::ALL)?;
    let gone: std::collections::BTreeSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let by_loc: BTreeMap<&str, &Record> = records
        .iter()
        .filter(|r| !r.meta.source.is_empty() && !gone.contains(r.meta.id.as_str()))
        .filter_map(|r| r.meta.source.rsplit_once('#').map(|(loc, _)| (loc, r)))
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    items.retain(|i| seen.insert(i.source.clone()));
    for it in &mut items {
        let loc = it.source.rsplit_once('#').map(|x| x.0).unwrap_or("");
        if let Some(r) = by_loc.get(loc) {
            if r.meta.source == it.source {
                it.state = "same";
                it.id = r.meta.id.clone();
            } else {
                it.state = "changed";
                it.old = r.meta.id.clone();
            }
        }
    }
    if !dry_run {
        if !repo.root.join(ktesio_model::KTESIO_DIR).is_dir() {
            return Err(Error::env("no .ktesio/ folder; run `ktb init` first"));
        }
        for it in items.iter_mut().filter(|i| i.state != "same") {
            let r = ktesio_model::record(
                repo,
                RecordArgs {
                    kind: it.kind,
                    title: it.title.clone(),
                    body: it.body.clone(),
                    supersedes: if it.old.is_empty() {
                        vec![]
                    } else {
                        vec![it.old.clone()]
                    },
                    tags: it.tags.clone(),
                    source: it.source.clone(),
                    ..Default::default()
                },
            )?;
            it.id = r.id;
        }
    }
    let mut counts = BTreeMap::new();
    for it in &items {
        *counts
            .entry(format!("{}:{}", it.kind.as_str(), it.state))
            .or_insert(0) += 1;
    }
    let mut removed = false;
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
    Ok(ImportOut {
        from: from.into(),
        dry_run,
        items,
        counts,
        scaffolding,
        removed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn speckit_spec_to_intent() {
        let spec = "# Feature Specification: CSV export\n\n**Feature Branch**: `001-csv`\n\n## User Scenarios & Testing\n\nUsers export their ledger rows as CSV.\n\n### Acceptance Scenarios\n\n1. **Given** rows, **When** export, **Then** a CSV downloads\n2. **Given** no rows, **When** export, **Then** an empty file with headers\n\n## Clarifications\n\n- Q: Which delimiter? → A: Comma\n\nDates use [NEEDS CLARIFICATION: which timezone?]\n";
        let doc = Doc::parse(spec);
        assert_eq!(title_of(&doc, "x"), "CSV export");
        let b = intent_body(&doc, "specs/001-csv/spec.md", None);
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
        let b = intent_body(&doc, "s.md", None);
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

    /// heronis.run 6-19: each AC is its own `### AC1 — …` heading with a
    /// Given/When/Then paragraph, under a `## Acceptance Criteria` that holds
    /// only a quote.
    #[test]
    fn ac_sub_headings_become_checks() {
        let story = "# Story X-6.19: Reclaim\n\n## Story\n\nAs an operator I want slots freed.\n\n## Acceptance Criteria\n\n> All ACs marked (BUILD) run offline.\n\n### AC1 — Reclaim frees the slot (BUILD)\n\n**Given** a completed container\n**When** the run reaches terminal\n**Then** the DO **disposes** it\n\n### AC2: The diagnosis is authored\n\n**Given** an open question, **When** staged, **Then** a runbook exists\n\n## Tasks / Subtasks\n\n- [ ] T1 not a check\n";
        let doc = Doc::parse(story);
        let b = intent_body(&doc, "s.md", None);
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

    /// heronis.run 9-5: hard-wrapped list items keep their continuation
    /// lines; a check still too long is clipped and cites its line.
    #[test]
    fn wrapped_list_items_are_joined() {
        let story = "# Story\n\n## Acceptance Criteria\n\n1. **Given** the tree,\n   **When** reviewed,\n   **Then** three packages are present at exact\n   pins *(AC1)*\n- Given a body, when inspected, then every element\nis enumerated in the one schema literal\n  - and nested detail stays with it\n\nNot part of an item.\n- Given a very long check, when written, then it goes on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on\n";
        let doc = Doc::parse(story);
        let b = intent_body(&doc, "s.md", None);
        let got = acs(&b);
        assert_eq!(
            got[0],
            "Given the tree, When reviewed, Then three packages are present at exact pins *(AC1)*"
        );
        assert_eq!(
            got[1],
            "Given a body, when inspected, then every element is enumerated in the one schema literal and nested detail stays with it"
        );
        assert!(got[2].ends_with("... (line 14)"), "{}", got[2]);
        assert_eq!(got.len(), 3, "{b}");
    }

    /// BMAD quick-flow specs: YAML front matter, `## Tasks & Acceptance`
    /// with `**Execution:**` and `**Acceptance Criteria:**` labels.
    #[test]
    fn front_matter_and_labelled_blocks() {
        let spec = "---\ntitle: 'HACR-14.7: The invite gate replaces Cloudflare Access'\ntype: 'feature'\nstatus: 'in-review'\ncontext:\n  - '{project-root}/x.md'\n---\n\n<frozen-after-approval reason=\"human-owned\">\n\n## Intent\n\n**Problem:** Only Access keeps strangers out.\n\n## Tasks & Acceptance\n\n**Execution:**\n- [x] migration and hook\n\n**Acceptance Criteria:**\n- Given an uninvited address, when sign-up is called, then it is refused.\n- Given an invited address, when it signs up, then the account exists.\n";
        let doc = Doc::parse(spec);
        assert_eq!(doc.fm["type"], "feature");
        assert_eq!(
            title_of(&doc, "14-7-the-invite-gate"),
            "HACR-14.7: The invite gate replaces Cloudflare Access"
        );
        assert_eq!(doc.status().as_deref(), Some("in-review"));
        let b = intent_body(&doc, "s.md", doc.status().as_deref());
        assert!(b.starts_with("Problem: Only Access"), "{b}");
        assert_eq!(acs(&b).len(), 2, "{b}");
        assert!(!b.contains("migration and hook"), "{b}");
        assert!(b.contains("\nStatus: in-review\n"), "{b}");
        assert_eq!(norm_status("in-review"), Some("in-progress"));
        assert_eq!(norm_status("ready-for-dev"), Some("open"));
        assert_eq!(norm_status("Superseded by ADR 0001"), Some("dropped"));
        assert_eq!(norm_status("done"), Some("done"));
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
        let b = intent_body(&doc, "s.md", None);
        assert_eq!(acs(&b).len(), 2, "{b}");
        assert!(b.contains("ac1: Given a user When they sign in Then they see home"));
    }

    #[test]
    fn decisions_split_sub_sections_and_keys_stay_unique() {
        let root = tmp("sections");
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
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bmad_nested_planning_folders_and_epic_headings() {
        let tmp = tmp("bmad");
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
        let _ = std::fs::remove_dir_all(&tmp);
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
