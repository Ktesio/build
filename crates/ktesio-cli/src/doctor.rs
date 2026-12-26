//! `ktb doctor`: tests each host capability and Ktesio Build's own parts, and
//! prints the yes / partial / no matrix with the fallback in effect.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ktesio_hosts::{self as hosts, AGENTS, Cap, Env, Host, SKILLS, State};
use ktesio_model::{
    Config, GitError, Kind, Repo, Result, Tiers, VERSION, est_tokens, git, git_find,
    git_find_stdin, in_git, newer, ver,
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::args::Args;
use crate::emit;

#[derive(Serialize)]
struct Out {
    ok: bool,
    root: Option<String>,
    ktesio: Vec<Cap>,
    hosts: Vec<HostOut>,
}

#[derive(Serialize)]
struct HostOut {
    host: &'static str,
    version: Option<String>,
    active: bool,
    tiers: Option<String>,
    ready: bool,
    caps: Vec<Cap>,
}

fn row(
    name: &'static str,
    state: State,
    how: impl Into<String>,
    fallback: impl Into<String>,
) -> Cap {
    Cap {
        name,
        state,
        how: how.into(),
        fallback: fallback.into(),
    }
}

fn set(caps: &mut [Cap], name: &str, state: State, how: String, fallback: &str) {
    if let Some(c) = caps.iter_mut().find(|c| c.name == name) {
        c.state = state;
        c.how = how;
        c.fallback = fallback.into();
    }
}

const REINIT: &str = "run `ktb init`";
/// A rules or MCP file ktb cannot read: init refuses to rewrite it.
const UNREADABLE: &str = "save it as UTF-8 text (or move it aside), then run `ktb init`";
/// A plan init would stop on (a file it cannot read or parse).
const BLOCKED: &str = "fix the file it names (or move it aside), then run `ktb init`";
const CLI_TWINS: &str = "use the CLI twins: ktb status | recall | record";

pub fn run(cwd: &Path, a: &mut Args, json: bool) -> Result<u8> {
    a.done()?;
    let env = Env::from_process();
    let repo = Repo::discover(cwd).ok();
    let root = repo
        .as_ref()
        .map(|r| r.root.clone())
        .unwrap_or_else(|| cwd.to_path_buf());
    let mut k = Vec::new();

    // --- Ktesio Build's own parts
    let cfg = match &repo {
        None => {
            k.push(row(
                "config",
                State::No,
                "no ktesio.toml here or above",
                REINIT,
            ));
            None
        }
        Some(r) => match Config::load(&r.root) {
            Ok(c) => {
                let hs: Vec<&str> = c.tiers.keys().map(String::as_str).collect();
                k.push(row(
                    "config",
                    State::Yes,
                    format!("ktesio.toml, hosts: {}", hs.join(", ")),
                    "",
                ));
                Some(c)
            }
            Err(e) => {
                k.push(row(
                    "config",
                    State::No,
                    e.msg().to_string(),
                    "fix ktesio.toml or delete it and rerun init",
                ));
                None
            }
        },
    };
    if let Some(r) = &repo {
        match r.load(&Kind::ALL) {
            Ok((ok, bad)) if bad.is_empty() => k.push(row(
                "records",
                State::Yes,
                format!("{} valid", ok.len()),
                "",
            )),
            Ok((ok, bad)) => k.push(row(
                "records",
                State::Partial,
                format!("{} valid, {} invalid: {}", ok.len(), bad.len(), bad[0].0),
                "invalid files are skipped; fix them by hand",
            )),
            Err(e) => k.push(row("records", State::No, e.msg().to_string(), "")),
        }
        let ignored = fs::read_to_string(r.root.join(".ktesio/.gitignore"))
            .is_ok_and(|t| t.lines().any(|l| l.trim() == "cache/"));
        k.push(if ignored {
            row(
                "cache ignored",
                State::Yes,
                ".ktesio/.gitignore has cache/",
                "",
            )
        } else {
            row(
                "cache ignored",
                State::No,
                ".ktesio/cache/ is not git-ignored",
                REINIT,
            )
        });
        if let Some(i) = ignored_records(&r.root) {
            k.push(row(
                "records in git",
                if i.private { State::Partial } else { State::No },
                i.say(),
                Ignored::FIX,
            ));
        }
    }
    if let Some(r) = &repo {
        k.push(
            match hosts::block_current(&r.root, "AGENTS.md", &hosts::rules_for(&r.root)) {
                Ok(Some(true)) => row("rules", State::Yes, "AGENTS.md block is current", ""),
                Ok(Some(false)) => row(
                    "rules",
                    State::Partial,
                    "AGENTS.md block is out of date",
                    REINIT,
                ),
                Ok(None) => row(
                    "rules",
                    State::No,
                    "no Ktesio Build block in AGENTS.md, so hosts may skip the ktb skills",
                    REINIT,
                ),
                Err(e) => row("rules", State::No, format!("unreadable: {e}"), UNREADABLE),
            },
        );
        // What a rerun would touch, so the fix can be judged before it runs.
        // Planned only when the stamp is behind.
        // A plan init would stop on gets that error and its own fallback,
        // so the row never sends the person to an init that refuses.
        let would = || match hosts::pending(&r.root, &env) {
            Ok(Some(p)) if !p.is_empty() => {
                const SHOWN: usize = 4;
                let what = format!(
                    "; `ktb init` would change {} file{}: {}{}",
                    p.len(),
                    if p.len() == 1 { "" } else { "s" },
                    p[..p.len().min(SHOWN)].join(", "),
                    match p.len().saturating_sub(SHOWN) {
                        0 => String::new(),
                        more => format!(" and {more} more"),
                    }
                );
                (what, REINIT)
            }
            Ok(_) => (String::new(), REINIT),
            Err(e) => (format!("; `ktb init` would stop: {e}"), BLOCKED),
        };
        k.push(match hosts::stale(&r.root) {
            None => row(
                "installed files",
                State::Yes,
                format!("what ktb {VERSION} installs"),
                "",
            ),
            Some(hosts::Stale::Older(v)) if v.is_empty() => {
                let (what, fix) = would();
                row(
                    "installed files",
                    State::Partial,
                    format!("no .ktesio/installed stamp{what}"),
                    fix,
                )
            }
            Some(hosts::Stale::Older(v)) if v == VERSION => {
                let (what, fix) = would();
                row(
                    "installed files",
                    State::Partial,
                    format!("not what ktb {VERSION} installs{what}"),
                    fix,
                )
            }
            Some(hosts::Stale::Older(v)) => {
                let (what, fix) = would();
                row(
                    "installed files",
                    State::Partial,
                    format!("from ktb {v}; this is ktb {VERSION}{what}"),
                    fix,
                )
            }
            Some(hosts::Stale::Newer(v)) => row(
                "installed files",
                State::Partial,
                format!("from ktb {v}, newer than this ktb ({VERSION})"),
                "run `ktb update`",
            ),
        });
        if let Some((fw, file)) = ktesio_model::framework_block(&r.root) {
            k.push(row(
                "rules conflict",
                State::Partial,
                format!(
                    "{file} also has a {fw} workflow block; the Ktesio Build block defers to it until the move"
                ),
                "run /ktb-migrate; its cleanup removes that block and rewrites ours",
            ));
        }
        k.push(other_workflows(&r.root, &env));
        let left: Vec<String> = hosts::legacy(&r.root, &env)
            .into_iter()
            .filter_map(|o| match o {
                hosts::Op::Remove { rel, .. } => Some(rel),
                _ => None,
            })
            .collect();
        if !left.is_empty() {
            let user = left.iter().any(|p| p.starts_with('~'));
            k.push(row(
                "old names",
                State::Partial,
                format!(
                    "{} from before skills and agents were renamed to ktb-*",
                    left.join(", ")
                ),
                if user {
                    "run `ktb init --yes`; it removes them (user-level too)"
                } else {
                    "run `ktb init`; it removes them"
                },
            ));
        }
    }
    k.push(match env.which(hosts::MCP_CMD) {
        Some(p) => path_row(&p, &env),
        None => row(
            "on PATH",
            State::No,
            match env.which(hosts::OLD_CMD) {
                Some(p) => format!(
                    "only the old `{}` at {}; hosts now start `ktb mcp`",
                    hosts::OLD_CMD,
                    p.display()
                ),
                None => "hosts start the MCP server as `ktb mcp`".into(),
            },
            "install it on PATH: cargo install --path crates/ktesio-cli",
        ),
    });
    k.push(mcp_selftest(cwd));
    let git = git_row(&root);
    let unread = git.state == State::No;
    k.push(git);
    // A cache no command can sync, damaged or a newer ktb's, fails doctor.
    let unusable = match (&repo, &cfg) {
        (Some(r), Some(c)) => index_rows(r, c, &mut k),
        _ => false,
    };
    if let Some(i) = k.iter_mut().find(|c| unread && c.name == "index") {
        i.how
            .push_str("; git unreadable, so sync keeps it as it is");
        if i.state == State::Yes {
            i.state = State::Partial;
            i.fallback = "fix the `git` row, then run `ktb sync`".into();
        }
    }

    // --- Hosts: configured ones plus any detected on this machine.
    let found = hosts::detect(&root, &env);
    let wanted: Vec<Host> = Host::ALL
        .into_iter()
        .filter(|h| {
            cfg.as_ref().is_some_and(|c| c.tiers.contains_key(h.key()))
                || found.iter().any(|d| d.host == *h && d.found())
        })
        .collect();
    // `--version` of Node-based CLIs takes ~100s of ms; run them in parallel.
    let versions: Vec<Option<String>> = std::thread::scope(|s| {
        let hs: Vec<_> = wanted
            .iter()
            .map(|h| {
                let cli = found
                    .iter()
                    .find(|d| d.host == *h)
                    .and_then(|d| d.cli.clone());
                s.spawn(move || cli.and_then(|c| hosts::version(&c, Duration::from_secs(5))))
            })
            .collect();
        hs.into_iter().map(|h| h.join().ok().flatten()).collect()
    });

    let mut hout = Vec::new();
    for (h, version) in wanted.into_iter().zip(versions) {
        let det = found
            .iter()
            .find(|d| d.host == h)
            .expect("detect covers all hosts");
        let tiers = cfg.as_ref().and_then(|c| c.tiers.get(h.key()));
        let mut caps = Vec::new();
        if h.has_cli() {
            caps.push(match (&det.cli, &version) {
                // int-14vtd1#ac2: ktb drives OpenCode as of version 2.
                (Some(_), Some(v)) if h == Host::Opencode && major(v).is_some_and(|m| m < 2) => {
                    row(
                        "cli",
                        State::Partial,
                        format!("{v}: needs OpenCode 2 or newer"),
                        "update OpenCode",
                    )
                }
                (Some(_), Some(v)) => row("cli", State::Yes, v.clone(), ""),
                (Some(p), None) => row(
                    "cli",
                    State::Partial,
                    format!("{} gave no version", p.display()),
                    format!("check `{} --version`", h.bin()),
                ),
                (None, _) => row(
                    "cli",
                    State::No,
                    format!("`{}` not on PATH", h.bin()),
                    format!("install {} or put `{}` on PATH", h.label(), h.bin()),
                ),
            });
        }
        let mut static_caps = hosts::caps(h);
        let expects_mcp = static_caps
            .iter()
            .find(|c| c.name == "mcp client")
            .is_some_and(|c| c.state == State::Yes);
        check_install(h, &root, &env, tiers, &mut static_caps, &mut caps);
        // Only these built-in capabilities are checked on disk (when the host
        // actually supports them). Inherent limits (e.g. token estimates, or
        // Aider having no MCP client) survive any install.
        let ready = caps
            .iter()
            .chain(
                static_caps
                    .iter()
                    .filter(|c| c.name == "skills" || (expects_mcp && c.name == "mcp client")),
            )
            .all(|c| c.state == State::Yes);
        caps.extend(static_caps);
        hout.push(HostOut {
            host: h.key(),
            version,
            active: det.active,
            tiers: tiers.map(crate::tiers_line),
            ready,
            caps,
        });
    }

    let critical = ["config", "on PATH", "mcp server", "git", "records in git"];
    let ok = !unusable
        && k.iter()
            .all(|c| !(critical.contains(&c.name) && c.state == State::No));
    let out = Out {
        ok,
        root: repo.map(|r| r.root.display().to_string()),
        ktesio: k,
        hosts: hout,
    };
    emit(json, &out, || human(&out))?;
    Ok(if ok { 0 } else { 3 })
}

/// The major version in a `--version` line such as `opencode v2.4.5`: the
/// first word that is digits, with an optional `v`, before a `.`.
fn major(line: &str) -> Option<u64> {
    line.split_whitespace().find_map(|w| {
        let w = w.strip_prefix('v').unwrap_or(w);
        let (m, _) = w.split_once('.')?;
        m.parse().ok()
    })
}

/// Rows only this machine can answer: are the files in place, and will the
/// host actually load them.
fn check_install(
    h: Host,
    root: &Path,
    env: &Env,
    tiers: Option<&Tiers>,
    caps: &mut [Cap],
    extra: &mut Vec<Cap>,
) {
    // A plain init refreshes configured hosts only, even with --yes.
    let add = tiers
        .is_none()
        .then(|| format!("run `ktb init --host {}`", h.key()));
    if let Some(fix) = &add {
        extra.push(row("installed", State::No, "not in ktesio.toml", fix));
    }
    let reinit = add.as_deref().unwrap_or(REINIT);
    let skill_dir = match h {
        Host::Claude => ".claude/skills",
        _ => ".agents/skills",
    };
    let missing: Vec<&str> = SKILLS
        .iter()
        .map(|(n, _)| *n)
        .filter(|n| !root.join(skill_dir).join(n).join("SKILL.md").is_file())
        .collect();
    if !missing.is_empty() {
        set(
            caps,
            "skills",
            State::No,
            format!("missing in {skill_dir}/: {}", missing.join(", ")),
            reinit,
        );
    }
    match h {
        Host::Claude => {
            match hosts::claude_md_ok(root) {
                Ok(true) => {}
                Ok(false) => extra.push(row(
                    "rules import",
                    State::No,
                    "CLAUDE.md does not import AGENTS.md",
                    reinit,
                )),
                Err(e) => extra.push(row(
                    "rules import",
                    State::No,
                    format!("unreadable: {e}"),
                    UNREADABLE,
                )),
            }
            match json_mcp(root, ".mcp.json", reinit) {
                Ok(()) => set(
                    caps,
                    "mcp client",
                    State::Yes,
                    ".mcp.json (Claude Code asks once to approve project servers)".into(),
                    "",
                ),
                Err((why, fix)) => set(caps, "mcp client", State::No, why, fix),
            }
            let n = AGENTS
                .iter()
                .filter(|(n, ..)| root.join(format!(".claude/agents/{n}.md")).is_file())
                .count();
            extra.push(if n == AGENTS.len() {
                row(
                    "tier agents",
                    State::Yes,
                    format!("{n} in .claude/agents/"),
                    "",
                )
            } else {
                row(
                    "tier agents",
                    State::Partial,
                    format!("{n} of {} in .claude/agents/", AGENTS.len()),
                    reinit,
                )
            });
        }
        Host::Copilot | Host::Zcode => {
            let (mcp, dir, ext) = if h == Host::Copilot {
                (".mcp.json", ".github/agents", "agent.md")
            } else {
                (".agents/mcp.json", ".zcode/agents", "md")
            };
            if let Err((why, fix)) = json_mcp(root, mcp, reinit) {
                set(caps, "mcp client", State::No, why, fix);
            }
            let n = AGENTS
                .iter()
                .filter(|(n, ..)| root.join(format!("{dir}/{n}.{ext}")).is_file())
                .count();
            extra.push(if n == AGENTS.len() {
                row("tier agents", State::Yes, format!("{n} in {dir}/"), "")
            } else {
                row(
                    "tier agents",
                    State::Partial,
                    format!("{n} of {} in {dir}/", AGENTS.len()),
                    reinit,
                )
            });
        }
        Host::Opencode => {
            // The entry sits in .opencode/opencode.jsonc when that file exists.
            let ent = hosts::opencode_mcp_entry(root);
            let file = ent.rel;
            match mcp_entry(Ok(ent.cmd), file) {
                Err(m) => set(
                    caps,
                    "mcp client",
                    State::No,
                    m.why,
                    &format!("{reinit} and check its note if it skips the entry"),
                ),
                Ok(()) if !ent.current => set(
                    caps,
                    "mcp client",
                    State::No,
                    format!("{file} needs a local server running `ktb mcp`"),
                    &format!("{reinit} and check its note if it skips the entry"),
                ),
                // init keeps the user's other members; name them so an
                // `environment` or `enabled: false` is not unseen.
                Ok(()) if !ent.extra.is_empty() => set(
                    caps,
                    "mcp client",
                    State::Partial,
                    format!(
                        "{file} runs `{}`; its entry also sets {}",
                        hosts::MCP_CMD,
                        ent.extra.join(", ")
                    ),
                    "init keeps these as you wrote them; check they are meant",
                ),
                Ok(()) => {}
            }
            let n = AGENTS
                .iter()
                .filter(|(n, ..)| root.join(format!(".opencode/agents/{n}.md")).is_file())
                .count();
            extra.push(if n == AGENTS.len() {
                row(
                    "tier agents",
                    State::Yes,
                    format!("{n} in .opencode/agents/"),
                    "",
                )
            } else {
                set(
                    caps,
                    "subagents",
                    State::Partial,
                    format!("{n} of {} tier agents in .opencode/agents/", AGENTS.len()),
                    reinit,
                );
                row(
                    "tier agents",
                    State::Partial,
                    format!("{n} of {} in .opencode/agents/", AGENTS.len()),
                    reinit,
                )
            });
        }
        Host::Codex => {
            check_codex_mcp(root, env, reinit, caps);
            extra.push(codex_profiles(env, tiers, reinit));
        }
        Host::Cursor => {
            check_rule_block(root, ".cursor/rules/ktesio.mdc", reinit, extra);
            if let Err((why, fix)) = json_mcp(root, ".cursor/mcp.json", reinit) {
                set(caps, "mcp client", State::No, why, fix);
            }
        }
        Host::Gemini => {
            match hosts::gemini_md_ok(root) {
                Ok(true) => {}
                Ok(false) => extra.push(row(
                    "rules import",
                    State::No,
                    "GEMINI.md does not import AGENTS.md",
                    reinit,
                )),
                Err(e) => extra.push(row(
                    "rules import",
                    State::No,
                    format!("unreadable: {e}"),
                    UNREADABLE,
                )),
            }
            if let Err((why, fix)) = json_mcp(root, ".gemini/settings.json", reinit) {
                set(caps, "mcp client", State::No, why, fix);
            }
        }
        Host::Antigravity => {
            check_rule_block(root, ".agent/rules/ktesio.md", reinit, extra);
            let fix = "run `ktb init --host antigravity --yes`";
            match hosts::user_mcp_path(h, env) {
                Some((rel, abs)) => {
                    if let Err((why, f)) = json_mcp_at(&abs, &rel, fix) {
                        set(caps, "mcp client", State::No, why, f);
                    }
                }
                None => set(
                    caps,
                    "mcp client",
                    State::No,
                    "no home folder for ~/.gemini/antigravity/mcp_config.json".into(),
                    fix,
                ),
            }
        }
        Host::Windsurf => {
            check_rule_block(root, ".windsurf/rules/ktesio.md", reinit, extra);
            let fix = "run `ktb init --host windsurf --yes`";
            match hosts::user_mcp_path(h, env) {
                Some((rel, abs)) => {
                    if let Err((why, f)) = json_mcp_at(&abs, &rel, fix) {
                        set(caps, "mcp client", State::No, why, f);
                    }
                }
                None => set(
                    caps,
                    "mcp client",
                    State::No,
                    "no home folder for ~/.codeium/windsurf/mcp_config.json".into(),
                    fix,
                ),
            }
        }
        Host::Cline => {
            check_rule_block(root, ".clinerules/ktesio.md", reinit, extra);
            if let Err((why, fix)) = json_mcp(root, ".roo/mcp.json", reinit) {
                set(caps, "mcp client", State::No, why, fix);
            }
        }
        Host::Aider => match hosts::aider_conf_ok(root) {
            Ok(true) => {}
            Ok(false) => extra.push(row(
                "rules import",
                State::No,
                ".aider.conf.yml does not list AGENTS.md under read:",
                reinit,
            )),
            Err(e) => extra.push(row(
                "rules import",
                State::No,
                format!("unreadable: {e}"),
                UNREADABLE,
            )),
        },
    }
}

fn check_rule_block(root: &Path, rel: &str, reinit: &str, extra: &mut Vec<Cap>) {
    match hosts::block_current(root, rel, &hosts::rules_for(root)) {
        Ok(Some(true)) => {}
        Ok(Some(false)) => extra.push(row(
            "rules import",
            State::Partial,
            format!("{rel} block is out of date"),
            reinit,
        )),
        Ok(None) => extra.push(row(
            "rules import",
            State::No,
            format!("no Ktesio Build block in {rel}"),
            reinit,
        )),
        Err(e) => extra.push(row(
            "rules import",
            State::No,
            format!("unreadable: {e}"),
            UNREADABLE,
        )),
    }
}

/// Read the launch settings together. Only stale command and argument values
/// are repairable by init. It keeps restrictions and refuses remote entries.
fn json_mcp<'a>(
    root: &Path,
    file: &str,
    reinit: &'a str,
) -> std::result::Result<(), (String, &'a str)> {
    json_mcp_at(&root.join(file), file, reinit)
}

