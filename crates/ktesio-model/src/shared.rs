//! Read-only cross-repo shared organizational memory (`[memory] shared = [...]`,
//! int-jqm6yp#ac2). Reads only `decision`, `contract`, and `lesson` records from
//! configured local paths with explicit `shared:<label>` provenance, creating no
//! cache files or writes of any kind in shared directories.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::config::Config;
use crate::record::{KTESIO_DIR, Kind, Record, parse};

/// Record kinds imported read-only from shared organizational repositories.
pub const SHARED_KINDS: &[Kind] = &[Kind::Decision, Kind::Contract, Kind::Lesson];

#[derive(Clone, Debug)]
pub struct SharedRecord {
    /// Provenance label: `"shared:<label>"`.
    pub provenance: String,
    pub record: Record,
}

#[derive(Clone, Debug)]
pub struct SharedIssue {
    pub path: String,
    pub kind: &'static str,
    pub msg: String,
}

#[derive(Clone, Debug, Default)]
pub struct SharedLoaded {
    pub records: Vec<SharedRecord>,
    pub issues: Vec<SharedIssue>,
    /// Fast stat-based fingerprint for `pack` cache invalidation.
    pub fingerprint: u64,
}

fn expand_path(repo_root: &Path, raw: &str) -> PathBuf {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix("~/").or_else(|| t.strip_prefix("~\\")) {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return PathBuf::from(home).join(rest);
        }
    }
    let p = PathBuf::from(t);
    if p.is_absolute() {
        p
    } else {
        repo_root.join(p)
    }
}

fn label_for(raw: &str, abs: &Path, used: &mut BTreeMap<String, usize>) -> String {
    let base = abs
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && *n != KTESIO_DIR)
        .or_else(|| {
            abs.parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
        })
        .unwrap_or(raw)
        .to_string();
    let count = used.entry(base.clone()).or_insert(0);
    *count += 1;
    if *count == 1 {
        format!("shared:{base}")
    } else {
        format!("shared:{base}-{}", *count)
    }
}

fn mix(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

/// Read active `Decision`, `Contract`, and `Lesson` records from every path in
/// `[memory] shared`. Strictly read-only: never creates files, locks, or caches
/// inside any shared path.
pub fn load_shared(repo_root: &Path, cfg: &Config) -> SharedLoaded {
    let mut out = SharedLoaded::default();
    if cfg.memory.shared.is_empty() {
        return out;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut used_labels: BTreeMap<String, usize> = BTreeMap::new();

    for raw in &cfg.memory.shared {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let abs = expand_path(repo_root, trimmed);
        let prov = label_for(trimmed, &abs, &mut used_labels);
        h = mix(h, prov.as_bytes());
        if !abs.is_dir() {
            out.issues.push(SharedIssue {
                path: trimmed.to_string(),
                kind: "shared-missing",
                msg: format!(
                    "shared memory path {trimmed:?} ({prov}) does not exist or is not a folder"
                ),
            });
            continue;
        }
        let ktesio_root = if abs.join(KTESIO_DIR).is_dir() {
            abs.join(KTESIO_DIR)
        } else {
            abs.clone()
        };

        let mut raw_recs: Vec<Record> = Vec::new();
        for &kind in SHARED_KINDS {
            let dir = ktesio_root.join(kind.dir());
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "md"))
                .collect();
            paths.sort();
            for p in paths {
                let Ok(meta) = fs::metadata(&p) else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0);
                let rel = p
                    .strip_prefix(&abs)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                h = mix(h, rel.as_bytes());
                h = mix(h, &meta.len().to_le_bytes());
                h = mix(h, &mtime.to_le_bytes());
                match fs::read_to_string(&p) {
                    Ok(text) => match parse(&text) {
                        Ok((meta, body)) => {
                            if meta.kind == kind {
                                raw_recs.push(Record {
                                    meta,
                                    body,
                                    path: rel,
                                    newer: Vec::new(),
                                });
                            } else {
                                out.issues.push(SharedIssue {
                                    path: format!("{prov}/{rel}"),
                                    kind: "shared-invalid",
                                    msg: format!(
                                        "{prov}/{rel}: kind {} does not match folder {}",
                                        meta.kind.as_str(),
                                        kind.dir()
                                    ),
                                });
                            }
                        }
                        Err(e) => out.issues.push(SharedIssue {
                            path: format!("{prov}/{rel}"),
                            kind: "shared-invalid",
                            msg: format!("{prov}/{rel}: {e}"),
                        }),
                    },
                    Err(e) => out.issues.push(SharedIssue {
                        path: format!("{prov}/{rel}"),
                        kind: "shared-invalid",
                        msg: format!("{prov}/{rel}: {e}"),
                    }),
                }
            }
        }

        // Keep only active (non-superseded within this shared dir) records.
        let gone: HashSet<String> = raw_recs
            .iter()
            .flat_map(|r| r.meta.supersedes.iter().cloned())
            .collect();
        for rec in raw_recs {
            if !gone.contains(&rec.meta.id) {
                out.records.push(SharedRecord {
                    provenance: prov.clone(),
                    record: rec,
                });
            }
        }
    }
    out.fingerprint = h;
    out
}

/// Rank active shared records against a text query using lightweight term
/// matching over title, subject, tags, and body (zero writes or index needed).
pub fn search_shared<'a>(shared: &'a [SharedRecord], query: &str) -> Vec<&'a SharedRecord> {
    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|w| w.len() >= 2)
        .collect();
    if terms.is_empty() || shared.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(usize, &SharedRecord)> = Vec::new();
    for sr in shared {
        let title = sr.record.meta.title.to_ascii_lowercase();
        let subj = sr.record.meta.subject.to_ascii_lowercase();
        let tags = sr.record.meta.tags.join(" ").to_ascii_lowercase();
        let body = sr.record.body.to_ascii_lowercase();
        let mut score = 0usize;
        for t in &terms {
            if sr.record.meta.id.eq_ignore_ascii_case(t) {
                score += 10;
            }
            if title.contains(t.as_str()) {
                score += 4;
            }
            if !subj.is_empty() && subj.contains(t.as_str()) {
                score += 3;
            }
            if tags.contains(t.as_str()) {
                score += 2;
            }
            if body.contains(t.as_str()) {
                score += 1;
            }
        }
        if score > 0 {
            scored.push((score, sr));
        }
    }
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.record.meta.id.cmp(&b.1.record.meta.id))
    });
    scored.into_iter().map(|(_, sr)| sr).collect()
}
