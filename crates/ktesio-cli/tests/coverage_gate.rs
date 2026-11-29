//! The CI job that holds workspace line coverage at its floor.

const CI: &str = include_str!("../../../.github/workflows/ci.yml");

/// int-1kneyg#ac2, int-1kneyg#ac3: CI measures line coverage of the whole
/// workspace in its own job and fails a pull request under 90%.
#[test]
fn ci_fails_under_ninety_percent_line_coverage() {
    let rest = CI
        .split("\n  coverage:\n")
        .nth(1)
        .expect("ci.yml has a coverage job");
    // The job ends at the next key indented two spaces, the next job.
    let job: Vec<&str> = rest
        .lines()
        .take_while(|l| !(l.starts_with("  ") && !l.starts_with("   ")))
        .collect();
    let job = job.join("\n");
    let run = job
        .lines()
        .find(|l| l.contains("cargo llvm-cov"))
        .expect("the coverage job runs cargo llvm-cov");
    assert!(run.contains("--workspace"), "{run}");
    assert!(run.contains("--locked"), "{run}");
    assert!(run.contains("--fail-under-lines 90"), "{run}");
    assert!(
        job.contains("llvm-tools-preview"),
        "the job installs the llvm tools"
    );
}
