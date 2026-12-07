use serde::Serialize;

use crate::Host;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Yes,
    Partial,
    No,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Yes => "yes",
            State::Partial => "partial",
            State::No => "no",
        }
    }
}

/// One row of the host capability matrix.
#[derive(Clone, Debug, Serialize)]
pub struct Cap {
    pub name: &'static str,
    pub state: State,
    /// How Ktesio Build uses it on this host, or why it is limited.
    pub how: String,
    /// What happens instead when the state is not `yes`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fallback: String,
}

fn cap(name: &'static str, state: State, how: &str, fallback: &str) -> Cap {
    Cap {
        name,
        state,
        how: how.into(),
        fallback: fallback.into(),
    }
}

/// What each host supports, per its docs as of 2026-11. Doctor overrides the
/// rows it can test on this machine (skills, MCP).
pub fn caps(h: Host) -> Vec<Cap> {
    use State::*;
    match h {
        Host::Claude => vec![
            cap(
                "per-task model",
                Yes,
                "model: in each .claude/agents/ktb-*.md",
                "",
            ),
            cap(
                "per-task effort",
                Yes,
                "effort: in each .claude/agents/ktb-*.md",
                "",
            ),
            cap(
                "subagents",
                Yes,
                "tier agents ktb-fast, ktb-balanced, ktb-deep",
                "",
            ),
            cap(
                "parallel subagents",
                Yes,
                "independent tasks dispatched together",
                "",
            ),
            cap(
                "skills",
                Yes,
                ".claude/skills/ (symlinks to .agents/skills/)",
                "",
            ),
            cap("mcp client", Yes, ".mcp.json", ""),
            cap("headless runs", Yes, "claude -p", ""),
            cap(
                "token usage",
                Partial,
                "reported by headless runs, not to tools in a live session",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Codex => vec![
            cap(
                "per-task model",
                Partial,
                "tier profiles for codex exec --profile; one model per live session",
                "routing is advice inside a live session",
            ),
            cap(
                "per-task effort",
                Partial,
                "model_reasoning_effort in each tier profile",
                "live session runs at its own effort",
            ),
            cap(
                "subagents",
                Partial,
                "one codex exec per task",
                "tasks run in the main session, one after another",
            ),
            cap(
                "parallel subagents",
                Partial,
                "parallel codex exec runs",
                "tasks run in sequence; wall time goes up, tokens don't",
            ),
            cap("skills", Yes, ".agents/skills/", ""),
            cap(
                "mcp client",
                Yes,
                ".codex/config.toml (trusted projects)",
                "",
            ),
            cap("headless runs", Yes, "codex exec", ""),
            cap(
                "token usage",
                Partial,
                "reported by codex exec --json, not to tools in a live session",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Copilot => vec![
            cap(
                "per-task model",
                Partial,
                "copilot -p --model per tier; custom agents in .github/agents/",
                "routing is advice inside a live session",
            ),
            cap(
                "per-task effort",
                Partial,
                "copilot -p --effort per tier",
                "live session runs at its own effort",
            ),
            cap(
                "subagents",
                Partial,
                "custom agents ktb-fast, ktb-balanced, ktb-deep (.github/agents/); plan runs tasks inline here",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                Partial,
                "parallel copilot -p runs",
                "tasks run in sequence",
            ),
            cap("skills", Yes, ".agents/skills/", ""),
            cap("mcp client", Yes, ".mcp.json (workspace)", ""),
            cap("headless runs", Yes, "copilot -p", ""),
            cap(
                "token usage",
                Partial,
                "copilot -p --usage-output-file; cost is premium requests, not USD",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Zcode => vec![
            cap(
                "per-task model",
                Partial,
                "model and effort in each .zcode/agents/ktb-*.md",
                "headless zcode -p has no model flag: one model per run",
            ),
            cap(
                "per-task effort",
                Partial,
                "effort in each .zcode/agents/ktb-*.md",
                "headless runs use the provider's effort",
            ),
            cap(
                "subagents",
                Partial,
                "tier agents ktb-fast, ktb-balanced, ktb-deep (.zcode/agents/); plan runs tasks inline here",
                "the live session does each task itself, at its own model",
            ),
            cap("parallel subagents", Yes, "background agents", ""),
            cap("skills", Yes, ".agents/skills/", ""),
            cap("mcp client", Yes, ".agents/mcp.json", ""),
            cap("headless runs", Yes, "zcode -p --json", ""),
            cap(
                "token usage",
                Partial,
                "read from zcode -p --json when it reports usage",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Opencode => vec![
            cap(
                "per-task model",
                Partial,
                "tier agents carry provider/model#effort once set; default means the host's model",
                "routing is advice inside a live session",
            ),
            cap(
                "per-task effort",
                Partial,
                "tier agents carry provider/model#effort once set; default means the host's model",
                "live session runs at its own effort",
            ),
            cap(
                "subagents",
                Partial,
                "tier agents ktb-fast, ktb-balanced, ktb-deep (.opencode/agents/)",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                Partial,
                "not yet: part 2",
                "tasks run in sequence",
            ),
            cap("skills", Yes, ".agents/skills/", ""),
            cap("mcp client", Yes, ".opencode/opencode.json", ""),
            cap(
                "headless runs",
                Partial,
                "not yet: part 2",
                "no headless runs",
            ),
            cap(
                "token usage",
                Partial,
                "estimated",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
    }
}
