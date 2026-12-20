//! Optional evidence on checked-out branches. Read Git objects through this
//! checkout, never through a sibling's working files or configuration.
use ktesio_model::{self as model, Config, Kind, Repo, StatusOut};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

#[derive(Serialize)]
pub struct Report<'a> {
    #[serde(flatten)]
    status: &'a StatusOut,
    worktrees: Vec<Evidence>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    worktree_warnings: Vec<String>,
}

#[derive(Serialize)]
struct Evidence {
    branch: String,
    commit: String,
    criteria: BTreeSet<String>,
    verified: bool,
}

impl Report<'_> {
    pub fn human(&self) -> String {
        use std::fmt::Write;
        let mut out = super::human_status(self.status);
        out.push_str("\nSibling worktrees (unmerged, no local credit)\n");
        for e in &self.worktrees {
            let kind = if e.verified {
                "verified commit"
            } else {
                "reference only"
            };
            let ids = e
                .criteria
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "  {} {} ({kind}) {ids}", e.branch, e.commit);
        }
        if self.worktrees.is_empty() {
            out.push_str("  No matching evidence found.\n");
        }
        for warn in &self.worktree_warnings {
            let _ = writeln!(out, "  {warn}");
        }
        out
    }
}

fn local<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut v = vec![
        "--no-lazy-fetch",
        "--no-replace-objects",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "log.showSignature=false",
        "-c",
        "grep.fullName=false",
        "-c",
        "blame.ignoreRevsFile=",
    ];
    v.extend_from_slice(args);
    v
}

pub fn report<'a>(repo: &Repo, cfg: &Config, status: &'a StatusOut) -> model::Result<Report<'a>> {
    let mut out = Report {
        status,
        worktrees: vec![],
        worktree_warnings: vec![],
    };
    let Some(left) = &status.left else {
        return Ok(out);
    };
    let root = &repo.root;
    let Some(top) = root.ancestors().find(|p| p.join(".git").exists()) else {
        return Ok(out);
    };
    let relative = root.strip_prefix(top).expect("ancestor");
    let siblings = model::sibling_worktrees(top);
    if siblings.is_empty() {
        return Ok(out);
    }
    let (records, _) = repo.load(&[Kind::Intent])?;
    let intents = records.iter().map(|r| (r.meta.id.as_str(), r)).collect();
    let mut wanted = HashSet::new();
    for item in &left.intents {
        for id in model::status_aliases(&records, &item.id) {
            for ac in &item.missing {
                wanted.insert(format!("{id}#{ac}"));
            }
        }
    }
    if wanted.is_empty() {
        return Ok(out);
    }
    let Ok(list) = model::git(root, &local(&["worktree", "list", "--porcelain", "-z"])) else {
        out.worktree_warnings
            .push("Cannot list local branches with lazy fetching disabled.".into());
        return Ok(out);
    };
    for block in list.split("\0\0") {
        let field = |key: &str| block.split('\0').find_map(|s| s.strip_prefix(key));
        let (Some(path), Some(tip), Some(branch)) = (
            field("worktree "),
            field("HEAD "),
            field("branch refs/heads/"),
        ) else {
            continue;
        };
        let Ok(path) = Path::new(path).canonicalize() else {
            continue;
        };
        if !siblings.contains(&path) || field("prunable").is_some() {
            continue;
        }
        let Ok(rows) = cited(root, tip, &wanted) else {
            out.worktree_warnings.push(format!(
                "Could not read all local Git evidence on {branch}."
            ));
            continue;
        };
        for (commit, criteria) in rows {
            let project = path.join(relative);
            let verified = model::git(root, &local(&["log", "-1", "--format=%B", &commit, "--"]))
                .inspect_err(|_| {
                    out.worktree_warnings.push(format!(
                        "Could not read the message for {commit} on {branch}."
                    ))
                })
                .is_ok_and(|msg| {
                    let trailers = cfg.trackers.build_trailers(&msg, &intents);
                    trailers.iter().any(|&(key, task)| {
                        key == "Ktesio-Task"
                            && project.canonicalize().is_ok_and(|p| p == project)
                            && ktesio_store::passed_commit(&project, task, &commit)
                    })
                });
            out.worktrees.push(Evidence {
                branch: branch.into(),
                commit,
                criteria,
                verified,
            });
        }
    }
    out.worktrees
        .sort_by(|a, b| (&a.branch, &a.commit).cmp(&(&b.branch, &b.commit)));
    Ok(out)
}

// Attribute only surviving citations. A deleted line, a message naming
// a check, or a commit reachable from HEAD doesn't supply a new reference.
fn cited(
    root: &Path,
    tip: &str,
    wanted: &HashSet<String>,
) -> Result<BTreeMap<String, BTreeSet<String>>, model::GitError> {
    let mut rows: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let range = format!("HEAD..{tip}");
    let log = model::git(root, &local(&["rev-list", &range, "--"]))?;
    let unique: HashSet<_> = log.lines().collect();
    if unique.is_empty() {
        return Ok(rows);
    }
    let mut args = local(&[
        "grep",
        "--no-color",
        "--no-textconv",
        "-I",
        "-z",
        "-l",
        "-F",
    ]);
    for key in wanted {
        args.extend(["-e", key]);
    }
    args.extend([tip, "--", "."]);
    let Some(paths) = model::git_find(root, &args)? else {
        return Ok(rows);
    };
    for entry in paths.split_terminator('\0') {
        let Some((_, file)) = entry.split_once(':') else {
            continue;
        };
        if !model::View::citation_path(file) {
            continue;
        }
        let lines = model::git(
            root,
            &local(&[
                "blame",
                "--ignore-revs-file",
                "",
                "--no-textconv",
                "--porcelain",
                &range,
                "--",
                file,
            ]),
        )?;
        let mut source = None;
        for line in lines.lines() {
            if let Some(text) = line.strip_prefix('\t') {
                if let Some(sha) = source.take() {
                    let mut refs = HashSet::new();
                    model::citations(text, &mut refs);
                    for key in refs.intersection(wanted) {
                        rows.entry(String::from(sha))
                            .or_default()
                            .insert(key.clone());
                    }
                }
            } else if let Some((hash, _)) = line.split_once(' ')
                && unique.contains(hash)
            {
                source = Some(hash);
            }
        }
    }
    Ok(rows)
}
