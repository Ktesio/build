use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use ktesio_model::{Tier, Tiers};

use crate::Host;

/// A snapshot of the environment, so detection is pure and testable.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub home: Option<PathBuf>,
    pub path: Option<OsString>,
    pub vars: Vec<(String, String)>,
    /// Where GUI apps live (`/Applications`); `KTESIO_APPS_DIR` overrides it.
    pub apps: Option<PathBuf>,
}

/// Variables a host sets in the shells and tools it runs.
const ACTIVE: &[(Host, &str)] = &[
    (Host::Claude, "CLAUDECODE"),
    (Host::Claude, "CLAUDE_CODE_ENTRYPOINT"),
    (Host::Codex, "CODEX_THREAD_ID"),
    (Host::Codex, "CODEX_SANDBOX"),
    (Host::Codex, "CODEX_SANDBOX_NETWORK_DISABLED"),
    (Host::Codex, "CODEX_CI"),
    (Host::Gemini, "GEMINI_CLI"),
    (Host::Cursor, "CURSOR_AGENT"),
    (Host::Antigravity, "ANTIGRAVITY_AGENT"),
];

/// Each host's config folder: the variable that moves it, else its folder
/// under `$HOME`.
const HOMES: &[(Host, &str, &str)] = &[
    (Host::Claude, "CLAUDE_CONFIG_DIR", ".claude"),
    (Host::Codex, "CODEX_HOME", ".codex"),
    (Host::Copilot, "COPILOT_HOME", ".copilot"),
    (Host::Zcode, "ZCODE_HOME", ".zcode"),
    (Host::Cursor, "CURSOR_HOME", ".cursor"),
    (Host::Gemini, "GEMINI_HOME", ".gemini"),
    (Host::Antigravity, "ANTIGRAVITY_HOME", ".gemini/antigravity"),
    (Host::Windsurf, "WINDSURF_HOME", ".codeium/windsurf"),
    (Host::Cline, "CLINE_HOME", ".cline"),
    (Host::Aider, "AIDER_HOME", ".aider"),
];

/// OpenCode documents no variable of its own: its folder is
/// `$XDG_CONFIG_HOME/opencode` (when absolute, per the XDG spec), else
/// `~/.config/opencode` (dec-zdrpp0).
const XDG: &str = "XDG_CONFIG_HOME";

impl Env {
    pub fn from_process() -> Env {
        let keep = |k: &str| {
            ACTIVE.iter().any(|(_, v)| *v == k) || HOMES.iter().any(|(_, v, _)| *v == k) || k == XDG
        };
        Env {
            home: std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from),
            path: std::env::var_os("PATH"),
            vars: std::env::vars().filter(|(k, _)| keep(k)).collect(),
            apps: std::env::var_os("KTESIO_APPS_DIR")
                .map(PathBuf::from)
                .or_else(|| cfg!(target_os = "macos").then(|| PathBuf::from("/Applications"))),
        }
    }

    pub fn var(&self, k: &str) -> Option<&str> {
        self.vars
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
    }

    /// Find an executable on PATH without spawning anything.
    pub fn which(&self, bin: &str) -> Option<PathBuf> {
        let path = self.path.as_ref()?;
        std::env::split_paths(path).find_map(|d| exe_in(&d, bin))
    }

    /// The executables named `bin` in PATH's absolute folders, in PATH
    /// order, each folder looked at when asked for. An empty or relative
    /// entry names the current folder, which a cloned repo controls.
    pub fn each<'a>(&'a self, bin: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
        let dirs = self.path.iter().flat_map(std::env::split_paths);
        dirs.filter(|d| d.is_absolute())
            .filter_map(move |d| exe_in(&d, bin))
    }

    /// All of [`Env::each`], each once.
    pub fn which_all(&self, bin: &str) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for p in self.each(bin) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    /// The host's own config folder: its variable (`$CODEX_HOME`) when set,
    /// else its folder under `$HOME` (`~/.codex`).
    pub fn host_home(&self, h: Host) -> Option<PathBuf> {
        if h == Host::Opencode {
            return self
                .var(XDG)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("opencode"))
                .or_else(|| self.home.as_ref().map(|h| h.join(".config/opencode")));
        }
        let (_, var, dir) = HOMES.iter().find(|(x, ..)| *x == h)?;
        self.var(var)
            .map(PathBuf::from)
            .or_else(|| self.home.as_ref().map(|h| h.join(dir)))
    }

    /// Which host is running this process, from its env markers. When
    /// hosts are nested (Codex started from Claude Code, or the reverse) both
    /// sets of markers are inherited, so the nearest host ancestor process
    /// decides.
    pub fn active(&self) -> Option<Host> {
        let marked: Vec<Host> = Host::ALL
            .into_iter()
            .filter(|h| ACTIVE.iter().any(|(x, v)| x == h && self.var(v).is_some()))
            .collect();
        match marked.as_slice() {
            [] => None,
            [h] => Some(*h),
            // Codex's sandbox blocks `ps`; CODEX_SANDBOX is set only on
            // commands Codex itself runs, so it marks Codex as innermost.
            _ => nearest_host_ancestor()
                .or_else(|| self.var("CODEX_SANDBOX").map(|_| Host::Codex))
                .or(Some(marked[0])),
        }
    }
}

