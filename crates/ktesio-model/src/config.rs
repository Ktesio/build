use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

pub const CONFIG_FILE: &str = "ktesio.toml";

/// `ktesio.toml`. Hosts are the keys of `tiers`, so adding a host is an
/// append of one `[tiers.<host>]` table and never rewrites user edits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub budgets: Budgets,
    #[serde(default)]
    pub tiers: BTreeMap<String, Tiers>,
    #[serde(default, skip_serializing_if = "Index::is_default")]
    pub index: Index,
    #[serde(default)]
    pub verify: Verify,
    #[serde(default)]
    pub guard: Guard,
    #[serde(default)]
    pub trackers: Trackers,
    #[serde(default)]
    pub run: Run,
    #[serde(default)]
    pub team: Team,
    #[serde(default, skip_serializing_if = "Memory::is_default")]
    pub memory: Memory,
    #[serde(default, skip_serializing_if = "Check::is_default")]
    pub check: Check,
    /// `[[status]]`: the repo's intent statuses, in column order. None: the
    /// built-in open, in-progress, on-hold and done. Never written by init,
    /// so an older ktb only refuses a file a person gave statuses.
    #[serde(default, rename = "status", skip_serializing_if = "Vec::is_empty")]
    pub statuses: Vec<crate::status::Status>,
}

/// `[check]`: what `ktb check` leaves alone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Check {
    /// Paths or globs whose citations of superseded records are kept as
    /// written: no `stale-citation` for them.
    pub keep_citations: Vec<String>,
    /// Paths or globs of shared append-only files (a ledger every slice
    /// adds to): an assumption `plan` writes does not watch them.
    pub shared: Vec<String>,
}

impl Check {
    fn is_default(&self) -> bool {
        *self == Check::default()
    }

    /// A file many slices append to, so a change to it says nothing about
    /// one assumption: anything under `.ktesio/`, a changelog or release
    /// notes by name ([`changelog`]), or a path `shared` covers.
    pub fn is_shared(&self, path: &str) -> bool {
        path.starts_with(".ktesio/")
            || path == ".ktesio"
            || changelog(path)
            || self
                .shared
                .iter()
                .any(|s| !s.trim().is_empty() && crate::path_matches(s.trim(), path))
    }
}

/// Extensions of documents: Markdown, text, reStructuredText, AsciiDoc.
pub const DOC_EXTS: [&str; 6] = ["md", "mdx", "markdown", "txt", "rst", "adoc"];

/// A changelog or release notes by name: `CHANGELOG`, `CHANGES`,
/// `HISTORY`, `NEWS`, `RELEASES`, `RELEASE-NOTES` or `release_notes`, in
/// any case, as a document ([`DOC_EXTS`]) or with no extension.
pub fn changelog(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
    let doc = ext.is_empty() || DOC_EXTS.contains(&ext.to_ascii_lowercase().as_str());
    doc && matches!(
        stem.to_ascii_lowercase().as_str(),
        "changelog"
            | "changes"
            | "history"
            | "news"
            | "releases"
            | "release-notes"
            | "release_notes"
    )
}

/// `[team]`: share routing outcomes through git.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Team {
    /// Each task commit refreshes `.ktesio/learned/<member>.toml` (counts per
    /// task kind and tier), so teammates' routers learn from this clone.
    pub share: bool,
    /// Automatically export sanitized outcomes on verify (commits and retries)
    /// and apply cross-language/tier team priors to reduce cold-start retries.
    pub auto_share: bool,
}

impl Team {
    pub fn shares(&self) -> bool {
        self.share || self.auto_share
    }
}

/// `[memory]`: read-only cross-repo shared organizational memory.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Memory {
    /// Local directories (either a repo root containing `.ktesio/` or a
    /// `.ktesio` folder directly) read read-only for org decisions, contracts,
    /// and lessons. Never written to.
    pub shared: Vec<String>,
}

impl Memory {
    fn is_default(&self) -> bool {
        self.shared.is_empty()
    }
}

