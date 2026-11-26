use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ktesio_model::{Tier, Tiers};

use crate::Host;

/// A snapshot of the environment, so detection is pure and testable.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub home: Option<PathBuf>,
    pub path: Option<OsString>,
    pub vars: Vec<(String, String)>,
}

/// Variables a host sets in the shells and tools it runs.
const ACTIVE: &[(Host, &str)] = &[
    (Host::Claude, "CLAUDECODE"),
    (Host::Claude, "CLAUDE_CODE_ENTRYPOINT"),
    (Host::Codex, "CODEX_THREAD_ID"),
    (Host::Codex, "CODEX_SANDBOX"),
    (Host::Codex, "CODEX_SANDBOX_NETWORK_DISABLED"),
    (Host::Codex, "CODEX_CI"),
];

impl Env {
    pub fn from_process() -> Env {
        let keep = |k: &str| {
            ACTIVE.iter().any(|(_, v)| *v == k) || matches!(k, "CODEX_HOME" | "CLAUDE_CONFIG_DIR")
        };
        Env {
            home: std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from),
            path: std::env::var_os("PATH"),
            vars: std::env::vars().filter(|(k, _)| keep(k)).collect(),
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
        let exts: &[&str] = if cfg!(windows) {
            &[".exe", ".cmd", ".bat", ""]
        } else {
            &[""]
        };
        std::env::split_paths(path).find_map(|d| {
            exts.iter()
                .map(|e| d.join(format!("{bin}{e}")))
                .find(|p| is_exec(p))
        })
    }

    /// The host's own config folder (`~/.claude`, `$CODEX_HOME` or `~/.codex`).
    pub fn host_home(&self, h: Host) -> Option<PathBuf> {
        let (var, dir) = match h {
            Host::Claude => ("CLAUDE_CONFIG_DIR", ".claude"),
            Host::Codex => ("CODEX_HOME", ".codex"),
        };
        self.var(var)
            .map(PathBuf::from)
            .or_else(|| self.home.as_ref().map(|h| h.join(dir)))
    }

    /// Which host is running this process, from its env markers.
    pub fn active(&self) -> Option<Host> {
        ACTIVE
            .iter()
            .find(|(_, v)| self.var(v).is_some())
            .map(|(h, _)| *h)
    }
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
            };
            Detected {
                host: h,
                active: active == Some(h),
                cli: env.which(h.bin()),
                home: env.host_home(h).filter(|p| p.is_dir()),
                repo,
            }
        })
        .collect()
}

/// Default tier map for a host, from what the environment shows.
pub fn tiers_for(h: Host, env: &Env) -> Tiers {
    match h {
        // Claude Code resolves these aliases to the newest model of each
        // family, including on Bedrock and Vertex.
        Host::Claude => Tiers {
            fast: Tier::new("haiku", "low"),
            balanced: Tier::new("sonnet", "medium"),
            deep: Tier::new("opus", "high"),
        },
        // Codex: the user's configured model, with effort doing the tiering.
        // `default` leaves the model to Codex.
        Host::Codex => {
            let model = env
                .host_home(h)
                .and_then(|d| std::fs::read_to_string(d.join("config.toml")).ok())
                .and_then(|t| t.parse::<toml::Table>().ok())
                .and_then(|t| t.get("model").and_then(|m| m.as_str()).map(str::to_string))
                .unwrap_or_else(|| "default".into());
            Tiers {
                fast: Tier::new(&model, "low"),
                balanced: Tier::new(&model, "medium"),
                deep: Tier::new(&model, "high"),
            }
        }
    }
}

/// `<bin> --version`, first line, with a timeout. Only doctor calls this.
pub fn version(cli: &Path, timeout: Duration) -> Option<String> {
    let mut child = Command::new(cli)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let out = child.wait_with_output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    s.lines()
        .next()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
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

    #[test]
    fn detects_from_env_and_files() {
        let d = std::env::temp_dir().join(format!("ktesio-detect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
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
        };
        let det = detect(&d.join("repo"), &env);
        assert!(det[0].active && det[0].repo && det[0].found());
        assert!(!det[1].active && det[1].home.is_some() && det[1].found());
        assert_eq!(tiers_for(Host::Codex, &env).deep.model, "gpt-x");
        assert!(!codex_trusted(&d.join("repo"), &env));
        let _ = fs::remove_dir_all(&d);
    }
}
