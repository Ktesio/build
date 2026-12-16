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

/// int-asf52b#ac10: every release target runs the smoke script on the binary
/// it built before the upload, and CI runs the same script on each system.
#[test]
fn every_release_binary_is_smoke_tested_before_upload() {
    let build = job(&read(".github/workflows/release.yml"), "build");
    let at = |s: &str| build.find(s).unwrap_or_else(|| panic!("no {s:?}: {build}"));
    let upload = at("actions/upload-artifact@");
    let bin = "target/${{ matrix.target }}/release/ktb";
    let unix = format!("if: runner.os != 'Windows'\n        run: sh scripts/smoke.sh {bin}");
    let windows = format!(
        "if: runner.os == 'Windows'\n        shell: pwsh\n        run: ./scripts/smoke.ps1 {bin}.exe"
    );
    assert!(at(&unix) < upload && at(&windows) < upload);
    assert!(
        !build.contains("matrix.run"),
        "no target is left out: {build}"
    );

    let ci = read(".github/workflows/ci.yml");
    for (name, run) in [
        ("check", "sh scripts/smoke.sh target/release/ktb"),
        ("macos", "sh scripts/smoke.sh target/debug/ktb"),
        ("windows", "./scripts/smoke.ps1 target/debug/ktb.exe"),
    ] {
        assert!(job(&ci, name).contains(run), "{name} lacks {run:?}");
    }
}

/// The two smoke scripts run the same steps, so neither falls behind.
#[test]
fn the_smoke_scripts_run_the_same_steps() {
    let steps = |file: &str, call: &str, quote: char| -> Vec<String> {
        read(file)
            .lines()
            .filter_map(|l| l.trim().strip_prefix(call))
            .filter_map(|l| l.split(quote).next().map(str::to_string))
            .collect()
    };
    let sh = steps("scripts/smoke.sh", "run \"", '"');
    let mut ps = steps("scripts/smoke.ps1", "Step '", '\'');
    // smoke.sh ends a check with a signal, which Windows has none of.
    assert_eq!(ps.pop().as_deref(), Some("a timeout ends the check"));
    assert!(sh.len() > 10, "{sh:?}");
    assert_eq!(sh, ps);
}

/// int-asf52b#ac11: a finished release run starts the check, which covers
/// each channel and system, updates from the version before, and needs no
/// secret and no permission but to read.
#[test]
fn a_release_is_installed_through_every_channel() {
    let yml = read(".github/workflows/release-check.yml");
    assert!(yml.contains("workflow_run:\n    workflows: [release]\n    types: [completed]"));
    assert!(read(".github/workflows/release.yml").starts_with("name: release\n"));
    assert!(yml.contains("\npermissions:\n  contents: read\n"), "{yml}");
    assert_eq!(yml.matches("permissions:").count(), 1, "one set for all");
    assert!(!yml.contains("secrets."), "no secret: {yml}");
    assert!(job(&yml, "which").contains("workflow_run.conclusion == 'success'"));
    let unix = job(&yml, "unix");
    for leg in [
        "{ channel: binary, os: ubuntu-22.04 }",
        "{ channel: binary, os: ubuntu-22.04-arm }",
        "{ channel: binary, os: macos-26 }",
        "{ channel: binary, os: macos-26-intel }",
        "{ channel: brew, os: macos-26 }",
        "{ channel: cargo, os: ubuntu-26.04 }",
        "{ channel: mise, os: ubuntu-26.04 }",
        "run: sh scripts/check-release.sh \"$CHANNEL\" \"$VERSION\" \"$PREVIOUS\"",
        "fail-fast: false",
    ] {
        assert!(unix.contains(leg), "{leg}: {unix}");
    }
    let windows = job(&yml, "windows");
    assert!(
        windows.contains("run: ./scripts/check-release.ps1 $env:VERSION $env:PREVIOUS"),
        "{windows}"
    );
    for uses in yml.lines().filter_map(|l| l.split_once("uses: ")) {
        let sha = uses.1.split_once('@').unwrap().1;
        assert!(
            sha.split(' ').next().unwrap().len() == 40,
            "{}: pin the action by its commit",
            uses.1
        );
    }
}
