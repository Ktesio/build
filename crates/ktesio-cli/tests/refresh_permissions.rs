//! An MCP command repair must keep the repo's permission choices.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const CODEX: &str = ".codex/config.toml";
const STAMP: &str = ".ktesio/installed";

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ktb-permissions-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let r = Self(dir);
        fs::create_dir(r.0.join("home")).unwrap();
        fs::create_dir_all(r.0.join("repo/.codex")).unwrap();
        r.git(&["init", "-q"]);
        r.write("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .current_dir(self.0.join("repo"))
            .env("HOME", self.0.join("home"))
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.0.join("repo").join(path), text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join("repo").join(path)).unwrap()
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ktb"))
            .current_dir(self.0.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.0.join("home"))
            .env("KTESIO_HOME", self.0.join("kh"))
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}", self.0.join("index").display()),
            )
            .env(
                "KTESIO_RELEASES_ENDPOINT",
                format!("file://{}", self.0.join("rel").display()),
            )
            .stdin(Stdio::null())
            .args(args)
            .arg("--json")
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        assert!(out.status.success(), "{args:?}: {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const RESTRICTED: &str = r#"# shared config
[mcp_servers.ktesio] # local
command  = "ktb" # use PATH
args = [
    "mcp", # subcommand
] # keep this
default_tools_approval_mode = "prompt" # team policy
disabled_tools = ["verify", "record"]
tool_timeout_sec = 120
startup_timeout_sec = 15
future_option = { mode = "strict" }

[mcp_servers.ktesio.tools.plan]
approval_mode = "prompt"

[mcp_servers.other]
command = "different"
"#;

/// int-b13xm0#ac1
#[test]
fn init_keeps_policy_and_repairs_only_the_launch_fields() {
    let r = Repo::new("codex");
    let want = RESTRICTED.replace('\n', "\r\n");
    let stale = want
        .replace("\"ktb\"", "\"ktesio\"")
        .replace("\"mcp\"", "\"serve\"");
    r.write(CODEX, &stale);
    r.ok(&["init", "--host", "codex", "--dry-run"]);
    assert_eq!(r.read(CODEX), stale);
    r.ok(&["init", "--host", "codex"]);
    assert_eq!(r.read(CODEX), want);
    r.ok(&["init"]);
    assert_eq!(r.read(CODEX), want);
}

/// int-b13xm0#ac1
#[test]
fn removing_obsolete_arguments_keeps_comments_inside_the_array() {
    let r = Repo::new("args");
    r.write(
        CODEX,
        r#"[mcp_servers.ktesio]
command = 'ktb'
args = [
    "mcp", # subcommand
    "--old", # old flag
]
enabled = false
"#,
    );
    r.ok(&["init", "--host", "codex"]);
    let got = r.read(CODEX);
    for part in [
        "command = 'ktb'",
        "# subcommand",
        "# old flag",
        "enabled = false",
    ] {
        assert!(got.contains(part), "{got}");
    }
    assert!(!got.contains("--old") && !got.contains("approval"), "{got}");
    r.ok(&["init"]);
    assert_eq!(r.read(CODEX), got);
}

/// int-b13xm0#ac1
#[test]
fn update_runs_init_and_preserves_the_restrictions() {
    let r = Repo::new("update");
    r.ok(&["init", "--host", "codex"]);
    r.write(CODEX, &RESTRICTED.replace("\"ktb\"", "\"ktesio\""));
    r.write(STAMP, "0.0.1 00000000\n");
    // Make the running binary the latest release, without a network or install.
    fs::create_dir_all(r.0.join("index/kt/es")).unwrap();
    fs::write(
        r.0.join("index/kt/es/ktesio-build"),
        format!(
            "{}\n",
            json!({"name":"ktesio-build","vers":env!("CARGO_PKG_VERSION"),"yanked":false})
        ),
    )
    .unwrap();
    let v = r.ok(&["update", "--init"]);
    assert!(v["repo"].get("error").is_none(), "{v}");
    assert!(r.read(STAMP).starts_with(env!("CARGO_PKG_VERSION")), "{v}");
    assert_eq!(r.read(CODEX), RESTRICTED);
}

/// int-b13xm0#ac2
#[test]
fn only_a_new_entry_gets_blanket_approval() {
    let r = Repo::new("approval");
    r.ok(&["init", "--host", "codex"]);
    let fresh = r.read(CODEX);
    let approval = "default_tools_approval_mode = \"approve\"\n";
    assert!(fresh.contains(approval), "{fresh}");
    r.ok(&["init"]);
    assert_eq!(r.read(CODEX), fresh);
    let edited = fresh.replace(approval, "");
    r.write(CODEX, &edited);
    r.ok(&["init", "--host", "codex"]);
    assert_eq!(r.read(CODEX), edited);

    r.git(&["add", "-f", CODEX]);
    r.git(&["commit", "-qm", "configure Codex"]);
    r.git(&["rm", "-q", CODEX]);
    r.git(&["commit", "-qm", "remove Codex config"]);
    r.ok(&["init"]);
    assert!(!r.0.join("repo").join(CODEX).exists());
}

/// int-b13xm0#ac1, int-b13xm0#ac2
#[test]
fn inline_server_with_no_approval_setting_keeps_it_absent() {
    let r = Repo::new("inline");
    let text =
        "mcp_servers = { ktesio = { command = 'old', disabled_tools = ['record'] } } # ours\n";
    r.write(CODEX, text);
    r.ok(&["init", "--host", "codex"]);
    let got = r.read(CODEX);
    assert!(
        got.contains("command = \"ktb\"") && got.contains("args = [\"mcp\"]"),
        "{got}"
    );
    assert!(
        got.contains("disabled_tools = ['record']") && got.contains("# ours"),
        "{got}"
    );
    assert!(!got.contains("approval"), "{got}");
    r.ok(&["init"]);
    assert_eq!(r.read(CODEX), got);
}

/// int-b13xm0#ac3
#[test]
fn json_hosts_keep_options_and_leave_current_files_byte_identical() {
    let r = Repo::new("json");
    let files = [".mcp.json", ".agents/mcp.json"];
    let mut doc = json!({"theme":"dark", "mcpServers":{
        "other":{"command":"other"},
        "ktesio":{"type":"stdio","command":"ktesio","args":["old","--flag"],
                  "disabled":true,"autoApprove":[],"disabledTools":["plan"],
                  "env":{"MODE":"test"},"timeout":42,"future":{"k":true}}
    }});
    fs::create_dir(r.0.join("repo/.agents")).unwrap();
    for path in files {
        r.write(path, &doc.to_string());
    }
    r.ok(&["init", "--host", "claude,copilot,zcode"]);
    doc["mcpServers"]["ktesio"]["command"] = json!("ktb");
    doc["mcpServers"]["ktesio"]["args"] = json!(["mcp"]);
    for path in files {
        assert_eq!(serde_json::from_str::<Value>(&r.read(path)).unwrap(), doc);
        r.write(path, &doc.to_string());
    }
    r.ok(&["init"]);
    for path in files {
        assert_eq!(r.read(path), doc.to_string());
    }
}

/// int-b13xm0#ac1, int-b13xm0#ac3
#[test]
fn unexpected_transports_and_invalid_entries_are_never_overwritten() {
    let r = Repo::new("invalid");
    for (host, path, text) in [
        (
            "codex",
            CODEX,
            "[mcp_servers.ktesio]\nurl = 'https://example.org'\n",
        ),
        ("codex", CODEX, "[mcp_servers]\nktesio = false\n"),
        ("codex", CODEX, "[mcp_servers.ktesio]\nargs = [1]\n"),
        (
            "claude",
            ".mcp.json",
            r#"{"mcpServers":{"ktesio":{"type":"sse"}}}"#,
        ),
        (
            "claude",
            ".mcp.json",
            r#"{"mcpServers":{"ktesio":{"url":"https://example.org"}}}"#,
        ),
        ("claude", ".mcp.json", r#"{"mcpServers":{"ktesio":null}}"#),
        (
            "claude",
            ".mcp.json",
            r#"{"mcpServers":{"ktesio":{"command":false}}}"#,
        ),
    ] {
        r.write(path, text);
        let out = r.run(&["init", "--host", host]);
        assert_eq!(out.status.code(), Some(3), "{text}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(path),
            "{out:?}"
        );
        assert_eq!(r.read(path), text);
    }
}

/// int-b13xm0#ac2: removing only the server must not restore approval.
#[test]
fn refresh_keeps_a_removed_entry_beside_another_server() {
    let r = Repo::new("removed-entry");
    let other = "[mcp_servers.other]\ncommand = \"other\"\n";
    r.write(CODEX, other);
    r.ok(&["init", "--host", "codex"]);
    let fresh = r.read(CODEX);
    assert!(fresh.contains("default_tools_approval_mode = \"approve\""));
    assert!(fresh.contains(other));
    r.git(&["add", "-f", CODEX]);
    r.git(&["commit", "-qm", "configure Codex"]);
    r.write(CODEX, other);
    r.git(&["commit", "-qam", "remove just the Ktesio server"]);
    r.ok(&["init"]);
    assert_eq!(r.read(CODEX), other);
    r.write(STAMP, "0.0.1 00000000\n");
    fs::create_dir_all(r.0.join("index/kt/es")).unwrap();
    fs::write(
        r.0.join("index/kt/es/ktesio-build"),
        format!(
            "{}\n",
            json!({"name":"ktesio-build","vers":env!("CARGO_PKG_VERSION"),"yanked":false})
        ),
    )
    .unwrap();
    let v = r.ok(&["update", "--init"]);
    assert!(v["repo"].get("error").is_none(), "{v}");
    assert_eq!(r.read(CODEX), other);
    // A withdrawn version's stamp is set aside while update runs init.
    r.write(STAMP, "98.0.0 00000000\n");
    let index = r.0.join("index/kt/es/ktesio-build");
    let releases = fs::read_to_string(&index).unwrap();
    fs::write(
        index,
        format!(
            "{releases}{}\n",
            json!({"name":"ktesio-build","vers":"98.0.0","yanked":true})
        ),
    )
    .unwrap();
    let v = r.ok(&["update", "--init"]);
    assert!(v["repo"].get("error").is_none(), "{v}");
    assert!(r.read(STAMP).starts_with(env!("CARGO_PKG_VERSION")), "{v}");
    assert_eq!(r.read(CODEX), other);
    r.ok(&["init", "--host", "codex"]);
    assert_eq!(r.read(CODEX), fresh);
}
