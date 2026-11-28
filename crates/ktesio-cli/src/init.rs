use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use ktesio_hosts::{self as hosts, Detected, Env, Host, Op, Step, StepState};
use ktesio_model::{Error, Repo, Result};
use serde::Serialize;

use crate::args::Args;
use crate::emit;

#[derive(Serialize)]
struct Out<'a> {
    root: String,
    hosts: Vec<HostOut<'a>>,
    dry_run: bool,
    steps: Vec<Step>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hints: Vec<&'static str>,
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

fn pick_hosts(arg: &str, found: &[Detected]) -> Result<Vec<Host>> {
    if arg == "auto" {
        let v: Vec<Host> = found.iter().filter(|d| d.found()).map(|d| d.host).collect();
        if v.is_empty() {
            return Err(Error::env(
                "no supported host found (Claude Code, Codex, Copilot CLI, ZCode); pass --host claude, codex, copilot or zcode",
            ));
        }
        return Ok(v);
    }
    let mut v = Vec::new();
    for h in arg.split(',') {
        let h = Host::parse(h.trim()).ok_or_else(|| {
            Error::usage(format!(
                "unknown host {h:?}; use auto, claude, codex, copilot or zcode"
            ))
        })?;
        if !v.contains(&h) {
            v.push(h);
        }
    }
    Ok(v)
}

/// One-line suggestions for layouts Ktesio Build can migrate from.
fn hints(root: &Path) -> Vec<&'static str> {
    let mut h = Vec::new();
    if root.join(".specify").is_dir() {
        h.push("SpecKit layout found: /kb-migrate will import it");
    }
    if ["_bmad", ".bmad-core", "bmad"]
        .iter()
        .any(|d| root.join(d).is_dir())
    {
        h.push("BMAD layout found: /kb-migrate will import it");
    }
    match ktesio_model::framework_block(root) {
        Some("BMAD") => h.push(
            "AGENTS.md has a BMAD workflow block: the Ktesio Build block defers to it until /kb-migrate finishes",
        ),
        Some(_) => h.push(
            "AGENTS.md has a SpecKit block: the Ktesio Build block defers to it until /kb-migrate finishes",
        ),
        None => {}
    }
    h
}

fn ask_user_level(ops: &[Op]) -> bool {
    let n = ops
        .iter()
        .filter(|o| {
            matches!(
                o,
                Op::File {
                    user: true,
                    content: Some(_),
                    ..
                }
            )
        })
        .count();
    if n == 0 || !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return false;
    }
    print!("Write {n} tier profiles to your Codex home folder (user-level)? [y/N] ");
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
    let env = Env::from_process();
    let found = hosts::detect(&root, &env);
    let picked = pick_hosts(&host_arg, &found)?;
    let (_cfg, ops) = hosts::plan(&root, &picked, &env)?;
    // Never prompt inside an agent host: hosts run commands in a PTY, so a
    // prompt would look interactive and hang the agent.
    let allow_user = yes || (!dry && !json && env.active().is_none() && ask_user_level(&ops));
    let steps = hosts::apply(&ops, dry, allow_user)?;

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
        dry_run: dry,
        steps,
        hints: hints(&root),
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
    for h in &o.hints {
        s.push_str(&format!("hint: {h}\n"));
    }
    s.push_str("next: ktb doctor\n");
    s
}
