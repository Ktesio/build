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

    // The step's own gate: a real release only, like the upload.
    let gate = lines[attest - 1].trim();
    assert!(
        gate.starts_with("- if: needs.meta.outputs.release == 'true'"),
        "{gate}"
    );

    // Its subjects are exactly what the release uploads.
    let subjects = lines[attest + 1..]
        .iter()
        .take_while(|l| !l.trim_start().starts_with("- "))
        .find_map(|l| l.trim().strip_prefix("subject-path:"))
        .expect("the attestation names its subjects by path")
        .trim();
    let uploaded = lines[upload]
        .split("gh release create \"$TAG\" ")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .expect("gh release create \"$TAG\" <files>");
    assert_eq!(subjects, uploaded, "attested and uploaded files differ");

    // SHA256SUMS is written into that same folder, so it is attested too.
    assert!(publish.contains("> SHA256SUMS"), "SHA256SUMS is in dist/");
    assert_eq!(uploaded, "dist/*");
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