/// Walk up the parent processes (at most 16) to the first one named like a
/// host binary. Only runs when markers are ambiguous.
fn nearest_host_ancestor() -> Option<Host> {
    let mut pid = std::process::id();
    for _ in 0..16 {
        let out = Command::new("ps")
            .args(["-o", "ppid=,comm=", "-p", &pid.to_string()])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let line = String::from_utf8_lossy(&out.stdout);
        let line = line.trim();
        let (ppid, comm) = line.split_once(char::is_whitespace)?;
        let name = Path::new(comm.trim())
            .file_name()?
            .to_string_lossy()
            .to_ascii_lowercase();
        if pid != std::process::id() {
            if let Some(h) = Host::ALL
                .into_iter()
                .find(|h| name == h.bin() || name.starts_with(&format!("{}-", h.bin())))
            {
                return Some(h);
            }
        }
        pid = ppid.trim().parse().ok().filter(|p: &u32| *p > 1)?;
    }
    None
}

/// `dir/bin` (with Windows' executable extensions) when it is an executable.
fn exe_in(dir: &Path, bin: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ""]
    } else {
        &[""]
    };
    exts.iter()
        .map(|e| dir.join(format!("{bin}{e}")))
        .find(|p| is_exec(p))
}

fn is_exec(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Detected {
    pub host: Host,
    /// This process runs inside the host.
    pub active: bool,
    pub cli: Option<PathBuf>,
    /// The host's config folder, when it exists.
    pub home: Option<PathBuf>,
    /// The repo already has files for this host.
    pub repo: bool,
}

impl Detected {
    pub fn found(&self) -> bool {
        self.active || self.cli.is_some() || self.home.is_some() || self.repo
    }

    /// Short reason list for reports, e.g. "running here, cli, ~/.codex".
    pub fn signals(&self) -> String {
        let mut v = Vec::new();
        if self.active {
            v.push("running here");
        }
        if self.cli.is_some() {
            v.push("cli on PATH");
        }
        if self.home.is_some() {
            v.push("config folder");
        }
        if self.repo {
            v.push("repo files");
        }
        v.join(", ")
    }
}

/// Detect every supported host. Pure file and env checks; no process is spawned.
pub fn detect(root: &Path, env: &Env) -> Vec<Detected> {
    let active = env.active();
    Host::ALL
        .into_iter()
        .map(|h| {
            let repo = match h {
                Host::Claude => ["CLAUDE.md", ".claude", ".mcp.json"]
                    .iter()
                    .any(|f| root.join(f).exists()),
                Host::Codex => [".codex", "AGENTS.md"]
                    .iter()
                    .any(|f| root.join(f).exists()),
                Host::Copilot => [".github/copilot-instructions.md", ".github/agents"]
                    .iter()
                    .any(|f| root.join(f).exists()),
                Host::Zcode => root.join(".zcode").exists(),
                // A bare `.opencode` is not enough: BMAD installs create
                // `.opencode/commands`.
                Host::Opencode => [
                    "opencode.json",
                    "opencode.jsonc",
                    ".opencode/opencode.json",
                    ".opencode/opencode.jsonc",
                    ".opencode/agents",
                ]
                .iter()
                .any(|f| root.join(f).exists()),
                Host::Cursor => [".cursor/rules", ".cursor/mcp.json", ".cursorrules"]
                    .iter()
                    .any(|f| root.join(f).exists()),
                Host::Gemini => [".gemini/settings.json", "GEMINI.md"]
                    .iter()
                    .any(|f| root.join(f).exists()),
                Host::Antigravity => [".agent/rules", ".antigravity"]
                    .iter()
                    .any(|f| root.join(f).exists()),
                Host::Windsurf => [".windsurf/rules", ".windsurfrules"]
                    .iter()
                    .any(|f| root.join(f).exists()),
                Host::Cline => [".clinerules", ".roo/mcp.json", ".roo/rules"]
                    .iter()
                    .any(|f| root.join(f).exists()),
                Host::Aider => root.join(".aider.conf.yml").exists(),
            };
            let cli = match h {
                // ZCode bundles its CLI inside the app rather than on PATH.
                Host::Zcode => env.which("zcode").or_else(|| crate::zcode_cli(env)),
                _ if !h.has_cli() => None,
                _ => env.which(h.bin()),
            };
            Detected {
                host: h,
                active: active == Some(h),
                cli,
                home: env.host_home(h).filter(|p| p.is_dir()),
                repo,
            }
        })
        .collect()
}

/// Default tier map for a host, from what the environment shows.
pub fn tiers_for(h: Host, _env: &Env) -> Tiers {
    match h {
        // Claude Code resolves these aliases to the newest model of each
        // family, including on Bedrock and Vertex.
        Host::Claude => Tiers {
            fast: Tier::new("haiku", "low"),
            balanced: Tier::new("sonnet", "medium"),
            deep: Tier::new("opus", "high"),
        },
        // Codex: tiers differ by effort and leave the model to Codex, so
        // ktesio.toml carries no machine-specific model names into git.
        // Set a model per tier in ktesio.toml to pin one.
        Host::Codex => Tiers {
            fast: Tier::new("default", "low"),
            balanced: Tier::new("default", "medium"),
            deep: Tier::new("default", "high"),
        },
        // Copilot's models depend on the plan (or a BYOK provider), so
        // tiers differ by effort; pin models per tier in ktesio.toml.
        Host::Copilot => Tiers {
            fast: Tier::new("default", "low"),
            balanced: Tier::new("default", "medium"),
            deep: Tier::new("default", "high"),
        },
        // OpenCode resolves models through the user's own providers, so
        // tiers default to its model and differ by effort (dec-8by2wv).
        Host::Opencode => Tiers {
            fast: Tier::new("default", "low"),
            balanced: Tier::new("default", "medium"),
            deep: Tier::new("default", "high"),
        },
        // ZCode picks its GLM model itself; agents carry model and effort.
        Host::Zcode => Tiers {
            fast: Tier::new("default", "low"),
            balanced: Tier::new("default", "medium"),
            deep: Tier::new("default", "high"),
        },
        // Cursor, Gemini CLI, Antigravity, Windsurf, Cline/Roo Code and Aider
        // use the user's configured model by default; pin models per tier in
        // ktesio.toml when desired.
        Host::Cursor
        | Host::Gemini
        | Host::Antigravity
        | Host::Windsurf
        | Host::Cline
        | Host::Aider => Tiers {
            fast: Tier::new("default", "low"),
            balanced: Tier::new("default", "medium"),
            deep: Tier::new("default", "high"),
        },
    }
}

/// `<bin> --version`, first line, with a timeout. Doctor asks so, and an MCP
/// server when a `ktb` it watches changed.
pub fn version(cli: &Path, timeout: Duration) -> Option<String> {
    version_with(cli, timeout, &[])
}

/// [`version`] with extra variables set for the child.
pub fn version_with(cli: &Path, timeout: Duration, vars: &[(&str, &str)]) -> Option<String> {
    let (_, line) = ask_version(cli, timeout, vars).ok()?;
    Some(line).filter(|l| !l.is_empty())
}

/// Why a program gave no answer to `--version`.
pub enum NoAnswer {
    /// It did not start.
    Start(std::io::Error),
    /// It ran past the timeout and was killed, or its answer was lost.
    Slow,
}

/// How long a file that is being written is tried again.
const BUSY: Duration = Duration::from_secs(1);

/// `start`, again for up to `wait` while the file it starts is being written.
fn while_busy<T>(
    wait: Duration,
    mut start: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let begun = Instant::now();
    loop {
        match start() {
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy && begun.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(50));
            }
            r => return r,
        }
    }
}

