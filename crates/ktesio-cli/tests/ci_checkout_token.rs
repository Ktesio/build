//! Workflow checkouts drop the job's token once cloned, so later steps
//! cannot read it from git's config.

/// Every workflow in `.github/workflows/`, read when the test runs, so a new
/// one is checked too: (file name, text).
fn workflows() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "yml" || x == "yaml"))
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&p).unwrap())
        })
        .collect();
    out.sort();
    assert!(out.len() >= 5, "found {} workflows", out.len());
    out
}

/// Whether a step drops its token: `persist-credentials` set to exactly
/// `false` (not `"false"`, an expression or a typo).
fn drops_token(step: &str) -> bool {
    let set: Vec<&str> = step
        .lines()
        .filter_map(|l| l.trim().strip_prefix("persist-credentials:"))
        .map(str::trim)
        .collect();
    assert!(
        set.iter().all(|v| *v == "false"),
        "persist-credentials must be false:\n{step}"
    );
    set == ["false"]
}

/// Each checkout step: the job it is in, and the step's lines.
fn checkouts(text: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut job = String::new();
    for (i, l) in lines.iter().enumerate() {
        if l.starts_with("  ") && !l.starts_with("   ") && l.ends_with(':') {
            job = l.trim().trim_end_matches(':').to_string();
        }
        if !l.contains("uses: actions/checkout@") {
            continue;
        }
        let indent = l.len() - l.trim_start().len();
        // The step runs to the next `- ` at its dash's indent, or a job.
        let dash = if l.trim_start().starts_with("- ") {
            indent
        } else {
            indent - 2
        };
        let mut step = vec![*l];
        for n in &lines[i + 1..] {
            let ind = n.len() - n.trim_start().len();
            if !n.trim().is_empty() && ind <= dash {
                break;
            }
            step.push(n);
        }
        out.push((job.clone(), step.join("\n")));
    }
    out
}

/// int-rxj5kg#ac1: every checkout sets `persist-credentials: false`, but
/// the release `meta` job (read-only token, `git ls-remote` on a private
/// repository) and the Homebrew tap checkout, which pushes with its own
/// app token.
#[test]
fn checkouts_keep_no_token_unless_a_step_needs_it() {
    let mut kept = Vec::new();
    let mut seen = 0;
    for (file, text) in &workflows() {
        for (job, step) in checkouts(text) {
            seen += 1;
            if drops_token(&step) {
                continue;
            }
            kept.push(format!("{file} {job}"));
            assert!(
                (*file == "release.yml" && job == "meta")
                    || (*file == "release.yml"
                        && job == "homebrew"
                        && step.contains("token: ${{ steps.app.outputs.token }}")),
                "{file}: the checkout in job {job} keeps its token:\n{step}"
            );
        }
    }
    assert!(seen >= 9, "found {seen} checkouts");
    assert_eq!(kept, ["release.yml meta", "release.yml homebrew"]);
}

/// int-rxj5kg#ac1: the job that holds `contents: write` keeps no token in
/// git's config; it uploads with `gh` and `GH_TOKEN`.
#[test]
fn the_publish_job_drops_its_write_token() {
    let all = workflows();
    let release = &all.iter().find(|w| w.0 == "release.yml").unwrap().1;
    let publish: Vec<_> = checkouts(release)
        .into_iter()
        .filter(|(job, _)| job == "publish")
        .collect();
    assert_eq!(publish.len(), 1);
    assert!(drops_token(&publish[0].1));
}