fn json_mcp_at<'a>(
    abs: &Path,
    file: &str,
    reinit: &'a str,
) -> std::result::Result<(), (String, &'a str)> {
    let doc: Value = match fs::read_to_string(abs) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| (format!("{file}: {e}"), BLOCKED))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err((format!("unreadable: {file}: {e}"), UNREADABLE)),
    };
    if !doc.is_object() || doc.get("mcpServers").is_some_and(|v| !v.is_object()) {
        return Err((
            format!("{file} needs a JSON object with mcpServers"),
            BLOCKED,
        ));
    }
    let Some(server) = doc.pointer("/mcpServers/ktesio") else {
        return Err((format!("no ktesio entry in {file}"), reinit));
    };
    let Some(fields) = server.as_object() else {
        return Err((
            format!("{file}: mcpServers.ktesio is not an object"),
            BLOCKED,
        ));
    };
    for (key, value) in fields {
        match (key.as_str(), value.as_bool()) {
            ("disabled" | "enabled", None) => {
                return Err((format!("{file}: invalid ktesio {key} flag"), BLOCKED));
            }
            ("disabled", Some(true)) | ("enabled", Some(false)) => {
                return Err((
                    format!("ktesio disabled in {file} (\"{key}\": {value})"),
                    CLI_TWINS,
                ));
            }
            // Match the transports accepted by init's check_stdio.
            ("type" | "transport", _) if matches!(value.as_str(), Some("stdio" | "local")) => {
                continue;
            }
            ("url" | "httpUrl" | "serverUrl" | "type" | "transport", _) => {
                return Err((
                    format!("{file} sets an incompatible {key} for ktesio"),
                    "check the ktesio entry by hand. It needs a local stdio server",
                ));
            }
            _ => {}
        }
    }
    if fields.get("command").is_some_and(|v| !v.is_string())
        || fields.get("args").is_some_and(|v| {
            !v.as_array()
                .is_some_and(|args| args.iter().all(Value::is_string))
        })
    {
        return Err((format!("{file}: invalid ktesio command or args"), BLOCKED));
    }
    let cmd = server["command"].as_str().map(str::to_owned);
    mcp_entry(Ok(cmd), file).map_err(|m| (m.why, reinit))?;
    if server["args"] != json!(hosts::MCP_ARGS) {
        return Err((
            format!(
                "{file} needs \"args\": {:?} to start `ktb mcp`",
                hosts::MCP_ARGS
            ),
            reinit,
        ));
    }
    Ok(())
}

