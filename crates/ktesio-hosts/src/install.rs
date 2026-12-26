//! `ktb init` as data: [`plan`] turns the repo state into a list of
//! [`Op`]s with their final content (merges done up front), and [`apply`]
//! writes only what differs. A rerun with nothing new writes nothing.

use std::fs;
use std::path::{Path, PathBuf};

use ktesio_model::{
    CONFIG_FILE, Config, Error, KTESIO_DIR, Result, STAMP_FILE, Tiers, VERSION, stamp_text,
};
use serde::Serialize;

use crate::Host;
use crate::detect::{Env, tiers_for};

pub const MCP_CMD: &str = "ktb";
/// The command before the rename to `ktb`; doctor flags MCP entries that still start it.
pub const OLD_CMD: &str = "ktesio";
pub const MCP_ARGS: &[&str] = &["mcp"];

/// Skills, one source in crates/ktesio-hosts/packages/, installed to `.agents/skills/<name>/`.
pub const SKILLS: &[(&str, &str)] = &[
    (
        "ktb-help",
        include_str!("../packages/skills/ktb-help/SKILL.md"),
    ),
    (
        "ktb-sync",
        include_str!("../packages/skills/ktb-sync/SKILL.md"),
    ),
    (
        "ktb-workflow",
        include_str!("../packages/skills/ktb-workflow/SKILL.md"),
    ),
    (
        "ktb-shape",
        include_str!("../packages/skills/ktb-shape/SKILL.md"),
    ),
    (
        "ktb-build",
        include_str!("../packages/skills/ktb-build/SKILL.md"),
    ),
    (
        "ktb-check",
        include_str!("../packages/skills/ktb-check/SKILL.md"),
    ),
    (
        "ktb-digest",
        include_str!("../packages/skills/ktb-digest/SKILL.md"),
    ),
    (
        "ktb-migrate",
        include_str!("../packages/skills/ktb-migrate/SKILL.md"),
    ),
    (
        "ktb-learn",
        include_str!("../packages/skills/ktb-learn/SKILL.md"),
    ),
    (
        "ktb-pivot",
        include_str!("../packages/skills/ktb-pivot/SKILL.md"),
    ),
];

/// The always-loaded rule block init keeps in AGENTS.md (Claude Code gets it
/// through an `@AGENTS.md` import in CLAUDE.md).
pub const RULES: &str = include_str!("../packages/rules.md");
/// The block while another framework's own block is still in the file:
/// it defers to that block until ktb-migrate finishes, so a session never
/// gets two opposite rules. `{framework}` is BMAD or SpecKit, `{file}` the
/// file that holds its block.
pub const RULES_PENDING: &str = include_str!("../packages/rules-pending.md");

/// The block init writes for this repo.
pub fn rules_for(root: &Path) -> String {
    match ktesio_model::framework_block(root) {
        Some((fw, file)) => RULES_PENDING
            .replace("{framework}", fw)
            .replace("{file}", file),
        None => RULES.to_string(),
    }
}
pub const RULES_BEGIN: &str = "<!-- ktesio-build:begin (managed by `ktb init`) -->";
pub const RULES_END: &str = "<!-- ktesio-build:end -->";
const MARK_BEGIN: &str = "<!-- ktesio-build:begin";
const CLAUDE_IMPORT: &str = "@AGENTS.md";

/// Claude Code agents; `{model}` and `{effort}` come from the host's tiers.
pub const AGENTS: &[(&str, Option<&str>, &str)] = &[
    (
        "ktb-fast",
        Some("fast"),
        include_str!("../packages/agents/ktb-fast.md"),
    ),
    (
        "ktb-balanced",
        Some("balanced"),
        include_str!("../packages/agents/ktb-balanced.md"),
    ),
    (
        "ktb-deep",
        Some("deep"),
        include_str!("../packages/agents/ktb-deep.md"),
    ),
    // Triage runs on the fast tier's model at medium effort.
    (
        "ktb-triage",
        None,
        include_str!("../packages/agents/ktb-triage.md"),
    ),
    // Review lenses need judgment, not breadth: the balanced tier.
    (
        "ktb-review",
        Some("balanced"),
        include_str!("../packages/agents/ktb-review.md"),
    ),
];

/// The skill and agent prefix before the rename to `ktb-`. init removes
/// what it installed under the old names; doctor lists what is left.
pub const OLD_PREFIX: &str = "kb-";

const fn mix(mut h: u32, s: &str) -> u32 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        h = (h ^ b[i] as u32).wrapping_mul(0x0100_0193);
        i += 1;
    }
    (h ^ 0xff).wrapping_mul(0x0100_0193)
}

const fn rev() -> u32 {
    let mut h = 0x811c_9dc5;
    let mut i = 0;
    while i < SKILLS.len() {
        h = mix(h, SKILLS[i].0);
        h = mix(h, SKILLS[i].1);
        i += 1;
    }
    i = 0;
    while i < AGENTS.len() {
        h = mix(h, AGENTS[i].0);
        h = mix(h, AGENTS[i].2);
        i += 1;
    }
    h = mix(h, RULES);
    h = mix(h, RULES_PENDING);
    mix(h, MCP_CMD)
}

/// FNV-1a over the packaged skills, agents, rules and MCP command, computed at compile time.
pub const REV: u32 = rev();

/// Installed files don't match what this ktb installs. The string is the
/// version in the stamp, empty when the file is missing or not a stamp.
#[derive(Debug, PartialEq, Eq)]
pub enum Stale {
    Older(String),
    Newer(String),
}

/// `None` when the stamp in `root` holds this ktb's [`REV`]. One stat and
/// one short read; anything but a small regular file counts as no stamp, so
/// a pipe or an endless file a repo ships can't hold a command up.
pub fn stale(root: &Path) -> Option<Stale> {
    let text = stamp_text(root);
    let (v, rev) = text.trim().split_once(' ').unwrap_or((text.trim(), ""));
    if rev.len() == 8
        && rev.bytes().all(|b| b.is_ascii_hexdigit())
        && u32::from_str_radix(rev, 16) == Ok(REV)
    {
        return None;
    }
    // The version reaches the terminal: a junk value becomes "".
    let v = if ktesio_model::ver(v).is_some() {
        v
    } else {
        ""
    };
    Some(if ktesio_model::newer(v, VERSION) {
        Stale::Newer(v.into())
    } else {
        Stale::Older(v.into())
    })
}

/// Whether a run of `ktb init` over every host writes the stamp: the files
/// differ from this ktb's, or they match and the stamp names an older ktb,
/// so it says which ktb last wrote or checked them. A newer version stays:
/// teammates on two versions with the same files don't trade it back and
/// forth.
pub fn stamp_due(root: &Path) -> bool {
    stale(root).is_some() || {
        let text = stamp_text(root);
        let v = text.trim().split(' ').next().unwrap_or("");
        ktesio_model::ver(v).is_none() || ktesio_model::newer(VERSION, v)
    }
}

/// The hosts `ktb init` covers with no `--host`: the ones in ktesio.toml
/// (`[tiers.<host>]`), or, in a repo with none yet, the ones detected on
/// this machine or in the repo. A host found after setup is added only by
/// `--host`, so an upgrade keeps the repo's hosts ([`not_added`]).
pub fn auto_hosts(root: &Path, found: &[crate::Detected]) -> Vec<Host> {
    let v: Vec<Host> = Config::load(root)
        .map(|c| c.tiers.keys().filter_map(|k| Host::parse(k)).collect())
        .unwrap_or_default();
    if !v.is_empty() {
        return v;
    }
    found.iter().filter(|d| d.found()).map(|d| d.host).collect()
}

/// The hosts detected here that [`auto_hosts`] leaves out of a repo set
/// up for others, in detection order.
pub fn not_added<'a>(picked: &[Host], found: &'a [crate::Detected]) -> Vec<&'a crate::Detected> {
    found
        .iter()
        .filter(|d| d.found() && !picked.contains(&d.host))
        .collect()
}

/// The repo files `ktb init` (no `--host`, no `--yes`) would create,
/// update or remove here, the stamp aside. `Ok(None)` with no host to
/// plan for; the plan's error (a file init cannot read or parse) when init
/// would stop. Writes nothing, but reads every installed file: for doctor,
/// not for commands that must stay cheap in any repo.
pub fn pending(root: &Path, env: &Env) -> Result<Option<Vec<String>>> {
    let hosts = auto_hosts(root, &crate::detect(root, env));
    if hosts.is_empty() {
        return Ok(None);
    }
    let (_, ops) = plan(root, &hosts, env, false)?;
    let steps = apply(&ops, true, false)?;
    let mut paths = Vec::new();
    for (op, st) in ops.iter().zip(steps) {
        let changed = matches!(
            st.state,
            StepState::Created | StepState::Updated | StepState::Removed
        );
        if changed && !matches!(op, Op::Dir { .. }) && st.path != STAMP_FILE {
            paths.push(st.path);
        }
    }
    Ok(Some(paths))
}

/// What to tell a person whose installed files don't match this ktb, and
/// what to run; `None` when they match.
pub fn stale_note(root: &Path) -> Option<String> {
    Some(match stale(root)? {
        Stale::Older(v) if v.is_empty() => format!(
            "skills and agents here are from an older ktb; this is ktb {VERSION}. Run `ktb init` (`ktb init --dry-run` lists what it changes)."
        ),
        // A build between releases: same version, other files.
        Stale::Older(v) if v == VERSION => format!(
            "skills and agents here differ from the ones this ktb ({VERSION}) installs. Run `ktb init` (`ktb init --dry-run` lists what it changes)."
        ),
        Stale::Older(v) => format!(
            "skills and agents here are from ktb {v}; this is ktb {VERSION}. Run `ktb init` (`ktb init --dry-run` lists what it changes)."
        ),
        Stale::Newer(v) => format!(
            "skills and agents here are from ktb {v}, newer than this ktb ({VERSION}). Run `ktb update`."
        ),
    })
}

