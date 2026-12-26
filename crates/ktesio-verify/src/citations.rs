//! `stale-citation`: a file outside `.ktesio/` that cites a superseded
//! record id (`Story: int-xxxxxx`, `per dec-xxxxxx`), with the live head
//! to cite instead. One pass over each file's bytes; no index, no thread.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ktesio_model::{Config, Error, Kind, Record, Repo, Result, changelog, git, path_matches};
use serde::Serialize;

use crate::check::{Finding, f, ref_doc};

/// One superseded record ID replacement made (or previewed) in a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CitationEdit {
    pub line: usize,
    pub from: String,
    pub to: String,
}

/// One file updated (or previewed) by `ktb check --fix-citations`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FixedFile {
    pub path: String,
    pub edits: Vec<CitationEdit>,
}

/// Output of `ktb check --fix-citations`.
#[derive(Clone, Debug, Default, Serialize)]
pub struct FixCitationsOut {
    pub dry_run: bool,
    pub scope: String,
    pub files: Vec<FixedFile>,
    pub replacements: usize,
}

/// How many ids one finding's message names before "and N more".
const SHOWN: usize = 5;

/// Extensions of files that are never text, skipped before they are opened.
const BINARY: [&str; 26] = [
    "png", "jpg", "jpeg", "gif", "webp", "avif", "ico", "bmp", "tif", "tiff", "pdf", "woff",
    "woff2", "ttf", "otf", "eot", "zip", "gz", "tgz", "xz", "7z", "mp3", "mp4", "mov", "webm",
    "wasm",
];

/// Files that keep the ids they were written with: dated documents, and
/// changelogs, by name or front matter.
fn dated(path: &str, text: &[u8]) -> bool {
    let iso = |s: &str| {
        s.as_bytes().windows(10).any(|w| {
            w.iter().enumerate().all(|(i, b)| match i {
                4 | 7 => *b == b'-',
                _ => b.is_ascii_digit(),
            })
        })
    };
    if path.split('/').any(iso) {
        return true;
    }
    if changelog(path) {
        return true;
    }
    // Front matter (`---` or `+++` on the first line) with a `date` key.
    let head = String::from_utf8_lossy(&text[..text.len().min(4096)]);
    let head = head.trim_start_matches('\u{feff}');
    let mut lines = head.lines();
    let Some(fence) = lines
        .next()
        .map(str::trim_end)
        .filter(|l| *l == "---" || *l == "+++")
    else {
        return false;
    };
    for l in lines.take(60) {
        if l.trim_end() == fence {
            break;
        }
        let t = l.trim_start();
        if t.get(..4).is_some_and(|k| k.eq_ignore_ascii_case("date"))
            && t[4..].trim_start().starts_with([':', '='])
        {
            return true;
        }
    }
    false
}

/// The file's bytes, or none for a binary file (a NUL in its first 8000
/// bytes, read before the rest).
fn text_of(p: &std::path::Path, len: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    let mut text = Vec::with_capacity(len as usize);
    f.by_ref().take(8000).read_to_end(&mut text).ok()?;
    if text.contains(&0) {
        return None;
    }
    f.read_to_end(&mut text).ok()?;
    Some(text)
}

/// Each id in `text` that `want` takes, with the line it is first on, in
/// order. An id is three lowercase letters, `-` and six letters or digits,
/// with no letter, digit, `_` or `-` on either side.
fn cited<'a>(text: &'a [u8], want: &dyn Fn(&str) -> bool) -> Vec<(&'a str, usize)> {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let mut out: Vec<(&str, usize)> = Vec::new();
    let mut line = 1;
    for (i, &b) in text.iter().enumerate() {
        if b == b'\n' {
            line += 1;
            continue;
        }
        if b != b'-' || i < 3 || i + 7 > text.len() {
            continue;
        }
        let s = i - 3;
        if (s > 0 && word(text[s - 1]))
            || !text[s..i].iter().all(u8::is_ascii_lowercase)
            || !text[i + 1..i + 7]
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            || text.get(i + 7).is_some_and(|&c| word(c))
        {
            continue;
        }
        let id = std::str::from_utf8(&text[s..i + 7]).unwrap_or("");
        if want(id) && !out.iter().any(|(x, _)| *x == id) {
            out.push((id, line));
        }
    }
    out
}

struct EligibleFile {
    path: String,
    text: Vec<u8>,
    every: bool,
}