fn check_codex_mcp(root: &Path, env: &Env, reinit: &str, caps: &mut [Cap]) {
    let file = hosts::CODEX_TOML;
    let cmd = match hosts::codex_mcp_entry(root) {
        Ok(hosts::CodexMcp {
            conflict: Some(why),
            ..
        }) => {
            return set(caps, "mcp client", State::No, why, BLOCKED);
        }
        Ok(e) if !e.enabled => {
            return set(
                caps,
                "mcp client",
                State::No,
                format!("ktesio disabled in {file} (enabled = false or invalid)"),
                CLI_TWINS,
            );
        }
        Ok(e) if e.cmd.as_deref() == Some(hosts::MCP_CMD) && !e.args_match => {
            return set(
                caps,
                "mcp client",
                State::No,
                format!(
                    "{file} needs args = {:?} to start `ktb mcp`",
                    hosts::MCP_ARGS
                ),
                reinit,
            );
        }
        entry => entry.map(|e| e.cmd),
    };
    match mcp_entry(cmd, file) {
        Ok(()) if hosts::codex_trusted(root, env) => set(
            caps,
            "mcp client",
            State::Yes,
            format!("{file}, project trusted"),
            "",
        ),
        Ok(()) => set(
            caps,
            "mcp client",
            State::Partial,
            format!("project not trusted, so Codex skips {file}"),
            "trust the project in Codex, or use the CLI twins",
        ),
        Err(m) if m.unreadable => set(caps, "mcp client", State::No, m.why, UNREADABLE),
        Err(m) => match hosts::codex_deleted(root) {
            Some(c) => set(
                caps,
                "mcp client",
                State::No,
                format!("{file} deleted in {c}"),
                hosts::CODEX_RESTORE,
            ),
            None => set(caps, "mcp client", State::No, m.why, CLI_TWINS),
        },
    }
}

