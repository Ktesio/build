//! What shipped docs and skills say, checked against their acceptance
//! checks: the build skill asks plan's questions (int-2ashtb), the hosts
//! page covers OpenCode (int-14vtd1) and the install docs show how to
//! verify a download (int-khdqdp).

fn read(rel: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// int-2ashtb#ac1: the packaged ktb-build skill asks the card's questions
/// with the host's question tool, names Claude Code's, and only shows the
/// card as text, ending the turn, where there is none. Its token budget is
/// held by `tests/budgets.rs`.
#[test]
fn the_build_skill_asks_the_cards_questions() {
    let skill = read("crates/ktesio-hosts/packages/skills/ktb-build/SKILL.md");
    let line = skill
        .lines()
        .find(|l| l.contains("`card` not empty"))
        .expect("ktb-build has a line for the card");
    for want in [
        "host's question tool",
        "AskUserQuestion",
        "else show it as given and end the turn",
    ] {
        assert!(
            line.contains(want),
            "ktb-build card line lacks {want:?}: {line}"
        );
    }
}

/// int-14vtd1#ac3: the hosts page covers OpenCode in its tables and its own
/// section, with `[tiers.opencode]` as `provider/model` and an effort, and no
/// page says OpenCode has no headless runs.
#[test]
fn the_hosts_page_covers_opencode() {
    let hosts = read("docs/content/docs/hosts.md");
    let rows = hosts
        .lines()
        .filter(|l| l.starts_with('|') && l.contains("OpenCode"))
        .count();
    assert!(
        rows >= 4,
        "hosts.md: {rows} table rows name OpenCode, want detection, install, tier and capability rows"
    );
    assert!(
        hosts.contains("\n## OpenCode\n"),
        "hosts.md has no OpenCode section"
    );
    for want in ["[tiers.opencode]", "provider/model", "effort"] {
        assert!(hosts.contains(want), "hosts.md lacks {want:?}");
    }
    for rel in [
        "README.md",
        "docs/data/facts.toml",
        "docs/content/docs/run.md",
    ] {
        let text = read(rel).to_lowercase();
        for line in text.lines().filter(|l| l.contains("opencode")) {
            assert!(
                !line.contains("no headless"),
                "{rel} says OpenCode has no headless runs: {line}"
            );
        }
    }
}

/// int-khdqdp#ac3: getting started and the README show
/// `gh attestation verify <file> --repo Ktesio/build`, and getting started
/// says what mise, cargo and Homebrew users do.
#[test]
fn the_install_docs_show_how_to_verify_a_download() {
    let start = read("docs/content/docs/getting-started.md");
    let readme = read("README.md");
    for (rel, text) in [("getting-started.md", &start), ("README.md", &readme)] {
        assert!(
            text.contains("gh attestation verify ") && text.contains("--repo Ktesio/build"),
            "{rel} doesn't show gh attestation verify"
        );
    }
    for who in ["**mise**", "**cargo**", "**Homebrew**"] {
        assert!(
            start.contains(who),
            "getting-started.md doesn't say what {who} users do"
        );
    }
}