/// Collect all files eligible for citation scanning or autofixing, paired with
/// their raw UTF-8/byte contents and whether every superseded ID (not only
/// `fresh` ones) applies to the file. Respects `.ktesio/`, `BINARY`, `sources`,
/// `[check] keep_citations`, symlinks, `max_file_kb`, binary NUL sniff, and
/// dated/changelog documents.
fn eligible_files<'a>(
    repo: &Repo,
    cfg: &Config,
    records: &'a [Record],
    heads: &HashMap<&'a str, &'a Record>,
    changed: &[String],
    all: bool,
) -> Result<(Vec<EligibleFile>, BTreeSet<&'a str>)> {
    let changed_set: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
    // Ids whose head is a record changed since `HEAD`.
    let fresh: BTreeSet<&str> = heads
        .iter()
        .filter(|(_, h)| changed_set.contains(h.path.as_str()))
        .map(|(&old, _)| old)
        .collect();
    let mut files: BTreeSet<String> = changed.iter().cloned().collect();
    if all || !fresh.is_empty() {
        if ktesio_model::in_git(&repo.root) {
            if let Some(tracked) = ktesio_model::tracked_files_native(&repo.root) {
                files.extend(tracked);
            } else {
                let tracked = git(&repo.root, &["ls-files", "-z"])?;
                files.extend(
                    tracked
                        .split('\0')
                        .filter(|p| !p.is_empty())
                        .map(str::to_string),
                );
            }
        }
    }
    if files.is_empty() {
        return Ok((Vec::new(), fresh));
    }
    let sources: BTreeSet<String> = records
        .iter()
        .flat_map(|r| {
            let src = r.meta.source.split(['@', '#']).next().unwrap_or("").trim();
            [
                (!src.is_empty()).then(|| src.trim_start_matches("./").to_string()),
                ref_doc(repo, &r.meta.tracker),
            ]
        })
        .flatten()
        .collect();
    let max = u64::from(cfg.index.max_file_kb) * 1024;
    let mut out = Vec::new();
    for path in files {
        let ext = path.rsplit_once('.').map_or("", |x| x.1);
        if path.starts_with(".ktesio/")
            || BINARY.iter().any(|b| ext.eq_ignore_ascii_case(b))
            || sources.contains(&path)
            || cfg
                .check
                .keep_citations
                .iter()
                .any(|k| !k.trim().is_empty() && path_matches(k, &path))
        {
            continue;
        }
        let p = repo.root.join(&path);
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if !meta.is_file() || meta.len() > max {
            continue;
        }
        let Some(text) = text_of(&p, meta.len()) else {
            continue;
        };
        if dated(&path, &text) {
            continue;
        }
        let every = all || changed_set.contains(path.as_str());
        out.push(EligibleFile { path, text, every });
    }
    Ok((out, fresh))
}

/// Replace all boundary-delimited superseded record IDs in `text` that `allow`
/// accepts, preserving surrounding bytes and line endings verbatim.
fn replace_ids(
    text: &[u8],
    heads: &HashMap<&str, &Record>,
    allow: &dyn Fn(&str) -> bool,
) -> (Vec<u8>, Vec<CitationEdit>) {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let mut out = Vec::with_capacity(text.len());
    let mut edits = Vec::new();
    let mut line = 1usize;
    let mut i = 0usize;
    while i < text.len() {
        if text[i] == b'\n' {
            line += 1;
            out.push(b'\n');
            i += 1;
            continue;
        }
        if i + 10 <= text.len()
            && text[i + 3] == b'-'
            && (i == 0 || !word(text[i - 1]))
            && text[i..i + 3].iter().all(u8::is_ascii_lowercase)
            && text[i + 4..i + 10]
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && !text.get(i + 10).is_some_and(|&c| word(c))
            && let Ok(id) = std::str::from_utf8(&text[i..i + 10])
            && allow(id)
            && let Some(head) = heads.get(id)
        {
            let to = head.meta.id.as_str();
            out.extend_from_slice(to.as_bytes());
            edits.push(CitationEdit {
                line,
                from: id.to_string(),
                to: to.to_string(),
            });
            i += 10;
            continue;
        }
        out.push(text[i]);
        i += 1;
    }
    (out, edits)
}