#[derive(Clone, Debug)]
pub enum Op {
    Dir {
        rel: String,
        abs: PathBuf,
    },
    /// `content` is the full wanted file; `None` means the existing file
    /// already holds what we need (a merge found nothing to add).
    File {
        rel: String,
        abs: PathBuf,
        content: Option<String>,
        user: bool,
    },
    /// Symlink to a relative target; copies `copy_from` where links fail.
    Link {
        rel: String,
        abs: PathBuf,
        target: String,
        copy_from: PathBuf,
    },
    /// A file, or a skill folder or link, that init installed under an old
    /// name. A folder loses only its SKILL.md, and stays if anything else is in it.
    Remove {
        rel: String,
        abs: PathBuf,
        user: bool,
    },
    /// A file this run leaves alone, and why: an old name, or a
    /// [`CODEX_TOML`] a commit deleted.
    Keep {
        rel: String,
        note: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    Created,
    Updated,
    Unchanged,
    Skipped,
    Removed,
}

#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub path: String,
    pub state: StepState,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

fn file(root: &Path, rel: &str, content: String) -> Op {
    Op::File {
        rel: rel.into(),
        abs: root.join(rel),
        content: Some(content),
        user: false,
    }
}

/// Where a tier is set, for an error: `[tiers.opencode] fast`.
fn tier_at(h: Host, tier: Option<&str>) -> String {
    format!("[tiers.{}] {}", h.key(), tier.unwrap_or("fast"))
}

/// A tier's model and effort go into agent frontmatter: a control character
/// or newline in one would add or break a line there. `at` names the tier.
fn check_tier_value(at: &str, model: &str, effort: &str) -> Result<()> {
    if model.chars().chain(effort.chars()).any(char::is_control) {
        return Err(Error::env(format!(
            "{at}: model or effort has a control character or a newline; fix it in ktesio.toml"
        )));
    }
    Ok(())
}

fn render_agent(tpl: &str, model: &str, effort: &str, at: &str) -> Result<String> {
    check_tier_value(at, model, effort)?;
    Ok(tpl.replace("{model}", model).replace("{effort}", effort))
}

/// The effective config: the existing file plus default tiers for any
/// newly installed host. Returns the config and the ktesio.toml op.
fn config_op(root: &Path, hosts: &[Host], env: &Env) -> Result<(Config, Op)> {
    let abs = root.join(CONFIG_FILE);
    let existing = match fs::read_to_string(&abs) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let defaults: Vec<(&str, Tiers)> = hosts
        .iter()
        .map(|h| (h.key(), tiers_for(*h, env)))
        .collect();
    let (text, changed) = match &existing {
        None => (Config::render_new(&defaults), true),
        Some(t) => {
            let cfg = Config::parse(t)?;
            let mut text = t.clone();
            let mut changed = false;
            for (h, tiers) in &defaults {
                if !cfg.tiers.contains_key(*h) {
                    if !text.ends_with('\n') {
                        text.push_str(eol_of(t));
                    }
                    text.push_str(&in_eol(t, tiers.to_toml(h)));
                    changed = true;
                }
            }
            (text, changed)
        }
    };
    let cfg = Config::parse(&text)?;
    let op = Op::File {
        rel: CONFIG_FILE.into(),
        abs,
        content: changed.then_some(text),
        user: false,
    };
    Ok((cfg, op))
}

/// A remote server named ktesio is not a stale local command. Check before
/// planning any writes, even when the launch fields already match.
fn check_stdio<'a>(
    rel: &str,
    fields: impl Iterator<Item = (&'a str, Option<&'a str>)>,
) -> Result<()> {
    for (key, value) in fields {
        match key {
            "url" | "httpUrl" | "serverUrl" => {}
            "type" | "transport" if !matches!(value, Some("stdio" | "local")) => {}
            _ => continue,
        }
        return Err(Error::env(format!(
            "{rel}: unexpected {key} for the ktesio stdio server"
        )));
    }
    Ok(())
}

fn mcp_json(root: &Path, rel: &str) -> Result<Op> {
    mcp_json_at(root.join(rel), rel, false)
}

/// Update or create a JSON file with `mcpServers.ktesio = {command, args}`,
/// preserving all other keys and servers. Used for repo-local MCP configs and
/// user-level configs (`user = true`, gated behind `--yes`).
fn mcp_json_at(abs: PathBuf, rel: &str, user: bool) -> Result<Op> {
    let (text, mut doc): (String, serde_json::Value) = match fs::read_to_string(&abs) {
        Ok(t) => {
            let doc = serde_json::from_str(&t).map_err(|e| Error::env(format!("{rel}: {e}")))?;
            (t, doc)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            (String::new(), serde_json::json!({}))
        }
        Err(e) => return Err(unreadable(rel, &e)),
    };
    let obj = doc
        .as_object_mut()
        .ok_or_else(|| Error::env(format!("{rel}: not a JSON object")))?;
    let servers = obj
        .entry("mcpServers")
        .or_insert_with(|| serde_json::json!({}));
    let server = servers
        .as_object_mut()
        .ok_or_else(|| Error::env(format!("{rel}: mcpServers is not an object")))?
        .entry("ktesio")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| Error::env(format!("{rel}: mcpServers.ktesio is not an object")))?;
    check_stdio(rel, server.iter().map(|(k, v)| (k.as_str(), v.as_str())))?;
    if server.get("command").is_some_and(|v| !v.is_string())
        || server.get("args").is_some_and(|v| {
            !v.as_array()
                .is_some_and(|a| a.iter().all(|arg| arg.is_string()))
        })
    {
        return Err(Error::env(format!("{rel}: invalid ktesio command or args")));
    }
    let args = serde_json::json!(MCP_ARGS);
    if server.get("command").and_then(|v| v.as_str()) == Some(MCP_CMD)
        && server.get("args") == Some(&args)
    {
        return Ok(Op::File {
            rel: rel.into(),
            abs,
            content: None,
            user,
        });
    }
    server.insert("command".into(), MCP_CMD.into());
    server.insert("args".into(), args);
    let mut s = serde_json::to_string_pretty(&doc).expect("json");
    s.push('\n');
    Ok(Op::File {
        rel: rel.into(),
        abs,
        content: Some(in_eol(&text, s)),
        user,
    })
}

/// User-level MCP config path `(display_rel, abs)` for hosts that store MCP
/// config under the user's home directory (Antigravity and Windsurf).
pub fn user_mcp_path(h: Host, env: &Env) -> Option<(String, PathBuf)> {
    match h {
        Host::Antigravity => env.host_home(h).map(|home| {
            (
                "~/.gemini/antigravity/mcp_config.json".into(),
                home.join("mcp_config.json"),
            )
        }),
        Host::Windsurf => env.host_home(h).map(|home| {
            (
                "~/.codeium/windsurf/mcp_config.json".into(),
                home.join("mcp_config.json"),
            )
        }),
        _ => None,
    }
}

/// OpenCode's project config: init updates `.opencode/opencode.jsonc` in
/// place when it exists, else `.opencode/opencode.json` (dec-hrwbwm).
const OPENCODE_JSON: &str = ".opencode/opencode.json";
const OPENCODE_JSONC: &str = ".opencode/opencode.jsonc";
/// A config bigger than this is not read.
const OPENCODE_MAX: u64 = 1 << 20;
/// Where the entry sits in OpenCode's V2 config.
const OPENCODE_PATH: [&str; 3] = ["mcp", "servers", "ktesio"];

/// Which of the two config files init uses, and the other one when both
/// are usable.
struct Pick {
    rel: &'static str,
    other: Option<&'static str>,
}

/// A config file that exists and stays in the repo (a dangling link, or one
/// that leaves it, is not one init or doctor reads).
fn opencode_usable(root: &Path, rel: &str) -> bool {
    let abs = root.join(rel);
    fs::metadata(&abs).is_ok() && ktesio_model::link_out(root, rel).is_none()
}

/// Whether the file already holds an `mcp.servers.ktesio` entry.
fn opencode_holds(root: &Path, rel: &str) -> bool {
    opencode_text(root, rel)
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&jsonc_plain(&t)).ok())
        .is_some_and(|d| d.pointer("/mcp/servers/ktesio").is_some())
}

/// With both files, the one holding the entry, else `.jsonc` (dec-hrwbwm).
fn opencode_pick(root: &Path) -> Pick {
    match (
        opencode_usable(root, OPENCODE_JSONC),
        opencode_usable(root, OPENCODE_JSON),
    ) {
        (true, true) => {
            if opencode_holds(root, OPENCODE_JSON) && !opencode_holds(root, OPENCODE_JSONC) {
                Pick {
                    rel: OPENCODE_JSON,
                    other: Some(OPENCODE_JSONC),
                }
            } else {
                Pick {
                    rel: OPENCODE_JSONC,
                    other: Some(OPENCODE_JSON),
                }
            }
        }
        (true, false) => Pick {
            rel: OPENCODE_JSONC,
            other: None,
        },
        (false, true) => Pick {
            rel: OPENCODE_JSON,
            other: None,
        },
        // Neither is usable: a file that exists but leaves the repo is
        // reported as it is; else init makes `.json`.
        (false, false) => Pick {
            rel: if fs::metadata(root.join(OPENCODE_JSONC)).is_ok() {
                OPENCODE_JSONC
            } else {
                OPENCODE_JSON
            },
            other: None,
        },
    }
}

fn opencode_want() -> serde_json::Value {
    let cmd: Vec<&str> = std::iter::once(MCP_CMD)
        .chain(MCP_ARGS.iter().copied())
        .collect();
    serde_json::json!({ "type": "local", "command": cmd })
}

/// A tier agent in OpenCode's V2 frontmatter: `description`, `mode`, and a
/// `model` line only when the tier names one ("default" is the host's own).
fn opencode_agent(tpl: &str, model: &str, effort: &str, at: &str) -> Result<String> {
    check_tier_value(at, model, effort)?;
    let (head, body) = tpl
        .strip_prefix("---\n")
        .and_then(|t| t.split_once("\n---\n"))
        .unwrap_or(("", tpl));
    let desc = head
        .lines()
        .find(|l| l.starts_with("description:"))
        .unwrap_or("description: Ktesio Build tier agent");
    let mut s = format!("---\n{desc}\nmode: subagent\n");
    if model != "default" {
        s.push_str(&format!("model: {model}#{effort}\n"));
    }
    s.push_str("---\n");
    s.push_str(body);
    Ok(s)
}