fn codex_profiles(env: &Env, tiers: Option<&Tiers>, reinit: &str) -> Cap {
    const NAME: &str = "tier profiles";
    let Some(tiers) = tiers else {
        return row(
            NAME,
            State::Partial,
            "no Codex tiers in ktesio.toml",
            reinit,
        );
    };
    const INSTALL: &str = "run `ktb init --yes` (user-level)";
    let Some(home) = env.host_home(Host::Codex) else {
        return row(NAME, State::Partial, "0 of 3 in Codex home", INSTALL);
    };
    let runner = hosts::Runner::Codex {
        home: Some(home.clone()),
    };
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    for (name, tier) in [
        ("fast", &tiers.fast),
        ("balanced", &tiers.balanced),
        ("deep", &tiers.deep),
    ] {
        if runner.codex_profile_matches(name, &tier.model, &tier.effort) {
            continue;
        }
        let file = format!("ktb-{name}.config.toml");
        // Only a confirmed absence warrants suggesting installation.
        if matches!(home.join(&file).try_exists(), Ok(false)) {
            missing.push(file);
        } else {
            mismatched.push(file);
        }
    }
    let count = 3 - missing.len() - mismatched.len();
    if count == 3 {
        return row(
            NAME,
            State::Yes,
            "all 3 profiles match this repo's Codex tiers",
            "",
        );
    }
    let mut how = format!("{count} of 3 profiles match this repo");
    if !missing.is_empty() {
        how.push_str(&format!(". Missing {}", missing.join(", ")));
    }
    let fix = if mismatched.is_empty() {
        INSTALL
    } else {
        how.push_str(&format!(
            ". Unreadable or mismatched {}",
            mismatched.join(", ")
        ));
        "check TOML, model and effort against [tiers.codex] in ktesio.toml. `ktb run` uses flags for these tiers"
    };
    row(NAME, State::Partial, how, fix)
}

