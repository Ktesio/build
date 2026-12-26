//! `ktb`: the one binary behind every Ktesio Build skill. Each MCP tool has a
//! command of the same name with the same JSON. Output is JSON when stdout
//! is not a terminal (or with --json) and one short screen when it is.
//!
//! Exit codes: 0 ok, 1 a check failed, 2 usage error, 3 environment problem.

mod args;
mod cap;
mod doctor;
mod goal;
mod import;
mod init;
mod provenance;
mod report;
mod restate;
mod runner;
mod tracker;
mod tuf;
mod ui;
mod update;
mod upstream;
mod work_items;
mod workflow;
mod worktrees;

use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

use args::Args;
use ktesio_model::{self as model, Config, Error, Kind, RecallArgs, RecordArgs, Repo, Result};
use serde::Serialize;

pub const HELP: &str = include_str!("help.txt");

fn main() -> ExitCode {
    let mut argv = std::env::args().skip(1);
    let cmd = argv.next().unwrap_or_else(|| "help".into());
    if cmd == update::BG {
        return ExitCode::from(update::background());
    }
    let res = Args::parse_for(&cmd, argv.collect()).and_then(|a| run(&cmd, a));
    match res {
        Ok(code) => {
            update::notice(&cmd);
            init::stale_notice(&cmd);
            ExitCode::from(code)
        }
        Err(e) => {
            // An error can quote a record, a commit or an agent's output.
            let msg = format!("ktb {cmd}: {e}");
            let _ = writeln!(std::io::stderr(), "{}", model::printable(&msg));
            ExitCode::from(e.exit_code())
        }
    }
}

