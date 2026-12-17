//! The CI job that holds workspace line coverage at its floor.

const CI: &str = include_str!("../../../.github/workflows/ci.yml");

/// The lines of ci.yml's coverage job.
fn coverage_job() -> String {
    let rest = CI
        .split("\n  coverage:\n")
        .nth(1)
        .expect("ci.yml has a coverage job");
    // The job ends at the next key indented two spaces, the next job.
    let job: Vec<&str> = rest
        .lines()
        .take_while(|l| !(l.starts_with("  ") && !l.starts_with("   ")))
        .collect();
    job.join("\n")
}

/// int-asf52b#ac3: a test that kills a spawned `ktb` can leave a `.profraw`
/// half written. llvm-profdata names it in a warning and merges the rest; it
/// still fails when no profile can be read.
#[test]
fn one_unreadable_profile_does_not_fail_the_job() {
    let job = coverage_job();
    assert!(
        job.lines()
            .any(|l| l.trim() == "LLVM_PROFDATA_FLAGS: --failure-mode=all"),
        "{job}"
    );
}

/// int-1kneyg#ac2, int-1kneyg#ac3: CI measures line coverage of the whole
/// workspace in its own job and fails a pull request under 90%.
#[test]
fn ci_fails_under_ninety_percent_line_coverage() {
    let job = coverage_job();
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

/// int-1kneyg#ac1: every test that clears the environment before starting a
/// process passes `LLVM_PROFILE_FILE` on, so `cargo llvm-cov` counts that
/// `ktb` and it writes no `default.profraw` into the test's repo.
#[test]
fn every_env_clear_passes_the_profile_path_on() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut missing = Vec::new();
    for krate in std::fs::read_dir(&crates).unwrap().flatten() {
        let Ok(tests) = std::fs::read_dir(krate.path().join("tests")) else {
            continue;
        };
        for f in tests.flatten() {
            let p = f.path();
            if p.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            // Each `.env_clear()` call, then the rest of its builder chain.
            for (at, _) in text.match_indices(".env_clear()") {
                let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
                let before = &text[line_start..at];
                if before.contains("//") || before.ends_with('"') {
                    continue; // a comment or a string, like this file's own
                }
                let chain = &text[at..];
                let chain = &chain[..chain.find(';').unwrap_or(chain.len())];
                if !chain.contains("LLVM_PROFILE_FILE") {
                    let line = text[..at].lines().count();
                    missing.push(format!("{}:{line}", p.display()));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "env_clear() without LLVM_PROFILE_FILE passed on: {missing:?}"
    );
}
