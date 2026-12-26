//! Concise GitHub-Flavored Markdown PR summaries for `ktb check --format markdown`
//! and `ktb digest --format markdown` (int-76wdsa#ac2).

use std::fmt::Write;

use ktesio_model::{Config, Kind, Record, Repo, StatusArgs, status};

use crate::check::CheckOut;
use crate::digest::DigestOut;

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace(['\r', '\n'], " ")
}

fn append_intents_section(out: &mut String, repo: &Repo, cfg: &Config) {
    let args = StatusArgs {
        left: true,
        ..Default::default()
    };
    let Ok(st) = status(repo, cfg, None, args) else {
        return;
    };
    let _ = writeln!(out, "### Intents & Acceptance Checks\n");
    let Some(left) = st.left else {
        return;
    };
    if left.intents.is_empty() {
        let _ = writeln!(out, "All active intents complete ({} done).\n", left.done);
        return;
    }
    let _ = writeln!(out, "| Intent | Title | Status | ACs |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    for it in left.intents.iter().take(25) {
        let state = if it.status.is_empty() {
            it.state.as_str()
        } else {
            it.status.as_str()
        };
        let acs = if it.acs.is_empty() {
            "—"
        } else {
            it.acs.as_str()
        };
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {} |",
            md_cell(&it.id),
            md_cell(&it.title),
            md_cell(state),
            md_cell(acs)
        );
    }
    if left.more > 0 {
        let _ = writeln!(out, "\n_...and {} more intent(s)._\n", left.more);
    } else {
        out.push('\n');
    }
}

fn append_open_assumptions(out: &mut String, repo: &Repo) {
    let Ok((records, _)) = repo.load(&[Kind::Assumption, Kind::Decision]) else {
        return;
    };
    let active = crate::check::active(&records);
    let asms: Vec<&Record> = active
        .into_iter()
        .filter(|r| r.meta.kind == Kind::Assumption)
        .collect();
    let _ = writeln!(out, "### Open Assumptions\n");
    if asms.is_empty() {
        let _ = writeln!(out, "No unsettled assumptions.\n");
        return;
    }
    let _ = writeln!(out, "| ID | Title | Confidence | Leash |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    for r in asms.iter().take(20) {
        let conf = r
            .meta
            .confidence
            .map(|c| format!("{:.0}%", c * 100.0))
            .unwrap_or_else(|| "—".into());
        let leash = r
            .meta
            .leash
            .map(|l| l.to_string())
            .unwrap_or_else(|| "—".into());
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {} |",
            md_cell(&r.meta.id),
            md_cell(&r.meta.title),
            conf,
            leash
        );
    }
    out.push('\n');
}

/// Render `ktb check` output as a concise GFM PR summary covering intents,
/// AC status, drift findings, and unsettled assumptions.
pub fn check_markdown(repo: &Repo, cfg: &Config, check: &CheckOut) -> String {
    let errors = check
        .findings
        .iter()
        .filter(|f| f.severity == "error")
        .count();
    let warns = check
        .findings
        .iter()
        .filter(|f| f.severity != "error")
        .count();
    let mut out = String::new();
    let badge = if check.ok {
        "✅ Ktesio Build check passed"
    } else {
        "❌ Ktesio Build check failed"
    };
    let _ = writeln!(out, "## {badge}\n");
    let _ = writeln!(
        out,
        "Scope: `{}` · Records: {} · Errors: {} · Warnings: {}\n",
        check.scope, check.records, errors, warns
    );
    if let Some(w) = &check.warning {
        let _ = writeln!(out, "> ⚠️ Warning: {}\n", md_cell(w));
    }
    if let Some(s) = &check.stale {
        let _ = writeln!(out, "> ⚠️ Stale index: {}\n", md_cell(s));
    }

    append_intents_section(&mut out, repo, cfg);

    let _ = writeln!(out, "### Drift Findings\n");
    if check.findings.is_empty() {
        let _ = writeln!(out, "No drift findings.\n");
    } else {
        let _ = writeln!(out, "| Severity | Kind | ID | Details |");
        let _ = writeln!(out, "| --- | --- | --- | --- |");
        for f in check.findings.iter().take(40) {
            let _ = writeln!(
                out,
                "| {} | `{}` | `{}` | {} |",
                md_cell(f.severity),
                md_cell(f.kind),
                md_cell(&f.id),
                md_cell(&f.msg)
            );
        }
        if check.findings.len() > 40 {
            let _ = writeln!(
                out,
                "\n_...and {} more finding(s)._\n",
                check.findings.len() - 40
            );
        } else {
            out.push('\n');
        }
    }

    append_open_assumptions(&mut out, repo);
    out
}

/// Render `ktb digest` output as a concise GFM PR summary covering built
/// commits, intents & ACs, drift findings, unsettled assumptions, and cost.
pub fn digest_markdown(repo: &Repo, cfg: &Config, d: &DigestOut) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "## Ktesio Build Digest\n");

    if !d.built.is_empty() {
        let _ = writeln!(out, "### Built\n");
        let _ = writeln!(out, "| Commit | Subject | Task |");
        let _ = writeln!(out, "| --- | --- | --- |");
        for b in d.built.iter().take(25) {
            let sha = &b.sha[..b.sha.len().min(8)];
            let _ = writeln!(
                out,
                "| `{}` | {} | {} |",
                sha,
                md_cell(&b.subject),
                if b.task.is_empty() {
                    "—".into()
                } else {
                    format!("`{}`", md_cell(&b.task))
                }
            );
        }
        out.push('\n');
    }

    append_intents_section(&mut out, repo, cfg);

    let _ = writeln!(out, "### Unsettled Assumptions\n");
    if d.waiting.is_empty() {
        let _ = writeln!(out, "No unsettled assumptions.\n");
    } else {
        let _ = writeln!(out, "| ID | Title | Confidence | Uses / Leash | Commits |");
        let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
        for w in &d.waiting {
            let _ = writeln!(
                out,
                "| `{}` | {} | {:.0}% | {}/{} | {} |",
                md_cell(&w.id),
                md_cell(&w.title),
                w.confidence * 100.0,
                w.used,
                w.leash,
                w.commits
            );
        }
        out.push('\n');
    }

    let _ = writeln!(out, "### Drift Findings\n");
    if d.drift.is_empty() {
        let _ = writeln!(out, "No drift findings.\n");
    } else {
        for item in d.drift.iter().take(30) {
            let _ = writeln!(out, "- {}", md_cell(item));
        }
        out.push('\n');
    }

    if !d.cost.is_empty() {
        let _ = writeln!(out, "### Cost by Tier\n");
        let _ = writeln!(out, "| Tier | Tasks | First Try | Tokens |");
        let _ = writeln!(out, "| --- | --- | --- | --- |");
        for c in &d.cost {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                md_cell(&c.tier),
                c.tasks,
                c.first_try,
                c.tokens
            );
        }
        out.push('\n');
    }

    out
}
