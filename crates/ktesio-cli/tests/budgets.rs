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