/// Whether an MCP entry's command (`cmd`, from `file`) is the current one.
/// An entry from before the rename to `ktb` gets its own message: init
/// rewrites it.
fn mcp_entry(cmd: Result<Option<String>>, file: &str) -> std::result::Result<(), Miss> {
    let miss = |why: String| {
        Err(Miss {
            why,
            unreadable: false,
        })
    };
    match cmd {
        Err(e) => Err(Miss {
            why: format!("unreadable: {e}"),
            unreadable: true,
        }),
        Ok(cmd) => match cmd.as_deref() {
            Some(hosts::MCP_CMD) => Ok(()),
            Some(hosts::OLD_CMD) => miss(format!(
                "{file} still starts `{}`, renamed to `{}`",
                hosts::OLD_CMD,
                hosts::MCP_CMD
            )),
            Some(c) => miss(format!("{file} starts `{c}`, not `{}`", hosts::MCP_CMD)),
            None => miss(format!("no ktesio entry in {file}")),
        },
    }
}

/// Why an MCP entry is not the current one; `unreadable` when its file
/// exists but cannot be read, so `ktb init` would refuse it.
struct Miss {
    why: String,
    unreadable: bool,
}

/// Other workflow frameworks a session could pick instead of the ktb skills:
/// their folders in the repo, their skills or commands, or a Claude Code
/// plugin enabled for the user.
fn other_workflows(root: &Path, env: &Env) -> Cap {
    const NAMES: &[&str] = &["bmad", "speckit", "spec-kit"];
    let hit = |n: &str| {
        let n = n.to_ascii_lowercase();
        NAMES.iter().any(|w| n.contains(w))
    };
    // `_bmad/` counts while BMAD itself is installed; cleanup leaves your
    // customisations there.
    let installed = |d: &str| {
        let p = root.join(d);
        p.is_dir()
            && (d != "_bmad"
                || ["_config", "core", "bmm"]
                    .iter()
                    .any(|m| p.join(m).is_dir()))
    };
    let mut found: Vec<String> = [".specify", "_bmad", ".bmad-core", "bmad"]
        .iter()
        .filter(|d| installed(d))
        .map(|d| format!("{d}/"))
        .collect();
    let bmad = found.iter().any(|f| f != ".specify/");
    for dir in [".claude/skills", ".agents/skills", ".claude/commands"] {
        for e in fs::read_dir(root.join(dir)).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if hit(&n) {
                found.push(format!("{dir}/{n}"));
            }
        }
    }
    if let Some(home) = env.host_home(Host::Claude)
        && let Ok(t) = fs::read_to_string(home.join("settings.json"))
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&t)
        && let Some(p) = v.get("enabledPlugins").and_then(|p| p.as_object())
    {
        for (k, on) in p {
            if on.as_bool() == Some(true) && hit(k) {
                found.push(format!("Claude Code plugin {k}"));
            }
        }
    }
    if found.is_empty() {
        return row("other workflows", State::Yes, "none found", "");
    }
    found.truncate(3);
    let mut detail = format!("{} compete with the ktb skills", found.join(", "));
    if bmad {
        // Where import will read BMAD documents, so a wrong guess shows first.
        let f = crate::import::bmad_folders(root);
        let rel: Vec<String> = f
            .output
            .iter()
            .chain(&f.planning)
            .chain(&f.implementation)
            .map(|p| p.strip_prefix(root).unwrap_or(p).display().to_string())
            .collect();
        if !rel.is_empty() {
            detail.push_str(&format!("; BMAD documents in {}", rel.join(", ")));
        }
    }
    row(
        "other workflows",
        State::Partial,
        detail,
        "run /ktb-migrate, then remove or disable them",
    )
}

