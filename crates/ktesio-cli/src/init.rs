use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use ktesio_hosts::{self as hosts, Detected, Env, Host, Op, Stale, Step, StepState};
use ktesio_model::{Error, Repo, Result, VERSION};
use serde::Serialize;

use crate::args::Args;
use crate::emit;

#[derive(Serialize)]
struct Out<'a> {
    root: String,
    hosts: Vec<HostOut<'a>>,
    /// Hosts found here that a plain init leaves out of a repo set up for
    /// others: `--host` adds them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_added: Vec<HostOut<'a>>,
    dry_run: bool,
    steps: Vec<Step>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hints: Vec<String>,
    /// HEAD is behind its upstream: pull before importing.
    #[serde(skip_serializing_if = "Option::is_none")]
    behind: Option<crate::upstream::Behind>,
    /// The embedding model, when init fetched it: `on (<model>)`, or
    /// `off (model not fetched: <why>; run ktb sync)`. A failed fetch is a
    /// note, never an init failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    embeddings: Option<String>,
}

#[derive(Serialize)]
struct HostOut<'a> {
    host: &'a str,
    signals: String,
}

/// The repo root: an existing Ktesio Build repo above `cwd`, else the git root,
/// else `cwd` itself.
fn root_for(cwd: &Path) -> PathBuf {
    if let Ok(r) = Repo::discover(cwd) {
        return r.root;
    }
    cwd.ancestors()
        .find(|d| d.join(".git").exists())
        .unwrap_or(cwd)
        .to_path_buf()
}

/// `claude, codex, copilot, zcode or opencode`, from `Host::ALL`.
fn or_list() -> String {
    let keys: Vec<_> = Host::ALL.iter().map(|h| h.key()).collect();
    let (last, rest) = keys.split_last().expect("hosts");
    format!("{} or {last}", rest.join(", "))
}

fn pick_hosts(root: &Path, arg: &str, found: &[Detected]) -> Result<Vec<Host>> {
    if arg == "auto" {
        let v = hosts::auto_hosts(root, found);
        if v.is_empty() {
            let labels: Vec<_> = Host::ALL.iter().map(|h| h.label()).collect();
            return Err(Error::env(format!(
                "no supported host found ({}); pass --host {}",
                labels.join(", "),
                or_list(),
            )));
        }
        return Ok(v);
    }
    let mut v = Vec::new();
    for h in arg.split(',') {
        let h = Host::parse(h.trim())
            .ok_or_else(|| Error::usage(format!("unknown host {h:?}; use auto, {}", or_list())))?;
        if !v.contains(&h) {
            v.push(h);
        }
    }
    Ok(v)
}

/// One-line suggestions for layouts Ktesio Build can migrate from. A layout
/// is named only until it is imported: the specs and notes an import keeps
/// (`.specify/memory`, `_bmad/custom`) would otherwise hint forever.
fn hints(root: &Path) -> Vec<String> {
    let mut h = Vec::new();
    let speckit = root.join(".specify").is_dir();
    let bmad = ["_bmad", ".bmad-core", "bmad"]
        .iter()
        .any(|d| root.join(d).is_dir());
    // Imported records carry a `source` and the framework's tag.
    let recs = if speckit || bmad {
        Repo::new(root)
            .load(&ktesio_model::Kind::ALL)
            .map(|x| x.0)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let imported = |tags: &[&str]| {
        recs.iter().any(|r| {
            !r.meta.source.is_empty() && r.meta.tags.iter().any(|t| tags.contains(&t.as_str()))
        })
    };
    if speckit && !imported(&["speckit", "constitution"]) {
        h.push("SpecKit layout found: /ktb-migrate will import it".into());
    }
    if bmad && !imported(&["bmad"]) {
        h.push("BMAD layout found: /ktb-migrate will import it".into());
    }
    if let Some((fw, file)) = ktesio_model::framework_block(root) {
        h.push(format!(
            "{file} has a {fw} workflow block: the Ktesio Build block defers to it until /ktb-migrate finishes"
        ));
    }
    if let Some(i) = crate::doctor::ignored_records(root) {
        h.push(format!("{}: {}", i.say(), crate::doctor::Ignored::FIX));
    }
    h
}

/// User-level files this run would change: a file whose content differs
/// from what is on disk, or a removal of a path that is there.
fn user_level_changes(ops: &[Op]) -> usize {
    ops.iter()
        .filter(|o| match o {
            Op::File {
                user: true,
                abs,
                content: Some(c),
                ..
            } => std::fs::read(abs).map_or(true, |cur| cur != c.as_bytes()),
            Op::Remove {
                user: true, abs, ..
            } => abs.symlink_metadata().is_ok(),
            _ => false,
        })
        .count()
}

fn ask_user_level(ops: &[Op]) -> bool {
    let n = user_level_changes(ops);
    if n == 0 || !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return false;
    }
    let only_codex = ops.iter().all(|o| match o {
        Op::File {
            user: true, rel, ..
        }
        | Op::Remove {
            user: true, rel, ..
        } => rel.contains("codex"),
        _ => true,
    });
    if only_codex {
        let what = if n == 1 { "profile" } else { "profiles" };
        print!("Write or remove {n} tier {what} in your Codex home folder (user-level)? [y/N] ");
    } else {
        let what = if n == 1 { "file" } else { "files" };
        print!("Write or remove {n} user-level host config {what} under your home folder? [y/N] ");
    }
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).is_ok() && matches!(line.trim(), "y" | "Y" | "yes")
}