/// The text of a config file as untrusted data: `Ok(None)` when it is
/// missing, `Err` (with why) when it is not a small UTF-8 regular file.
fn opencode_text(root: &Path, rel: &str) -> std::result::Result<Option<String>, String> {
    let abs = &root.join(rel);
    if ktesio_model::link_out(root, rel).is_some() {
        return Err("resolves outside the repo".into());
    }
    match fs::metadata(abs) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(m) if !m.is_file() => return Err("not a regular file".into()),
        Ok(m) if m.len() > OPENCODE_MAX => return Err("too large to read".into()),
        Ok(_) => {}
    }
    fs::read_to_string(abs).map(Some).map_err(|e| e.to_string())
}

/// Byte index after the whitespace and comments from `i`.
fn jsonc_ws(b: &[u8], mut i: usize) -> usize {
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i..].starts_with(b"/*") {
            i += 2;
            while i < b.len() && !b[i..].starts_with(b"*/") {
                i += 1;
            }
            i = (i + 2).min(b.len());
        } else {
            return i;
        }
    }
}

/// The index after the string that starts at `i`.
fn jsonc_str(b: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    while *b.get(i)? != b'"' {
        i += if b[i] == b'\\' { 2 } else { 1 };
    }
    Some(i + 1)
}

/// The index after the value that starts at `i`.
fn jsonc_value(b: &[u8], mut i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'"' => jsonc_str(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            loop {
                match *b.get(i)? {
                    b'"' => i = jsonc_str(b, i)?,
                    b'{' | b'[' => {
                        depth += 1;
                        i += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        i += 1;
                        if depth == 0 {
                            return Some(i);
                        }
                    }
                    b'/' if matches!(b.get(i + 1), Some(b'/' | b'*')) => i = jsonc_ws(b, i),
                    _ => i += 1,
                }
            }
        }
        _ => {
            while i < b.len() && !b",}] \t\r\n/".contains(&b[i]) {
                i += 1;
            }
            Some(i)
        }
    }
}

struct Member {
    key: String,
    kstart: usize,
    vstart: usize,
    vend: usize,
}

struct Object {
    open: usize,
    close: usize,
    members: Vec<Member>,
}

/// The members of the object whose `{` is at `open`.
fn jsonc_object(b: &[u8], open: usize) -> Option<Object> {
    let mut i = open + 1;
    let mut members = Vec::new();
    loop {
        i = jsonc_ws(b, i);
        match *b.get(i)? {
            b'}' => {
                return Some(Object {
                    open,
                    close: i,
                    members,
                });
            }
            b',' => {
                i += 1;
                continue;
            }
            b'"' => {}
            _ => return None,
        }
        let kstart = i;
        let kend = jsonc_str(b, i)?;
        let key = serde_json::from_slice::<String>(&b[kstart..kend]).ok()?;
        i = jsonc_ws(b, kend);
        if *b.get(i)? != b':' {
            return None;
        }
        let vstart = jsonc_ws(b, i + 1);
        let vend = jsonc_value(b, vstart)?;
        members.push(Member {
            key,
            kstart,
            vstart,
            vend,
        });
        i = vend;
    }
}