/// The `on PATH` row for the `ktb` hosts start (`first`): its version, the
/// latest release the update check last saw (its cache; no network here),
/// and a newer `ktb` it shadows, later on PATH or installed by mise. `no`
/// when it can't run: the hosts that start it can't either.
fn path_row(first: &Path, env: &Env) -> Cap {
    let me = std::env::current_exe()
        .ok()
        .and_then(|e| e.canonicalize().ok());
    let data = mise_data();
    let in_data = |p: &Path| data.as_ref().is_some_and(|d| p.starts_with(d));
    let is_shim = |p: &Path| {
        data.as_ref()
            .is_some_and(|d| p.starts_with(d.join("shims")))
    };
    // Only absolute paths are asked: a relative PATH entry names whatever
    // folder doctor runs in. A mise shim must not install a missing version,
    // so its failure says nothing about a run that may. `Err` says why a
    // `ktb` can't run; `Ok(None)`, that it gave no version.
    let version_of = |p: &Path, secs: u64| -> std::result::Result<Option<String>, String> {
        if me.is_some() && p.canonicalize().ok() == me {
            return Ok(Some(VERSION.to_string()));
        }
        if !p.is_absolute() {
            return Ok(None);
        }
        let quiet = [("MISE_NOT_FOUND_AUTO_INSTALL", "0")];
        let line = match hosts::ask_version(p, Duration::from_secs(secs), &quiet) {
            Ok((st, line)) if st.success() && !line.is_empty() => line,
            Ok((st, _)) if !st.success() && !is_shim(p) => {
                return Err(format!("fails: `ktb --version` ended with {st}"));
            }
            Err(hosts::NoAnswer::Start(e)) => return Err(format!("can't be started: {e}")),
            Ok(_) | Err(hosts::NoAnswer::Slow) => return Ok(None),
        };
        let v = line.strip_prefix("ktb ").map(str::trim);
        Ok(v.filter(|v| ver(v).is_some()).map(str::to_string))
    };
    let v = match version_of(first, 5) {
        Ok(Some(v)) => v,
        Ok(None) => return row("on PATH", State::Yes, first.display().to_string(), ""),
        Err(why) => {
            return row(
                "on PATH",
                State::No,
                format!("{} {why}", first.display()),
                "reinstall ktb there, or remove that file: hosts start the first `ktb` on PATH",
            );
        }
    };
    let mut how = format!("{}, ktb {v}", first.display());
    // The newest copy that loses to `first`: later on PATH, or in mise's
    // installs. Only a few PATH copies are asked, each with `--version`.
    // A `first` from mise (a shim, an install) that runs a version mise
    // holds runs the one mise is set to, maybe an older one pinned on
    // purpose. A shim with no version set runs the next `ktb` on PATH.
    let installs = data.as_deref().map(mise_installs).unwrap_or_default();
    // Under mise's folder (a shim), or a link to one of its installs, as
    // `ktb update` tells them apart.
    let in_mise = in_data(first)
        || first
            .canonicalize()
            .is_ok_and(|c| crate::update::from_mise(&c));
    let from_mise = in_mise && installs.iter().any(|(w, _)| *w == v);
    let mut shadowed: Option<(String, PathBuf, bool)> = None;
    let later = env
        .which_all(hosts::MCP_CMD)
        .into_iter()
        .filter(|p| p != first)
        .take(3);
    let found = later
        .filter_map(|p| Some((version_of(&p, 2).ok()??, p, false)))
        .chain(
            installs
                .into_iter()
                .filter(|_| !from_mise)
                .map(|(v, p)| (v, p, true)),
        );
    for (w, p, mise) in found {
        if newer(&w, &v) && shadowed.as_ref().is_none_or(|(s, ..)| newer(&w, s)) {
            shadowed = Some((w, p, mise));
        }
    }
    let latest = crate::update::cached_latest().filter(|l| newer(l, &v));
    if let Some(l) = &latest {
        how.push_str(&format!("; ktb {l} is out"));
        if from_mise {
            how.push_str(", mise sets this version");
        }
    }
    let Some((w, p, mise)) = shadowed else {
        return match latest {
            // As the daily line: a version mise sets is someone's choice.
            Some(_) if !from_mise => row("on PATH", State::Partial, how, "run `ktb update`"),
            _ => row("on PATH", State::Yes, how, ""),
        };
    };
    how.push_str(&format!(
        "; it comes first and shadows ktb {w} at {}",
        p.display()
    ));
    let fallback = if mise && in_mise {
        format!("set mise's version: `mise use -g {}@{w}`", mise_tool(&p))
    } else if mise {
        format!(
            "remove {}, or put mise's shims before it on PATH and run `mise use -g {}@{w}`",
            first.display(),
            mise_tool(&p)
        )
    } else {
        format!(
            "remove {}, or put {} before it on PATH",
            first.display(),
            p.parent().unwrap_or(&p).display()
        )
    };
    row("on PATH", State::Partial, how, fallback)
}

