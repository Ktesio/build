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
        "runs-on: blacksmith-6vcpu-macos-26\n",
        "run: arch -x86_64 /usr/bin/true",
        "timeout-minutes: ",
        "Swatinem/rust-cache@",
        "cargo test --locked -p ktesio-model -p ktesio-verify",
        "python3 scripts/bench-e2e.py target/debug/ktb --host solution",
    ] {
        assert!(macos.contains(want), "the macos job lacks {want:?}");
    }
}

/// int-raa0jf#ac1: Blacksmith runs the installer and builds both Darwin targets.
#[test]
fn installer_and_darwin_builds_use_blacksmith() {
    let sh = job(&read(".github/workflows/install.yml"), "sh");
    let build = job(&read(".github/workflows/release.yml"), "build");
    for matrix in [&sh, &build] {
        assert!(matrix.contains("runs-on: ${{ matrix.os }}"));
    }
    assert!(sh.contains("os: [ubuntu-26.04, blacksmith-6vcpu-macos-26]"));
    for arch in ["aarch64", "x86_64"] {
        let leg = format!("{{ target: {arch}-apple-darwin, os: blacksmith-6vcpu-macos-26 }}");
        assert!(build.contains(&leg), "missing {leg}");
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
        "runs-on: ${{ matrix.os }}",
        "{ channel: binary, os: ubuntu-22.04 }",
        "{ channel: binary, os: ubuntu-22.04-arm }",
        "{ channel: binary, os: blacksmith-6vcpu-macos-26 }",
        "{ channel: binary, os: macos-26-intel }",
        "{ channel: brew, os: blacksmith-6vcpu-macos-26 }",
        "{ channel: cargo, os: ubuntu-26.04 }",
        "{ channel: mise, os: ubuntu-26.04 }",
        "run: sh scripts/check-release.sh \"$CHANNEL\" \"$VERSION\" \"$PREVIOUS\"",
        "fail-fast: false",
    ] {
        assert!(unix.contains(leg), "{leg}: {unix}");
    }
    let windows = job(&yml, "install-ps1");
    assert!(
        windows.contains("run: ./scripts/check-release.ps1 $env:VERSION $env:PREVIOUS"),
        "{windows}"
    );
    // The smoke scripts come from the release under check.
    for leg in [&unix, &windows] {
        for part in [
            "          ref: ${{ needs.which.outputs.version }}\n          path: release\n",
            "CHECK_RELEASE_TREE: ${{ github.workspace }}/release",
        ] {
            assert!(leg.contains(part), "{part}: {leg}");
        }
    }
    assert!(read("scripts/check-release.ps1").contains("$env:CHECK_RELEASE_TREE"));
    for uses in yml.lines().filter_map(|l| l.split_once("uses: ")) {
        let sha = uses.1.split_once('@').unwrap().1;
        assert!(
            sha.split(' ').next().unwrap().len() == 40,
            "{}: pin the action by its commit",
            uses.1
        );
    }
}

/// int-asf52b#ac12: each push to main keeps its own run, while a new push to
/// a pull request still ends the run before it.
#[test]
fn runs_on_main_are_not_cancelled() {
    for file in ["ci.yml", "install.yml", "docs.yml"] {
        let yml = read(&format!(".github/workflows/{file}"));
        let name = file.trim_end_matches(".yml");
        let want = format!(
            "\nconcurrency:\n  group: {name}-${{{{ github.event_name == 'pull_request' && github.ref || github.sha }}}}\n  cancel-in-progress: ${{{{ github.event_name == 'pull_request' }}}}\n"
        );
        assert!(yml.contains(&want), "{file} needs {want}");
    }
}

/// The names the checks of a workflow go by: each job's id and its `name`.
fn check_names(yml: &str) -> Vec<&str> {
    let jobs = yml.split_once("\njobs:\n").unwrap().1;
    jobs.lines()
        .filter_map(|l| {
            let id = l.strip_prefix("  ").and_then(|l| l.strip_suffix(':'));
            id.filter(|id| !id.starts_with([' ', '#']))
                .or_else(|| l.strip_prefix("    name: "))
        })
        .collect()
}

/// int-asf52b#ac12: the checks development.md lists as required are jobs that
/// start on every pull request: one that does not start blocks the merge. The
/// ruleset knows a check by its name alone, so no other job has that name.
#[test]
fn required_checks_start_on_every_pull_request() {
    let doc = read("docs/content/docs/development.md");
    let line = doc
        .lines()
        .find_map(|l| l.split_once("require these checks: "))
        .expect("development.md lists the required checks")
        .1;
    let line = line.split_once('.').unwrap().0;
    let listed: Vec<&str> = line.split(", ").map(|c| c.trim_matches('`')).collect();
    let want = [
        ("check", "ci"),
        ("msrv", "ci"),
        ("coverage", "ci"),
        ("macos", "ci"),
        ("windows", "ci"),
        ("deny", "deny"),
        ("pr-title", "pr-title"),
    ];
    assert_eq!(listed, want.map(|w| w.0));
    for (check, file) in want {
        let yml = read(&format!(".github/workflows/{file}.yml"));
        let head = yml.split_once("\njobs:\n").unwrap().0;
        assert!(head.contains("  pull_request"), "{file}: {head}");
        assert!(!head.contains("paths:"), "{file} has a path filter: {head}");
        let job = job(&yml, check);
        // At job level: a skipped job counts as passed, a renamed one is missing.
        assert!(!job.contains("\n    if: "), "{check} can be skipped");
        assert!(!job.contains("\n    name: "), "{check} has another name");
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
    let mut seen = Vec::new();
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        let file = f.file_name().into_string().unwrap();
        let yml = read(&format!(".github/workflows/{file}"));
        for name in check_names(&yml) {
            if listed.contains(&name) {
                seen.push(format!("{name} in {file}"));
            }
        }
    }
    seen.sort();
    let mut once = want.map(|(check, file)| format!("{check} in {file}.yml"));
    once.sort();
    assert_eq!(seen, once);
}

/// int-tgaz61#ac3: CI's windows job runs core unit tests across all workspace
/// crates, builds ktb.exe, and runs smoke.ps1.
#[test]
fn ci_tests_workspace_unit_tests_on_windows() {
    let windows = job(&read(".github/workflows/ci.yml"), "windows");
    for want in [
        "runs-on: windows-2025\n",
        "cargo test --locked --workspace --lib --bins",
        "cargo build --locked",
        "./scripts/smoke.ps1 target/debug/ktb.exe",
    ] {
        assert!(windows.contains(want), "the windows job lacks {want:?}");
    }
}

/// int-asf52b#ac12: nothing is published before ci is green on the commit.
#[test]
fn a_release_waits_for_ci() {
    let yml = read(".github/workflows/release.yml");
    assert!(job(&yml, "publish").contains("    needs: [meta, build, gate]"));
    let gate = job(&yml, "gate");
    assert!(
        gate.contains("run: sh scripts/wait-ci.sh \"$GITHUB_SHA\""),
        "{gate}"
    );
    assert!(gate.contains("      actions: read"), "{gate}");
    assert!(
        gate.contains("if: needs.meta.outputs.release == 'true'"),
        "{gate}"
    );
    for after in ["crates", "homebrew"] {
        assert!(job(&yml, after).contains("    needs: [meta, publish]"));
    }
}