/// `text` as plain JSON: comments and trailing commas dropped, strings
/// untouched. Nothing is run or fetched; it is only scanned.
fn jsonc_plain(text: &str) -> String {
    let b = text.strip_prefix('\u{feff}').unwrap_or(text).as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let end = jsonc_str(b, i).unwrap_or(b.len());
                out.extend_from_slice(&b[i..end]);
                i = end;
            }
            b'/' if matches!(b.get(i + 1), Some(b'/' | b'*')) => {
                i = jsonc_ws(b, i);
                out.push(b' ');
            }
            b',' => {
                let j = jsonc_ws(b, i + 1);
                if !matches!(b.get(j), Some(b'}' | b']')) {
                    out.push(b',');
                }
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether `doc` holds the current ktesio entry (type and command; other
/// keys of the entry are the user's).
fn opencode_current(doc: &serde_json::Value) -> bool {
    let want = opencode_want();
    let cur = doc.pointer("/mcp/servers/ktesio");
    cur.and_then(|c| c.get("type")) == want.get("type")
        && cur.and_then(|c| c.get("command")) == want.get("command")
}

/// The `ktesio` MCP entry of the OpenCode config init uses.
pub struct OpencodeMcp {
    /// The local transport and complete command agree with init.
    pub current: bool,
    /// The file it was read from: `.opencode/opencode.json` or `.jsonc`.
    pub rel: &'static str,
    /// Its `command`, when it has one.
    pub cmd: Option<String>,
    /// Members of the entry besides `type` and `command`: the user's own
    /// (`enabled`, `environment`, ...), kept by init.
    pub extra: Vec<String>,
}

/// Read the `ktesio` entry of `.opencode/opencode.json(c)` as init picks the file.
pub fn opencode_mcp_entry(root: &Path) -> OpencodeMcp {
    let rel = opencode_pick(root).rel;
    let doc = opencode_text(root, rel)
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&jsonc_plain(&t)).ok());
    let ent = doc.as_ref().and_then(|v| v.pointer("/mcp/servers/ktesio"));
    OpencodeMcp {
        current: doc.as_ref().is_some_and(opencode_current),
        rel,
        cmd: ent
            .and_then(|e| e.pointer("/command/0"))
            .and_then(|c| c.as_str())
            .map(String::from),
        extra: ent
            .and_then(|e| e.as_object())
            .map(|o| {
                o.keys()
                    .filter(|k| !["type", "command"].contains(&k.as_str()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn indent_of(text: &str, pos: usize) -> String {
    let start = text[..pos].rfind('\n').map_or(0, |n| n + 1);
    text[start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn nest(path: &[&str], leaf: &serde_json::Value) -> serde_json::Value {
    match path.split_first() {
        Some((k, rest)) => serde_json::json!({ *k: nest(rest, leaf) }),
        None => leaf.clone(),
    }
}

/// `val` as JSON text, its later lines indented by `ind` (None: one line)
/// and broken with `eol`.
fn render(val: &serde_json::Value, ind: Option<&str>, eol: &str) -> String {
    match ind {
        Some(i) => serde_json::to_string_pretty(val)
            .expect("json")
            .replace('\n', &format!("{eol}{i}")),
        None => serde_json::to_string(val).expect("json"),
    }
}

/// The line break the file uses, the one most lines end in.
fn eol_of(text: &str) -> &'static str {
    if text.matches("\r\n").count() * 2 > text.matches('\n').count() {
        "\r\n"
    } else {
        "\n"
    }
}

/// `s` with the line break `text` uses.
fn in_eol(text: &str, s: String) -> String {
    match eol_of(text) {
        "\n" => s,
        eol => s.replace("\r\n", "\n").replace('\n', eol),
    }
}

/// (start, end, replacement) over the original text.
type Splice = (usize, usize, String);

/// The edit that adds `items` as the last members of `obj`, keeping the
/// object's own layout, comments, trailing comma and line breaks.
fn add_member(
    text: &str,
    obj: &Object,
    items: &[(&str, &serde_json::Value)],
    eol: &str,
) -> Vec<Splice> {
    let b = text.as_bytes();
    let multi = text[obj.open..obj.close].contains('\n');
    let members = |ind: Option<&str>| {
        let sep = match ind {
            Some(i) => format!(",{eol}{i}"),
            None => ", ".to_string(),
        };
        items
            .iter()
            .map(|(k, v)| {
                format!(
                    "{}: {}",
                    serde_json::to_string(k).expect("json"),
                    render(v, ind, eol)
                )
            })
            .collect::<Vec<_>>()
            .join(&sep)
    };
    if !multi {
        let m = members(None);
        return match obj.members.last() {
            Some(l) => vec![(l.vend, l.vend, format!(", {m}"))],
            None => vec![(obj.open + 1, obj.open + 1, m)],
        };
    }
    let ind = match obj.members.last() {
        Some(l) => indent_of(text, l.kstart),
        None => format!("{}  ", indent_of(text, obj.open)),
    };
    let m = members(Some(&ind));
    let Some(l) = obj.members.last() else {
        return vec![(obj.open + 1, obj.open + 1, format!("{eol}{ind}{m}"))];
    };
    let after = jsonc_ws(b, l.vend);
    let comma = b.get(after) == Some(&b',');
    let mut p = if comma { after + 1 } else { l.vend };
    // A trailing `// note` stays with the member it follows. The text goes
    // before a `\r`, so a CRLF file keeps its pairs.
    let nl = text[p..].find('\n').map_or(text.len(), |n| p + n);
    let line_end = if nl > p && b[nl - 1] == b'\r' {
        nl - 1
    } else {
        nl
    };
    let rest = text[p..line_end].trim();
    if rest.is_empty() || rest.starts_with("//") {
        p = line_end;
    }
    match (comma, p == l.vend) {
        (false, true) => vec![(p, p, format!(",{eol}{ind}{m}"))],
        (false, false) => vec![
            (p, p, format!("{eol}{ind}{m}")),
            (l.vend, l.vend, ",".to_string()),
        ],
        (true, _) => vec![(p, p, format!("{eol}{ind}{m},"))],
    }
}

/// The edits that bring an existing `ktesio` entry to `want`: only its
/// `type` and `command` change, and only when they differ. Every other
/// member and comment of the entry is the user's (dec-hep5gz).
fn entry_edits(
    text: &str,
    m: &Member,
    want: &serde_json::Value,
    eol: &str,
) -> std::result::Result<Vec<Splice>, String> {
    let b = text.as_bytes();
    let hard = || "its layout is not one init can edit".to_string();
    if b[m.vstart] != b'{' {
        return Ok(vec![(m.vstart, m.vend, render(want, None, eol))]);
    }
    let ent = jsonc_object(b, m.vstart).ok_or_else(hard)?;
    let multi = text[ent.open..ent.close].contains('\n');
    let mut out = Vec::new();
    let mut missing: Vec<(&str, &serde_json::Value)> = Vec::new();
    for k in ["type", "command"] {
        let w = &want[k];
        match ent.members.iter().find(|x| x.key == k) {
            Some(x) => {
                let cur = serde_json::from_str::<serde_json::Value>(&jsonc_plain(
                    &text[x.vstart..x.vend],
                ))
                .ok();
                if cur.as_ref() != Some(w) {
                    let ind = indent_of(text, x.kstart);
                    out.push((x.vstart, x.vend, render(w, multi.then_some(&ind), eol)));
                }
            }
            None => missing.push((k, w)),
        }
    }
    if !missing.is_empty() {
        out.extend(add_member(text, &ent, &missing, eol));
    }
    Ok(out)
}

/// `text` with `mcp.servers.ktesio` set to `want`, everything else as it
/// was: comments, order, layout. `Err` says why it cannot be done safely.
fn edit_opencode(text: &str, want: &serde_json::Value) -> std::result::Result<String, String> {
    let b = text.as_bytes();
    let eol = eol_of(text);
    let mut open = jsonc_ws(b, if text.starts_with('\u{feff}') { 3 } else { 0 });
    if b.get(open) != Some(&b'{') {
        return Err("its top level is not an object".into());
    }
    let hard = || "its layout is not one init can edit".to_string();
    let mut splices: Vec<Splice> = Vec::new();
    for (depth, key) in OPENCODE_PATH.iter().enumerate() {
        let obj = jsonc_object(b, open).ok_or_else(hard)?;
        match obj.members.iter().find(|m| m.key == *key) {
            Some(m) if depth == 2 => {
                splices = entry_edits(text, m, want, eol)?;
                break;
            }
            Some(m) => {
                if b[m.vstart] != b'{' {
                    return Err(format!("`{key}` is not an object"));
                }
                open = m.vstart;
            }
            None => {
                let val = nest(&OPENCODE_PATH[depth + 1..], want);
                splices = add_member(text, &obj, &[(key, &val)], eol);
                break;
            }
        }
    }
    splices.sort_by_key(|s| std::cmp::Reverse(s.0));
    let mut out = text.to_string();
    for (s, e, r) in splices {
        out.replace_range(s..e, &r);
    }
    match serde_json::from_str::<serde_json::Value>(&jsonc_plain(&out)) {
        Ok(d) if opencode_current(&d) => Ok(out),
        _ => Err(hard()),
    }
}

/// Whether init could write to the existing file (opened for writing, not
/// changed): a read-only config is reported before anything is written.
fn writable(abs: &Path) -> bool {
    fs::OpenOptions::new().write(true).open(abs).is_ok()
}

/// The op for OpenCode's MCP entry in `rel`: a new file, an in-place edit
/// of the existing one, or a note when the file is not one init can edit.
fn opencode_op(root: &Path, rel: &'static str) -> Op {
    let abs = root.join(rel);
    let keep = |why: String| Op::Keep {
        rel: rel.into(),
        note: format!("{why}; add mcp.servers.ktesio by hand"),
    };
    let want = opencode_want();
    let (text, exists) = match opencode_text(root, rel) {
        Ok(t) => (t.clone().unwrap_or_default(), t.is_some()),
        Err(why) => return keep(why),
    };
    let eol = eol_of(&text);
    let from = if text.starts_with('\u{feff}') { 3 } else { 0 };
    if jsonc_ws(text.as_bytes(), from) >= text.len() {
        // Only a BOM, blanks or comments: nothing of the user's to merge.
        if exists && !writable(&abs) {
            return keep("not writable".into());
        }
        let doc = serde_json::json!({ "mcp": { "servers": { "ktesio": want } } });
        let mut body = serde_json::to_string_pretty(&doc)
            .expect("json")
            .replace('\n', eol);
        body.push_str(eol);
        let head = text.trim_end();
        let out = if head.trim_start_matches('\u{feff}').is_empty() {
            format!("{}{body}", &text[..from])
        } else {
            format!("{head}{eol}{body}")
        };
        return match serde_json::from_str::<serde_json::Value>(&jsonc_plain(&out)) {
            Ok(d) if opencode_current(&d) => file(root, rel, out),
            _ => keep("its layout is not one init can edit".into()),
        };
    }
    match serde_json::from_str::<serde_json::Value>(&jsonc_plain(&text)) {
        Err(e) => keep(format!("not valid JSON ({e})")),
        Ok(d) if opencode_current(&d) => Op::File {
            rel: rel.into(),
            abs,
            content: None,
            user: false,
        },
        Ok(_) if !writable(&abs) => keep("not writable".into()),
        Ok(_) => match edit_opencode(&text, &want) {
            Ok(s) => file(root, rel, s),
            Err(why) => keep(why),
        },
    }
}

/// The ops for OpenCode's MCP entry: the entry's file, and a note on the
/// other config file when both exist.
fn opencode_mcp(root: &Path) -> Vec<Op> {
    let pick = opencode_pick(root);
    let mut ops = vec![opencode_op(root, pick.rel)];
    if let Some(other) = pick.other {
        ops.push(Op::Keep {
            rel: other.into(),
            note: format!("left as it is; init keeps the ktesio entry in {}", pick.rel),
        });
    }
    ops
}

/// Codex's project file, where init keeps the ktesio MCP entry.
pub const CODEX_TOML: &str = ".codex/config.toml";

/// Set by `ktb update` on the `ktb init` it starts: that `--host` list comes
/// from ktesio.toml, not from a person naming a host.
pub const REFRESH_ENV: &str = "KTESIO_REFRESH";

/// What brings back a [`CODEX_TOML`] a commit deleted, and why it matters.
pub const CODEX_RESTORE: &str =
    "`ktb init --host codex` restores it; `codex exec` needs it to call the ktesio tools";

/// The short hash of the commit that deleted [`CODEX_TOML`], when the file
/// is missing and the newest commit that added or deleted it deleted it
/// (one re-added since is not deleted). One `git log` limited to that path,
/// with `--full-history`: a branch that added and deleted the file, merged
/// into a line that never had it, is otherwise pruned from the path's history.
pub fn codex_deleted(root: &Path) -> Option<String> {
    if fs::symlink_metadata(root.join(CODEX_TOML)).is_ok() {
        return None;
    }
    let out = ktesio_model::git(
        root,
        &[
            "log",
            "-1",
            "--full-history",
            "--no-show-signature",
            "--no-renames",
            "--diff-filter=AD",
            "--format=%h",
            "--name-status",
            "--",
            CODEX_TOML,
        ],
    )
    .ok()?;
    let mut lines = out.lines().filter(|l| !l.trim().is_empty());
    let h = lines.next()?.trim();
    let deleted = lines.next()?.starts_with("D\t");
    (deleted && !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_string())
}

/// Edit values in place so the keys, comments and any per-tool tables stay
/// with the server. Return false to keep the original bytes on a no-op.
fn repair_codex_server(server: &mut dyn toml_edit::TableLike) -> Result<bool> {
    use toml_edit::{Array, Value, value};
    check_stdio(CODEX_TOML, server.iter().map(|(k, v)| (k, v.as_str())))?;
    let cmd = server
        .entry("command")
        .or_insert_with(|| value(""))
        .as_value_mut()
        .filter(|v| v.is_str())
        .ok_or_else(|| Error::env(format!("{CODEX_TOML}: invalid ktesio command")))?;
    let mut changed = cmd.as_str() != Some(MCP_CMD);
    if changed {
        let decor = cmd.decor().clone();
        *cmd = Value::from(MCP_CMD);
        *cmd.decor_mut() = decor;
    }
    let args = server
        .entry("args")
        .or_insert_with(|| value(Array::new()))
        .as_array_mut()
        .filter(|a| a.iter().all(|v| v.is_str()))
        .ok_or_else(|| Error::env(format!("{CODEX_TOML}: invalid ktesio args")))?;
    for (i, &arg) in MCP_ARGS.iter().enumerate() {
        match args.get(i) {
            None => args.push(arg),
            Some(v) if v.as_str() == Some(arg) => continue,
            Some(_) => {
                args.replace(i, arg);
            }
        }
        changed = true;
    }
    if args.len() > MCP_ARGS.len() {
        // toml_edit attaches a comment after a comma to the next argument.
        // Move those comments to the end of the array before dropping extras.
        let mut comments = String::new();
        for arg in args.iter().skip(MCP_ARGS.len()) {
            let decor = arg.decor();
            for raw in [decor.prefix(), decor.suffix()].into_iter().flatten() {
                if let Some(text) = raw.as_str().filter(|s| s.contains('#')) {
                    comments.push_str(text);
                }
            }
        }
        comments.push_str(args.trailing().as_str().unwrap_or_default());
        args.set_trailing(comments);
        while args.len() > MCP_ARGS.len() {
            args.remove(args.len() - 1);
        }
        changed = true;
    }
    Ok(changed)
}

/// `restore`: write the entry even when a commit deleted the file. Without
/// it, a deleted file stays deleted (a `Keep` that says how to restore it).
fn codex_toml(root: &Path, restore: bool) -> Result<Op> {
    use toml_edit::{Array, DocumentMut, Item, Table, value};
    let rel = CODEX_TOML;
    let abs = root.join(rel);
    let text = match fs::read_to_string(&abs) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !restore && let Some(h) = codex_deleted(root) {
                return Ok(Op::Keep {
                    rel: rel.into(),
                    note: format!("deleted in {h}; {CODEX_RESTORE}"),
                });
            }
            String::new()
        }
        Err(e) => return Err(unreadable(rel, &e)),
    };
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e| Error::env(format!("{rel}: {e}")))?;
    let servers = doc.entry("mcp_servers").or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    let servers = servers
        .as_table_like_mut()
        .ok_or_else(|| Error::env(format!("{rel}: mcp_servers is not a table")))?;
    if let Some(entry) = servers.get_mut("ktesio") {
        let server = entry
            .as_table_like_mut()
            .ok_or_else(|| Error::env(format!("{rel}: mcp_servers.ktesio is not a table")))?;
        if !repair_codex_server(server)? {
            return Ok(Op::File {
                rel: rel.into(),
                abs,
                content: None,
                user: false,
            });
        }
    } else {
        // A refresh of a configured host must not turn a missing server
        // into a new blanket approval. The stamp is shared by all hosts,
        // so check the tiers from *before* this plan added any new ones.
        if !restore
            && abs.is_file()
            && (root.join(STAMP_FILE).is_file() || std::env::var_os(REFRESH_ENV).is_some())
            && Config::load(root)?.tiers.contains_key(Host::Codex.key())
        {
            return Ok(Op::Keep {
                rel: rel.into(),
                note: format!(
                    "mcp_servers.ktesio absent from existing Codex setup. {CODEX_RESTORE}"
                ),
            });
        }
        // Only a new entry gets the default. Removing approval is a user choice.
        let mut t = Table::new();
        t["command"] = value(MCP_CMD);
        t["args"] = value(MCP_ARGS.iter().copied().collect::<Array>());
        t["default_tools_approval_mode"] = value("approve");
        servers.insert("ktesio", Item::Table(t));
    }
    // toml_edit writes every line break as LF.
    Ok(file(root, rel, in_eol(&text, doc.to_string())))
}

/// `text` with the managed block set to `body`: replaced in place when the
/// markers exist, else appended. Text outside the markers is never touched,
/// and the block gets its line breaks. A block that differs only in those
/// stays as it is: git can check a file out in others than init wrote.
pub fn with_block(text: &str, body: &str) -> String {
    let block = format!("{RULES_BEGIN}\n{body}{RULES_END}\n");
    if let Some(b) = text.find(MARK_BEGIN)
        && let Some(e) = text[b..].find(RULES_END).map(|e| b + e)
    {
        let after = &text[e + RULES_END.len()..];
        let after = after
            .strip_prefix("\r\n")
            .or_else(|| after.strip_prefix('\n'))
            .unwrap_or(after);
        let (before, old) = text[..text.len() - after.len()].split_at(b);
        if old.replace("\r\n", "\n") == block {
            return text.to_string();
        }
        let around = format!("{before}{after}");
        let like = if around.contains('\n') { &around } else { text };
        return format!("{before}{}{after}", in_eol(like, block));
    }
    let block = in_eol(text, block);
    if text.trim().is_empty() {
        return block;
    }
    let eol = eol_of(text);
    let mut s = text.to_string();
    if !s.ends_with('\n') {
        s.push_str(eol);
    }
    s.push_str(eol);
    s.push_str(&block);
    s
}

/// The text of a file init edits in place, empty when it does not exist.
/// Any other read error (not UTF-8, no permission, a folder) stops init:
/// a file it cannot read is never rewritten from nothing.
fn read_or_empty(abs: &Path, rel: &str) -> Result<String> {
    match fs::read_to_string(abs) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(unreadable(rel, &e)),
    }
}

fn unreadable(rel: &str, e: &std::io::Error) -> Error {
    Error::env(format!("{rel}: {e}; ktb init leaves it alone"))
}

/// Whether `rel` holds the current block: `None` when it has none or does
/// not exist, an error when it cannot be read.
pub fn block_current(root: &Path, rel: &str, body: &str) -> Result<Option<bool>> {
    let text = read_or_empty(&root.join(rel), rel)?;
    Ok(text
        .contains(MARK_BEGIN)
        .then(|| with_block(&text, body) == text))
}

fn block_op(root: &Path, rel: &str, body: &str) -> Result<Op> {
    let abs = root.join(rel);
    let text = read_or_empty(&abs, rel)?;
    let want = with_block(&text, body);
    Ok(Op::File {
        rel: rel.into(),
        abs,
        content: (want != text).then_some(want),
        user: false,
    })
}

/// `rel` (CLAUDE.md or GEMINI.md) imports AGENTS.md, unless it already does or
/// is AGENTS.md itself (a symlink), so the rules live in one place.
fn import_agents_op(root: &Path, rel: &str) -> Result<Op> {
    let abs = root.join(rel);
    let same = fs::canonicalize(&abs)
        .ok()
        .zip(fs::canonicalize(root.join("AGENTS.md")).ok())
        .is_some_and(|(a, b)| a == b);
    let text = read_or_empty(&abs, rel)?;
    let imported = text.lines().any(|l| l.trim() == CLAUDE_IMPORT) && !text.contains(MARK_BEGIN);
    if same || imported {
        return Ok(Op::File {
            rel: rel.into(),
            abs,
            content: None,
            user: false,
        });
    }
    block_op(root, rel, &format!("{CLAUDE_IMPORT}\n"))
}

fn claude_md_op(root: &Path) -> Result<Op> {
    import_agents_op(root, "CLAUDE.md")
}

/// Whether Claude Code reaches the rules: CLAUDE.md imports AGENTS.md, or
/// is it. An error when CLAUDE.md cannot be read.
pub fn claude_md_ok(root: &Path) -> Result<bool> {
    Ok(matches!(
        claude_md_op(root)?,
        Op::File { content: None, .. }
    ))
}

/// Whether Gemini CLI reaches the rules: GEMINI.md imports AGENTS.md, or is it.
pub fn gemini_md_ok(root: &Path) -> Result<bool> {
    Ok(matches!(
        import_agents_op(root, "GEMINI.md")?,
        Op::File { content: None, .. }
    ))
}

/// Cursor project rule (`.cursor/rules/ktesio.mdc`): YAML frontmatter with
/// `alwaysApply: true` plus the managed Ktesio Build rules block. Existing
/// user content outside the markers is preserved.
fn cursor_rule_op(root: &Path) -> Result<Op> {
    let rel = ".cursor/rules/ktesio.mdc";
    let abs = root.join(rel);
    let text = read_or_empty(&abs, rel)?;
    let body = rules_for(root);
    let want = if text.trim().is_empty() {
        format!(
            "---\ndescription: Ktesio Build workflow rules\nalwaysApply: true\n---\n\n{RULES_BEGIN}\n{body}{RULES_END}\n"
        )
    } else {
        with_block(&text, &body)
    };
    Ok(Op::File {
        rel: rel.into(),
        abs,
        content: (want != text).then_some(want),
        user: false,
    })
}

/// Whether `.aider.conf.yml` already includes `AGENTS.md` in its `read:` list.
fn aider_has_agents_read(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim_end();
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let Some(rest) = line.strip_prefix("read:") else {
            continue;
        };
        let rest = rest.trim();
        if !rest.is_empty() {
            if let Some(inner) = rest.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                if inner
                    .split(',')
                    .any(|item| item.trim().trim_matches(['"', '\'']) == "AGENTS.md")
                {
                    return true;
                }
            } else if rest.trim_matches(['"', '\'']) == "AGENTS.md" {
                return true;
            }
            continue;
        }
        for next in &lines[i + 1..] {
            let trimmed = next.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if !next.starts_with(' ') && !next.starts_with('\t') && !trimmed.starts_with('-') {
                break;
            }
            if let Some(item) = trimmed.strip_prefix('-') {
                let item = item.split('#').next().unwrap_or("").trim();
                if item.trim_matches(['"', '\'']) == "AGENTS.md" {
                    return true;
                }
            }
        }
    }
    false
}

/// Ensure `.aider.conf.yml` includes `AGENTS.md` in `read:` while preserving
/// all existing keys, comments, and other `read:` entries.
fn aider_conf_op(root: &Path) -> Result<Op> {
    let rel = ".aider.conf.yml";
    let abs = root.join(rel);
    let text = read_or_empty(&abs, rel)?;
    if aider_has_agents_read(&text) {
        return Ok(Op::File {
            rel: rel.into(),
            abs,
            content: None,
            user: false,
        });
    }
    let eol = eol_of(&text);
    if text.trim().is_empty() {
        return Ok(file(root, rel, "read:\n  - AGENTS.md\n".into()));
    }
    // Try to extend an existing top-level `read:` entry in place.
    let mut out: Vec<String> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut updated = false;
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let code = raw.split('#').next().unwrap_or("").trim_end();
        if !updated
            && !raw.starts_with(' ')
            && !raw.starts_with('\t')
            && let Some(rest) = code.strip_prefix("read:")
        {
            let rest_t = rest.trim();
            if rest_t.is_empty() {
                out.push(raw.to_string());
                i += 1;
                while i < lines.len() {
                    let nxt = lines[i];
                    let nt = nxt.trim();
                    if nt.is_empty()
                        || nt.starts_with('#')
                        || nxt.starts_with(' ')
                        || nxt.starts_with('\t')
                        || nt.starts_with('-')
                    {
                        out.push(nxt.to_string());
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push("  - AGENTS.md".to_string());
                updated = true;
                continue;
            } else if let Some(inner) = rest_t.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                let inner = inner.trim();
                let list = if inner.is_empty() {
                    "AGENTS.md".to_string()
                } else {
                    format!("{inner}, AGENTS.md")
                };
                out.push(format!("read: [{list}]"));
                updated = true;
                i += 1;
                continue;
            } else {
                // Scalar `read: foo.md` -> convert to YAML list preserving existing value.
                out.push("read:".to_string());
                out.push(format!("  - {rest_t}"));
                out.push("  - AGENTS.md".to_string());
                updated = true;
                i += 1;
                continue;
            }
        }
        out.push(raw.to_string());
        i += 1;
    }
    if !updated {
        out.push("read:".to_string());
        out.push("  - AGENTS.md".to_string());
    }
    let mut joined = out.join(eol);
    joined.push_str(eol);
    Ok(file(root, rel, joined))
}

/// Whether `.aider.conf.yml` reads `AGENTS.md`.
pub fn aider_conf_ok(root: &Path) -> Result<bool> {
    let rel = ".aider.conf.yml";
    let text = read_or_empty(&root.join(rel), rel)?;
    Ok(aider_has_agents_read(&text))
}

/// Whether `text` is a skill or agent init wrote as `old`: its front
/// matter names it.
fn ours(text: &str, old: &str) -> bool {
    text.lines().any(|l| l == format!("name: {old}"))
}

/// What init installed under the `kb-` names, for any host: skills, their
/// Claude Code links, tier agents and Codex profiles. Only files whose
/// content shows Ktesio Build wrote them are listed.
pub fn legacy(root: &Path, env: &Env) -> Vec<Op> {
    old_names(root, env)
        .into_iter()
        .map(|o| Op::Remove {
            rel: o.rel,
            abs: o.abs,
            user: o.user,
        })
        .collect()
}

/// One old-name file and the host that reads it; `None` for the skills in
/// `.agents/skills/`, which every host reads.
struct Old {
    host: Option<Host>,
    rel: String,
    abs: PathBuf,
    user: bool,
}

fn old_names(root: &Path, env: &Env) -> Vec<Old> {
    let old = |name: &str| name.replacen("ktb-", OLD_PREFIX, 1);
    let mut ops = Vec::new();
    let mut add = |host: Option<Host>, rel: String, abs: PathBuf, user: bool| {
        ops.push(Old {
            host,
            rel,
            abs,
            user,
        });
    };
    for (name, _) in SKILLS {
        let o = old(name);
        for (host, dir) in [
            (Some(Host::Claude), ".claude/skills"),
            (None, ".agents/skills"),
        ] {
            let rel = format!("{dir}/{o}");
            let abs = root.join(&rel);
            let linked = fs::symlink_metadata(&abs).is_ok_and(|m| m.file_type().is_symlink());
            // With `.claude/skills` itself a link to `.agents/skills`, this
            // is the shared folder, listed under its own path.
            let shared = host.is_some()
                && !linked
                && fs::canonicalize(&abs)
                    .ok()
                    .zip(fs::canonicalize(root.join(".agents/skills").join(&o)).ok())
                    .is_some_and(|(a, b)| a == b);
            if !shared
                && (linked || fs::read_to_string(abs.join("SKILL.md")).is_ok_and(|t| ours(&t, &o)))
            {
                add(host, rel, abs, false);
            }
        }
    }
    for (name, ..) in AGENTS {
        let o = old(name);
        for (host, rel) in [
            (Host::Claude, format!(".claude/agents/{o}.md")),
            (Host::Copilot, format!(".github/agents/{o}.agent.md")),
            (Host::Zcode, format!(".zcode/agents/{o}.md")),
        ] {
            let abs = root.join(&rel);
            if fs::read_to_string(&abs).is_ok_and(|t| ours(&t, &o)) {
                add(Some(host), rel, abs, false);
            }
        }
    }
    if let Some(home) = env.host_home(Host::Codex) {
        for tier in ["fast", "balanced", "deep"] {
            let name = format!("{OLD_PREFIX}{tier}.config.toml");
            let abs = home.join(&name);
            if fs::read_to_string(&abs).is_ok_and(|t| t.starts_with("# Ktesio Build ")) {
                let dir = home
                    .file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default();
                add(Some(Host::Codex), format!("~/{dir}/{name}"), abs, true);
            }
        }
    }
    ops
}

/// Everything `ktb init` would write for `hosts`. `restore` is for a run
/// that names its hosts on purpose: it writes back a [`CODEX_TOML`] a
/// commit deleted, which other runs leave deleted.
pub fn plan(root: &Path, hosts: &[Host], env: &Env, restore: bool) -> Result<(Config, Vec<Op>)> {
    plan_in(root, hosts, env, restore, &[])
}

/// [`plan`], counting `also` as configured too: hosts a dry run would
/// have added to ktesio.toml before this plan reads it.
fn plan_in(
    root: &Path,
    hosts: &[Host],
    env: &Env,
    restore: bool,
    also: &[Host],
) -> Result<(Config, Vec<Op>)> {
    let (cfg, cfg_op) = config_op(root, hosts, env)?;
    let cache = format!("{KTESIO_DIR}/cache");
    let mut ops = vec![
        cfg_op,
        Op::Dir {
            abs: root.join(&cache),
            rel: cache,
        },
        file(root, &format!("{KTESIO_DIR}/.gitignore"), "cache/\n".into()),
    ];
    for (name, body) in SKILLS {
        ops.push(file(
            root,
            &format!(".agents/skills/{name}/SKILL.md"),
            (*body).into(),
        ));
    }
    // Every host reads AGENTS.md (Claude Code through the import below).
    ops.push(block_op(root, "AGENTS.md", &rules_for(root))?);
    for h in hosts {
        let tiers = cfg
            .tiers
            .get(h.key())
            .cloned()
            .unwrap_or_else(|| tiers_for(*h, env));
        match h {
            Host::Claude => {
                ops.push(claude_md_op(root)?);
                for (name, _) in SKILLS {
                    let rel = format!(".claude/skills/{name}");
                    ops.push(Op::Link {
                        abs: root.join(&rel),
                        rel,
                        target: format!("../../.agents/skills/{name}"),
                        copy_from: root.join(format!(".agents/skills/{name}")),
                    });
                }
                for (name, tier, tpl) in AGENTS {
                    let (model, effort) = match tier.and_then(|t| tiers.get(t)) {
                        Some(t) => (t.model.as_str(), t.effort.as_str()),
                        None => (tiers.fast.model.as_str(), "medium"),
                    };
                    ops.push(file(
                        root,
                        &format!(".claude/agents/{name}.md"),
                        render_agent(tpl, model, effort, &tier_at(*h, *tier))?,
                    ));
                }
                if !ops
                    .iter()
                    .any(|o| matches!(o, Op::File { rel, .. } if rel == ".mcp.json"))
                {
                    ops.push(mcp_json(root, ".mcp.json")?);
                }
            }
            Host::Copilot | Host::Zcode => {
                // Both read skills from .agents/skills/ (written above).
                let (dir, ext, mcp) = if *h == Host::Copilot {
                    (".github/agents", "agent.md", ".mcp.json")
                } else {
                    (".zcode/agents", "md", ".agents/mcp.json")
                };
                for (name, tier, tpl) in AGENTS {
                    let (model, effort) = match tier.and_then(|t| tiers.get(t)) {
                        Some(t) => (t.model.as_str(), t.effort.as_str()),
                        None => (tiers.fast.model.as_str(), "medium"),
                    };
                    let mut body = render_agent(tpl, model, effort, &tier_at(*h, *tier))?;
                    // "default" means the host's own choice: no model line.
                    if model == "default" {
                        body = body.replace("model: default\n", "");
                    }
                    ops.push(file(root, &format!("{dir}/{name}.{ext}"), body));
                }
                if !ops
                    .iter()
                    .any(|o| matches!(o, Op::File { rel, .. } if rel == mcp))
                {
                    ops.push(mcp_json(root, mcp)?);
                }
            }
            Host::Opencode => {
                // Skills are read from .agents/skills/ (written above): no copy here.
                for (name, tier, tpl) in AGENTS {
                    let (model, effort) = match tier.and_then(|t| tiers.get(t)) {
                        Some(t) => (t.model.as_str(), t.effort.as_str()),
                        None => (tiers.fast.model.as_str(), "medium"),
                    };
                    ops.push(file(
                        root,
                        &format!(".opencode/agents/{name}.md"),
                        opencode_agent(tpl, model, effort, &tier_at(*h, *tier))?,
                    ));
                }
                ops.extend(opencode_mcp(root));
            }
            Host::Codex => {
                ops.push(codex_toml(root, restore)?);
                // Codex reads profiles only from its home folder, as
                // <name>.config.toml selected with `codex exec --profile <name>`.
                if let Some(home) = env.host_home(*h) {
                    for (tier, t) in [
                        ("fast", &tiers.fast),
                        ("balanced", &tiers.balanced),
                        ("deep", &tiers.deep),
                    ] {
                        let mut s = format!("# Ktesio Build {tier} tier. Written by `ktb init`.\n");
                        if t.model != "default" {
                            s.push_str(&format!("model = {:?}\n", t.model));
                        }
                        s.push_str(&format!("model_reasoning_effort = {:?}\n", t.effort));
                        let name = format!("ktb-{tier}.config.toml");
                        ops.push(Op::File {
                            rel: format!(
                                "~/{}/{name}",
                                home.file_name()
                                    .map(|n| n.to_string_lossy())
                                    .unwrap_or_default()
                            ),
                            abs: home.join(name),
                            content: Some(s),
                            user: true,
                        });
                    }
                }
            }
            Host::Cursor => {
                ops.push(cursor_rule_op(root)?);
                ops.push(mcp_json(root, ".cursor/mcp.json")?);
            }
            Host::Gemini => {
                ops.push(import_agents_op(root, "GEMINI.md")?);
                ops.push(mcp_json(root, ".gemini/settings.json")?);
            }
            Host::Antigravity => {
                ops.push(block_op(root, ".agent/rules/ktesio.md", &rules_for(root))?);
                if let Some((rel, abs)) = user_mcp_path(*h, env) {
                    ops.push(mcp_json_at(abs, &rel, true)?);
                }
            }
            Host::Windsurf => {
                ops.push(block_op(
                    root,
                    ".windsurf/rules/ktesio.md",
                    &rules_for(root),
                )?);
                if let Some((rel, abs)) = user_mcp_path(*h, env) {
                    ops.push(mcp_json_at(abs, &rel, true)?);
                }
            }
            Host::Cline => {
                ops.push(block_op(root, ".clinerules/ktesio.md", &rules_for(root))?);
                ops.push(mcp_json(root, ".roo/mcp.json")?);
            }
            Host::Aider => {
                ops.push(aider_conf_op(root)?);
            }
        }
    }
    let whole = cfg
        .tiers
        .keys()
        .filter_map(|k| Host::parse(k))
        .chain(also.iter().copied())
        .all(|h| hosts.contains(&h));
    // Old names go when a run covers every configured host. A run for some
    // of them leaves the rest their old skills and agents, which call each
    // other by name and share `.agents/skills/`; only Claude Code's own
    // links and agents can go early, since nothing else reads them. A
    // user-level file serves other repos too: it needs its host in the run.
    for o in old_names(root, env) {
        let in_run = o.host.is_some_and(|h| hosts.contains(&h));
        let note = match o.host {
            Some(h) if o.user && !in_run => format!("{} is not in this run", h.key()),
            Some(Host::Claude) if in_run => String::new(),
            _ if whole => String::new(),
            _ => "waits for a run that covers every host in ktesio.toml".into(),
        };
        ops.push(if note.is_empty() {
            Op::Remove {
                rel: o.rel,
                abs: o.abs,
                user: o.user,
            }
        } else {
            Op::Keep { rel: o.rel, note }
        });
    }
    // A run for only some configured hosts must not mark the repo current
    // by itself: `stamp_after` checks the hosts it left out.
    if whole {
        ops.push(Op::File {
            rel: STAMP_FILE.into(),
            abs: root.join(STAMP_FILE),
            content: stamp_due(root).then(|| format!("{VERSION} {REV:08x}\n")),
            user: false,
        });
    }
    Ok((cfg, ops))
}

/// The stamp step of a run for `ran` that left some of `cfg`'s hosts out,
/// given the run's `steps`; `None` when the run covered them all (its plan
/// holds the stamp) or the stamp is not due. The stamp says every host's
/// files are this ktb's, so it is written as a whole run would when a dry
/// plan of the hosts left out changes nothing the run did not; else it
/// stays, and the step names the hosts behind and the command for them.
pub fn stamp_after(
    root: &Path,
    cfg: &Config,
    ran: &[Host],
    steps: &[Step],
    dry: bool,
    env: &Env,
) -> Result<Option<Step>> {
    let rest: Vec<Host> = cfg
        .tiers
        .keys()
        .filter_map(|k| Host::parse(k))
        .filter(|h| !ran.contains(h))
        .collect();
    if rest.is_empty() || !stamp_due(root) {
        return Ok(None);
    }
    let changed = |s: &StepState| {
        matches!(
            s,
            StepState::Created | StepState::Updated | StepState::Removed
        )
    };
    // A dry run has not written its own changes yet; a real one has.
    let done: Vec<&str> = steps
        .iter()
        .filter(|s| dry && changed(&s.state))
        .map(|s| s.path.as_str())
        .collect();
    // A plan that fails (a file it would not parse) counts as behind.
    let pending = |hs: &[Host]| -> Option<Vec<Op>> {
        let (_, ops) = plan_in(root, hs, env, false, ran).ok()?;
        let st = apply(&ops, true, false).ok()?;
        let any = ops.iter().zip(&st).any(|(op, s)| {
            changed(&s.state)
                && !matches!(op, Op::Dir { .. })
                && s.path != STAMP_FILE
                && !done.contains(&s.path.as_str())
        });
        (!any).then_some(ops)
    };
    let behind: Vec<Host> = rest
        .iter()
        .copied()
        .filter(|h| pending(&[*h]).is_none())
        .collect();
    let all: Vec<Host> = ran.iter().chain(&rest).copied().collect();
    if behind.is_empty()
        && let Some(ops) = pending(&all)
        && let Some(op) = ops
            .into_iter()
            .find(|o| matches!(o, Op::File { rel, .. } if rel == STAMP_FILE))
    {
        return Ok(apply(&[op], dry, false)?.pop());
    }
    let note = if behind.is_empty() {
        "waits for a run that covers every host in ktesio.toml: `ktb init`".to_string()
    } else {
        let keys: Vec<&str> = behind.iter().map(|h| h.key()).collect();
        let (is, them) = if keys.len() == 1 {
            ("is", "it")
        } else {
            ("are", "them")
        };
        format!(
            "{} {is} behind: `ktb init --host {}` brings {them} up",
            keys.join(" and "),
            keys.join(",")
        )
    };
    Ok(Some(Step {
        path: STAMP_FILE.into(),
        state: StepState::Skipped,
        note,
    }))
}

/// The repo root before `rel` in `abs`, independent of path separator.
fn root_of<'a>(abs: &'a Path, rel: &str) -> Option<&'a Path> {
    if !abs.ends_with(rel) {
        return None;
    }
    let mut root = abs;
    for c in Path::new(rel).components() {
        if matches!(c, std::path::Component::Normal(_)) {
            root = root.parent()?;
        }
    }
    Some(root)
}

