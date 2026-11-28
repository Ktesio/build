//! crates.io needs a version on every internal dependency, and it has to be
//! the version being released. Keep them equal to the workspace version.

#[test]
fn internal_dependencies_carry_the_workspace_version() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
    let manifest = std::fs::read_to_string(path).expect("workspace Cargo.toml");
    let version = manifest
        .lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .and_then(|v| v.strip_suffix('"'))
        .expect("workspace version");
    let want = format!("version = \"{version}\"");
    let internal: Vec<&str> = manifest
        .lines()
        .filter(|l| l.starts_with("ktesio-") && l.contains("path = "))
        .collect();
    assert!(internal.len() >= 9, "internal dependencies not found");
    for line in internal {
        assert!(line.contains(&want), "{line}: needs {want}");
    }
    // The docs site shows the version in its header.
    let site = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/config.toml");
    let site = std::fs::read_to_string(site).expect("docs/config.toml");
    assert!(
        site.lines().any(|l| l == want),
        "docs/config.toml: [extra] needs {want}"
    );
    // The release workflow takes this section as the GitHub release notes.
    let log = concat!(env!("CARGO_MANIFEST_DIR"), "/../../CHANGELOG.md");
    let log = std::fs::read_to_string(log).expect("CHANGELOG.md");
    let head = format!("## [{version}] - ");
    assert!(
        log.lines().any(|l| l.starts_with(&head)),
        "CHANGELOG.md needs a {head}YYYY-MM-DD section"
    );
}
