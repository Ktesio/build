//! Fixed budgets from the skills spec. A breach fails the build.
//! Token counts are estimates (bytes / 3.5, see `est_tokens`).
//! Cold start (< 20 ms) is measured on the release binary by scripts/cold-start.py.

use ktesio_model::est_tokens;

const SKILL_MAX: usize = 1_200;
const SCHEMAS_MAX: usize = 1_500; // all 9 tools together once they ship
const TOOLS_PLANNED: usize = 9;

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
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/static/install.md");
    let guide = std::fs::read_to_string(path).expect("docs/static/install.md");
    let t = est_tokens(&guide);
    assert!(t < SKILL_MAX, "install.md: ~{t} tokens, budget {SKILL_MAX}");
    for h in ktesio_hosts::Host::ALL {
        let row = format!("| {} | `{}` |", h.label(), h.key());
        assert!(guide.contains(&row), "install.md: no row {row}");
    }
}
