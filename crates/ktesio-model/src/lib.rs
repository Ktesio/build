//! Record types, the `.ktesio/` file format, `ktesio.toml`, and the
//! file-backed record store with the core operations (status, recall, record).
//!
//! Records are the source of truth and live in git: one Markdown file per
//! record with TOML front matter, at `.ktesio/<kind>s/<id>.md`. Everything
//! derivable (superseded state, open counts) is computed, never stored.

mod branch;
mod checkout;
mod config;
mod drift;
mod error;
mod git;
mod impact;
mod lock;
mod moves;
mod newer;
mod ops;
pub mod outcome;
mod progress;
mod rec_cache;
mod record;
mod scan;
mod shared;
pub mod signal;
mod status;
mod util;
mod version;

pub use branch::{
    BranchSlice, BranchTask, LENSES, SliceCommit, SliceHistory, SliceReverted,
    named as branch_slice, on_branch, slice_commits, slice_history, task as branch_task,
    task_commit,
};
pub use checkout::{linked_worktree, own_checkout, sibling_worktrees};
pub use config::{
    Budgets, CONFIG_FILE, Check, Config, DEFAULT_MODEL, DOC_EXTS, Guard, Index, Memory, Run, Team,
    Tier, Tiers, Trackers, Verify, VerifyRule, changelog,
};
pub use drift::{SourceDrift, SourceDriftFn, set_source_drift, source_drift};
pub use error::{Error, Result};
pub use git::{
    GitDirs, GitError, GitFault, GitRead, HeadState, drop_own_lock, git, git_cmd, git_dir,
    git_dirs, git_find, git_find_stdin, git_history, git_start, git_write, in_git, own_group,
    partial_clone, read_branch_native, read_head_native, resolve_head,
};
pub use impact::{BuiltCommit, BuiltOn, MAX_COMMITS, MAX_TASKS, built_on, normal_paths};
pub use lock::{FileLock, lock_file, lock_held, lock_holder};
pub use moves::{
    Due, MOVED_BY_KTB, Move, MovesLock, Pending as PendingMove, Seen, Synced as MovesSynced,
    Written as MovesWritten, any as any_moves, due, keep as keep_moves, moved_line, moved_of,
    same_intent, strip_moved, sync as sync_moves, write as write_moves,
    write_held as write_moves_held, write_into as write_moves_into,
};
pub use newer::foreign_id;
pub use ops::{
    RecallArgs, RecallItem, RecallOut, RecordArgs, RecordOut, StatusArgs, StatusOut,
    TRACKER_CHOICE, TRACKER_QUEUE, controlled_verify, managed, recall, recall_with_shared, record,
    search_window, status,
};
pub use progress::{
    CapAsk, Facts, GoalView, IntentLeft, Left, Next, OpenSlice, Part, Signal, StatusCount,
    StatusTable, View, WordCount, ac_bare, ac_id, acs_of, citations, done_and_built, done_intents,
    facts, goal_view, goal_view_skipping, goal_with_slices, import_source, live_intent,
    missing_release_files, status_aliases, status_head, status_table, stranded, try_facts,
};
pub use record::{
    KTESIO_DIR, Kind, Meta, RELS, Record, Repo, fit_title, follow, heads, link_out, parse, render,
    set_status, stays_in_repo, valid_id, validate, well_formed, write_atomic, write_in_repo,
};
pub use scan::{WorktreeChanges, clean_index_stats, tracked_files_native, worktree_changes_native};
pub use shared::{
    SHARED_KINDS, SharedIssue, SharedLoaded, SharedRecord, load_shared, search_shared,
};
pub use status::{Status, Statuses, status_word, validate as validate_statuses};
pub use util::{
    closed_mark, date, est_tokens, framework_block, given_up, new_id, path_matches, printable,
    resolved_label, resolved_line, status_dropped, title_given_up, today, untracked,
};
pub use util::{free_kb, read_repo_file, repo_file};
pub use version::{STAMP_FILE, Ver, newer, stamp_newer, stamp_text, ver};

/// Version of this build, shared by every crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