/// mise's data folder: `$MISE_DATA_DIR`, else `$XDG_DATA_HOME/mise`, else
/// `~/.local/share/mise`.
fn mise_data() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    if let Some(d) = var("MISE_DATA_DIR") {
        return Some(PathBuf::from(d));
    }
    if let Some(x) = var("XDG_DATA_HOME") {
        return Some(PathBuf::from(x).join("mise"));
    }
    Some(PathBuf::from(var("HOME")?).join(".local/share/mise"))
}

/// Each `ktb` mise installed (`installs/<tool>/<version>/ktb`, any tool
/// whose folder names ktesio-build), whether or not a version is set.
fn mise_installs(data: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for tool in fs::read_dir(data.join("installs"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if !tool.file_name().to_string_lossy().contains("ktesio-build") {
            continue;
        }
        for e in fs::read_dir(tool.path()).into_iter().flatten().flatten() {
            let v = e.file_name().to_string_lossy().into_owned();
            let bin = ["ktb", "bin/ktb"]
                .iter()
                .map(|b| e.path().join(b))
                .find(|b| b.is_file());
            if let Some(bin) = bin.filter(|_| ver(&v).is_some()) {
                out.push((v, bin));
            }
        }
    }
    out
}

/// The tool name mise knows a ktb install by, from the `short` line of its
/// `.mise.backend.toml`; `github:Ktesio/build` when that can't be read.
fn mise_tool(bin: &Path) -> String {
    bin.ancestors()
        .take(4)
        .map(|d| d.join(".mise.backend.toml"))
        .find(|f| f.is_file())
        .and_then(|f| fs::read_to_string(f).ok())
        .and_then(|t| {
            t.lines().find_map(|l| {
                let v = l.strip_prefix("short")?.trim().strip_prefix('=')?.trim();
                let v = v.trim_matches('"');
                v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b":/-_.@".contains(&b))
                    .then(|| v.to_string())
            })
        })
        .unwrap_or_else(|| "github:Ktesio/build".into())
}

/// Run the MCP server in-process: initialize, list tools, call status.
fn mcp_selftest(cwd: &Path) -> Cap {
    let mut s = ktesio_mcp::Server::new(cwd.to_path_buf());
    let init = s.handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"ktesio-doctor"}}}));
    let list = s.handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    let tools = list.as_ref().and_then(|l| l.pointer("/result/tools"));
    let n = tools.and_then(Value::as_array).map_or(0, Vec::len);
    if init.is_none() || n == 0 {
        return row(
            "mcp server",
            State::No,
            "initialize or tools/list failed",
            CLI_TWINS,
        );
    }
    // Minified, as the server sends them: `TOOLS` is laid out for reading.
    let tokens = tools.map_or(0, |t| est_tokens(&t.to_string()));
    match s.run("status", json!({})) {
        Ok(_) => row(
            "mcp server",
            State::Yes,
            format!("{n} tools, schemas ~{tokens} tokens (estimated)"),
            "",
        ),
        Err(e) => row(
            "mcp server",
            State::Partial,
            format!("{n} tools; status failed: {}", e.msg()),
            REINIT,
        ),
    }
}

fn human(o: &Out) -> String {
    let mut s = String::new();
    let line = |s: &mut String, c: &Cap| {
        let fb = if c.fallback.is_empty() || c.state == State::Yes {
            String::new()
        } else {
            format!("  -> {}", c.fallback)
        };
        s.push_str(&format!(
            "  {:<8}{:<20}{}{fb}\n",
            c.state.as_str(),
            c.name,
            c.how
        ));
    };
    s.push_str(&format!(
        "Ktesio Build {}  {}\n",
        ktesio_model::VERSION,
        o.root.as_deref().unwrap_or("(no repo)")
    ));
    for c in &o.ktesio {
        line(&mut s, c);
    }
    for h in &o.hosts {
        let label = Host::parse(h.host).map(|x| x.label()).unwrap_or(h.host);
        let here = if h.active { "  (running here)" } else { "" };
        s.push_str(&format!("\n{label}{here}\n"));
        s.push_str(if h.ready {
            "  ready   yes\n"
        } else {
            "  ready   no\n"
        });
        if let Some(t) = &h.tiers {
            s.push_str(&format!("  tiers   {t}\n"));
        }
        for c in &h.caps {
            line(&mut s, c);
        }
    }
    if o.hosts.is_empty() {
        let keys: Vec<_> = Host::ALL.iter().map(|h| h.key()).collect();
        s.push_str(&format!(
            "\nno host found or configured; run `ktb init --host {}`\n",
            keys.join("|")
        ));
    }
    s.push_str(if o.ok {
        "\nok\n"
    } else {
        "\nproblems found (exit 3)\n"
    });
    s
}

/// The ignore rule that keeps new records out of git.
pub struct Ignored {
    rule: String,
    file: String,
    line: String,
    /// It is in `.git/info/exclude`, this clone's own list, where someone
    /// puts it who means to keep the records to themselves.
    private: bool,
}

impl Ignored {
    pub const FIX: &'static str = "remove or narrow that rule, then commit .ktesio/";

    pub fn say(&self) -> String {
        format!(
            "git ignores new records (`{}`, line {} of {}), so they are never committed and no other clone sees them",
            self.rule, self.line, self.file
        )
    }
}