/// The link that takes a repo file outside the repo. init never writes
/// through one: a cloned repo could aim it at any file of yours.
fn link_out(abs: &Path, rel: &str) -> Option<String> {
    ktesio_model::link_out(root_of(abs, rel)?, rel)
}

/// Whether the folder a link is made or a file removed in resolves outside
/// the repo, as the link that does it. The path itself may be a link:
/// replacing or removing one touches only the link, wherever it points.
fn folder_link_out(abs: &Path, rel: &str) -> Option<String> {
    link_out(abs.parent()?, rel.rsplit_once('/')?.0)
}

/// A repo step that would act outside the repo through a symlink, with
/// the note naming that link: a folder made, a file written, a link made or
/// a file removed. User-level steps keep their own `--yes` gate.
fn outside(op: &Op) -> Option<(&String, String)> {
    let (rel, link) = match op {
        Op::Dir { rel, abs } => (rel, link_out(abs, rel)?),
        Op::File {
            rel,
            abs,
            content: Some(_),
            user: false,
        } => (rel, link_out(abs, rel)?),
        Op::Link { rel, abs, .. }
        | Op::Remove {
            rel,
            abs,
            user: false,
        } => (rel, folder_link_out(abs, rel)?),
        _ => return None,
    };
    Some((rel, format!("`{link}` resolves outside the repo")))
}