pub fn run(cwd: &Path, a: &mut Args, json: bool) -> Result<u8> {
    let host_arg = a.value("host")?.unwrap_or_else(|| "auto".into());
    let yes = a.flag("yes");
    let dry = a.flag("dry-run");
    a.done()?;

    let root = root_for(cwd);
    if let Some(Stale::Newer(v)) = hosts::stale(&root) {
        return Err(Error::env(format!(
            "the skills and agents here were written by ktb {v}, newer than this ktb ({VERSION}); run `ktb update` first, or delete {} to install this ktb's",
            hosts::STAMP_FILE
        )));
    }
    let env = Env::from_process();
    let found = hosts::detect(&root, &env);
    let picked = pick_hosts(&root, &host_arg, &found)?;
    // A `--host` a person typed names the hosts on purpose, so it writes
    // back a host file a commit deleted; with no `--host`, or from
    // `ktb update`'s refresh, the deletion stands.
    let restore = host_arg != "auto" && std::env::var_os(hosts::REFRESH_ENV).is_none();
    let (cfg, ops) = hosts::plan(&root, &picked, &env, restore)?;
    // Never prompt inside an agent host: hosts run commands in a PTY, so a
    // prompt would look interactive and hang the agent.
    let allow_user = yes || (!dry && !json && env.active().is_none() && ask_user_level(&ops));
    let mut steps = hosts::apply(&ops, dry, allow_user)?;
    if let Some(st) = hosts::stamp_after(&root, &cfg, &picked, &steps, dry, &env)? {
        steps.push(st);
    }
    // After the files, with the full limits, so the first pack or recall
    // has the model; a failure leaves it to `ktb sync`.
    let embeddings = if dry {
        None
    } else {
        ktesio_index::fetch_model(&cfg).map(|r| r.unwrap_or_else(|e| e))
    };

    let out = Out {
        root: root.display().to_string(),
        hosts: picked
            .iter()
            .map(|h| HostOut {
                host: h.key(),
                signals: found
                    .iter()
                    .find(|d| d.host == *h)
                    .map(|d| d.signals())
                    .unwrap_or_default(),
            })
            .collect(),
        not_added: if host_arg == "auto" {
            hosts::not_added(&picked, &found)
                .into_iter()
                .map(|d| HostOut {
                    host: d.host.key(),
                    signals: d.signals(),
                })
                .collect()
        } else {
            Vec::new()
        },
        dry_run: dry,
        steps,
        hints: hints(&root),
        behind: crate::upstream::behind(&root),
        embeddings,
    };
    emit(json, &out, || human(&out))?;
    Ok(0)
}

