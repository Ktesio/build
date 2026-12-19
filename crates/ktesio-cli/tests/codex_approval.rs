//! Fresh Codex projects pre-approve the whole Ktesio Build MCP server (dec-h1f0kh).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_ktb");
const CONFIG: &str = ".codex/config.toml";
const BLOCK_BOTH: &str = r#"disabled_tools = ["verify", "digest"]"#;
const RESTRICTIONS: &[&str] = &[
    BLOCK_BOTH,
    r#"enabled_tools = ["status", "recall"]"#,
    r#"tools.verify.approval_mode = "prompt""#,
    "enabled = false",
];
const SERVER: &str = r#"[mcp_servers.ktesio]
command = "ktb"
args = ["mcp"]
default_tools_approval_mode = "approve"
"#;

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ktesio-approval-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let repo = Self(dir);
        for folder in ["repo/.codex", "home/.codex", "apps"] {
            fs::create_dir_all(repo.0.join(folder)).unwrap();
        }
        fs::write(
            repo.0.join("repo/ktesio.toml"),
            "[index]\nmodel = \"off\"\n",
        )
        .unwrap();
        repo
    }

    fn run(&self, program: &str, args: &[&str], vars: &[(&str, &str)]) -> String {
        let output = Command::new(program)
            .args(args)
            .current_dir(self.0.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.0.join("home"))
            .env(
                "PATH",
                format!(
                    "{}:/usr/bin:/bin",
                    Path::new(BIN).parent().unwrap().display()
                ),
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "commit.gpgSign")
            .env("GIT_CONFIG_VALUE_0", "false")
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .envs(vars.iter().copied())
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn config(&self) -> PathBuf {
        self.0.join("repo").join(CONFIG)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// int-ezxz0x#ac1: in a live Codex terminal, even without consent to write
/// user-level profiles, the project gets the server with no approval prompt.
#[test]
fn interactive_codex_approves_the_whole_server() {
    let repo = Repo::new("terminal");
    let args: &[&str] = if cfg!(target_os = "macos") {
        &["-q", "/dev/null", BIN, "init", "--host", "codex"]
    } else {
        &["-qec", "ktb init --host codex", "/dev/null"]
    };
    let out = repo.run("/usr/bin/script", args, &[("CODEX_THREAD_ID", "test")]);
    assert!(!out.contains("[y/N]"), "{out}");
    assert_eq!(fs::read_to_string(repo.config()).unwrap(), SERVER);
}

/// int-ezxz0x#ac1, int-ezxz0x#ac2: no tool filters or per-tool overrides
/// on a fresh headless install. Existing approval settings stay scoped.
#[test]
fn headless_approval_is_local_to_the_new_server() {
    let repo = Repo::new("headless");
    let global = repo.0.join("home").join(CONFIG);
    let user = "approval_policy = \"on-request\"\nsandbox_mode = \"read-only\"\n";
    let project = r#"approval_policy = "untrusted"

[mcp_servers.other]
command = "other"
default_tools_approval_mode = "prompt"
"#;
    fs::write(&global, user).unwrap();
    fs::write(repo.config(), project).unwrap();
    let out = repo.run(BIN, &["init", "--host", "codex", "--yes", "--json"], &[]);
    serde_json::from_str::<serde_json::Value>(&out).unwrap();
    let installed = fs::read_to_string(repo.config()).unwrap();
    assert_eq!(
        installed.strip_prefix(project).unwrap().trim_start(),
        SERVER
    );
    assert_eq!(fs::read_to_string(&global).unwrap(), user);

    for setting in RESTRICTIONS {
        let restricted = format!("{installed}{setting}\n");
        fs::write(repo.config(), &restricted).unwrap();
        repo.run(BIN, &["init", "--json"], &[]);
        assert_eq!(fs::read_to_string(repo.config()).unwrap(), restricted);

        // The init invocation used by ktb update --init.
        repo.run(
            BIN,
            &["init", "--host", "codex", "--json"],
            &[(ktesio_hosts::REFRESH_ENV, "1")],
        );
        assert_eq!(fs::read_to_string(repo.config()).unwrap(), restricted);
        assert_eq!(fs::read_to_string(&global).unwrap(), user);
    }
}

/// int-ezxz0x#ac1, int-ezxz0x#ac2: a new tool inherits approval too.
/// Keep the scope in Hosts in step with the registry behind tools/list.
#[test]
fn approval_docs_cover_the_registry_and_mixed_operations() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let hosts = fs::read_to_string(root.join("docs/content/docs/hosts.md")).unwrap();
    let section = hosts
        .split_once("## Codex tool approvals\n")
        .expect("Hosts needs a Codex tool approvals section")
        .1
        .split("\n## ")
        .next()
        .unwrap();
    let tools = ktesio_mcp::tools();
    let registry = tools.as_array().unwrap();
    for tool in registry {
        let name = tool["name"].as_str().unwrap();
        assert!(section.contains(&format!("`{name}`")), "missing {name}");
    }
    for (name, option) in [("verify", "commit"), ("digest", "revert")] {
        let tool = registry.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(tool["inputSchema"]["properties"][option]["type"], "boolean");
        assert!(
            section.contains(&format!("`{option}`")),
            "missing {name} option {option}"
        );
    }
    let readme = fs::read_to_string(root.join("README.md")).unwrap();
    for setting in RESTRICTIONS {
        assert!(section.contains(setting), "missing {setting}");
    }
    assert!(readme.contains(BLOCK_BOTH));
    assert!(readme.contains("/docs/hosts/#codex-tool-approvals"));
}
