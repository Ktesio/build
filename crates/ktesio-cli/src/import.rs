//! `ktesio import --from bmad|speckit`: turn another framework's documents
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
}

fn sections(text: &str) -> Vec<Section> {
    let mut v = vec![Section {
        level: 0,
        head: String::new(),
        body: vec![],
    }];
    let mut fence = false;
    for l in text.lines() {
        if l.trim_start().starts_with("```") {
            fence = !fence;
        }
        let hashes = l.chars().take_while(|c| *c == '#').count();
        if !fence && (1..=6).contains(&hashes) && l[hashes..].starts_with(' ') {
            v.push(Section {
                level: hashes,
                head: clean(&l[hashes..]),
                body: vec![],
            });
        } else {
            v.last_mut().expect("non-empty").body.push(l.to_string());
        }
    }
    v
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
        if s.len() >= p.len() && s[..p.len()].eq_ignore_ascii_case(p) {
            return s[p.len()..].trim_start_matches([':', ' ', '-', '—']).trim();
        }
    }
    s
}

fn title_of(secs: &[Section], fallback: &str) -> String {
    let h = secs
        .iter()
        .find(|s| s.level == 1)
        .map(|s| s.head.as_str())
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

/// Top-level list items, markdown stripped.
fn items(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| {
            let t = l
                .strip_prefix("- ")
                .or_else(|| l.strip_prefix("* "))
                .or_else(|| {
                    let d = l.chars().take_while(char::is_ascii_digit).count();
                    (d > 0).then(|| l[d..].strip_prefix(". ")).flatten()
                })?;
            let t = t
                .trim_start_matches("[ ] ")
                .trim_start_matches("[x] ")
                .trim_start_matches("[X] ");
            let t = clean(t);
            (!t.is_empty()).then_some(t)
        })
        .collect()
}

fn para(lines: &[String]) -> String {
    let text: Vec<&str> = lines
        .iter()
        .map(|l| l.trim())
        .skip_while(|l| l.is_empty())
        .take_while(|l| !l.is_empty())
        .filter(|l| {
            !l.starts_with('>')
                && !l.starts_with("**Feature Branch")
                && !l.starts_with("**Created")
                && !l.starts_with("**Status")
        })
        .collect();
    clip(&clean(&text.join(" ")), 600)
}