fn run(cmd: &str, mut a: Args) -> Result<u8> {
    if a.flag("help") {
        return match command_help(cmd) {
            Some(h) => {
                print!("{h}");
                Ok(0)
            }
            None => print_help(),
        };
    }
    let explicit_json = a.flag("json");
    let json = explicit_json || !std::io::stdout().is_terminal();
    let cwd = std::env::current_dir()?;
    // `check`, as a command or a tool call, asks the importer which source
    // documents changed.
    model::set_source_drift(import::drift);
    let code = match cmd {
        "help" | "--help" | "-h" => return print_help(),
        "--version" | "-V" | "version" => {
            println!("ktb {}", model::VERSION);
            0
        }
        "update" => {
            let dry = a.flag("dry-run");
            let init = a.flag("init");
            let refresh_roots = a.flag("refresh-roots");
            a.done()?;
            if refresh_roots {
                if dry || init {
                    return Err(Error::usage(
                        "--refresh-roots cannot be combined with --dry-run or --init",
                    ));
                }
                let out = update::refresh_roots()?;
                emit(json, &out, || update::human_refresh(&out))?;
            } else {
                let out = update::run(dry, init, &cwd)?;
                emit(json, &out, || update::human(&out, dry, init))?;
            }
            0
        }
        "init" => init::run(&cwd, &mut a, json)?,
        "doctor" => doctor::run(&cwd, &mut a, json)?,
        "mcp" => {
            a.done()?;
            ktesio_mcp::serve(cwd)?;
            0
        }
        "status" => {
            let left = a.flag("left");
            let worktrees = a.flag("worktrees");
            if worktrees && !left {
                return Err(Error::usage("--worktrees requires --left"));
            }
            let skip = skip_arg(&mut a)?;
            if skip.is_some() && !left {
                return Err(Error::usage("--skip pages --left: add --left"));
            }
            a.done()?;
            let repo = Repo::discover(&cwd)?;
            let cfg = Config::load(&repo.root)?;
            let host = ktesio_hosts::Env::from_process().active().map(|h| h.key());
            let (slices, ask, stopped, run_state) = ktesio_guard::local_at(&repo.root);
            let skills = ktesio_hosts::stale_note(&repo.root);
            let args = model::StatusArgs {
                left,
                skip,
                slices,
                ask,
                stopped,
                run_state,
                skills,
            };
            let s = model::status(&repo, &cfg, host, args)?;
            if worktrees {
                let report = worktrees::report(&repo, &cfg, &s)?;
                emit(json, &report, || report.human())?;
            } else {
                emit(json, &s, || human_status(&s))?;
            }
            0
        }
        "recall" => {
            let kind = a.value("kind")?.map(|k| parse_kind(&k)).transpose()?;
            let limit = a
                .value("limit")?
                .map(|n| {
                    n.parse()
                        .map_err(|_| Error::usage("--limit takes a number"))
                })
                .transpose()?;
            let skip = skip_arg(&mut a)?;
            let full = a.flag("full");
            let text = a.value("text")?;
            let from = a.value("from")?;
            let edge = a.value("edge")?;
            let depth = a
                .value("depth")?
                .map(|n| {
                    n.parse()
                        .map_err(|_| Error::usage("--depth takes a number"))
                })
                .transpose()?;
            let mut ids = a.rest()?;
            let repo = Repo::discover(&cwd)?;
            let cfg = Config::load(&repo.root)?;
            let (mut limit, searched) = (limit, text.is_some());
            let mut said = ktesio_index::Said::default();
            if let Some(t) = &text {
                let (page, fetch) = model::search_window(limit, skip);
                limit = Some(page);
                let mut store = ktesio_store::Store::open_to_read(&repo.root)?;
                let mut models = ktesio_index::Models::default();
                said = ktesio_index::sync_to_read(&repo, &cfg, &mut store, &mut models)?;
                let m = models.get(&store, &cfg);
                ids.extend(ktesio_context::recall_text(&store, m, t, fetch)?);
            }
            let mut out = if text.is_some() && ids.is_empty() && cfg.memory.shared.is_empty() {
                model::RecallOut {
                    records: vec![],
                    missing: vec![],
                    more: 0,
                    total: 0,
                    page: String::new(),
                    warning: None,
                    stale: None,
                }
            } else {
                model::recall_with_shared(
                    &repo,
                    &cfg,
                    RecallArgs {
                        ids,
                        kind,
                        full,
                        limit,
                        skip,
                        text: if cfg.memory.shared.is_empty() {
                            None
                        } else {
                            text
                        },
                        searched,
                        from,
                        edge,
                        depth,
                    },
                    cfg.budgets.reply,
                )?
            };
            (out.warning, out.stale) = (said.warning, said.stale);
            emit(json, &out, || human_recall(&out))?;
            0
        }
        "record" if a.has("state") => {
            let out = restate::run(&cwd, &mut a)?;
            emit(json, &out, || out.human())?;
            0
        }
        "record" if a.has("map-status") => {
            a.flag("map-status");
            let out = restate::map_status(&cwd, &mut a)?;
            emit(json, &out, || out.human())?;
            0
        }
        "record" => {
            let title = a
                .value("title")?
                .ok_or_else(|| Error::usage("--title is required"))?;
            let supersedes = a.values("supersedes")?;
            let links = a.values("link")?;
            let paths = a.values("path")?;
            let tags = a.values("tag")?;
            let subject = a.value("subject")?.unwrap_or_default();
            let a_check = a.value("check")?.unwrap_or_default();
            let a_sev = a.value("severity")?.unwrap_or_default();
            let a_ref = a.value("ref")?;
            let source = a.value("source")?.unwrap_or_default();
            let fresh = a.flag("fresh");
            let confidence = a
                .value("confidence")?
                .map(|v| {
                    v.parse()
                        .map_err(|_| Error::usage("--confidence takes 0..1"))
                })
                .transpose()?;
            let leash = a
                .value("leash")?
                .map(|v| {
                    v.parse()
                        .map_err(|_| Error::usage("--leash takes a number"))
                })
                .transpose()?;
            let rest = a.rest()?;
            let [kind] = rest.as_slice() else {
                return Err(Error::usage("usage: ktb record <kind> --title T < body"));
            };
            let kind = parse_kind(kind)?;
            let mut body = String::new();
            if !std::io::stdin().is_terminal() {
                std::io::stdin().read_to_string(&mut body)?;
            }
            let repo = Repo::discover(&cwd)?;
            let out = ktesio_guard::record(
                &repo,
                RecordArgs {
                    kind,
                    title,
                    body,
                    links,
                    supersedes,
                    paths,
                    tags,
                    subject,
                    confidence,
                    leash,
                    check: a_check,
                    severity: a_sev,
                    tracker: a_ref,
                    source,
                    fresh,
                    copied: false,
                },
            )?;
            emit(json, &out, || {
                let i = &out.inherited;
                let mut took = Vec::new();
                if !i.tracker.is_empty() {
                    took.push(format!("ref {}", i.tracker));
                }
                if !i.source.is_empty() {
                    took.push(format!("source {}", i.source));
                }
                if !i.paths.is_empty() {
                    took.push(format!("paths {}", i.paths.join(", ")));
                }
                let took = if took.is_empty() {
                    String::new()
                } else {
                    let drop = if i.tracker.is_empty() {
                        "`--fresh` drops it"
                    } else {
                        "`--ref \"\"` drops the ref, `--fresh` all of it"
                    };
                    format!(
                        "took from what it supersedes: {} ({drop})\n",
                        took.join("; ")
                    )
                };
                let mut s = format!("{}  {}\n{took}", out.id, out.path);
                for b in &out.built_on {
                    let shown = b.commits.len() + b.more + b.path_only;
                    if shown == 0 && b.tasks.is_empty() && b.note.is_none() {
                        continue;
                    }
                    s.push_str(&format!("Built on {}:\n", b.id));
                    for c in &b.commits {
                        s.push_str(&format!(
                            "  {}  {}\n",
                            &c.sha[..c.sha.len().min(12)],
                            c.subject
                        ));
                    }
                    if b.more > 0 {
                        s.push_str(&format!("  ... and {} more commits\n", b.more));
                    }
                    if b.path_only > 0 {
                        let what = if b.path_only == 1 {
                            "other commit touches"
                        } else {
                            "other commits touch"
                        };
                        s.push_str(&format!(
                            "  {} {what} its paths without citing it, newest:\n",
                            b.path_only
                        ));
                        for c in &b.path_only_newest {
                            s.push_str(&format!(
                                "    {}  {}\n",
                                &c.sha[..c.sha.len().min(12)],
                                c.subject
                            ));
                        }
                    }
                    if !b.tasks.is_empty() {
                        let more = if b.tasks_more > 0 {
                            format!(" ... and {} more", b.tasks_more)
                        } else {
                            String::new()
                        };
                        s.push_str(&format!("  tasks not done: {}{more}\n", b.tasks.join(" ")));
                    }
                    if let Some(n) = &b.note {
                        s.push_str(&format!("  note: {n}\n"));
                    }
                }
                s
            })?;
            0
        }
        "sync" => {
            let full = a.flag("full");
            a.done()?;
            let repo = Repo::discover(&cwd)?;
            let cfg = Config::load(&repo.root)?;
            let mut store = ktesio_store::Store::open(&repo.root)?;
            let out = ktesio_index::sync_moved(
                &repo,
                &cfg,
                &mut store,
                full,
                &mut ktesio_index::Models::default(),
            )?;
            emit(json, &out, || {
                let mut s = format!(
                    "synced {} changed, {} removed · {} symbols · {} edges · {} new vectors · {} records · {} ms\nembeddings {}\n",
                    out.files,
                    out.removed,
                    out.symbols,
                    out.edges,
                    out.embedded,
                    out.records,
                    out.ms,
                    out.embeddings
                );
                if !out.affected.is_empty() {
                    s.push_str(&format!("affected  {}\n", out.affected.join(" ")));
                }
                for m in &out.moved {
                    s.push_str(&format!(
                        "moved     {} {} -> {} on {} ({})\n",
                        m.id, m.from, m.to, m.event, m.commit
                    ));
                }
                if let Some(w) = &out.warning {
                    s.push_str(&format!("warning: {w}\n"));
                }
                s
            })?;
            0
        }
        "pack" => {
            let files = a.values("file")?;
            let ids = a.values("id")?;
            let tier = a.value("tier")?;
            let task = a.rest()?.join(" ");
            let repo = Repo::discover(&cwd)?;
            let cfg = Config::load(&repo.root)?;
            let mut store = ktesio_store::Store::open_to_read(&repo.root)?;
            let out = ktesio_context::pack_with(
                &repo,
                &cfg,
                &mut store,
                ktesio_context::PackArgs {
                    task,
                    files,
                    ids,
                    tier,
                },
                &mut ktesio_index::Models::default(),
            )?;
            emit(json, &out, || {
                format!(
                    "{}\n-- ~{} tokens (estimated) of {} · {} records · {} files · {} ms{}\n{}",
                    out.pack.trim_end(),
                    out.tokens,
                    out.budget,
                    out.ids.len(),
                    out.files.len(),
                    out.ms,
                    if out.cached { " · cached" } else { "" },
                    warned(&out.warning, &out.stale)
                )
            })?;
            0
        }
        "share" => {
            a.done()?;
            let (repo, _cfg, store) = open(&cwd)?;
            let out = ktesio_guard::team::share(&repo.root, &store)?;
            emit(json, &out, || {
                format!(
                    "{} {} ({} rows){}\n",
                    if out.changed { "wrote" } else { "unchanged" },
                    out.path,
                    out.rows,
                    if out.changed {
                        "; commit it to share"
                    } else {
                        ""
                    }
                )
            })?;
            0
        }
        "report" => {
            a.done()?;
            let (repo, _cfg, store) = open(&cwd)?;
            let out = report::report(&repo.root, &store)?;
            emit(json, &out, || report::human(&out))?;
            0
        }
        "ui" => ui::run(&cwd, &mut a, explicit_json)?,
        "import" => {
            let from = a.value("from")?;
            let dry = a.flag("dry-run");
            let cleanup = a.flag("cleanup");
            let no_statuses = a.flag("no-statuses");
            let force = a.flag("force");
            let only = a.values("only")?;
            let refs = a.values("source-ref")?;
            a.done()?;
            let repo = Repo::discover(&cwd)?;
            let from = match from {
                Some(f) => f,
                None => match import::detect(&repo.root)[..] {
                    [] => {
                        return Err(Error::usage(
                            "no BMAD or SpecKit files found; pass --from bmad|speckit",
                        ));
                    }
                    [one] => one.to_string(),
                    ref many => return Err(Error::usage(import::ambiguous(&repo.root, many))),
                },
            };
            // Old documents make old records: a writing import waits for a
            // pull, unless the branch has work of its own on top.
            let behind = upstream::behind(&repo.root);
            if let Some(b) = behind.as_ref().filter(|b| !dry && !force && b.ahead == 0) {
                return Err(Error::env(format!(
                    "{}: pull first, or pass --force to import this checkout as it is",
                    b.say()
                )));
            }
            // A ktb older than the one that last set this repo up may read
            // the documents otherwise than the dry run a newer one showed.
            let newer = ktesio_hosts::stamp_newer(&repo.root);
            if let Some(v) = newer.as_ref().filter(|_| !dry && !force) {
                return Err(Error::env(format!(
                    "{}: run `ktb update` (or move the mise pin), or pass --force to import with this ktb",
                    import::newer_say(v)
                )));
            }
            // The sync after it would fail, with the records written.
            if !dry && let Some(Ok(conn)) = ktesio_store::open_read_only(&repo.root) {
                ktesio_store::refuse_newer(&conn)?;
            }
            let mut out =
                import::import_with(&repo, &from, dry, cleanup, &only, &refs, !no_statuses)?;
            out.behind = behind;
            out.newer = newer;
            if !dry {
                let cfg = Config::load(&repo.root)?;
                let mut store = ktesio_store::Store::open(&repo.root)?;
                ktesio_index::sync(&repo, &cfg, &mut store, false)?;
            }
            emit(json, &out, || {
                let mut s = String::new();
                for it in out.items.iter().filter(|i| i.state != "same") {
                    let id = if it.id.is_empty() {
                        "(dry run)"
                    } else {
                        it.id.as_str()
                    };
                    let sup = if it.old.is_empty() {
                        String::new()
                    } else {
                        format!("  supersedes {}", it.old)
                    };
                    s.push_str(&format!(
                        "{:<10} {:<9} {}{sup}\n",
                        id,
                        it.kind.as_str(),
                        it.title
                    ));
                    if let Some(c) = &it.changes {
                        s.push_str(&format!("{:<20} {}\n", "", c.say()));
                        for d in c.dropped() {
                            s.push_str(&format!("{:<20} {d}\n", ""));
                        }
                    }
                }
                if let Some(b) = &out.behind {
                    s.push_str(&format!("warning: {}\n", b.say()));
                }
                if let Some(v) = &out.newer {
                    s.push_str(&format!("warning: {}\n", import::newer_say(v)));
                }
                let c: Vec<String> = out.counts.iter().map(|(k, v)| format!("{v} {k}")).collect();
                s.push_str(&format!("{}: {}\n", out.from, c.join(", ")));
                let t: Vec<String> = out
                    .by_type
                    .iter()
                    .map(|(k, v)| format!("{v} {k}"))
                    .collect();
                s.push_str(&format!("by type: {}\n", t.join(", ")));
                if !out.folders.is_empty() {
                    s.push_str(&format!("folders: {}\n", out.folders.join(" ")));
                }
                if !out.links.is_empty() {
                    s.push_str(&format!(
                        "read through symlinks (records name the real path): {}\n",
                        out.links.join(", ")
                    ));
                }
                if let Some(t) = &out.tracker {
                    s.push_str(&format!(
                        "tracker {}: {} keys matched, {} without a file, {} story files not tracked\n",
                        t.file,
                        t.matched,
                        t.keys_without_file.len(),
                        t.files_without_key.len()
                    ));
                    if !t.merged.is_empty() {
                        let n = t.merged.len();
                        s.push_str(&format!(
                            "tracker may be behind: a merge names {n} {} it has open: {}\n",
                            if n == 1 { "story" } else { "stories" },
                            t.merged
                                .iter()
                                .map(|m| format!(
                                    "{} ({}) at {}",
                                    m.key,
                                    m.status,
                                    m.commit.split(' ').next().unwrap_or("")
                                ))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    let (hand, rest): (Vec<_>, Vec<_>) =
                        t.conflicts.iter().partition(|c| c.kept == "hand");
                    let (ktb, file): (Vec<_>, Vec<_>) =
                        rest.into_iter().partition(|c| c.kept == "ktb");
                    if !file.is_empty() {
                        s.push_str(&format!(
                            "status conflicts (the file's own status is imported; fix the stale one): {}\n",
                            file.iter()
                                .map(|c| format!(
                                    "{} says {}, tracker says {}",
                                    c.file, c.file_status, c.tracker
                                ))
                                .collect::<Vec<_>>()
                                .join("; ")
                        ));
                    }
                    if !hand.is_empty() {
                        s.push_str(&format!(
                            "states set by hand kept (a new status in the file wins): {}\n",
                            hand.iter()
                                .map(|c| format!(
                                    "{} {} ({}; file says {}, tracker says {})",
                                    c.file,
                                    c.hand,
                                    c.ids.join(" "),
                                    if c.file_status.is_empty() {
                                        "nothing"
                                    } else {
                                        &c.file_status
                                    },
                                    if c.tracker.is_empty() {
                                        "nothing"
                                    } else {
                                        &c.tracker
                                    },
                                ))
                                .collect::<Vec<_>>()
                                .join("; ")
                        ));
                    }
                    if !ktb.is_empty() {
                        s.push_str(&format!(
                            "states moved by ktb kept (a new status in the file wins): {}\n",
                            ktb.iter()
                                .map(|c| format!(
                                    "{} {} ({}; file says {}, tracker says {})",
                                    c.file,
                                    c.hand,
                                    c.ids.join(" "),
                                    if c.file_status.is_empty() {
                                        "nothing"
                                    } else {
                                        &c.file_status
                                    },
                                    if c.tracker.is_empty() {
                                        "nothing"
                                    } else {
                                        &c.tracker
                                    },
                                ))
                                .collect::<Vec<_>>()
                                .join("; ")
                        ));
                    }
                }
                if !out.skipped.is_empty() {
                    s.push_str(&format!(
                        "skipped {} non-story files (see --json)\n",
                        out.skipped.len()
                    ));
                }
                if !out.stale.is_empty() {
                    s.push_str(&format!(
                        "stale (their file is skipped or their section is gone): {}\n",
                        out.stale.join(" ")
                    ));
                }
                for d in &out.state_drift {
                    s.push_str(&format!(
                        "{}: {} is {} but {} says {}\n",
                        if d.kept == Some("ktb") {
                            "state moved by ktb kept"
                        } else if d.kept.is_some() {
                            "state set by hand kept"
                        } else {
                            "state drift"
                        },
                        d.id,
                        if d.record.is_empty() {
                            "untagged"
                        } else {
                            &d.record
                        },
                        d.source,
                        d.document
                    ));
                }
                if !out.lines_moved.is_empty() {
                    s.push_str(&format!(
                        "lines moved, records kept (text no record holds changed): {}\n",
                        out.lines_moved.join(" ")
                    ));
                }
                if !out.unpinned.is_empty() {
                    s.push_str(&format!(
                        "named without a commit (no commit holds the text read): {}\n",
                        out.unpinned.join(" ")
                    ));
                }
                if !out.unlinked.is_empty() {
                    s.push_str(&format!(
                        "links left out (no record holds the document linked to): {}\n",
                        out.unlinked.join("; ")
                    ));
                }
                if !out.matched.is_empty() {
                    s.push_str(&format!(
                        "matched {} epics-file stories, deferred entries and document parts to intents written by hand (see --json)\n",
                        out.matched.len()
                    ));
                }
                if !out.orphans.is_empty() {
                    s.push_str(&format!(
                        "orphan status lines (no ledger entry holds them): {}\n",
                        out.orphans.join("; ")
                    ));
                }
                if let Some(st) = out.statuses.as_ref().filter(|s| !s.adopted.is_empty()) {
                    let w: Vec<String> = st.adopted.iter().map(|a| a.name.clone()).collect();
                    let verb = if st.written {
                        "written to ktesio.toml"
                    } else {
                        "to write to ktesio.toml (--no-statuses keeps the built-in four)"
                    };
                    s.push_str(&format!(
                        "statuses taken from sprint-status.yaml, {verb}: {}\n",
                        w.join(", ")
                    ));
                }
                if let Some(st) = out.statuses.as_ref() {
                    for n in &st.notes {
                        s.push_str(&format!("{n}\n"));
                    }
                    if let Some(v) = &st.needs_ktb {
                        let lead = if st.written {
                            "ktesio.toml now needs"
                        } else {
                            "would write ktesio.toml; it would then need"
                        };
                        s.push_str(&format!(
                            "{lead} ktb {v} or newer: an older ktb (teammates, CI, the MCP server) refuses it\n"
                        ));
                    }
                }
                if let Some(st) = out.statuses.as_ref().filter(|s| !s.unmatched.is_empty()) {
                    let w: Vec<String> = st
                        .unmatched
                        .iter()
                        .map(|u| format!("{} x{} ({})", u.word, u.count, u.files.join(", ")))
                        .collect();
                    s.push_str(&format!(
                        "statuses no [[status]] names, left without a status tag: {}\n",
                        w.join("; ")
                    ));
                }
                if out.checks_cut > 0 {
                    s.push_str(&format!(
                        "cut {} checks too long for one record; each names its line\n",
                        out.checks_cut
                    ));
                }
                if !out.kept.is_empty() {
                    s.push_str(&format!("kept by cleanup: {}\n", out.kept.join(" ")));
                }
                if !out.scaffolding.is_empty() {
                    let verb = if out.removed {
                        "removed"
                    } else {
                        "scaffolding (remove with --cleanup)"
                    };
                    s.push_str(&format!("{verb}: {}\n", out.scaffolding.join(" ")));
                }
                for m in &out.references {
                    let more = if m.more > 0 {
                        format!(" and {} more", m.more)
                    } else {
                        String::new()
                    };
                    let comments = if m.comments.is_empty() {
                        String::new()
                    } else {
                        format!(" (only in comments: {})", m.comments.join(", "))
                    };
                    s.push_str(&format!(
                        "still mentioned: {} in {}{more}{comments}\n",
                        m.path,
                        m.files.join(", ")
                    ));
                }
                if !out.rules_block.is_empty() {
                    let files = out.rules_block.join(", ");
                    s.push_str(&if out.removed {
                        format!("rules block: removed from {files}\n")
                    } else {
                        format!("rules block in {files} (--cleanup removes it)\n")
                    });
                }
                if !out.rules_open.is_empty() {
                    s.push_str(&format!(
                        "rules block without an end marker in {}: delete it by hand, then run `ktb init`\n",
                        out.rules_open.join(", ")
                    ));
                }
                s
            })?;
            0
        }
        "run" => {
            let host = a.value("host")?;
            let dry_run = a.flag("dry-run");
            let parallel = a.flag("parallel");
            let reset_spend = a.flag("reset-spend");
            let intent = a.value("intent")?;
            let max_usd = a
                .value("max-usd")?
                .map(|s| {
                    s.parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite() && *n > 0.0)
                        .ok_or_else(|| {
                            Error::usage(format!("--max-usd: {s:?} is not a positive amount"))
                        })
                })
                .transpose()?
                .unwrap_or(0.0);
            let max_tokens = a
                .value("max-tokens")?
                .map(|s| {
                    s.parse::<u64>().ok().filter(|n| *n > 0).ok_or_else(|| {
                        Error::usage(format!(
                            "--max-tokens: {s:?} is not a positive whole number"
                        ))
                    })
                })
                .transpose()?
                .unwrap_or(0);
            let answer = a.value("answer")?;
            let target = a.rest()?.join(" ");
            let (repo, cfg, mut store) = open(&cwd)?;
            if !dry_run && answer.is_none() && model::managed(&repo)? {
                return Err(Error::usage(
                    "planning and review only here; dispatch scoped actions with ktb workflow execute",
                ));
            }
            if let Some(answer) = answer {
                if intent.is_some()
                    || dry_run
                    || parallel
                    || host.is_some()
                    || max_usd > 0.0
                    || max_tokens > 0
                {
                    return Err(Error::usage(
                        "ktb run --answer WORD [RUN] takes no other options",
                    ));
                }
                let run = (!target.is_empty()).then_some(target.as_str());
                // A run that died waits for no answer.
                goal::reconcile(&store)?;
                let said = cap::write(&store, run, &answer.trim().to_ascii_lowercase())?;
                emit(json, &serde_json::json!({ "answered": said }), || {
                    format!("{said}\n")
                })?;
                return Ok(0);
            }
            if let Some(intent) = intent {
                if !target.is_empty() {
                    return Err(Error::usage(
                        "ktb run takes a slice, a task or --intent, not both",
                    ));
                }
                let out = goal::run(
                    &repo,
                    &cfg,
                    &mut store,
                    goal::GoalArgs {
                        intent,
                        host,
                        dry_run,
                        cap: goal::Cap {
                            usd: max_usd,
                            tokens: max_tokens,
                        },
                        reset_spend,
                    },
                )?;
                emit(json, &out, || goal::human(&out))?;
                return Ok(run_code(out.pass || dry_run));
            }
            if max_usd > 0.0 || max_tokens > 0 || reset_spend {
                return Err(Error::usage(
                    "--max-usd, --max-tokens and --reset-spend go with --intent",
                ));
            }
            let out = runner::run(
                &repo,
                &cfg,
                &mut store,
                runner::RunArgs {
                    target,
                    host,
                    dry_run,
                    parallel,
                },
            )?;
            emit(json, &out, || runner::human(&out))?;
            run_code(out.pass || dry_run)
        }
        "plan" => {
            let file = a.value("file")?;
            let close = a.value("close")?;
            let reverts = a.values("revert")?;
            a.done()?;
            if !reverts.is_empty() && close.is_none() {
                return Err(Error::usage(
                    "--revert needs --close SLICE: it backs out commits of the slice you close",
                ));
            }
            let args: ktesio_guard::PlanArgs = if let Some(slice) = close {
                if file.is_some() {
                    return Err(Error::usage("--close takes a slice id and no plan"));
                }
                // Nothing to plan: stdin is not read.
                ktesio_guard::PlanArgs {
                    slice,
                    close: true,
                    ..Default::default()
                }
            } else {
                let text = match file {
                    Some(f) => std::fs::read_to_string(&f)?,
                    None => {
                        let mut t = String::new();
                        std::io::stdin().read_to_string(&mut t)?;
                        t
                    }
                };
                serde_json::from_str(&text).map_err(|e| {
                    Error::usage(format!("plan JSON: {e} ({})", ktesio_guard::PLAN_SHAPE))
                })?
            };
            let (repo, cfg, mut store) = open(&cwd)?;
            // The sync below would fail, with the revert commit made.
            ktesio_store::refuse_newer(&store.conn)?;
            // Back the named commits out first: a refusal then leaves the
            // slice open too, and the close's own records come after.
            let reverted = if reverts.is_empty() {
                Vec::new()
            } else {
                ktesio_verify::revert_slice(&repo, &store, &args.slice, &reverts)?
            };
            // Past this point the revert commit exists: a failure says so.
            let after = |step: &str, e: Error| {
                if reverted.is_empty() {
                    return e;
                }
                let by = model::git(&repo.root, &["rev-parse", "--short=12", "HEAD"])
                    .unwrap_or_default();
                let m = format!("reverted in {}, but {step} failed: {e}", by.trim());
                match e {
                    Error::Usage(_) => Error::usage(m),
                    Error::Env(_) => Error::env(m),
                }
            };
            ktesio_index::sync(&repo, &cfg, &mut store, false)
                .map_err(|e| after("the index sync", e.into()))?;
            let host = host_key();
            let slice = args.slice.clone();
            let mut out = ktesio_guard::plan(&repo, &cfg, &store, host, args)
                .map_err(|e| after(&format!("closing {slice}"), e))?;
            out.reverted = reverted;
            emit(json, &out, || human_plan(&out))?;
            0
        }
        "verify" if a.has("status") || a.has("acknowledge") => {
            let repo = Repo::discover(&cwd)?;
            let ack = a.value("acknowledge")?;
            if a.flag("status") && ack.is_some() {
                return Err(Error::usage("choose --status or --acknowledge"));
            }
            let rest = a.rest()?;
            let [task] = rest.as_slice() else {
                return Err(Error::usage("expected one task"));
            };
            let out = if let Some(id) = ack {
                ktesio_verify::acknowledge(&repo, task, &id)?
            } else {
                ktesio_verify::verification_status(&repo, task)?
            };
            emit(json, &out, || format!("{out:#}\n"))?;
            0
        }
        "verify" => {
            let commit = a.flag("commit");
            let tracked = a.flag("tracked");
            let tokens = a
                .value("tokens")?
                .map(|n| {
                    n.parse()
                        .map_err(|_| Error::usage("--tokens takes a number"))
                })
                .transpose()?;
            let timeout = a
                .value("timeout")?
                .map(|n| {
                    n.parse()
                        .map_err(|_| Error::usage("--timeout takes a number of seconds"))
                })
                .transpose()?;
            let message = match a.value("message")? {
                // `-`: the message is on stdin, with no shell quoting.
                Some(m) if m == "-" => {
                    let mut t = String::new();
                    std::io::stdin().read_to_string(&mut t)?;
                    if t.trim().is_empty() {
                        return Err(Error::usage("--message -: no message on stdin"));
                    }
                    t
                }
                Some(m) if m.trim().is_empty() => {
                    return Err(Error::usage("--message needs the message text"));
                }
                Some(m) => m,
                None => String::new(),
            };
            let task = a.rest()?.join(" ");
            if task.trim().is_empty() {
                return Err(Error::usage(
                    "usage: ktb verify <task-id or text> [--commit [--tracked] [--message TEXT]] [--timeout S]",
                ));
            }
            let (repo, cfg, mut store) = open(&cwd)?;
            let out = ktesio_verify::verify(
                &repo,
                &cfg,
                &mut store,
                host_key(),
                ktesio_verify::VerifyArgs {
                    task,
                    commit,
                    tracked,
                    tokens,
                    message,
                    timeout,
                    ..Default::default()
                },
            )?;
            emit(json, &out, || human_verify(&out))?;
            u8::from(!out.pass)
        }
        "check" => {
            let all = a.flag("all");
            let scope = a
                .value("scope")?
                .unwrap_or_else(|| if all { "all".into() } else { "touched".into() });
            let mut confirm = a.values("confirm")?;
            let review = a.flag("review");
            let expected = a.value("expect")?;
            let note = a.value("note")?.unwrap_or_default();
            let fix_citations = a.flag("fix-citations");
            let dry_run = a.flag("dry-run");
            let format = a.value("format")?;
            a.done()?;
            let markdown = parse_format(format.as_deref(), explicit_json)?;
            if dry_run && !fix_citations {
                return Err(Error::usage("--dry-run goes with --fix-citations"));
            }
            if fix_citations {
                if review
                    || !confirm.is_empty()
                    || expected.is_some()
                    || !note.is_empty()
                    || markdown
                {
                    return Err(Error::usage(
                        "use --fix-citations [--all | --scope touched|all] [--dry-run] alone",
                    ));
                }
                let repo = Repo::discover(&cwd)?;
                let cfg = Config::load(&repo.root)?;
                let out = ktesio_verify::fix_citations(&repo, &cfg, &scope, dry_run)?;
                emit(json, &out, || {
                    if out.files.is_empty() {
                        return "no stale citations to fix\n".into();
                    }
                    let verb = if out.dry_run {
                        "would update"
                    } else {
                        "updated"
                    };
                    let mut s = format!(
                        "{verb} {} citation(s) across {} file(s)\n",
                        out.replacements,
                        out.files.len()
                    );
                    for f in &out.files {
                        for e in &f.edits {
                            s.push_str(&format!(
                                "  {}:{}  {} -> {}\n",
                                f.path, e.line, e.from, e.to
                            ));
                        }
                    }
                    s
                })?;
                return Ok(0);
            }
            if review {
                if scope != "all"
                    || !confirm.is_empty()
                    || expected.is_some()
                    || !note.is_empty()
                    || markdown
                {
                    return Err(Error::usage(
                        "use ktb check --all --review without confirmation options",
                    ));
                }
                let (repo, cfg, mut store) = open_to_read(&cwd)?;
                let out = ktesio_verify::review_decisions(&repo, &cfg, &mut store)?;
                emit(json, &out, || human_review(&out))?;
                return Ok(u8::from(!out.check.ok));
            }
            if expected.is_some() || confirm.len() > 1 {
                if all || scope != "touched" || expected.is_none() || markdown {
                    return Err(Error::usage(
                        "use --confirm ID [--confirm ID ...] --expect DIGEST --note TEXT without --all or --scope",
                    ));
                }
                let (repo, cfg, mut store) = open_to_read(&cwd)?;
                let out = ktesio_verify::confirm_reviewed(
                    &repo,
                    &cfg,
                    &mut store,
                    &confirm,
                    expected.as_deref().unwrap_or_default(),
                    &note,
                )?;
                emit(json, &out, || {
                    out.iter()
                        .map(|c| {
                            format!("confirmed {} · commit {} with the change\n", c.id, c.path)
                        })
                        .collect()
                })?;
                return Ok(0);
            }
            if let Some(id) = confirm.pop() {
                if all || scope != "touched" || markdown {
                    return Err(Error::usage("--confirm takes no --all or --scope"));
                }
                let repo = Repo::discover(&cwd)?;
                let out = ktesio_verify::confirm(&repo, &id, &note)?;
                emit(json, &out, || {
                    format!(
                        "confirmed {} still holds for {}\nwrote {}; commit it with the change\n",
                        out.id,
                        out.files.join(", "),
                        out.path
                    )
                })?;
                return Ok(0);
            }
            if !note.is_empty() {
                return Err(Error::usage("--note goes with --confirm ID"));
            }
            let (repo, cfg, mut store) = open_to_read(&cwd)?;
            let out =
                ktesio_verify::check(&repo, &cfg, &mut store, ktesio_verify::CheckArgs { scope })?;
            if markdown {
                print!("{}", ktesio_verify::check_markdown(&repo, &cfg, &out));
            } else {
                emit(json, &out, || human_check(&out))?;
            }
            u8::from(!out.ok)
        }
        "digest" | "accept" | "reject" => {
            let since = a.value("since")?;
            let peek = a.flag("peek");
            let note = a.value("note")?.unwrap_or_default();
            let revert = a.flag("revert");
            let format = if cmd == "digest" {
                a.value("format")?
            } else {
                None
            };
            let rest = a.rest()?;
            let markdown = parse_format(format.as_deref(), explicit_json)?;
            let id = match (cmd, rest.as_slice()) {
                ("digest", []) => None,
                ("accept" | "reject", [id]) => Some(id.clone()),
                _ => {
                    return Err(Error::usage(format!(
                        "usage: ktb {cmd}{}",
                        if cmd == "digest" {
                            " [--since D] [--peek] [--format markdown]"
                        } else {
                            " <asm-id> [--note T]"
                        }
                    )));
                }
            };
            let (repo, cfg, mut store) = if id.is_none() {
                open_to_read(&cwd)?
            } else {
                open(&cwd)?
            };
            if markdown {
                let d = ktesio_verify::digest(
                    &repo,
                    &cfg,
                    &mut store,
                    ktesio_verify::DigestArgs { since, peek },
                )?;
                print!("{}", ktesio_verify::digest_markdown(&repo, &cfg, &d));
                return Ok(0);
            }
            let din = ktesio_mcp::DigestIn {
                since,
                peek,
                accept: id.clone().filter(|_| cmd == "accept"),
                reject: id.filter(|_| cmd == "reject"),
                note,
                revert,
            };
            let v = ktesio_mcp::digest_or_settle(&repo, &cfg, &mut store, din)?;
            emit(json, &v, || match v.get("text").and_then(|t| t.as_str()) {
                Some(t) if !t.is_empty() => t.to_string(),
                Some(_) => "nothing new\n".into(),
                None => {
                    let commits = v["commits"].as_array().map(|c| c.len()).unwrap_or(0);
                    let rev = if v["reverted"].as_bool() == Some(true) {
                        ", reverted"
                    } else {
                        ""
                    };
                    format!(
                        "{}  {}  ({commits} commit(s) built on it{rev})\n",
                        v["id"].as_str().unwrap_or(""),
                        v["path"].as_str().unwrap_or("")
                    )
                }
            })?;
            0
        }
        "workflow" => workflow::command(&cwd, &a.rest()?, json)?,
        "tracker" => tracker::run(&cwd, &mut a, json)?,
        other => {
            return Err(Error::usage(format!(
                "unknown command {other:?}; see `ktb help`"
            )));
        }
    };
    Ok(code)
}

fn open(cwd: &std::path::Path) -> Result<(Repo, Config, ktesio_store::Store)> {
    let repo = Repo::discover(cwd)?;
    let cfg = Config::load(&repo.root)?;
    let store = ktesio_store::Store::open(&repo.root)?;
    Ok((repo, cfg, store))
}

fn parse_format(format: Option<&str>, explicit_json: bool) -> Result<bool> {
    match format {
        None | Some("text") => Ok(false),
        Some("json") => Ok(false),
        Some("markdown" | "md") => {
            if explicit_json {
                return Err(Error::usage(
                    "--format markdown cannot be combined with --json",
                ));
            }
            Ok(true)
        }
        Some(other) => Err(Error::usage(format!(
            "unknown --format {other:?}; use markdown, text or json"
        ))),
    }
}

/// [`open`] for a command that only reads the cache, so one that can't be
/// written is no reason to fail.
fn open_to_read(cwd: &std::path::Path) -> Result<(Repo, Config, ktesio_store::Store)> {
    let repo = Repo::discover(cwd)?;
    let cfg = Config::load(&repo.root)?;
    let store = ktesio_store::Store::open_to_read(&repo.root)?;
    Ok((repo, cfg, store))
}

fn host_key() -> Option<&'static str> {
    ktesio_hosts::Env::from_process().active().map(|h| h.key())
}

fn human_plan(p: &ktesio_guard::PlanOut) -> String {
    let mut s = if p.status.is_empty() {
        format!("slice {}\n", p.slice)
    } else {
        format!("slice {} {}\n", p.slice, p.status)
    };
    if !p.dropped.is_empty() {
        s.push_str(&format!("  dropped {}\n", p.dropped.join(" ")));
    }
    for c in &p.commits {
        s.push_str(&format!(
            "  {}  {}\n",
            &c.sha[..c.sha.len().min(12)],
            c.subject
        ));
    }
    if !p.reverted.is_empty() {
        let short: Vec<&str> = p.reverted.iter().map(|c| &c[..c.len().min(12)]).collect();
        s.push_str(&format!("  reverted {} in one commit\n", short.join(", ")));
    }
    for t in &p.tasks {
        let tri = if t.needs_triage {
            "  (triage)".to_string()
        } else if t.status.is_empty() {
            String::new()
        } else {
            format!("  ({})", t.status)
        };
        s.push_str(&format!(
            "  g{} {} {:<8} {}{tri}\n      {}\n",
            t.group, t.id, t.tier, t.goal, t.run
        ));
    }
    for c in &p.calls {
        s.push_str(&format!(
            "  {:<6} {}{}\n",
            format!("{:?}", c.policy).to_lowercase(),
            c.text,
            if c.id.is_empty() {
                String::new()
            } else {
                format!("  ({})", c.id)
            }
        ));
    }
    if let Some(c) = &p.slice_intent {
        s.push_str(&c.human());
    }
    for w in &p.warn {
        s.push_str(&format!("  warn {w}\n"));
    }
    if !p.card.is_empty() {
        s.push_str(&format!("\n{}", p.card));
    }
    s
}

fn human_verify(v: &ktesio_verify::VerifyOut) -> String {
    let mut s = String::new();
    for r in &v.ran {
        let c = if r.cached { " (cached)" } else { "" };
        s.push_str(&format!(
            "  {} {} {} ms{c}\n",
            match (r.ok, r.timeout) {
                (true, _) => "ok  ",
                (false, true) => "TIME",
                (false, false) => "FAIL",
            },
            r.cmd,
            r.ms
        ));
    }
    if !v.failure.is_empty() {
        s.push_str(&format!("{}\n", v.failure));
    }
    for f in &v.flags {
        s.push_str(&format!("  flag {f}\n"));
    }
    if let Some(c) = &v.slice_intent {
        s.push_str(&c.human());
    }
    if !v.index_error.is_empty() {
        // A newer ktb's index names its own ways out: a plain sync is none.
        let retry = if v.index_error.contains("`ktb sync --full`") {
            ""
        } else {
            "; `ktb sync` retries the index"
        };
        s.push_str(&format!(
            "  committed, but the cache was not updated after it: {}{retry}\n",
            v.index_error
        ));
    }
    s.push_str(&format!(
        "{} · next {}",
        if v.pass { "pass" } else { "fail" },
        v.next
    ));
    if let Some(t) = &v.tier {
        s.push_str(&format!(" ({t})"));
    }
    if !v.sha.is_empty() {
        s.push_str(&format!(" · {}", &v.sha[..v.sha.len().min(12)]));
    }
    s.push_str(&format!(
        " · review {} ({})\n",
        v.review.lenses.join(", "),
        v.review.when
    ));
    s
}

/// The help lines for one command (`ktb run --help`): its usage entries
/// and their indented continuations, then the footer. None for a command
/// the help doesn't list.
fn command_help(cmd: &str) -> Option<String> {
    let start = format!("  ktb {cmd}");
    let mut out = String::new();
    let mut inside = false;
    for l in HELP.lines() {
        if l.starts_with("  ktb ") {
            let rest = &l[start.len().min(l.len())..];
            inside = l.starts_with(&start) && (rest.is_empty() || rest.starts_with(' '));
        } else if !l.starts_with("    ") {
            inside = false;
        }
        if inside {
            out.push_str(l);
            out.push('\n');
        }
    }
    if out.is_empty() {
        return None;
    }
    let n = if matches!(cmd, "record" | "recall") {
        3
    } else {
        2
    };
    let foot: Vec<&str> = HELP.lines().rev().take(n).collect();
    out.push('\n');
    for l in foot.into_iter().rev() {
        out.push_str(l);
        out.push('\n');
    }
    Some(out)
}

fn print_help() -> Result<u8> {
    print!("{HELP}");
    Ok(0)
}

/// `--skip N`: the matches a paged reply leaves out before its page.
fn skip_arg(a: &mut Args) -> Result<Option<usize>> {
    a.value("skip")?
        .map(|n| n.parse().map_err(|_| Error::usage("--skip takes a number")))
        .transpose()
}

fn parse_kind(s: &str) -> Result<Kind> {
    Kind::parse(s).ok_or_else(|| {
        let all: Vec<&str> = Kind::ALL.iter().map(|k| k.as_str()).collect();
        Error::usage(format!("kind must be one of {}", all.join(", ")))
    })
}

/// `ktb run`'s exit code: 128 plus the signal that stopped it, else 0 when
/// done and 1 when not.
fn run_code(done: bool) -> u8 {
    match model::signal::caught() {
        Some(sig) => model::signal::exit_code(sig).clamp(0, 255) as u8,
        None => u8::from(!done),
    }
}

/// Print JSON (one line) or the human screen, which shows commit subjects
/// and record text: what a terminal would act on is left out.
pub fn emit<T: Serialize>(json: bool, v: &T, human: impl FnOnce() -> String) -> Result<()> {
    let mut out = std::io::stdout().lock();
    if json {
        serde_json::to_writer(&mut out, v).map_err(|e| Error::env(e.to_string()))?;
        out.write_all(b"\n")?;
    } else {
        out.write_all(model::printable(&human()).as_bytes())?;
    }
    Ok(())
}

fn tiers_line(t: &model::Tiers) -> String {
    format!(
        "fast {}/{} · balanced {}/{} · deep {}/{}",
        t.fast.model,
        t.fast.effort,
        t.balanced.model,
        t.balanced.effort,
        t.deep.model,
        t.deep.effort
    )
}

fn human_status(s: &model::StatusOut) -> String {
    let mut o = String::new();
    if let Some(q) = &s.work_items {
        o.push_str(&format!("tracker   {q}\n"));
    }
    for (h, t) in &s.tiers {
        let here = if s.host.as_deref() == Some(h) {
            " (here)"
        } else {
            ""
        };
        o.push_str(&format!("host      {h}{here}  {}\n", tiers_line(t)));
    }
    if s.tiers.is_empty() {
        o.push_str("host      none configured; run `ktb init`\n");
    }
    o.push_str(&format!(
        "synced    {}\n",
        s.synced.as_deref().unwrap_or("never")
    ));
    o.push_str(&format!(
        "open      {} assumptions · {} questions\nfindings  {}\n",
        s.open.assumptions, s.open.questions, s.findings
    ));
    for i in &s.invalid {
        o.push_str(&format!("  invalid {i}\n"));
    }
    if let Some(n) = &s.skills {
        o.push_str(&format!("skills    {n}\n"));
    }
    if let Some(e) = &s.git {
        o.push_str(&format!("git       {e}\n"));
    }
    if let Some(e) = &s.run_state {
        o.push_str(&format!("slices    {e}\n"));
    }
    if let Some(r) = &s.review {
        let of = if r.intent.is_empty() {
            String::new()
        } else {
            format!(" for {}", r.intent)
        };
        o.push_str(&format!(
            "review    {}{of}, {} task(s) on this branch: {}\n",
            r.slice,
            r.tasks.len(),
            if r.lenses.is_empty() {
                "no lenses recorded".to_string()
            } else {
                r.lenses.join(", ")
            }
        ));
    }
    if let Some(l) = &s.stopped {
        o.push_str(&format!("stopped   {l}\n"));
    }
    if let Some(t) = &s.statuses {
        let mut cells: Vec<String> = t
            .list
            .iter()
            .map(|c| {
                let built = if c.built > 0 {
                    format!(" ({} built)", c.built)
                } else {
                    String::new()
                };
                format!("{} {}{built}", c.status.name, c.count)
            })
            .collect();
        for u in &t.undefined {
            cells.push(format!("undefined status-{} {}", u.word, u.count));
        }
        if t.both > 0 {
            cells.push(format!("defined and undefined {}", t.both));
        }
        if t.untagged > 0 {
            cells.push(format!("untagged {}", t.untagged));
        }
        o.push_str(&format!("statuses  {}\n", cells.join(" · ")));
    }
    if let Some(l) = &s.left {
        o.push_str(&format!(
            "left      {} intent(s), {} done{}\n",
            l.total,
            l.done,
            if l.held > 0 {
                let word = if s.statuses.is_some() {
                    "held"
                } else {
                    "on hold"
                };
                format!(", {} {word}", l.held)
            } else {
                String::new()
            }
        ));
        for i in &l.intents {
            let mut extra = Vec::new();
            if !i.status.is_empty() {
                extra.push(format!("status {}", i.status));
            }
            if !i.acs.is_empty() {
                extra.push(format!("checks {}", i.acs));
            }
            if !i.uncommitted.is_empty() {
                extra.push(format!("uncommitted {}", i.uncommitted.join(" ")));
            }
            if !i.parts.is_empty() {
                extra.push(format!("parts {}", i.parts));
            }
            if !i.missing.is_empty() {
                extra.push(format!("missing {}", i.missing.join(" ")));
            }
            o.push_str(&format!(
                "  {} {:5} {}  ({})\n",
                i.id,
                i.state,
                i.title,
                extra.join(", ")
            ));
        }
        if !l.page.is_empty() {
            o.push_str(&format!(
                "  {}\n",
                page_line("intents", &l.page, "ktb status --left ")
            ));
        }
        if let Some(sl) = &l.slice {
            o.push_str(&format!(
                "  open slice {}: {} planned, {} done, {} unfinished\n",
                sl.id, sl.planned, sl.done, sl.unfinished
            ));
            if !sl.verifying.is_empty() {
                o.push_str(&format!("    verifying {}\n", sl.verifying.join(" ")));
            }
            if sl.stranded {
                o.push_str(&format!(
                    "    stranded: {} was rewritten as {}\n",
                    sl.intent, sl.live
                ));
            }
        }
        for g in &l.signals {
            o.push_str(&format!("  {} {}\n", g.n, g.kind));
            for t in &g.top {
                o.push_str(&format!("    {t}\n"));
            }
        }
        if !l.missing.is_empty() {
            o.push_str(&format!("  no {}\n", l.missing.join(", ")));
        }
        if let Some(src) = &l.import {
            o.push_str(&format!("  {src} specs to import\n"));
        }
    }
    o.push_str(&format!(
        "next      {}\n          {}\n          {}\n",
        s.next.action, s.next.cmd, s.next.why
    ));
    o
}

/// The line for an answer read from an index that could not be synced.
fn warned(warning: &Option<String>, stale: &Option<String>) -> String {
    let line = |k: &str, v: &Option<String>| v.iter().map(|v| format!("{k}: {v}\n")).collect();
    let s: String = line("stale", stale);
    s + &line("warning", warning)
}

fn human_review(out: &ktesio_verify::DecisionReview) -> String {
    let mut s = String::new();
    for group in &out.groups {
        s.push_str(&format!("stale · review {}\n", group.digest));
        for (path, blob) in &group.files {
            let hash = if blob.is_empty() {
                "deleted"
            } else {
                blob.as_str()
            };
            s.push_str(&format!("  {path}  {hash}\n"));
        }
        for d in &group.decisions {
            s.push_str(&format!("    {}  {}\n", d.id, d.title));
        }
    }
    if !out.groups.is_empty() {
        s.push_str("Review the changes and each decision. Select IDs from one group with ktb check --confirm ID [--confirm ID ...] --expect DIGEST --note TEXT\nOther findings:\n");
    }
    s.push_str(&human_check(&out.check));
    s
}

fn human_check(out: &ktesio_verify::CheckOut) -> String {
    use ktesio_verify::Finding;
    use std::collections::BTreeMap;

    // Only stale records share the confirm remedy. The first changed path
    // is sorted by check and already visible in the individual message.
    fn key(f: &Finding) -> Option<(&'static str, &str)> {
        match (f.kind, f.files.first()) {
            ("stale", Some(path)) => Some((f.severity, path)),
            _ => None,
        }
    }

    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for f in &out.findings {
        if let Some(k) = key(f) {
            groups.entry(k).or_default().push(f);
        }
    }

    let mut s = warned(&out.warning, &out.stale);
    let mut grouped = false;
    for f in &out.findings {
        if let Some((severity, path)) = key(f) {
            // Emit the group at its first finding, even across other kinds.
            let Some(group) = groups.remove(&(severity, path)) else {
                continue;
            };
            if group.len() > 1 {
                grouped = true;
                s.push_str(&format!(
                    "{severity:<5} {:<13} {path} ({} records)",
                    f.kind,
                    group.len()
                ));
                for (i, record) in group.iter().enumerate() {
                    if i > 0 && i % 5 == 0 {
                        s.push_str("\n                  ");
                    }
                    s.push_str("  ");
                    s.push_str(&record.id);
                    if record.files.len() > 1 {
                        s.push_str(&format!(" (+{})", record.files.len() - 1));
                    }
                }
                s.push('\n');
                continue;
            }
        }
        s.push_str(&format!("{:<5} {:<13} {}\n", f.severity, f.kind, f.msg));
    }
    if grouped {
        let scope = if out.scope == "all" { " --all" } else { "" };
        s.push_str(&format!(
            "Grouped by first changed file (+N more files per id). Run `ktb check{scope} --json` for details.\n\
             Review each record and its changes. If it still holds, run `ktb check --confirm ID`.\n"
        ));
    }
    s.push_str(&format!(
        "{} · {} records · {} finding(s) · {} ms\n",
        if out.ok { "ok" } else { "FAILED" },
        out.records,
        out.findings.len(),
        out.ms
    ));
    s
}

fn human_recall(r: &model::RecallOut) -> String {
    let mut o = warned(&r.warning, &r.stale);
    for it in &r.records {
        let sup = if it.superseded { "  (superseded)" } else { "" };
        o.push_str(&format!("{}  {}{sup}\n", it.id, it.title));
        if let Some(l) = &it.line {
            o.push_str(&format!("            {l}\n"));
        }
        if let Some(b) = &it.body {
            for l in b.lines() {
                o.push_str(&format!("    {l}\n"));
            }
            for l in &it.links {
                o.push_str(&format!("    link {l}\n"));
            }
            for s in &it.supersedes {
                o.push_str(&format!("    supersedes {s}\n"));
            }
        }
        for f in &it.followed {
            o.push_str(&format!("    follows {f}\n"));
        }
    }
    if r.records.is_empty() {
        o.push_str("no records\n");
    }
    for m in &r.missing {
        o.push_str(&format!("missing {m}\n"));
    }
    if !r.page.is_empty() {
        o.push_str(&page_line("records", &r.page, ""));
        o.push('\n');
    }
    o
}

/// A reply's `page` note for a person: `records 1-20 of 45, next: --skip 20`.
fn page_line(what: &str, page: &str, cmd: &str) -> String {
    format!(
        "{what} {}",
        page.replace("next skip ", &format!("next: {cmd}--skip "))
    )
}
