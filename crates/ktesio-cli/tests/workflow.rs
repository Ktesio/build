//! int-2q67b2#ac1 int-2q67b2#ac2 int-2q67b2#ac3
//! Link the workflow scenarios and their isolated Git fixture once.
#![cfg(unix)]
#[path = "workflow/drift_utc.rs"]
mod drift_utc;
#[path = "workflow/node_summary.rs"]
mod node_summary;
#[path = "workflow/npm_diagnostic.rs"]
mod npm_diagnostic;
#[path = "workflow/record_whitespace.rs"]
mod record_whitespace;
#[path = "workflow/review_decisions.rs"]
mod review_decisions;
#[path = "workflow/status_pending.rs"]
mod status_pending;
#[path = "workflow/status_worktrees.rs"]
mod status_worktrees;
#[path = "workflow/task_risk.rs"]
mod task_risk;
#[path = "support/verify_repo.rs"]
mod verify_repo;
