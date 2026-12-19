//! Host and model detection, per-host installers, and the static part of
//! the host capability matrix: Claude Code, Codex, GitHub Copilot CLI,
//! ZCode and OpenCode. T3 Code drives Claude Code or Codex, so it works
//! through those.

mod caps;
mod detect;
mod exec;
mod install;

pub use caps::{Cap, State, caps};
pub use detect::{
    Detected, Env, NoAnswer, ask_version, codex_trusted, detect, tiers_for, version, version_with,
};
pub use exec::{
    DENY, ExecOut, Left, Limits, PIDS_ENV, Runner, Usage, WATCH_EVERY, Watch, Watcher,
    codex_rollout_usage, copilot_usage, exec, exec_watched, kill_listed, listed_groups,
    parse_claude, parse_codex, parse_copilot, zcode_cli,
};
pub use install::{
    AGENTS, CODEX_RESTORE, CODEX_TOML, CodexMcp, MCP_ARGS, MCP_CMD, OLD_CMD, Op, OpencodeMcp,
    REFRESH_ENV, REV, RULES, RULES_PENDING, SKILLS, Stale, Step, StepState, apply, auto_hosts,
    block_current, claude_md_ok, codex_deleted, codex_has_mcp, codex_mcp_cmd, codex_mcp_entry,
    legacy, mcp_json_cmd, not_added, opencode_mcp_entry, pending, plan, rules_for, stale,
    stale_note, stamp_after, stamp_due, with_block,
};
pub use ktesio_model::{STAMP_FILE, stamp_newer};

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Host {
    Claude,
    Codex,
    Copilot,
    Zcode,
    Opencode,
}

impl Host {
    pub const ALL: [Host; 5] = [
        Host::Claude,
        Host::Codex,
        Host::Copilot,
        Host::Zcode,
        Host::Opencode,
    ];

    /// Key used in ktesio.toml and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Host::Claude => "claude",
            Host::Codex => "codex",
            Host::Copilot => "copilot",
            Host::Zcode => "zcode",
            Host::Opencode => "opencode",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Host::Claude => "Claude Code",
            Host::Codex => "Codex",
            Host::Copilot => "GitHub Copilot CLI",
            Host::Zcode => "ZCode",
            Host::Opencode => "OpenCode",
        }
    }

    pub fn parse(s: &str) -> Option<Host> {
        Host::ALL.into_iter().find(|h| h.key() == s)
    }

    /// CLI binary name.
    pub fn bin(self) -> &'static str {
        self.key()
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}
