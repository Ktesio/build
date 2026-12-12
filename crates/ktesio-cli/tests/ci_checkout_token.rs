//! Workflow checkouts drop the job's token once cloned, so later steps
//! cannot read it from git's config.

const WORKFLOWS: &[(&str, &str)] = &[
    ("ci.yml", include_str!("../../../.github/workflows/ci.yml")),
    (
        "docs.yml",
        include_str!("../../../.github/workflows/docs.yml"),
    ),
    (
        "install.yml",
        include_str!("../../../.github/workflows/install.yml"),
    ),
    (
        "pr-title.yml",
        include_str!("../../../.github/workflows/pr-title.yml"),
    ),
    (
        "release.yml",
        include_str!("../../../.github/workflows/release.yml"),
    ),
];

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
    for (file, text) in WORKFLOWS {
        for (job, step) in checkouts(text) {
            seen += 1;
            if step.contains("persist-credentials: false") {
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
    let release = WORKFLOWS.iter().find(|w| w.0 == "release.yml").unwrap().1;
    let publish: Vec<_> = checkouts(release)
        .into_iter()
        .filter(|(job, _)| job == "publish")
        .collect();
    assert_eq!(publish.len(), 1);
    assert!(publish[0].1.contains("persist-credentials: false"));
}
