//! Fixed budgets from the skills spec. A breach fails the build.
//! Token counts are estimates (bytes / 3.5, see `est_tokens`).
//! Cold start (< 20 ms) is measured on the release binary by scripts/cold-start.py.

use ktesio_model::est_tokens;

const SKILL_MAX: usize = 1_200;
const SCHEMAS_MAX: usize = 1_500; // all 9 tools together once they ship
const TOOLS_PLANNED: usize = 9;
const INSTALL: &str = include_str!("../../../docs/static/install.md");

fn skill(name: &str) -> &'static str {
    ktesio_hosts::SKILLS
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap()
        .1
}

/// int-h5gre5#ac1: measure headroom separately from the hard budgets.
#[test]
fn schema_and_guide_headroom() {
    let tools = ktesio_mcp::tools();
    assert_eq!(tools.as_array().unwrap().len(), TOOLS_PLANNED);
    let schemas = est_tokens(&tools.to_string());
    let build = est_tokens(skill("ktb-build"));
    let migrate = est_tokens(skill("ktb-migrate"));
    let install = est_tokens(INSTALL);
    assert!(
        schemas <= 1400 && build.max(migrate).max(install) <= 1100,
        "estimated tokens: schemas {schemas}/1400, build {build}/1100, migrate {migrate}/1100, install {install}/1100"
    );
}

fn requires(name: &str, body: &str, instructions: &[&str]) {
    for instruction in instructions {
        assert!(body.contains(instruction), "{name} lacks {instruction:?}");
    }
}

/// int-h5gre5#ac2: keep routing, cancellation and commit recovery explicit.
#[test]
fn build_routes_and_recovers_without_bypassing_verify() {
    requires(
        "ktb-build",
        skill("ktb-build"),
        &[
            "`needs_triage`",
            "`ktb-triage`",
            "`subagent`",
            "`exec`",
            "`inline`",
            "end the turn",
            "tagged `unattended`",
            "do not verify them again",
            "`verify {task, commit: true, tokens}`",
            "`retry`",
            "`escalate`",
            "`stop`",
            "On `verify cancelled`, stop and report without retrying",
            "`left_out`",
            "`pause`",
            "`git add` only the task's files",
            "Never skip verify",
            "never commit by hand",
        ],
    );
}

/// int-h5gre5#ac2: dry runs and user approval precede destructive or user-level changes.
#[test]
fn migration_and_install_keep_consent_and_refusal_rules() {
    requires(
        "ktb-migrate",
        skill("ktb-migrate"),
        &[
            "`ktb import --dry-run --json`",
            "`behind`",
            "`newer`",
            "`--force` only with user approval",
            "Ask before superseding `stale` records",
            "`ktb import --cleanup --dry-run --json`",
            "`references`",
            "Only with user approval run `ktb import --cleanup --json`",
            "Ask before removing the framework block",
        ],
    );
    requires(
        "install.md",
        INSTALL,
        &[
            "Never use sudo",
            "stop and show",
            "For an unsupported host, tell the user and stop",
            "Ask before installing Rust",
            "Ask before editing the user's shell profile",
            "pre-approves all nine Ktesio Build tools",
            "default_tools_approval_mode = \"approve\"",
            "Restore deleted entries only on explicit request",
            "Keep existing restrictions",
            "Use `--yes` only with user approval for user-level changes",
            "If declined, leave them skipped",
            "don't commit unless asked",
            "`ktb init --dry-run --json`",
            "`ktb doctor --json`",
            "On exit 3 inspect `ktesio`, fix the failing `no` row using its `fallback` and rerun",
            "Exit 0 covers global checks",
            "Find the requested `host` in `hosts`",
            "inspect its `caps`",
            "If the host is missing or `ready` is false, report incomplete setup",
            "`no` or `partial` rows with `how` and `fallback`",
            "Recheck after fixes",
        ],
    );
}

#[test]
fn skills_and_agents_fit() {
    let all = ktesio_hosts::SKILLS
        .iter()
        .map(|(n, b)| (*n, *b))
        .chain(ktesio_hosts::AGENTS.iter().map(|(n, _, b)| (*n, *b)));
    for (name, body) in all {
        let t = est_tokens(body);
        assert!(t < SKILL_MAX, "{name}: ~{t} tokens, budget {SKILL_MAX}");
        assert!(
            body.starts_with("---\nname: "),
            "{name}: needs name/description front matter"
        );
        assert!(
            body.contains("\ndescription: "),
            "{name}: needs a description"
        );
    }
}

#[test]
fn tool_schemas_fit() {
    let tools = ktesio_mcp::tools();
    let n = tools.as_array().unwrap().len();
    // Minified, as hosts receive them.
    let t = est_tokens(&tools.to_string());
    assert!(
        t < SCHEMAS_MAX,
        "tool schemas ~{t} tokens, budget {SCHEMAS_MAX}"
    );
    // Keep room for the tools still to come: the per-tool average must fit.
    let avg = t / n;
    assert!(
        avg * TOOLS_PLANNED < SCHEMAS_MAX,
        "~{avg} tokens/tool would breach {SCHEMAS_MAX} at {TOOLS_PLANNED} tools"
    );
}

/// Front matter must be strict YAML: Copilot drops a skill whose
/// description has an unquoted ": ".
#[test]
fn front_matter_is_strict_yaml() {
    let all = ktesio_hosts::SKILLS
        .iter()
        .map(|(n, b)| (*n, *b))
        .chain(ktesio_hosts::AGENTS.iter().map(|(n, _, b)| (*n, *b)));
    for (name, body) in all {
        let body = body.replace("{model}", "m").replace("{effort}", "low");
        let fm = body
            .strip_prefix("---\n")
            .and_then(|b| b.split("\n---\n").next())
            .unwrap_or_else(|| panic!("{name}: no front matter"));
        for line in fm.lines() {
            let (_, v) = line
                .split_once(": ")
                .unwrap_or_else(|| panic!("{name}: bad line {line:?}"));
            let quoted = v.starts_with('"') && v.ends_with('"') && v.len() > 1;
            assert!(
                quoted
                    || !(v.contains(": ")
                        || v.contains(" #")
                        || v.starts_with([
                            '"', '\'', '[', '{', '&', '*', '!', '|', '>', '%', '@', '`'
                        ])),
                "{name}: quote the value of {line:?}"
            );
        }
    }
}

/// The rules block and the MCP instructions load into every session.
#[test]
fn always_loaded_rules_fit() {
    for (name, body) in [
        ("AGENTS.md block", ktesio_hosts::RULES),
        ("pending AGENTS.md block", ktesio_hosts::RULES_PENDING),
    ] {
        let t = est_tokens(body);
        assert!(t < 200, "{name} ~{t} tokens, budget 200");
    }
    for i in [ktesio_mcp::INSTRUCTIONS, ktesio_mcp::INSTRUCTIONS_PENDING] {
        let mcp = est_tokens(i);
        assert!(mcp < 80, "MCP instructions ~{mcp} tokens, budget 80");
    }
}

/// docs/static/install.md is the guide agents fetch from
/// build.ktesio.dev/install.md. An agent reads all of it, so it keeps the
/// skill budget, and it must list every host `init` takes.
#[test]
fn install_guide_fits_and_lists_every_host() {
    let guide = INSTALL;
    let t = est_tokens(guide);
    assert!(t < SKILL_MAX, "install.md: ~{t} tokens, budget {SKILL_MAX}");
    for h in ktesio_hosts::Host::ALL {
        let row = format!("| {} | `{}` |", h.label(), h.key());
        assert!(guide.contains(&row), "install.md: no row {row}");
    }
}