/// Run `<bin> --version`: how it ended and its first line, maybe empty. A
/// file that can't start because someone still writes it (an install under
/// way) is tried again for up to [`BUSY`].
pub fn ask_version(
    cli: &Path,
    timeout: Duration,
    vars: &[(&str, &str)],
) -> Result<(ExitStatus, String), NoAnswer> {
    let mut ask = Command::new(cli);
    ask.arg("--version")
        .envs(vars.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = while_busy(BUSY, || ask.spawn()).map_err(NoAnswer::Start)?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(NoAnswer::Slow);
            }
        }
    }
    let out = child.wait_with_output().map_err(|_| NoAnswer::Slow)?;
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().next().unwrap_or("").trim().to_string();
    Ok((out.status, line))
}

/// Whether Codex trusts `root` (or a parent), which it requires before it
/// loads a project's `.codex/config.toml`.
pub fn codex_trusted(root: &Path, env: &Env) -> bool {
    let Some(home) = env.host_home(Host::Codex) else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(home.join("config.toml")) else {
        return false;
    };
    let Ok(t) = text.parse::<toml::Table>() else {
        return false;
    };
    let Some(projects) = t.get("projects").and_then(|p| p.as_table()) else {
        return false;
    };
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    root.ancestors().any(|a| {
        projects
            .get(&*a.to_string_lossy())
            .and_then(|p| p.get("trust_level"))
            .and_then(|v| v.as_str())
            == Some("trusted")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-6215cs#ac5: a file someone still writes is tried again until it
    /// starts or the time is up; any other failure is final.
    #[test]
    fn a_busy_file_is_tried_again() {
        let long = Duration::from_secs(60);
        let mut tries = 0;
        let r = while_busy(long, || {
            tries += 1;
            if tries < 3 {
                return Err(ErrorKind::ExecutableFileBusy.into());
            }
            Ok("started")
        });
        assert_eq!((r.unwrap(), tries), ("started", 3));

        for (wait, kind) in [
            (Duration::ZERO, ErrorKind::ExecutableFileBusy),
            (long, ErrorKind::NotFound),
        ] {
            let mut tries = 0;
            let r: std::io::Result<()> = while_busy(wait, || {
                tries += 1;
                Err(kind.into())
            });
            assert_eq!((r.unwrap_err().kind(), tries), (kind, 1));
        }
    }

    /// int-6215cs#ac5: and Linux says so of a program held open for writing,
    /// which starts once the writer is done.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_being_written_starts_once_it_is_written() {
        let d = std::env::temp_dir().join(format!("ktesio-busy-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let _rm = Rm(d.clone());
        let p = d.join("ktb");
        fs::copy("/bin/true", &p).unwrap();
        let mut writer = Some(fs::OpenOptions::new().append(true).open(&p).unwrap());
        let mut busy = 0;
        let mut child = while_busy(Duration::from_secs(60), || {
            let r = Command::new(&p).spawn();
            if r.is_err() {
                busy += 1;
                // Seen busy: the writer is done now.
                writer = None;
            }
            r
        })
        .unwrap();
        assert!(child.wait().unwrap().success());
        assert!(busy > 0 && writer.is_none());
    }

    #[test]
    fn detects_from_env_and_files() {
        let d = std::env::temp_dir().join(format!("ktesio-detect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        fs::create_dir_all(d.join("home/.codex")).unwrap();
        fs::create_dir_all(d.join("repo")).unwrap();
        fs::write(d.join("repo/CLAUDE.md"), "x").unwrap();
        fs::write(
            d.join("home/.codex/config.toml"),
            "model = \"gpt-x\"\n[projects.\"/nope\"]\ntrust_level = \"trusted\"\n",
        )
        .unwrap();
        let env = Env {
            home: Some(d.join("home")),
            path: Some(OsString::new()),
            vars: vec![("CLAUDECODE".into(), "1".into())],
            apps: None,
        };
        let det = detect(&d.join("repo"), &env);
        assert!(det[0].active && det[0].repo && det[0].found());
        assert!(!det[1].active && det[1].home.is_some() && det[1].found());
        assert_eq!(tiers_for(Host::Codex, &env).deep.model, "default");
        assert!(!codex_trusted(&d.join("repo"), &env));
    }

    #[test]
    fn every_host_has_a_home() {
        let env = Env {
            home: Some(PathBuf::from("/h")),
            ..Env::default()
        };
        for h in Host::ALL {
            assert!(env.host_home(h).is_some(), "{h:?}");
        }
        let xdg = |v: &str| Env {
            vars: vec![(XDG.into(), v.into())],
            ..env.clone()
        };
        let oc = |e: &Env| e.host_home(Host::Opencode);
        let abs = if cfg!(windows) { r"C:\x" } else { "/x" };
        assert_eq!(oc(&xdg(abs)), Some(PathBuf::from(abs).join("opencode")));
        assert_eq!(oc(&xdg("rel")), Some(PathBuf::from("/h/.config/opencode")));
    }
}
