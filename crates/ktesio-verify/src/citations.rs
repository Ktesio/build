//! `stale-citation`: a file outside `.ktesio/` that cites a superseded
//! record id (`Story: int-xxxxxx`, `per dec-xxxxxx`), with the live head
//! to cite instead. One pass over each file's bytes; no index, no thread.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ktesio_model::{Config, Kind, Record, Repo, git, heads, path_matches, same_intent};

use crate::check::{DOC_EXTS, Finding, f, ref_doc};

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
    let name = path.rsplit('/').next().unwrap_or(path);
    let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
    let stem = stem.to_ascii_lowercase();
    let doc = ext.is_empty() || DOC_EXTS.contains(&ext.to_ascii_lowercase().as_str());
    if doc
        && matches!(
            stem.as_str(),
            "changelog"
                | "changes"
                | "history"
                | "news"
                | "releases"
                | "release-notes"
                | "release_notes"
        )
    {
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

/// Superseded intent ids whose live head says the same but for its status
/// (`--state`, a move): every step from the id to the head kept the body,
/// as `status` counts them. A citation of one still holds.
fn restated<'a>(
    heads: &HashMap<String, String>,
    by_id: &HashMap<&'a str, &'a Record>,
) -> BTreeSet<&'a str> {
    let mut out = BTreeSet::new();
    let live: BTreeSet<&str> = heads.values().map(String::as_str).collect();
    for head in live {
        let Some(&h) = by_id.get(head) else {
            continue;
        };
        if h.meta.kind != Kind::Intent {
            continue;
        }
        // Back along `supersedes`, through intents that say what the head says.
        let mut ids: Vec<&Record> = vec![h];
        let mut i = 0;
        while i < ids.len() {
            for old in ids[i]
                .meta
                .supersedes
                .iter()
                .filter_map(|s| by_id.get(s.as_str()))
            {
                if old.meta.kind == Kind::Intent
                    && same_intent(old, h)
                    && !ids.iter().any(|r| r.meta.id == old.meta.id)
                {
                    ids.push(old);
                }
            }
            i += 1;
        }
        out.extend(
            ids[1..]
                .iter()
                .map(|r| r.meta.id.as_str())
                .filter(|id| heads.get(*id).is_some_and(|x| x == head)),
        );
    }
    out
}

/// `stale-citation` findings: one per file that cites a superseded record,
/// naming each id with its first line and its live head. `--all` reads
/// every tracked file; by default, the files changed since `HEAD`, and
/// every tracked file for ids whose head is a record changed since `HEAD`
/// (a re-import or a restatement not yet committed). An intent restated
/// only in status is not superseded here ([`restated`]). Left out: `.ktesio/`,
/// documents a record was imported from or names in `ref` (editing them
/// would make that record `source-changed` or `ref-changed`), dated
/// documents and changelogs, `[check] keep_citations`, symlinks, binary
/// files and files over `[index] max_file_kb`.
pub(crate) fn stale_citations(
    repo: &Repo,
    cfg: &Config,
    records: &[Record],
    changed: &[String],
    all: bool,
) -> Vec<Finding> {
    let by_id: HashMap<&str, &Record> = records.iter().map(|r| (r.meta.id.as_str(), r)).collect();
    let mut heads = heads(records);
    let same = restated(&heads, &by_id);
    heads.retain(|old, _| !same.contains(old.as_str()));
    if heads.is_empty() {
        return Vec::new();
    }
    let changed_set: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
    // Ids whose head is a record changed since `HEAD`.
    let fresh: BTreeSet<&str> = heads
        .iter()
        .filter(|(_, h)| {
            by_id
                .get(h.as_str())
                .is_some_and(|r| changed_set.contains(r.path.as_str()))
        })
        .map(|(old, _)| old.as_str())
        .collect();
    let mut files: BTreeSet<String> = changed.iter().cloned().collect();
    if all || !fresh.is_empty() {
        let tracked = git(&repo.root, &["ls-files", "-z"]).unwrap_or_default();
        files.extend(
            tracked
                .split('\0')
                .filter(|p| !p.is_empty())
                .map(str::to_string),
        );
    }
    if files.is_empty() {
        return Vec::new();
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
    for path in &files {
        let ext = path.rsplit_once('.').map_or("", |x| x.1);
        if path.starts_with(".ktesio/")
            || BINARY.iter().any(|b| ext.eq_ignore_ascii_case(b))
            || sources.contains(path)
            || cfg
                .check
                .keep_citations
                .iter()
                .any(|k| !k.trim().is_empty() && path_matches(k, path))
        {
            continue;
        }
        let p = repo.root.join(path);
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if !meta.is_file() || meta.len() > max {
            continue;
        }
        let Some(text) = text_of(&p, meta.len()) else {
            continue;
        };
        let every = all || changed_set.contains(path.as_str());
        let want = |id: &str| heads.contains_key(id) && (every || fresh.contains(id));
        let hits = cited(&text, &want);
        if hits.is_empty() || dated(path, &text) {
            continue;
        }
        // As the digest cuts it: the file, its first line and that id.
        let (first, line) = hits[0];
        let also: Vec<String> = hits[1..]
            .iter()
            .take(SHOWN - 1)
            .map(|(id, line)| format!("; {id} (line {line}), now {}", heads[*id]))
            .collect();
        let more = if hits.len() > SHOWN {
            format!("; and {} more", hits.len() - SHOWN)
        } else {
            String::new()
        };
        let mut live: BTreeMap<&str, &Record> = BTreeMap::new();
        for (id, _) in &hits {
            if let Some(r) = by_id.get(heads[*id].as_str()) {
                live.insert(r.meta.id.as_str(), r);
            }
        }
        let mut hit = f(
            "stale-citation",
            "warn",
            first,
            format!(
                "{path}:{line} cites {first}, now {}{}{more}; cite the live ids, or list the file in `[check] keep_citations`",
                heads[first],
                also.concat()
            ),
        )
        .of(live.into_values());
        hit.files = vec![path.clone()];
        out.push(hit);
    }
    out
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