/// `[run]`: how `ktb run` drives tasks headless.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Run {
    /// Host to run on: a `[tiers]` key, or empty for the one in use.
    pub host: String,
    /// A custom runner (any host CLI): run with `sh -c`, prompt on stdin;
    /// `KTESIO_TIER`, `KTESIO_MODEL`, `KTESIO_EFFORT` and `KTESIO_TASK` are set.
    pub cmd: String,
    /// Seconds one attempt may take.
    pub timeout_s: u64,
    /// Seconds an attempt may go without changing a file before it is
    /// stopped as stuck (a looping agent); 0 turns this off.
    pub stall_s: u64,
    /// Goal runs (`ktb run --intent`): spend cap in USD; 0 = none.
    pub max_usd: f64,
    /// Goal runs: spend cap in tokens; 0 = none. One cap is required.
    pub max_tokens: u64,
    /// Tier of the host session that plans and drives each intent.
    pub goal_tier: String,
    /// Seconds one intent's session may take, its nested runs included.
    pub session_s: u64,
    /// Seconds to wait for an answer when a session reaches the cap
    /// (keep, pause or kill); no answer pauses the session.
    pub cap_wait_s: u64,
    /// Run independent tasks in the same dependency group concurrently in
    /// ephemeral isolated git worktrees and merge passing commits in
    /// deterministic order.
    pub parallel: bool,
}

impl Default for Run {
    fn default() -> Self {
        Run {
            host: String::new(),
            cmd: String::new(),
            timeout_s: 1800,
            stall_s: 600,
            max_usd: 0.0,
            max_tokens: 0,
            goal_tier: "balanced".into(),
            session_s: 7200,
            cap_wait_s: 1800,
            parallel: false,
        }
    }
}

/// `[verify]`: what "done" runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Verify {
    /// Commands run in order, in place of the detected ones. Each must
    /// exit 0. One that names `paths` runs only for a change under them.
    pub commands: Vec<Lane>,
    /// Run all repository lanes without reusing a cached check.
    pub full: bool,
    /// With no `commands`, run the ones detected from the repo (Cargo, npm,
    /// Python, Go). Off: only task checks, rules and controls run.
    pub detect: bool,
    /// Environment variables set for every command verify runs.
    pub env: BTreeMap<String, String>,
    /// Run each command in its own process group with no stdin, so a
    /// timeout ends everything it started. Off: it runs as it would from
    /// the shell, in ktb's process group and with the terminal as stdin
    /// when ktb has one; a timeout then ends only the command itself.
    pub detach: bool,
    /// Acceptance checks on an intent must each be referenced by a test
    /// (`int-xxxxxx#ac1` in a test file).
    pub require_ac_tests: bool,
    pub timeout_s: u64,
    /// Seconds `git commit` may take, hooks and signing included, for a
    /// task's commit and a revert's. Past it git is stopped and the index
    /// put back.
    pub commit_timeout_s: u64,
    /// Per-path rules: required test levels and a coverage floor.
    pub rules: Vec<VerifyRule>,
    /// Run independent verification commands concurrently while preserving
    /// deterministic reporting, caching and cancellation.
    pub parallel: bool,
    /// Expand path-scoped `[verify] commands` through the code index's
    /// transitive dependency graph (falling back to running all when the
    /// index is missing or stale).
    pub graph: bool,
}

/// One of `[verify] commands`: a string, or `{ run = "...", paths = [...], graph = true }`.
/// An older ktb refuses the second form and runs nothing.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Lane {
    pub run: String,
    /// Paths or globs the command covers. None: it covers everything.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// Run when changed files transitively reach `paths` via the code index graph.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub graph: bool,
}

impl Lane {
    /// Whether a change to `files` needs this command.
    pub fn covers(&self, files: &[&str]) -> bool {
        self.paths.is_empty()
            || files
                .iter()
                .any(|f| self.paths.iter().any(|p| crate::path_matches(p, f)))
    }
}

impl<'de> Deserialize<'de> for Lane {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Lane, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Scoped {
            run: String,
            paths: Vec<String>,
            #[serde(default)]
            graph: bool,
        }
        struct Form;
        impl<'de> serde::de::Visitor<'de> for Form {
            type Value = Lane;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a [verify] command: a string, or { run = \"...\", paths = [\"...\"] }")
            }
            fn visit_str<E>(self, run: &str) -> std::result::Result<Lane, E> {
                Ok(Lane {
                    run: run.into(),
                    paths: Vec::new(),
                    graph: false,
                })
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                m: A,
            ) -> std::result::Result<Lane, A::Error> {
                let s = Scoped::deserialize(serde::de::value::MapAccessDeserializer::new(m))?;
                let bad = |why: String| {
                    Err(serde::de::Error::custom(format!(
                        "[verify] command {:?}: {why}",
                        s.run
                    )))
                };
                if s.run.trim().is_empty() {
                    return bad("`run` is empty".into());
                }
                if s.paths.is_empty() {
                    return bad(
                        "`paths` is empty; to run it for every change, write the command as a string"
                            .into(),
                    );
                }
                if let Some((p, why)) = s.paths.iter().find_map(|p| Some((p, unmatchable(p)?))) {
                    return bad(format!("path {p:?} {why}"));
                }
                Ok(Lane {
                    run: s.run,
                    paths: s.paths,
                    graph: s.graph,
                })
            }
        }
        d.deserialize_any(Form)
    }
}

