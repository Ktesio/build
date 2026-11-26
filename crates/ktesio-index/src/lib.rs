//! The code indexer: tree-sitter symbol extraction and incremental sync.
pub mod extract;
pub mod lang;
pub mod sync;

pub use sync::{SyncOut, list_files, model, sym_text, sync};
