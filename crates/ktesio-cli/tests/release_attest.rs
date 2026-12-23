//! The release workflow attests build provenance for every file it publishes.

const RELEASE: &str = include_str!("../../../.github/workflows/release.yml");

/// The lines of one job: from `  <name>:` to the next key indented two spaces.
fn job(name: &str) -> String {
    let rest = RELEASE
        .split(&format!("\n  {name}:\n"))
        .nth(1)
        .unwrap_or_else(|| panic!("release.yml has a {name} job"));
    rest.lines()
        .take_while(|l| !(l.starts_with("  ") && !l.starts_with("   ")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The names of the jobs, in order.
fn jobs() -> Vec<&'static str> {
    let body = RELEASE
        .split("\njobs:\n")
        .nth(1)
        .expect("release.yml has jobs");
    body.lines()
        .filter(|l| l.starts_with("  ") && !l.starts_with("   ") && l.ends_with(':'))
        .map(|l| l.trim().trim_end_matches(':'))
        .collect()
}

/// int-khdqdp#ac1, int-khdqdp#ac2: the attestation step's subjects are the
/// files `gh release create` uploads, archives and SHA256SUMS alike, it runs
/// before the upload under the same gate, and the action is pinned by commit.
#[test]
fn every_published_file_is_attested_before_the_upload() {
    let publish = job("publish");
    let lines: Vec<&str> = publish.lines().collect();
    let attest = lines
        .iter()
        .position(|l| l.contains("uses: actions/attest-build-provenance@"))
        .expect("the publish job attests build provenance");
    let upload = lines
        .iter()
        .position(|l| l.contains("gh release create"))
        .expect("the publish job uploads with gh release create");
    assert!(attest < upload, "the attestation runs before the upload");

    // Pinned to a full commit SHA, with the version in a comment.
    let pin = lines[attest].split('@').nth(1).unwrap();
    let (sha, comment) = pin.split_once(' ').unwrap_or((pin, ""));
    assert!(
        sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit()),
        "{}",
        lines[attest]
    );
    assert!(comment.trim_start().starts_with("# v"), "{}", lines[attest]);

    // The step's own gate: a real release of a public repository, so pull
    // requests, which run every job without publishing, attest nothing.
    assert_eq!(
        lines[attest - 1].trim(),
        "- if: needs.meta.outputs.release == 'true' && !github.event.repository.private"
    );

    // Its subjects are exactly what the release uploads.
    let subjects = lines[attest + 1..]
        .iter()
        .take_while(|l| !l.trim_start().starts_with("- "))
        .find_map(|l| l.trim().strip_prefix("subject-path:"))
        .expect("the attestation names its subjects by path")
        .trim();
    // Every file argument of the upload, up to the quoted flags.
    let uploaded: Vec<&str> = lines[upload]
        .split("gh release create \"$TAG\" ")
        .nth(1)
        .expect("gh release create \"$TAG\" <files>")
        .split_whitespace()
        .take_while(|a| !a.starts_with('"') && !a.starts_with('-'))
        .collect();
    assert_eq!(uploaded, ["dist/*"], "{}", lines[upload]);
    assert_eq!(subjects, uploaded[0], "attested and uploaded files differ");

    // SHA256SUMS is written into that same folder, so it is attested too.
    let sums = publish
        .split("- name: Checksums\n")
        .nth(1)
        .expect("the publish job has a Checksums step");
    let sums = &sums[..sums.find("\n      - ").unwrap_or(sums.len())];
    assert!(sums.contains("working-directory: dist\n"), "{sums}");
    assert!(sums.contains("> SHA256SUMS\n"), "{sums}");

    // The publish step copies the action's bundle-path output into dist/ so
    // `ktb update` can fetch `provenance.jsonl` alongside SHA256SUMS.
    assert!(
        publish.contains("BUNDLE: ${{ steps.attest.outputs.bundle-path }}"),
        "{publish}"
    );
    assert!(
        publish.contains("cp \"$BUNDLE\" dist/provenance.jsonl"),
        "{publish}"
    );
}

/// int-khdqdp#ac1: only the job that attests may mint attestations; the
/// workflow's default stays read-only.
#[test]
fn only_the_publish_job_may_write_attestations() {
    let top = RELEASE.split("\njobs:\n").next().unwrap();
    assert!(
        top.contains("permissions:\n  contents: read\n"),
        "the default is read-only"
    );
    let publish = job("publish");
    assert!(publish.contains("id-token: write"), "{publish}");
    assert!(publish.contains("attestations: write"), "{publish}");
    for name in jobs() {
        if name != "publish" {
            assert!(
                !job(name).contains("attestations: write"),
                "{name} may write attestations"
            );
        }
    }
}