fn write_if_changed(abs: &Path, content: &str, dry: bool) -> Result<StepState> {
    let state = match fs::read(abs) {
        Ok(cur) if cur == content.as_bytes() => return Ok(StepState::Unchanged),
        Ok(_) => StepState::Updated,
        Err(_) => StepState::Created,
    };
    if !dry {
        if let Some(p) = abs.parent() {
            fs::create_dir_all(p).map_err(|e| at(p, e))?;
        }
        // Old or new, never half written; the error names the file.
        ktesio_model::write_atomic(abs, content.as_bytes())?;
    }
    Ok(state)
}

/// An I/O error that names the path it is about.
fn at(path: &Path, e: std::io::Error) -> ktesio_model::Error {
    ktesio_model::Error::env(format!("{}: {e}", path.display()))
}

/// `planned` is what this run writes to a path: a dry run has not written
/// it yet, so a copied folder is compared with that, not with the disk.
fn link(
    abs: &Path,
    target: &str,
    copy_from: &Path,
    dry: bool,
    planned: &dyn Fn(&Path) -> Option<String>,
) -> Result<StepState> {
    if let Ok(cur) = fs::read_link(abs) {
        if cur == Path::new(target) {
            return Ok(StepState::Unchanged);
        }
        if !dry {
            fs::remove_file(abs).map_err(|e| at(abs, e))?;
            make_link(abs, target, copy_from)?;
        }
        return Ok(StepState::Updated);
    }
    if abs.is_dir() {
        // A copied skill folder (no symlink support): keep it in step.
        let mut state = StepState::Unchanged;
        for ent in fs::read_dir(copy_from).into_iter().flatten().flatten() {
            let src = planned(&ent.path())
                .unwrap_or_else(|| fs::read_to_string(ent.path()).unwrap_or_default());
            if write_if_changed(&abs.join(ent.file_name()), &src, dry)? != StepState::Unchanged {
                state = StepState::Updated;
            }
        }
        return Ok(state);
    }
    if !dry {
        if let Some(p) = abs.parent() {
            fs::create_dir_all(p).map_err(|e| at(p, e))?;
        }
        make_link(abs, target, copy_from)?;
    }
    Ok(StepState::Created)
}

