//! What CI and the release workflow promise: the platforms each change is
//! tested on.

use std::path::Path;

fn read(file: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(file);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// The lines of one job of a workflow, without comments.
fn job(yml: &str, name: &str) -> String {
    let rest = yml
        .split_once(&format!("\n  {name}:\n"))
        .unwrap_or_else(|| panic!("no job {name}"))
        .1;
    // The job ends at the next key indented two spaces, the next job.
    rest.lines()
        .take_while(|l| !(l.starts_with("  ") && !l.starts_with("   ") && !l.starts_with("  #")))
        .filter(|l| !l.trim().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// int-asf52b#ac9: the crates that read the work tree and run the checks are
/// tested on macOS, and the end-to-end fixtures run there, within a limit.
#[test]
fn ci_tests_records_and_verify_on_macos() {
    let macos = job(&read(".github/workflows/ci.yml"), "macos");
    for want in [
        "runs-on: macos-",
        "timeout-minutes: ",
        "Swatinem/rust-cache@",
        "cargo test --locked -p ktesio-model -p ktesio-verify",
        "python3 scripts/bench-e2e.py target/debug/ktb --host solution",
    ] {
        assert!(macos.contains(want), "the macos job lacks {want:?}");
    }
}
