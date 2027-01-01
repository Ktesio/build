//! Host and model detection, per-host installers, and the static part of
//! the host capability matrix: Claude Code, Codex, GitHub Copilot CLI,
//! ZCode, OpenCode, Cursor, Gemini CLI, Antigravity, Windsurf,
//! Cline / Roo Code, and Aider. T3 Code drives Claude Code or Codex, so it
//! works through those.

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
    codex_rollout_usage, codex_trace, codex_usage_file, copilot_usage, exec, exec_watched,
    kill_listed, listed_groups, parse_aider, parse_claude, parse_codex, parse_copilot,
    parse_gemini, zcode_cli,
};
pub use install::{
    AGENTS, CODEX_RESTORE, CODEX_TOML, CodexMcp, MCP_ARGS, MCP_CMD, OLD_CMD, Op, OpencodeMcp,
    REFRESH_ENV, REV, RULES, RULES_PENDING, SKILLS, Stale, Step, StepState, aider_conf_ok, apply,
    auto_hosts, block_current, claude_md_ok, codex_deleted, codex_has_mcp, codex_mcp_cmd,
    codex_mcp_entry, gemini_md_ok, legacy, mcp_json_cmd, not_added, opencode_mcp_entry, pending,
    plan, rules_for, stale, stale_note, stamp_after, stamp_due, user_mcp_path, with_block,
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
    Cursor,
    Gemini,
    Antigravity,
    Windsurf,
    Cline,
    Aider,
}

impl Host {
    pub const ALL: [Host; 11] = [
        Host::Claude,
        Host::Codex,
        Host::Copilot,
        Host::Zcode,
        Host::Opencode,
        Host::Cursor,
        Host::Gemini,
        Host::Antigravity,
        Host::Windsurf,
        Host::Cline,
        Host::Aider,
    ];

    /// Key used in ktesio.toml and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Host::Claude => "claude",
            Host::Codex => "codex",
            Host::Copilot => "copilot",
            Host::Zcode => "zcode",
            Host::Opencode => "opencode",
            Host::Cursor => "cursor",
            Host::Gemini => "gemini",
            Host::Antigravity => "antigravity",
            Host::Windsurf => "windsurf",
            Host::Cline => "cline",
            Host::Aider => "aider",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Host::Claude => "Claude Code",
            Host::Codex => "Codex",
            Host::Copilot => "GitHub Copilot CLI",
            Host::Zcode => "ZCode",
            Host::Opencode => "OpenCode",
            Host::Cursor => "Cursor",
            Host::Gemini => "Gemini CLI",
            Host::Antigravity => "Antigravity",
            Host::Windsurf => "Windsurf",
            Host::Cline => "Cline / Roo Code",
            Host::Aider => "Aider",
        }
    }

    pub fn parse(s: &str) -> Option<Host> {
        Host::ALL.into_iter().find(|h| h.key() == s)
    }

    /// CLI binary name (when [`Host::has_cli`] is true).
    pub fn bin(self) -> &'static str {
        self.key()
    }

    /// Whether this host ships a CLI binary that `detect` checks on PATH and
    /// `doctor` probes with `--version`. Editor/IDE hosts return false so
    /// `doctor` never spawns GUI apps.
    pub fn has_cli(self) -> bool {
        !matches!(
            self,
            Host::Cursor | Host::Antigravity | Host::Windsurf | Host::Cline
        )
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}
