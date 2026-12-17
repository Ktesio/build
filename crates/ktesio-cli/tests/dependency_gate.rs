//! The `deny` workflow: advisories, yanked crates, crates from outside
//! crates.io and licences, on every pull request and daily.

use std::path::Path;

fn read(file: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(file);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// int-asf52b#ac4: the job runs on every pull request, whatever it touches,
/// and once a day, with a pinned action and tool version; `deny.toml` denies
/// yanked crates and other sources, and an ignored advisory says why.
#[test]
fn dependencies_are_checked_on_every_pull_request_and_daily() {
    let yml = read(".github/workflows/deny.yml");
    let has = |l: &str| yml.lines().any(|x| x.trim() == l);
    assert!(has("pull_request:"), "{yml}");
    assert!(
        !yml.contains("paths:"),
        "a new advisory needs no changed file"
    );
    let cron = yml
        .lines()
        .find_map(|l| l.trim().strip_prefix("- cron: "))
        .expect("a schedule");
    assert!(cron.trim_matches('"').ends_with(" * * *"), "daily: {cron}");
    assert!(
        has("run: cargo deny --locked check advisories sources licenses"),
        "{yml}"
    );
    assert!(yml.contains("tool: cargo-deny@"), "{yml}");
    for uses in yml.lines().filter_map(|l| l.split_once("uses: ")) {
        let sha = uses.1.split_once('@').unwrap().1;
        let sha = sha.split(' ').next().unwrap();
        assert!(
            sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
            "{}: pin the action by its commit",
            uses.1
        );
    }

    let deny = read("deny.toml");
    for line in [
        "yanked = \"deny\"",
        "unknown-registry = \"deny\"",
        "unknown-git = \"deny\"",
    ] {
        assert!(deny.lines().any(|l| l == line), "deny.toml lacks {line}");
    }
    for l in deny.lines().filter(|l| !l.starts_with('#')) {
        assert!(
            !l.contains("RUSTSEC-") || l.contains("reason = \""),
            "{l}: say why it is ignored"
        );
    }
}
