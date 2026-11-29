//! Documents that changed after their records were imported. Only the
//! importer can tell: the hash in a record's `source` is of the record's
//! text, one per section. It lives in the `ktb` binary's crate, above the
//! crates that report drift, so the binary registers it here at start and
//! `check` calls it through this. With none registered there is no drift.
//! A document or section that is gone is not reported.

use std::sync::OnceLock;

use crate::record::{Record, Repo};

/// One source document whose imported records no longer match it.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceDrift {
    /// The document, relative to the repo.
    pub path: String,
    /// The live records imported from it that would be superseded.
    pub ids: Vec<String>,
    /// The frameworks whose import reads it: `bmad`, `speckit`.
    pub from: Vec<&'static str>,
}

pub type SourceDriftFn = fn(&Repo, &[Record]) -> Vec<SourceDrift>;

static HOOK: OnceLock<SourceDriftFn> = OnceLock::new();

/// Register the importer's comparison. The first call wins.
pub fn set_source_drift(f: SourceDriftFn) {
    let _ = HOOK.set(f);
}

/// Changed source documents among `records`, in path order.
pub fn source_drift(repo: &Repo, records: &[Record]) -> Vec<SourceDrift> {
    HOOK.get().map(|f| f(repo, records)).unwrap_or_default()
}