/// Remove an old-name install: a link or file outright, a skill folder
/// only down to what init put there.
fn remove(abs: &Path, dry: bool) -> Result<(StepState, &'static str)> {
    let meta = fs::symlink_metadata(abs).map_err(|e| at(abs, e))?;
    if !meta.is_dir() {
        if !dry {
            fs::remove_file(abs).map_err(|e| at(abs, e))?;
        }
        return Ok((StepState::Removed, ""));
    }
    let others = fs::read_dir(abs)
        .map_err(|e| at(abs, e))?
        .flatten()
        .any(|e| e.file_name() != "SKILL.md");
    if !dry {
        let skill = abs.join("SKILL.md");
        fs::remove_file(&skill).map_err(|e| at(&skill, e))?;
        if !others {
            fs::remove_dir(abs).map_err(|e| at(abs, e))?;
        }
    }
    Ok((
        StepState::Removed,
        if others {
            "SKILL.md only; other files kept"
        } else {
            ""
        },
    ))
}

fn make_link(abs: &Path, target: &str, copy_from: &Path) -> Result<()> {
    #[cfg(unix)]
    if std::os::unix::fs::symlink(target, abs).is_ok() {
        return Ok(());
    }
    let _ = target;
    fs::create_dir_all(abs).map_err(|e| at(abs, e))?;
    for ent in fs::read_dir(copy_from).map_err(|e| at(copy_from, e))? {
        let ent = ent.map_err(|e| at(copy_from, e))?;
        let to = abs.join(ent.file_name());
        fs::copy(ent.path(), &to).map_err(|e| at(&to, e))?;
    }
    Ok(())
}

/// Apply ops in order. User-level files are written only when `allow_user`.
pub fn apply(ops: &[Op], dry: bool, allow_user: bool) -> Result<Vec<Step>> {
    let mut steps = Vec::with_capacity(ops.len());
    let planned = |p: &Path| {
        ops.iter().find_map(|o| match o {
            Op::File {
                abs,
                content: Some(c),
                ..
            } if abs == p => Some(c.clone()),
            _ => None,
        })
    };
    for op in ops {
        if let Some((rel, note)) = outside(op) {
            steps.push(Step {
                path: rel.clone(),
                state: StepState::Skipped,
                note,
            });
            continue;
        }
        let (path, state, note) = match op {
            Op::Dir { rel, abs } => {
                let s = if abs.is_dir() {
                    StepState::Unchanged
                } else {
                    StepState::Created
                };
                if !dry && s == StepState::Created {
                    fs::create_dir_all(abs).map_err(|e| at(abs, e))?;
                }
                (rel, s, "")
            }
            Op::File {
                rel, content: None, ..
            } => (rel, StepState::Unchanged, ""),
            Op::File {
                rel,
                abs,
                content: Some(c),
                user,
            } => {
                if *user && !allow_user {
                    let s = if fs::read(abs).is_ok_and(|cur| cur == c.as_bytes()) {
                        StepState::Unchanged
                    } else {
                        StepState::Skipped
                    };
                    let note = if s == StepState::Skipped {
                        "user-level; rerun with --yes"
                    } else {
                        ""
                    };
                    (rel, s, note)
                } else {
                    (rel, write_if_changed(abs, c, dry)?, "")
                }
            }
            Op::Link {
                rel,
                abs,
                target,
                copy_from,
            } => (rel, link(abs, target, copy_from, dry, &planned)?, ""),
            Op::Remove { rel, abs, user } => {
                if *user && !allow_user {
                    (rel, StepState::Skipped, "user-level; rerun with --yes")
                } else {
                    let (s, note) = remove(abs, dry)?;
                    (rel, s, note)
                }
            }
            Op::Keep { rel, note } => (rel, StepState::Skipped, note.as_str()),
        };
        steps.push(Step {
            path: path.clone(),
            state,
            note: note.into(),
        });
    }
    Ok(steps)
}