/// An intent from a spec-like document: summary plus `acN:` checks taken
/// from acceptance, criteria and requirement sections.
fn intent_body(secs: &[Section], src: &str) -> String {
    let summary = secs
        .iter()
        .find(|s| {
            let h = s.head.to_ascii_lowercase();
            [
                "summary",
                "overview",
                "goal",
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
    let mut acs = Vec::new();
    for s in secs {
        let h = s.head.to_ascii_lowercase();
        if [
            "acceptance",
            "criteria",
            "functional requirements",
            "success",
        ]
        .iter()
        .any(|k| h.contains(k))
        {
            acs.extend(items(&s.body));
        }
    }
    acs.dedup();
    let mut b = summary;
    if !acs.is_empty() {
        b.push_str("\n\nAcceptance checks:\n");
        for (i, a) in acs.iter().take(ACS_MAX).enumerate() {
            b.push_str(&format!("ac{}: {}\n", i + 1, clip(a, 240)));
        }
        if acs.len() > ACS_MAX {
            b.push_str(&format!("({} more in {src})\n", acs.len() - ACS_MAX));
        }
    }
    b.push_str(&format!("\nFull text: {src}"));
    b
}

fn section_body(s: &Section, src: &str) -> String {
    let t = s.body.join("\n");
    let t = t.trim();
    if t.len() > BODY_MAX {
        format!("{}\n\nFull text: {src}", clip(t, BODY_MAX))
    } else {
        format!("{t}\n\nSource: {src}")
    }
}

struct Ctx<'a> {
    root: &'a Path,
    out: Vec<Item>,
}

impl Ctx<'_> {
    fn rel(&self, p: &Path) -> String {
        p.strip_prefix(self.root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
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
        if title.trim().is_empty() || body.trim().is_empty() {
            return;
        }
        let h = xxh3_64(format!("{key}\0{body}").as_bytes());
        // `path` alone when one record per file, `path@key` for sections.
        let at = if key.is_empty() {
            src_path.to_string()
        } else {
            format!("{src_path}@{}", clip(key, 60))
        };
        self.out.push(Item {
            kind,
            title,
            source: format!("{at}#{:08x}", h as u32),
            state: "new",
            id: String::new(),
            old: String::new(),
            body,
            tags: tags.iter().map(|s| s.to_string()).collect(),
        });
    }

    fn spec_like(&mut self, p: &Path, tag: &str) {
        let Ok(text) = std::fs::read_to_string(p) else {
            return;
        };
        let src = self.rel(p);
        let secs = sections(&text);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("spec");
        let fallback = p
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|s| s.to_str())
            .filter(|_| stem == "spec")
            .unwrap_or(stem);
        self.push(
            Kind::Intent,
            title_of(&secs, fallback),
            intent_body(&secs, &src),
            &src,
            "",
            &[tag],
        );
        self.clarifications(&secs, &text, &src, tag);
    }

    fn clarifications(&mut self, secs: &[Section], text: &str, src: &str, tag: &str) {
        for s in secs
            .iter()
            .filter(|s| s.head.to_ascii_lowercase().starts_with("clarification"))
        {
            for it in items(&s.body) {
                let it = it.trim_start_matches("Q:").trim();
                if let Some((q, a)) = it.split_once("→ A:").or_else(|| it.split_once("-> A:")) {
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

    /// Each H2 (or H3 under a single H2) section becomes a decision.
    fn decisions_by_section(&mut self, p: &Path, prefix: &str, tag: &str) {
        let Ok(text) = std::fs::read_to_string(p) else {
            return;
        };
        let src = self.rel(p);
        let secs = sections(&text);
        let level = if secs.iter().filter(|s| s.level == 2).count() <= 1 {
            3
        } else {
            2
        };
        for s in secs.iter().filter(|s| s.level == level) {
            let lines = s.body.iter().filter(|l| !l.trim().is_empty()).count();
            let h = s.head.to_ascii_lowercase();
            if lines < 2
                || [
                    "table of contents",
                    "change log",
                    "changelog",
                    "introduction",
                    "overview",
                    "next steps",
                ]
                .iter()
                .any(|k| h.contains(k))
            {
                continue;
            }
            let title = if prefix.is_empty() {
                clip(&s.head, 110)
            } else {
                clip(&format!("{prefix}: {}", s.head), 110)
            };
            self.push(
                Kind::Decision,
                title,
                section_body(s, &src),
                &src,
                &s.head,
                &[tag],
            );
        }
    }

    fn whole_decision(&mut self, p: &Path, tag: &str) {
        let Ok(text) = std::fs::read_to_string(p) else {
            return;
        };
        let src = self.rel(p);
        let secs = sections(&text);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("decision");
        let body = clip(text.trim(), BODY_MAX);
        self.push(
            Kind::Decision,
            title_of(&secs, stem),
            format!("{body}\n\nSource: {src}"),
            &src,
            "",
            &[tag],
        );
    }

    fn contract(&mut self, p: &Path, tag: &str) {
        let Ok(text) = std::fs::read_to_string(p) else {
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

    /// `## Epic N: title` sections in one file, one intent each.
    fn epics_file(&mut self, p: &Path) {
        let Ok(text) = std::fs::read_to_string(p) else {
            return;
        };
        let src = self.rel(p);
        let secs = sections(&text);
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
            let sub: Vec<Section> = std::iter::once(Section {
                level: 1,
                head: s.head.clone(),
                body: s.body.clone(),
            })
            .chain(
                secs[i + 1..]
                    .iter()
                    .take_while(|x| x.level > 2)
                    .map(|x| Section {
                        level: x.level,
                        head: x.head.clone(),
                        body: x.body.clone(),
                    }),
            )
            .collect();
            self.push(
                Kind::Intent,
                title_of(&sub, &s.head),
                intent_body(&sub, &src),
                &src,
                &s.head,
                &["bmad", "epic"],
            );
        }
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
                        let before = c.out.len();
                        c.epics_file(&p);
                        if c.out.len() == before {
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
    let mut c = Ctx {
        root: &repo.root,
        out: Vec::new(),
    };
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
            return Err(Error::env("no .ktesio/ folder; run `ktesio init` first"));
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

    #[test]
    fn speckit_spec_to_intent() {
        let spec = "# Feature Specification: CSV export\n\n**Feature Branch**: `001-csv`\n\n## User Scenarios & Testing\n\nUsers export their ledger rows as CSV.\n\n### Acceptance Scenarios\n\n1. **Given** rows, **When** export, **Then** a CSV downloads\n2. **Given** no rows, **When** export, **Then** an empty file with headers\n\n## Clarifications\n\n- Q: Which delimiter? → A: Comma\n\nDates use [NEEDS CLARIFICATION: which timezone?]\n";
        let secs = sections(spec);
        assert_eq!(title_of(&secs, "x"), "CSV export");
        let b = intent_body(&secs, "specs/001-csv/spec.md");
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
        let mut c = Ctx {
            root: &root,
            out: vec![],
        };
        c.clarifications(&secs, spec, "s.md", "speckit");
        let kinds: Vec<(Kind, &str)> = c.out.iter().map(|i| (i.kind, i.title.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (Kind::Decision, "Which delimiter? Comma"),
                (Kind::Question, "which timezone?")
            ]
        );
    }

    #[test]
    fn bmad_nested_planning_folders_and_epic_headings() {
        let tmp = std::env::temp_dir().join(format!("kt-import-bmad-{}", std::process::id()));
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
            "# Epics\n\n## Epic List\n\n- one\n\n## Epic 1: First\n\nDo the first.\n",
        )
        .unwrap();
        let mut c = Ctx {
            root: &tmp,
            out: vec![],
        };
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
        assert!(
            !got.iter()
                .any(|(_, t)| t.contains("Finding") || *t == "List"),
            "{got:?}"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn code_fences_hide_headings() {
        let s = sections("# A\n```\n# not a heading\n```\n## B\nx\n");
        assert_eq!(
            s.iter().map(|s| s.head.as_str()).collect::<Vec<_>>(),
            ["", "A", "B"]
        );
    }
}
