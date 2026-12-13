//! The code indexer: tree-sitter symbol extraction and incremental sync.
pub mod extract;
pub mod lang;
pub mod sync;

pub use sync::{Models, SyncOut, list_files, model, sym_text, sync, sync_with};