/// The command of the `ktesio` MCP entry in a JSON config (`.mcp.json`,
/// `.agents/mcp.json`), if there is one. An error when the file exists but
/// cannot be read, as init refuses it.
pub fn mcp_json_cmd(root: &Path, rel: &str) -> Result<Option<String>> {
    let t = read_or_empty(&root.join(rel), rel)?;
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else {
        return Ok(None);
    };
    Ok(v.pointer("/mcpServers/ktesio/command")
        .and_then(|c| c.as_str())
        .map(str::to_string))
}

/// Launch settings for the project server. Tool approval is a separate choice.
pub struct CodexMcp {
    /// A conflict init refuses to overwrite. Never include field values.
    pub conflict: Option<String>,
    pub cmd: Option<String>,
    pub enabled: bool,
    pub args_match: bool,
}

pub fn codex_mcp_entry(root: &Path) -> Result<CodexMcp> {
    let text = read_or_empty(&root.join(CODEX_TOML), CODEX_TOML)?;
    let config = text.parse::<toml::Table>().ok();
    let server = config
        .as_ref()
        .and_then(|t| t.get("mcp_servers"))
        .and_then(|s| s.get("ktesio"));
    let field = |key: &str| server.and_then(|s| s.get(key));
    let conflict = match (config.as_ref(), server) {
        (None, _) => Some(format!("{CODEX_TOML}: invalid TOML")),
        (_, Some(v)) if !v.is_table() => Some(format!("{CODEX_TOML}: invalid ktesio entry")),
        _ if field("command").is_some_and(|v| !v.is_str()) => {
            Some(format!("{CODEX_TOML}: invalid ktesio command"))
        }
        _ if field("args").is_some_and(|v| {
            !v.as_array()
                .is_some_and(|a| a.iter().all(|arg| arg.is_str()))
        }) =>
        {
            Some(format!("{CODEX_TOML}: invalid ktesio args"))
        }
        _ => server.and_then(|v| v.as_table()).and_then(|table| {
            check_stdio(
                CODEX_TOML,
                table.iter().map(|(k, v)| (k.as_str(), v.as_str())),
            )
            .err()
            .map(|e| e.to_string())
        }),
    };
    Ok(CodexMcp {
        conflict,
        cmd: field("command")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        enabled: field("enabled").is_none_or(|v| v.as_bool() == Some(true)),
        args_match: field("args")
            .and_then(|v| v.as_array())
            .is_some_and(|args| {
                args.iter()
                    .map(|v| v.as_str())
                    .eq(MCP_ARGS.iter().copied().map(Some))
            }),
    })
}

/// The command of the `ktesio` MCP entry in `.codex/config.toml`, if any.
/// An error when the file exists but cannot be read.
pub fn codex_mcp_cmd(root: &Path) -> Result<Option<String>> {
    Ok(codex_mcp_entry(root)?.cmd)
}

/// Whether the project entry is enabled and starts `ktb mcp`.
pub fn codex_has_mcp(root: &Path) -> bool {
    codex_mcp_entry(root).is_ok_and(|entry| {
        entry.conflict.is_none()
            && entry.enabled
            && entry.cmd.as_deref() == Some(MCP_CMD)
            && entry.args_match
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn stamp_shapes() {
        let d = std::env::temp_dir().join(format!("ktesio-stamp-{}", std::process::id()));
        let _rm = Rm(d.clone());
        fs::create_dir_all(d.join(KTESIO_DIR)).unwrap();
        let with = |s: &str| {
            fs::write(d.join(STAMP_FILE), s).unwrap();
            stale(&d)
        };
        let rev = format!("{REV:08x}");
        assert_eq!(with(&format!("{VERSION} {rev}\n")), None);
        assert_eq!(with(&format!("0.0.1 {rev}\r\n")), None, "same files");
        let older = |v: &str| Some(Stale::Older(v.into()));
        // Not exactly 8 hex digits, or more than one space: not a stamp.
        for bad in [
            format!("0.0.1 +{}", &rev[1..]),
            format!("0.0.1 {rev}0"),
            format!("0.0.1  {rev}"),
        ] {
            assert_eq!(with(&bad), older("0.0.1"), "{bad:?}");
        }
        assert_eq!(with(""), older(""));
        assert_eq!(with(&rev), older(""), "no version");
        assert_eq!(with("\x1b[31m 00000000"), older(""), "junk version");
        assert_eq!(with(&"9".repeat(200)), older(""), "too long to be one");
        assert_eq!(with("99.0.0 00000000"), Some(Stale::Newer("99.0.0".into())));
        assert_eq!(with(&format!("{VERSION} 00000000")), older(VERSION));
        assert!(stale_note(&d).unwrap().contains("differ from"));
        fs::remove_file(d.join(STAMP_FILE)).unwrap();
        assert_eq!(stale(&d), older(""), "no file");
    }

    #[test]
    fn stamp_version_moves_forward_only() {
        let d = std::env::temp_dir().join(format!("ktesio-stamp-due-{}", std::process::id()));
        let _rm = Rm(d.clone());
        fs::create_dir_all(d.join(KTESIO_DIR)).unwrap();
        let due = |v: &str| {
            fs::write(d.join(STAMP_FILE), format!("{v} {REV:08x}\n")).unwrap();
            stamp_due(&d)
        };
        assert!(!due(VERSION));
        assert!(due("0.0.1"));
        assert!(due("junk"));
        assert!(!due("99.0.0"));
        // Pre-releases come before their release.
        assert!(due(&format!("{VERSION}-rc.1")));
        assert!(!due("99.0.0-rc.1"));
    }

    #[test]
    fn block_is_appended_replaced_and_stable() {
        let a = with_block("", "one\n");
        assert_eq!(a, format!("{RULES_BEGIN}\none\n{RULES_END}\n"));
        let b = with_block("# Mine\n", "one\n");
        assert!(b.starts_with("# Mine\n\n<!-- ktesio-build:begin"));
        assert_eq!(with_block(&b, "one\n"), b, "rerun changes nothing");
        let c = with_block(&format!("{b}tail\n"), "two\n");
        assert_eq!(
            c,
            format!("# Mine\n\n{RULES_BEGIN}\ntwo\n{RULES_END}\ntail\n"),
            "replaced in place, text after kept"
        );
    }

    /// int-c0kkth#ac2: init's file writes name the path they fail on, keep
    /// what was there, leave no temp file, and write through an in-repo
    /// link (CLAUDE.md pointing at AGENTS.md) without replacing it.
    #[test]
    fn a_failed_write_names_the_file() {
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let d = Gone(std::env::temp_dir().join(format!("ktesio-atomic-{}", std::process::id())));
        let _ = fs::remove_dir_all(&d.0);
        fs::create_dir_all(d.0.join(".codex")).unwrap();
        let file = |rel: &str| Op::File {
            rel: rel.into(),
            abs: d.0.join(rel),
            content: Some("new\n".into()),
            user: false,
        };
        // `.mcp.json` is a folder, and `.agents` a file where a folder goes.
        fs::create_dir_all(d.0.join(".mcp.json/x")).unwrap();
        fs::write(d.0.join(".agents"), "keep\n").unwrap();
        for rel in [".mcp.json", ".agents/mcp.json"] {
            let e = apply(&[file(rel)], false, false).unwrap_err().to_string();
            let named = if rel == ".mcp.json" { rel } else { ".agents" };
            assert!(e.contains(named), "{rel}: {e}");
        }
        assert!(d.0.join(".mcp.json/x").is_dir());
        assert_eq!(fs::read_to_string(d.0.join(".agents")).unwrap(), "keep\n");
        fs::write(d.0.join(".codex/config.toml"), "old\n").unwrap();
        apply(&[file(".codex/config.toml")], false, false).unwrap();
        assert_eq!(
            fs::read_to_string(d.0.join(".codex/config.toml")).unwrap(),
            "new\n"
        );
        let names: Vec<_> = fs::read_dir(d.0.join(".codex"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names, ["config.toml"]);
        #[cfg(unix)]
        {
            fs::write(d.0.join("AGENTS.md"), "old\n").unwrap();
            std::os::unix::fs::symlink("AGENTS.md", d.0.join("CLAUDE.md")).unwrap();
            apply(&[file("CLAUDE.md")], false, false).unwrap();
            assert!(
                fs::symlink_metadata(d.0.join("CLAUDE.md"))
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(fs::read_to_string(d.0.join("AGENTS.md")).unwrap(), "new\n");
        }
    }

    #[test]
    fn outside_checks_dir_ops_and_root_derivation() {
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let d = Gone(std::env::temp_dir().join(format!("ktesio-dirop-{}", std::process::id())));
        let _ = fs::remove_dir_all(&d.0);
        let repo = d.0.join("repo");
        let out = d.0.join("outside");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&out).unwrap();
        let dir_op = Op::Dir {
            rel: ".ktesio/cache".into(),
            abs: repo.join(".ktesio").join("cache"),
        };
        assert_eq!(
            root_of(&repo.join(".ktesio").join("cache"), ".ktesio/cache"),
            Some(repo.as_path())
        );
        assert!(outside(&dir_op).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&out, repo.join(".ktesio")).unwrap();
            let hit = outside(&dir_op).expect("symlinked .ktesio must be rejected for Op::Dir");
            assert_eq!(hit.0, ".ktesio/cache");
            assert!(hit.1.contains(".ktesio"), "{}", hit.1);
        }
    }
}
