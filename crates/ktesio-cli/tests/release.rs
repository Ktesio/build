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

/// int-asf52b#ac14: the `msrv` job builds on the Rust that `rust-version`
/// declares, and every page that tells a user which Rust to have says it too.
#[test]
fn ci_builds_on_the_declared_minimum_rust() {
    let read = |f: &str| {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(f);
        std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{f}: {e}"))
    };
    let manifest = read("Cargo.toml");
    let msrv = manifest
        .lines()
        .find_map(|l| l.strip_prefix("rust-version = \""))
        .and_then(|v| v.strip_suffix('"'))
        .expect("workspace rust-version");
    let ci = read(".github/workflows/ci.yml");
    // Other jobs take the latest stable and name no version.
    let pinned: Vec<&str> = ci
        .lines()
        .filter_map(|l| l.trim().strip_prefix("toolchain: "))
        .collect();
    assert_eq!(pinned, [format!("\"{msrv}\"")], "ci.yml's msrv toolchain");
    let step = format!("- name: Builds on the declared minimum Rust ({msrv})\n");
    assert!(ci.contains(&step), "ci.yml needs {step:?}");
    for (file, said) in [
        (
            "docs/content/docs/development.md",
            format!("`rust-version` in `Cargo.toml` declares, {msrv}."),
        ),
        ("README.md", format!("needs Rust {msrv} or newer")),
        (
            "docs/content/docs/getting-started.md",
            format!("needs Rust {msrv} or newer"),
        ),
        ("docs/static/install.md", format!("needs Rust {msrv}+")),
    ] {
        assert!(read(file).contains(&said), "{file} needs {said:?}");
    }
}
