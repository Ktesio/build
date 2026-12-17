//! The code indexer: tree-sitter symbol extraction and incremental sync.
pub mod extract;
pub mod lang;
pub mod sync;

pub use ktesio_embed::Fetch;
pub use sync::{
    Models, Said, SyncOut, fetch_model, list_files, model, sym_text, sync, sync_moved,
    sync_to_read, sync_with, unbuilt,
};
