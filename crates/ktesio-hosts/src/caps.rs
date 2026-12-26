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
                "tier agents and opencode run carry provider/model#effort once a tier sets a model; default means OpenCode's own model",
                "routing is advice inside a live session",
            ),
            cap(
                "per-task effort",
                Partial,
                "effort rides in provider/model#effort on tier agents and runs, so it needs a tier that sets a model",
                "live session runs at its own effort",
            ),
            cap(
                "subagents",
                Partial,
                "tier agents ktb-fast, ktb-balanced, ktb-deep (.opencode/agents/); plan runs tasks inline here",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                Partial,
                "parallel opencode run runs",
                "tasks run in sequence",
            ),
            cap("skills", Yes, ".agents/skills/", ""),
            cap("mcp client", Yes, ".opencode/opencode.json(c)", ""),
            cap("headless runs", Yes, "opencode run", ""),
            cap(
                "token usage",
                Yes,
                "read from opencode run --format json step_finish events",
                "",
            ),
        ],
        Host::Cursor => vec![
            cap(
                "per-task model",
                Partial,
                "selected in Cursor UI; routing is advice inside a live session",
                "switch model per task in Cursor, or run headless via [run] cmd",
            ),
            cap(
                "per-task effort",
                No,
                "Cursor controls effort from its editor settings",
                "live session runs at its own effort",
            ),
            cap(
                "subagents",
                No,
                "plan runs tasks inline in the Cursor session",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                No,
                "no headless Cursor CLI runner built in",
                "tasks run in sequence, or set [run] cmd",
            ),
            cap(
                "skills",
                Yes,
                ".agents/skills/ and .cursor/rules/ktesio.mdc",
                "",
            ),
            cap("mcp client", Yes, ".cursor/mcp.json", ""),
            cap(
                "headless runs",
                No,
                "editor host without a built-in headless CLI adapter",
                "set [run] cmd in ktesio.toml to run tasks headless",
            ),
            cap(
                "token usage",
                Partial,
                "not reported to MCP tools in a live editor session",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Gemini => vec![
            cap(
                "per-task model",
                Partial,
                "gemini -p --model per tier; one model per live session",
                "routing is advice inside a live session",
            ),
            cap(
                "per-task effort",
                No,
                "gemini CLI has no per-call effort flag",
                "live and headless runs use the model's default effort",
            ),
            cap(
                "subagents",
                Partial,
                "headless `ktb run --host gemini` spawns one gemini -p per task; plan runs inline live",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                Partial,
                "parallel `ktb run --parallel --host gemini` worktree runs",
                "tasks run in sequence in a live session",
            ),
            cap(
                "skills",
                Yes,
                ".agents/skills/ and GEMINI.md -> @AGENTS.md",
                "",
            ),
            cap("mcp client", Yes, ".gemini/settings.json", ""),
            cap(
                "headless runs",
                Yes,
                "gemini -p --output-format stream-json",
                "",
            ),
            cap(
                "token usage",
                Partial,
                "reported by gemini -p --output-format stream-json, not live MCP calls",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Antigravity => vec![
            cap(
                "per-task model",
                Partial,
                "selected in Antigravity; routing is advice inside a live session",
                "switch model in Antigravity, or run headless via [run] cmd",
            ),
            cap(
                "per-task effort",
                Partial,
                "Antigravity effort is chosen per session or subagent",
                "live session runs at its own effort",
            ),
            cap(
                "subagents",
                Partial,
                "Antigravity manages subagents internally; plan runs tasks inline here",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                No,
                "no headless Antigravity CLI runner built in",
                "tasks run in sequence, or set [run] cmd",
            ),
            cap(
                "skills",
                Yes,
                ".agents/skills/ and .agent/rules/ktesio.md",
                "",
            ),
            cap(
                "mcp client",
                Yes,
                "~/.gemini/antigravity/mcp_config.json",
                "",
            ),
            cap(
                "headless runs",
                No,
                "editor host without a built-in headless CLI adapter",
                "set [run] cmd in ktesio.toml to run tasks headless",
            ),
            cap(
                "token usage",
                Partial,
                "not reported to MCP tools in a live session",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Windsurf => vec![
            cap(
                "per-task model",
                Partial,
                "selected in Windsurf Cascade; routing is advice inside a live session",
                "switch model in Windsurf, or run headless via [run] cmd",
            ),
            cap(
                "per-task effort",
                No,
                "Windsurf controls effort from its editor settings",
                "live session runs at its own effort",
            ),
            cap(
                "subagents",
                No,
                "plan runs tasks inline in Windsurf Cascade",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                No,
                "no headless Windsurf CLI runner built in",
                "tasks run in sequence, or set [run] cmd",
            ),
            cap(
                "skills",
                Yes,
                ".agents/skills/ and .windsurf/rules/ktesio.md",
                "",
            ),
            cap("mcp client", Yes, "~/.codeium/windsurf/mcp_config.json", ""),
            cap(
                "headless runs",
                No,
                "editor host without a built-in headless CLI adapter",
                "set [run] cmd in ktesio.toml to run tasks headless",
            ),
            cap(
                "token usage",
                Partial,
                "not reported to MCP tools in a live editor session",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Cline => vec![
            cap(
                "per-task model",
                Partial,
                "selected in Cline / Roo Code settings; routing is advice live",
                "switch model per task in Cline / Roo Code, or set [run] cmd",
            ),
            cap(
                "per-task effort",
                No,
                "Cline / Roo Code controls effort from extension settings",
                "live session runs at its own effort",
            ),
            cap(
                "subagents",
                No,
                "plan runs tasks inline in Cline / Roo Code",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                No,
                "no headless Cline / Roo Code CLI runner built in",
                "tasks run in sequence, or set [run] cmd",
            ),
            cap(
                "skills",
                Yes,
                ".agents/skills/ and .clinerules/ktesio.md",
                "",
            ),
            cap("mcp client", Yes, ".roo/mcp.json", ""),
            cap(
                "headless runs",
                No,
                "extension host without a built-in headless CLI adapter",
                "set [run] cmd in ktesio.toml to run tasks headless",
            ),
            cap(
                "token usage",
                Partial,
                "not reported to MCP tools in a live session",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
        Host::Aider => vec![
            cap(
                "per-task model",
                Partial,
                "aider --model per tier; one model per interactive session",
                "routing is advice inside an interactive session",
            ),
            cap(
                "per-task effort",
                No,
                "aider has no uniform per-call effort flag across providers",
                "runs use the provider's default effort",
            ),
            cap(
                "subagents",
                No,
                "plan runs tasks inline, or headless via `ktb run --host aider`",
                "the live session does each task itself, at its own model",
            ),
            cap(
                "parallel subagents",
                Partial,
                "parallel `ktb run --parallel --host aider` worktree runs",
                "tasks run in sequence in an interactive session",
            ),
            cap(
                "skills",
                Yes,
                ".agents/skills/ and .aider.conf.yml read: AGENTS.md",
                "",
            ),
            cap(
                "mcp client",
                No,
                "Aider has no MCP client",
                "use the CLI twins: ktb status | recall | record | pack | plan | verify",
            ),
            cap("headless runs", Yes, "aider --message --yes-always", ""),
            cap(
                "token usage",
                Partial,
                "parsed from aider stdout Tokens/Cost line in headless runs",
                "numbers estimated from pack sizes and labelled",
            ),
        ],
    }
}