/// Why no file git lists can match path `p`, or every one does. A scope
/// nothing matches would leave its command out for good.
fn unmatchable(p: &str) -> Option<&'static str> {
    if p.trim().is_empty() || p != p.trim() {
        Some("is blank or has spaces around it")
    } else if p.starts_with('/') || p.split('/').any(|c| c == "." || c == "..") {
        Some("must start at the repo root, as in \"apps/web\", with no `/`, `.` or `..`")
    } else if p.starts_with('!') || p.contains(['\\', '{', '?']) {
        Some(
            "uses what paths don't know: only `*` and `**` are wildcards, and `/` separates folders",
        )
    } else if p.trim_end_matches('/').split('/').any(str::is_empty) {
        Some("has an empty folder name: write one `/` between folders")
    } else if p.split('/').any(|c| c.contains("**") && c != "**") {
        Some("has `**` inside a name: it stands for whole folders, as in \"web/**/*.js\"")
    } else if p.split('/').any(|c| c.contains('*') && c.contains('[')) {
        // Alone, `[` is a name's: `app/[id]` is a real folder.
        Some("uses `[...]` as a wildcard, which paths don't know: give one path per ending")
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyRule {
    pub path: String,
    /// Names of required levels, each mapped to a command in `levels`.
    #[serde(default)]
    pub require: Vec<String>,
    /// level name -> command, e.g. integration = "cargo test --test it".
    #[serde(default)]
    pub levels: BTreeMap<String, String>,
    /// Minimum line coverage (percent) printed by `coverage`.
    #[serde(default)]
    pub coverage: Option<f64>,
    /// Command whose output ends with the coverage percentage.
    #[serde(default)]
    pub coverage_cmd: String,
}

impl Default for Verify {
    fn default() -> Self {
        Verify {
            commands: Vec::new(),
            full: false,
            detect: true,
            env: BTreeMap::new(),
            detach: true,
            require_ac_tests: true,
            timeout_s: 900,
            commit_timeout_s: 300,
            rules: Vec::new(),
            parallel: false,
            graph: false,
        }
    }
}

/// `[guard]`: the ask / probe / assume dial.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Guard {
    /// Tasks that may build on a costly assumption before its branch pauses.
    pub leash: u32,
    /// Tags that always ask, whatever the confidence.
    pub always_ask: Vec<String>,
    /// tag -> paths: code under these paths carries the tag.
    pub risk: BTreeMap<String, Vec<String>>,
}

impl Default for Guard {
    fn default() -> Self {
        Guard {
            leash: 2,
            always_ask: Vec::new(),
            risk: BTreeMap::new(),
        }
    }
}

/// `[trackers]`: commit trailers, PRs, and issue tracker sync. Every behaviour is off until set.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trackers {
    /// Add the intent's `ref` as a trailer, in `trailer` format ({ref}).
    pub trailers: bool,
    pub trailer: String,
    /// Open the slice's PR at slice end (never merges).
    pub pr: bool,
    /// GitHub repository (`owner/repo`) for `ktb tracker pull|push`.
    pub github: String,
    /// Prefix for status labels on GitHub Issues (default `"status:"` when empty).
    pub label_prefix: String,
    /// Optional map from ktb `[[status]]` name to GitHub label name.
    pub status_labels: BTreeMap<String, String>,
}

/// `[index]`: what the code indexer reads and how it embeds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Index {
    /// Embedding model: a hub name (`org/name`), a local folder, or `off`.
    pub model: String,
    /// Extra paths or globs to skip, on top of .gitignore and the built-ins.
    pub skip: Vec<String>,
    /// Files larger than this are skipped.
    pub max_file_kb: u32,
}