/// Whether git ignores a new record of any kind. One git call, for `init`
/// and `doctor` only; `None` when git can't say.
pub fn ignored_records(root: &Path) -> Option<Ignored> {
    let mut input = Vec::new();
    for k in Kind::ALL {
        input.extend_from_slice(
            format!("{}/{}/x.md\0", ktesio_model::KTESIO_DIR, k.dir()).as_bytes(),
        );
    }
    let out = git_find_stdin(root, &["check-ignore", "-v", "-z", "--stdin"], &input).ok()??;
    // Four NUL-delimited fields per match: `<file>\0<line>\0<rule>\0<path>\0`.
    // A `!` rule that lets a path in is listed too.
    let mut fields = out.split('\0');
    while let (Some(file), Some(line), Some(rule), Some(_path)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    {
        if !rule.is_empty() && !rule.starts_with('!') {
            return Some(Ignored {
                private: file.replace('\\', "/").ends_with("info/exclude"),
                line: line.into(),
                file: file.into(),
                rule: rule.into(),
            });
        }
    }
    None
}

/// Git as ktb's reads find it: its version, why it can't read this
/// checkout, and the settings and disk space that slow or stop it. `no`
/// only in a checkout git can't read, where commands stop or go stale.
fn git_row(root: &Path) -> Cap {
    const ASIDE: &str = "commands that need git stop with exit 3, and sync keeps the old index";
    let here = in_git(root);
    let fail = |how: String, e: GitError| {
        let state = if here { State::No } else { State::Partial };
        row("git", state, how, e.fix.as_deref().unwrap_or(ASIDE))
    };
    let version = match git(root, &["--version"]) {
        Ok(v) => v.trim().replacen("git version", "git", 1),
        Err(e) => return fail(e.line.clone(), e),
    };
    if !here {
        return row(
            "git",
            State::Partial,
            format!("{version}; no git repo here"),
            "run `git init`: without it ktb can't commit, or tell what changed",
        );
    }
    // What verify and status ask for, so a broken index or file monitor
    // shows here too.
    let read = git(root, &["status", "--porcelain", "-z"])
        .and_then(|_| git(root, &["rev-parse", "--is-shallow-repository"]));
    let shallow = match read {
        Ok(s) => s.trim() == "true",
        Err(e) => return fail(format!("{version}; git {} failed: {}", e.cmd, e.line), e),
    };
    let mut how = version;
    let mut fix = Vec::new();
    if shallow {
        how.push_str("; shallow clone");
        fix.push("run `git fetch --unshallow`: check, digest and commit matching read history");
    }
    for key in ["core.fsmonitor", "core.hooksPath"] {
        if let Ok(Some(v)) = git_find(root, &["config", "--get", key]) {
            how.push_str(&format!("; {key} {}", v.trim()));
        }
    }
    if let Some(kb) = ktesio_model::free_kb(root) {
        how.push_str(&format!("; {:.1} GB free", kb as f64 / 1024.0 / 1024.0));
        if kb < 1024 * 1024 {
            fix.push("free some disk space: git and the index stop when it runs out");
        }
    }
    let state = if fix.is_empty() {
        State::Yes
    } else {
        State::Partial
    };
    row("git", state, how, fix.join("; "))
}

/// Index and embedding rows. Opening the cache is cheap; no sync runs here.
/// True when no command can use the index: the cache file is damaged, which
/// nothing here moves or repairs (dec-q1k2qb), or a newer ktb made it. The
/// row names the remedy.
fn index_rows(repo: &Repo, cfg: &Config, k: &mut Vec<Cap>) -> bool {
    let db = repo.root.join(".ktesio/cache").join(ktesio_store::DB_FILE);
    if !db.is_file() {
        k.push(row(
            "index",
            State::No,
            "no index yet",
            "run `ktb sync` (pack also syncs on first use)",
        ));
        return false;
    }
    match ktesio_store::Store::open(&repo.root) {
        Ok(st) => {
            // A damaged file can still answer the counts below, so look
            // at every page first.
            if let Some(why) = st.damage() {
                // quick_check answers in lines, the first a heading.
                let why: Vec<&str> = why.lines().filter(|l| !l.starts_with("***")).collect();
                k.push(row(
                    "index",
                    State::No,
                    format!(
                        ".ktesio/cache/{} is damaged ({})",
                        ktesio_store::DB_FILE,
                        why.join("; ")
                    ),
                    ktesio_store::DAMAGED_REMEDY,
                ));
                return true;
            }
            // A newer ktb's tables may not be the ones counted below.
            if let Err(e) = ktesio_store::refuse_newer(&st.conn) {
                let (what, fix) = e.0.split_once(". ").unwrap_or((&e.0, ""));
                let what = what.strip_prefix("index: ").unwrap_or(what);
                k.push(row("index", State::No, what, fix));
                return true;
            }
            let (f, s, e, v) = st.counts().unwrap_or_default();
            let synced = st
                .meta("synced")
                .ok()
                .flatten()
                .unwrap_or_else(|| "no commit".into());
            k.push(row(
                "index",
                State::Yes,
                format!(
                    "{f} files, {s} symbols, {e} edges, {v} vectors; synced {}",
                    &synced[..synced.len().min(12)]
                ),
                "",
            ));
            k.push(match ktesio_index::model(&st, cfg, ktesio_index::Fetch::No) {
                Ok(m) => row(
                    "embeddings",
                    State::Yes,
                    format!("{} ({} dims, local)", cfg.index.model, m.dim()),
                    "",
                ),
                Err(e) => row(
                    "embeddings",
                    State::No,
                    e,
                    "search uses full-text plus graph walks; `ktb sync` fetches the model once when online",
                ),
            });
        }
        Err(e) if e.is_damaged() => {
            let how =
                e.0.strip_suffix(ktesio_store::DAMAGED_REMEDY)
                    .unwrap_or(&e.0);
            k.push(row(
                "index",
                State::No,
                how.strip_prefix("index: ")
                    .unwrap_or(how)
                    .trim_end_matches([';', ' ']),
                ktesio_store::DAMAGED_REMEDY,
            ));
            return true;
        }
        Err(e) => k.push(row(
            "index",
            State::No,
            e.0,
            "fix what it names and run `ktb sync`; keep .ktesio/cache/: it holds run state too",
        )),
    }
    false
}