/// `stale-citation` findings: one per file that cites a superseded record,
/// naming each id with its first line and its live head.
pub(crate) fn stale_citations(
    repo: &Repo,
    cfg: &Config,
    records: &[Record],
    changed: &[String],
    all: bool,
) -> ktesio_model::Result<Vec<Finding>> {
    let heads = Record::stale_citation_heads(records);
    if heads.is_empty() {
        return Ok(Vec::new());
    }
    let (eligible, fresh) = eligible_files(repo, cfg, records, &heads, changed, all)?;
    let mut out = Vec::new();
    for EligibleFile { path, text, every } in eligible {
        let want = |id: &str| heads.contains_key(id) && (every || fresh.contains(id));
        let hits = cited(&text, &want);
        if hits.is_empty() {
            continue;
        }
        // As the digest cuts it: the file, its first line and that id.
        let (first, line) = hits[0];
        let also: Vec<String> = hits[1..]
            .iter()
            .take(SHOWN - 1)
            .map(|(id, line)| format!("; {id} (line {line}), now {}", heads[*id].meta.id))
            .collect();
        let more = if hits.len() > SHOWN {
            format!("; and {} more", hits.len() - SHOWN)
        } else {
            String::new()
        };
        let mut live: BTreeMap<&str, &Record> = BTreeMap::new();
        for (id, _) in &hits {
            let r = heads[*id];
            live.insert(r.meta.id.as_str(), r);
        }
        let mut hit = f(
            "stale-citation",
            "warn",
            first,
            format!(
                "{path}:{line} cites {first}, now {}{}{more}; cite the live ids, or list the file in `[check] keep_citations`",
                heads[first].meta.id,
                also.concat()
            ),
        )
        .of(live.into_values());
        hit.files = vec![path];
        out.push(hit);
    }
    Ok(out)
}

/// Atomically rewrite stale superseded record IDs in eligible files
/// (`ktb check --fix-citations [--all] [--dry-run]`, int-76wdsa#ac1).
/// Respects `[check] keep_citations`, dated documents/changelogs, imported
/// source/ref docs, `.ktesio/`, symlinks, and binary files.
pub fn fix_citations(
    repo: &Repo,
    cfg: &Config,
    scope: &str,
    dry_run: bool,
) -> Result<FixCitationsOut> {
    let all = match scope {
        "" | "touched" => false,
        "all" => true,
        other => {
            return Err(Error::usage(format!(
                "unknown scope {other:?}; use touched or all"
            )));
        }
    };
    let (records, _) = repo.load(&Kind::ALL)?;
    let heads = Record::stale_citation_heads(&records);
    let mut out = FixCitationsOut {
        dry_run,
        scope: if all { "all" } else { "touched" }.into(),
        files: Vec::new(),
        replacements: 0,
    };
    if heads.is_empty() {
        return Ok(out);
    }
    let changed = crate::changed_files(repo)?;
    let (eligible, fresh) = eligible_files(repo, cfg, &records, &heads, &changed, all)?;
    for EligibleFile { path, text, every } in eligible {
        let allow = |id: &str| heads.contains_key(id) && (every || fresh.contains(id));
        let (updated, edits) = replace_ids(&text, &heads, &allow);
        if edits.is_empty() {
            continue;
        }
        if !dry_run {
            ktesio_model::write_in_repo(&repo.root, &path, &updated)?;
        }
        out.replacements += edits.len();
        out.files.push(FixedFile { path, edits });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_need_a_boundary_on_both_sides() {
        let want = |id: &str| id.starts_with("int-") || id.starts_with("dec-");
        let text = b"Story: int-abc123\nsee dec-xyz789#ac2, (int-abc123)\nx-int-abc124 int-abc1234 int_abc125 Int-abc126 int-abc12\n`dec-q1w2e3`.";
        assert_eq!(
            cited(text, &want),
            [("int-abc123", 1), ("dec-xyz789", 2), ("dec-q1w2e3", 4)]
        );
        // At the first and last byte, and lines counted across CRLF.
        let text = b"int-aaa111 x\r\n\r\nhttps://x.dev/dec-bbb222?a=1\r\nint-ccc333";
        assert_eq!(
            cited(text, &want),
            [("int-aaa111", 1), ("dec-bbb222", 3), ("int-ccc333", 4)]
        );
    }

    #[test]
    fn dated_by_name_or_front_matter() {
        assert!(dated("docs/apply/2026-11-20-auth.md", b"x"));
        assert!(dated("docs/2026-11-20/notes.md", b"x"));
        assert!(dated("CHANGELOG.md", b"x"));
        assert!(dated("docs/release-notes.md", b"x"));
        assert!(dated(
            "docs/adr/0003-x.md",
            b"---\ntitle: X\ndate: 2026-11-20\n---\nint-abc123"
        ));
        assert!(dated("docs/x.md", b"+++\ndate = 2026-11-20\n+++\n"));
        assert!(dated(
            "docs/x.md",
            "\u{feff}---\ndate: 2026-11-20\n---\n".as_bytes()
        ));
        // Near misses.
        assert!(!dated(
            "docs/adr/0003-x.md",
            b"---\ntitle: X\n---\ndate: 2026-11-20\n"
        ));
        assert!(!dated("docs/x.md", b"---\nupdated: 2026-11-20\n---\n"));
        assert!(!dated("src/v2026-1-20.rs", b"x"));
        assert!(!dated("docs/history-of-x.md", b"x"));
        assert!(!dated("src/changes.rs", b"x"));
    }
}