pub const DEFAULT_MODEL: &str = "minishlab/potion-base-8M";

impl Default for Index {
    fn default() -> Self {
        Index {
            model: DEFAULT_MODEL.into(),
            skip: Vec::new(),
            max_file_kb: 1024,
        }
    }
}

impl Index {
    fn is_default(&self) -> bool {
        *self == Index::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tiers {
    pub fast: Tier,
    pub balanced: Tier,
    pub deep: Tier,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tier {
    /// Host model name. `default` means the host's own default model.
    pub model: String,
    pub effort: String,
}

/// Token budgets: context pack size per tier, and the cap on a tool reply.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Budgets {
    pub fast: u32,
    pub balanced: u32,
    pub deep: u32,
    pub reply: u32,
}

impl Default for Budgets {
    fn default() -> Self {
        Budgets {
            fast: 4_000,
            balanced: 12_000,
            deep: 30_000,
            reply: 2_000,
        }
    }
}

impl Tier {
    pub fn new(model: &str, effort: &str) -> Self {
        Tier {
            model: model.into(),
            effort: effort.into(),
        }
    }
}

impl Tiers {
    pub fn get(&self, name: &str) -> Option<&Tier> {
        match name {
            "fast" => Some(&self.fast),
            "balanced" => Some(&self.balanced),
            "deep" => Some(&self.deep),
            _ => None,
        }
    }

    /// The `[tiers.<host>]` table as TOML text, for appending.
    pub fn to_toml(&self, host: &str) -> String {
        let row = |n: &str, t: &Tier| {
            format!(
                "{n} = {{ model = {:?}, effort = {:?} }}\n",
                t.model, t.effort
            )
        };
        format!(
            "\n[tiers.{host}]\n{}{}{}",
            row("fast", &self.fast),
            row("balanced", &self.balanced),
            row("deep", &self.deep)
        )
    }
}

/// toml's unknown-field error, kept whole, plus the hint when `.ktesio/installed`
/// names a newer ktb: a newer ktb may know the field. `None` when the error is
/// not an unknown field, or the stamp is missing, junk or not newer. The stamp
/// is read only after a failed parse.
fn older_ktb(root: &Path, msg: &str) -> Option<String> {
    msg.strip_prefix(&format!("{CONFIG_FILE}: unknown field `"))?;
    let theirs = crate::stamp_newer(root)?;
    Some(format!(
        "{msg}; this ktb ({}) may be older than ktb {theirs}, which last set this repo up: run `ktb update` (or move the mise pin), then restart the session so its MCP server starts the new ktb",
        crate::VERSION
    ))
}

impl Config {
    pub fn load(root: &Path) -> Result<Config> {
        Config::from_text(root, &Config::read(root)?)
    }

    /// [`Config::load`] for a caller that keeps the config between reads
    /// (the MCP server): `None` when the file still holds the text `seen`
    /// last took, else the new config, and `seen` takes its text. A first
    /// read (`seen` is `None`) always parses. A file that fails to parse
    /// leaves `seen` as it was, so it fails again on the next read rather
    /// than the old config being used.
    pub fn reload(root: &Path, seen: &mut Option<String>) -> Result<Option<Config>> {
        let text = Config::read(root)?;
        if seen.as_deref() == Some(text.as_str()) {
            return Ok(None);
        }
        let cfg = Config::from_text(root, &text)?;
        *seen = Some(text);
        Ok(Some(cfg))
    }

    fn read(root: &Path) -> Result<String> {
        fs::read_to_string(root.join(CONFIG_FILE))
            .map_err(|e| Error::env(format!("{CONFIG_FILE}: {e}")))
    }

    fn from_text(root: &Path, text: &str) -> Result<Config> {
        Config::parse(text).map_err(|e| match older_ktb(root, e.msg()) {
            Some(note) => Error::env(note),
            None => e,
        })
    }

    pub fn parse(text: &str) -> Result<Config> {
        let c: Config = toml::from_str(text)
            .map_err(|e| Error::env(format!("{CONFIG_FILE}: {}", e.message())))?;
        crate::status::validate(&c.statuses)
            .map_err(|e| Error::env(format!("{CONFIG_FILE}: {e}")))?;
        Ok(c)
    }

    /// Text of a fresh config file.
    pub fn render_new(tiers: &[(&str, Tiers)]) -> String {
        let b = Budgets::default();
        let mut s = format!(
            "# Ktesio Build config. Written by `ktb init`; edit freely.\n\
             # Tiers map Ktesio Build's fast/balanced/deep to each host's model and effort.\n\n\
             [budgets]\n\
             fast = {}      # context pack tokens per tier\n\
             balanced = {}\n\
             deep = {}\n\
             reply = {}     # max tokens in one tool reply\n",
            b.fast, b.balanced, b.deep, b.reply
        );
        for (h, t) in tiers {
            s.push_str(&t.to_toml(h));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder removed when the test ends, failing or not.
    struct Dir(std::path::PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reload_parses_only_a_changed_file() {
        let d = Dir(std::env::temp_dir().join(format!("ktesio-cfg-reload-{}", std::process::id())));
        let _ = fs::remove_dir_all(&d.0);
        fs::create_dir_all(&d.0).unwrap();
        let file = d.0.join(CONFIG_FILE);
        fs::write(&file, "").unwrap();
        let mut seen = None;
        let first = Config::reload(&d.0, &mut seen).unwrap();
        assert!(first.is_some(), "a first read parses, even an empty file");
        assert!(
            Config::reload(&d.0, &mut seen).unwrap().is_none(),
            "unchanged"
        );

        fs::write(&file, "[verify]\ntimeout_s = 5\n").unwrap();
        let cfg = Config::reload(&d.0, &mut seen).unwrap().expect("changed");
        assert_eq!(cfg.verify.timeout_s, 5);

        // A broken file fails on every read until it is fixed.
        fs::write(&file, "[verify\n").unwrap();
        for _ in 0..2 {
            assert!(Config::reload(&d.0, &mut seen).is_err());
        }
        fs::write(&file, "[verify]\ntimeout_s = 5\n").unwrap();
        assert!(
            Config::reload(&d.0, &mut seen).unwrap().is_none(),
            "back to the text last parsed"
        );
    }

    #[test]
    fn render_then_parse() {
        let t = Tiers {
            fast: Tier::new("haiku", "low"),
            balanced: Tier::new("sonnet", "medium"),
            deep: Tier::new("opus", "high"),
        };
        let mut text = Config::render_new(&[("claude", t.clone())]);
        text.push_str(&t.to_toml("codex"));
        let c = Config::parse(&text).unwrap();
        assert_eq!(c.budgets, Budgets::default());
        assert_eq!(c.tiers["claude"], t);
        assert_eq!(c.tiers.keys().collect::<Vec<_>>(), ["claude", "codex"]);
        assert!(Config::parse("nope = 1").is_err());
    }

    /// int-6hhjdz#ac1, int-6hhjdz#ac3
    #[test]
    fn shared_files() {
        let c = Config::parse("[check]\nshared = [\"docs/deferred-*.md\", \"notes\"]\n").unwrap();
        let s = &c.check;
        for p in [
            "CHANGELOG.md",
            "crates/x/CHANGELOG",
            "docs/release-notes.md",
            "RELEASE_NOTES.txt",
            "News.rst",
            ".ktesio/decisions/dec-abc123.md",
            "docs/deferred-work.md",
            "notes/2026.md",
        ] {
            assert!(s.is_shared(p), "{p}");
        }
        for p in [
            "src/changes.rs",
            "docs/history-of-x.md",
            "docs/deferred.md",
            "notes.md",
            "src/x.rs",
        ] {
            assert!(!s.is_shared(p), "{p}");
        }
        assert!(!Check::default().is_shared("docs/deferred-work.md"));
    }

    /// int-29becm#ac1, int-29becm#ac2, int-29becm#ac3
    #[test]
    fn parallel_and_graph_config_options() {
        let c = Config::parse(
            "[run]\nparallel = true\n\
             [verify]\nparallel = true\ngraph = true\n\
             commands = [\"echo all\", { run = \"echo app\", paths = [\"src/app\"], graph = true }]\n",
        )
        .unwrap();
        assert!(c.run.parallel);
        assert!(c.verify.parallel);
        assert!(c.verify.graph);
        assert_eq!(c.verify.commands.len(), 2);
        assert!(!c.verify.commands[0].graph);
        assert!(c.verify.commands[1].graph);
        assert!(
            Config::parse("[verify]\ncommands = [{ run = \"x\", paths = [\"a\"], bogus = true }]")
                .is_err()
        );
    }
}