fn human(o: &Out) -> String {
    let hs: Vec<String> = o
        .hosts
        .iter()
        .map(|h| {
            if h.signals.is_empty() {
                h.host.to_string()
            } else {
                format!("{} ({})", h.host, h.signals)
            }
        })
        .collect();
    let mut s = format!(
        "ktb init{}  {}\n",
        if o.dry_run { " --dry-run" } else { "" },
        hs.join(", ")
    );
    let mut same = 0;
    for st in &o.steps {
        let w = match st.state {
            StepState::Created => "created",
            StepState::Updated => "updated",
            StepState::Skipped => "skipped",
            StepState::Removed => "removed",
            StepState::Unchanged => {
                same += 1;
                continue;
            }
        };
        let note = if st.note.is_empty() {
            String::new()
        } else {
            format!("  ({})", st.note)
        };
        s.push_str(&format!("  {w:<8} {}{note}\n", st.path));
    }
    if same > 0 {
        s.push_str(&format!("  {same} unchanged\n"));
    }
    if !o.not_added.is_empty() {
        let all: Vec<&str> = o.hosts.iter().chain(&o.not_added).map(|h| h.host).collect();
        let found: Vec<String> = o
            .not_added
            .iter()
            .map(|h| format!("{} ({})", h.host, h.signals))
            .collect();
        s.push_str(&format!(
            "hint: found {}, not set up here: add with `ktb init --host {}`\n",
            found.join(", "),
            all.join(",")
        ));
    }
    for h in &o.hints {
        s.push_str(&format!("hint: {h}\n"));
    }
    if let Some(b) = &o.behind {
        let import = if o.hints.iter().any(|h| h.contains("ktb-migrate")) {
            "; pull before `ktb import`"
        } else {
            ""
        };
        s.push_str(&format!("warning: {}{import}\n", b.say()));
    }
    match o.embeddings.as_deref() {
        Some(e) if e.starts_with("off") => s.push_str(&format!("note: embeddings {e}\n")),
        Some(e) => s.push_str(&format!("embeddings {e}\n")),
        None => {}
    }
    s.push_str("next: ktb doctor\n");
    s
}

/// Called after commands that don't show it themselves. For a person at a
/// terminal: say on stderr when the repo's installed skills and agents don't
/// match this `ktb`. A piped run pays one isatty call and reads nothing.
pub fn stale_notice(cmd: &str) {
    const SKIP: [&str; 11] = [
        "mcp",
        "update",
        "init",
        "doctor",
        "status",
        "help",
        "--help",
        "-h",
        "version",
        "--version",
        "-V",
    ];
    if SKIP.contains(&cmd) || !std::io::stderr().is_terminal() {
        return;
    }
    let Ok(cwd) = std::env::current_dir() else {
        return;
    };
    let Ok(repo) = Repo::discover(&cwd) else {
        return;
    };
    if let Some(n) = hosts::stale_note(&repo.root) {
        let _ = writeln!(std::io::stderr(), "ktb: {n}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_names_hosts_not_added_with_the_command_to_add_them() {
        let host = |host, signals: &str| HostOut {
            host,
            signals: signals.to_string(),
        };
        let o = Out {
            root: "/r".into(),
            hosts: vec![host("claude", "repo files")],
            not_added: vec![host("opencode", "cli on PATH, config folder")],
            dry_run: false,
            steps: Vec::new(),
            hints: Vec::new(),
            behind: None,
            embeddings: None,
        };
        assert!(human(&o).contains(
            "hint: found opencode (cli on PATH, config folder), not set up here: add with `ktb init --host claude,opencode`\n"
        ));
        let o = Out {
            not_added: Vec::new(),
            ..o
        };
        assert!(!human(&o).contains("not set up here"));
        let o = Out {
            embeddings: Some("off (model not fetched: no network; run ktb sync)".into()),
            ..o
        };
        assert!(human(&o).contains(
            "note: embeddings off (model not fetched: no network; run ktb sync)\nnext: ktb doctor\n"
        ));
        let o = Out {
            embeddings: Some("on (org/model)".into()),
            ..o
        };
        assert!(human(&o).contains("\nembeddings on (org/model)\nnext: ktb doctor\n"));
    }
}
