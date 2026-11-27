//! Host and model detection, per-host installers, and the static part of
//! the host capability matrix. Claude Code and Codex ship in M0.

mod caps;
mod detect;
mod exec;
mod install;

pub use caps::{Cap, State, caps};
pub use detect::{Detected, Env, codex_trusted, detect, tiers_for, version};
pub use exec::{
    ExecOut, Limits, Runner, Usage, codex_rollout_usage, exec, parse_claude, parse_codex,
};
pub use install::{
    AGENTS, MCP_ARGS, MCP_CMD, Op, SKILLS, Step, StepState, apply, codex_has_mcp, plan,
};

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Host {
    Claude,
    Codex,
}

impl Host {
    pub const ALL: [Host; 2] = [Host::Claude, Host::Codex];

    /// Key used in ktesio.toml and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Host::Claude => "claude",
            Host::Codex => "codex",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Host::Claude => "Claude Code",
            Host::Codex => "Codex",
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
