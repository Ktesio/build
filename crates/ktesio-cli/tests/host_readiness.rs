//! Exercise the real init, doctor and refresh with isolated host homes and a local index.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const KTB: &str = env!("CARGO_BIN_EXE_ktb");
const ENTRY: &str = ".codex/config.toml";

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str, host: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ktb-ready-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let r = Self(dir);
        for sub in ["repo", "home", "bin", "index/kt/es"] {
            fs::create_dir_all(r.0.join(sub)).unwrap();
        }
        fs::write(
            r.0.join("index/kt/es/ktesio-build"),
            format!(
                "{{\"name\":\"ktesio-build\",\"vers\":\"{}\",\"yanked\":false}}\n",
                env!("CARGO_PKG_VERSION")
            ),
        )
        .unwrap();
        r.git(&["init", "-q"]);
        fs::write(r.0.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r.json(&["init", "--host", host]);
        r
    }

    fn run(&self, bin: &str, args: &[&str]) -> String {
        let path = format!(
            "{}/bin:{}:/usr/bin:/bin",
            self.0.display(),
            Path::new(KTB).parent().unwrap().display()
        );
        let o = Command::new(bin)
            .args(args)
            .current_dir(self.0.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.0.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .env("KTESIO_HOME", self.0.join("kh"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}/index", self.0.display()),
            )
            .output()
            .unwrap();
        assert!(o.status.success(), "{bin} {args:?}: {o:?}");
        String::from_utf8(o.stdout).unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        let mut a = vec![
            "-c",
            "user.name=test",
            "-c",
            "user.email=t@example.org",
            "-c",
            "commit.gpgsign=false",
        ];
        a.extend(args);
        self.run("git", &a).trim().to_owned()
    }

    fn json(&self, args: &[&str]) -> Value {
        let mut a = args.to_vec();
        a.push("--json");
        serde_json::from_str(&self.run(KTB, &a)).unwrap()
    }

    fn terminal(&self, args: &str) -> String {
        if cfg!(target_os = "macos") {
            let mut a = vec!["-q", "/dev/null", KTB];
            a.extend(args.split_whitespace());
            self.run("script", &a)
        } else {
            self.run("script", &["-qec", &format!("ktb {args}"), "/dev/null"])
        }
    }

    fn stale(&self) {
        fs::write(self.0.join("repo/.ktesio/installed"), "0.0.1 00000000\n").unwrap();
    }

    fn trust_codex(&self) {
        let cfg = self.0.join("home/.codex/config.toml");
        fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        let trust = format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            self.0.join("repo").canonicalize().unwrap().display()
        );
        fs::write(cfg, trust).unwrap();
    }

    fn ready_codex(name: &str) -> Self {
        let r = Self::new(name, "codex");
        exe::write_exe(r.0.join("bin/codex"), "#!/bin/sh\necho codex 1.0\n");
        r.trust_codex();
        r.json(&["init", "--yes"]);
        assert_eq!(host(&r.json(&["doctor"]), "codex")["ready"], true);
        r
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn host<'a>(v: &'a Value, key: &str) -> &'a Value {
    assert_eq!(v["ok"], true);
    v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["host"] == key)
        .unwrap()
}

fn cap<'a>(h: &'a Value, name: &str) -> &'a Value {
    h["caps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap()
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn newly_detected_host_is_not_added_and_missing_cli_is_not_ready() {
    let r = Repo::new("new", "claude");
    exe::write_exe(r.0.join("bin/codex"), "#!/bin/sh\necho codex 1.0\n");
    let init = r.json(&["init"]);
    assert!(
        init["not_added"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["host"] == "codex")
    );
    let v = r.json(&["doctor"]);
    let c = host(&v, "codex");
    assert_eq!(cap(c, "installed")["state"], "no");
    assert_eq!(
        cap(c, "tier profiles")["fallback"],
        "run `ktb init --host codex`"
    );
    assert_eq!(c["ready"], false);
    assert!(!c.to_string().contains("--yes"));
    let claude = host(&v, "claude");
    assert_eq!(cap(claude, "cli")["state"], "no");
    assert_eq!(claude["ready"], false);
    assert!(!r.0.join("repo").join(ENTRY).exists());
    exe::write_exe(r.0.join("bin/claude"), "#!/bin/sh\necho claude 1.0\n");
    let v = r.json(&["doctor"]);
    let claude = host(&v, "claude");
    assert_eq!(cap(claude, "token usage")["state"], "partial");
    assert_eq!(claude["ready"], true);
    let shown = r.terminal("doctor");
    assert!(
        shown.contains("ready   yes") && shown.contains("ready   no"),
        "{shown}"
    );
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn committed_deletion_has_its_own_remedy_even_during_refresh() {
    let r = Repo::new("deleted", "codex");
    r.json(&["init", "--yes"]);
    r.git(&["add", ENTRY]);
    r.git(&["commit", "-qm", "install"]);
    r.git(&["rm", "-q", ENTRY]);
    r.git(&["commit", "-qm", "opt out"]);
    let hash = r.git(&["rev-parse", "--short", "HEAD"]);
    r.stale();
    let shown = r.terminal("update --dry-run --init");
    assert!(
        shown.contains(ENTRY) && shown.contains(&hash) && !shown.contains("--yes"),
        "{shown}"
    );
    let v = r.json(&["update", "--init"]);
    let repo = &v["repo"];
    assert_eq!(repo["skipped"], 1, "{v}");
    let skip = &repo["skips"][0];
    assert_eq!(skip["path"], ENTRY);
    let note = skip["note"].as_str().unwrap();
    assert!(note.contains(&hash) && note.contains("ktb init --host codex"));
    assert!(!repo.to_string().contains("--yes"));
    assert!(!r.0.join("repo").join(ENTRY).exists());
    let v = r.json(&["doctor"]);
    let c = host(&v, "codex");
    assert_eq!(c["ready"], false);
    assert!(
        cap(c, "mcp client")["how"]
            .as_str()
            .unwrap()
            .contains(&hash)
    );
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn declined_profiles_and_project_trust_are_separate_from_each_other() {
    let r = Repo::new("consent", "codex");
    exe::write_exe(r.0.join("bin/codex"), "#!/bin/sh\necho codex 1.0\n");
    r.stale();
    let v = r.json(&["update", "--dry-run"]);
    assert_eq!(v["repo"]["skipped"], 3);
    let skips = v["repo"]["skips"].as_array().unwrap();
    assert_eq!(skips.len(), 3);
    assert!(
        skips
            .iter()
            .all(|s| s["note"].as_str().unwrap().contains("user-level"))
    );
    let shown = r.terminal("update --init");
    assert!(
        shown.contains("ktb init --yes") && shown.contains("ktb-fast.config.toml"),
        "{shown}"
    );
    assert!(!r.0.join("home/.codex/ktb-fast.config.toml").exists());
    // Trust alone cannot supply the profiles whose installation was declined.
    r.trust_codex();
    let v = r.json(&["doctor"]);
    let c = host(&v, "codex");
    assert_eq!(cap(c, "mcp client")["state"], "yes");
    assert_eq!(cap(c, "tier profiles")["state"], "partial");
    assert_eq!(c["ready"], false);
    r.json(&["init", "--yes"]);
    assert_eq!(host(&r.json(&["doctor"]), "codex")["ready"], true);
    fs::write(r.0.join("home/.codex/config.toml"), "").unwrap();
    let v = r.json(&["doctor"]);
    let c = host(&v, "codex");
    assert_eq!(cap(c, "tier profiles")["state"], "yes");
    assert_eq!(cap(c, "mcp client")["state"], "partial");
    assert_eq!(c["ready"], false);
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn claude_and_copilot_require_an_enabled_stdio_mcp_launch() {
    check_json_launch(".mcp.json", &["claude", "copilot"]);
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn zcode_requires_an_enabled_stdio_mcp_launch() {
    check_json_launch(".agents/mcp.json", &["zcode"]);
}

fn check_json_launch(file: &str, hosts: &[&str]) {
    let r = Repo::new(hosts[0], &hosts.join(","));
    for key in hosts {
        exe::write_exe(r.0.join("bin").join(key), "#!/bin/sh\necho 1.0\n");
    }
    let path = r.0.join("repo").join(file);
    let installed = r.json(&["doctor"]);
    for key in hosts {
        assert_eq!(host(&installed, key)["ready"], true, "{key}");
    }
    for (mut entry, reason, fallback) in [
        (
            json!({"type":"stdio","args":["mcp"],"enabled":true,"disabled":false}),
            "",
            "",
        ),
        (json!({"transport":"local","args":["mcp"]}), "", ""),
        (json!({"args":["status"]}), "args", "ktb init"),
        (json!({}), "args", "ktb init"),
        (json!({"args":["mcp","--old"]}), "args", "ktb init"),
        (json!({"args":"mcp"}), "args", "fix"),
        (json!({"args":["mcp"],"enabled":"false"}), "enabled", "fix"),
        (json!({"args":["mcp"],"type":"sse"}), "type", "stdio"),
        (
            json!({"args":["mcp"],"transport":"http"}),
            "transport",
            "stdio",
        ),
        (
            json!({"args":["mcp"],"url":"https://example.org"}),
            "url",
            "stdio",
        ),
        (json!({"args":["mcp"],"enabled":false}), "disabled", "CLI"),
        (json!({"args":["mcp"],"disabled":true}), "disabled", "CLI"),
    ] {
        entry["command"] = json!("ktb");
        entry["disabledTools"] = json!(["plan"]);
        let text = json!({"mcpServers":{"ktesio":entry}}).to_string();
        fs::write(&path, &text).unwrap();
        let report = r.json(&["doctor"]);
        for key in hosts {
            let h = host(&report, key);
            let mcp = cap(h, "mcp client");
            let ready = reason.is_empty();
            assert_eq!(h["ready"], ready, "{key} {text}: {mcp}");
            assert_eq!(mcp["state"], if ready { "yes" } else { "no" });
            let how = mcp["how"].as_str().unwrap();
            assert!(how.contains(file) && how.contains(reason), "{mcp}");
            if !ready {
                assert!(
                    mcp["fallback"].as_str().unwrap().contains(fallback),
                    "{mcp}"
                );
                assert!(!mcp.to_string().contains("--yes"));
            }
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        if entry["disabled"] == true {
            let shown = r.terminal("doctor");
            assert!(
                shown.contains("disabled") && !shown.contains("--yes"),
                "{shown}"
            );
        }
    }
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn trusted_codex_still_respects_a_disabled_server() {
    let r = Repo::ready_codex("disabled");
    let entry = r.0.join("repo").join(ENTRY);
    let disabled = fs::read_to_string(&entry).unwrap() + "\nenabled = false\n";
    fs::write(&entry, &disabled).unwrap();
    r.json(&["init"]);
    let v = r.json(&["doctor"]);
    let c = host(&v, "codex");
    assert_eq!(c["ready"], false);
    let mcp = cap(c, "mcp client");
    assert_eq!(mcp["state"], "no");
    assert!(mcp["how"].as_str().unwrap().contains("enabled = false"));
    assert!(mcp["fallback"].as_str().unwrap().contains("CLI"));
    let shown = r.terminal("doctor");
    assert!(
        shown.contains("enabled = false") && !shown.contains("--yes"),
        "{shown}"
    );
    assert_eq!(fs::read_to_string(entry).unwrap(), disabled);
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn trusted_codex_requires_the_mcp_arguments() {
    let r = Repo::ready_codex("args");
    let entry = r.0.join("repo").join(ENTRY);
    for args in ["args = ['status']", "args = ['mcp', '--old']", ""] {
        let text = format!("[mcp_servers.ktesio]\ncommand = 'ktb'\n{args}\n");
        fs::write(&entry, &text).unwrap();
        let v = r.json(&["doctor"]);
        let c = host(&v, "codex");
        assert_eq!(c["ready"], false, "{args}");
        let mcp = cap(c, "mcp client");
        assert_eq!(mcp["state"], "no");
        assert!(mcp["how"].as_str().unwrap().contains("args"));
        assert!(mcp["fallback"].as_str().unwrap().contains("ktb init"));
        assert!(!c.to_string().contains("--yes"));
        assert_eq!(fs::read_to_string(&entry).unwrap(), text);
    }
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn codex_profiles_must_match_repo_tiers_and_can_keep_manual_settings() {
    let r = Repo::ready_codex("profiles");
    let path = r.0.join("home/.codex/ktb-fast.config.toml");
    let config = r.0.join("repo/ktesio.toml");
    fs::write(
        config,
        "[index]\nmodel = 'off'\n[tiers.codex]\n\
        fast = { model = 'pinned', effort = 'medium' }\n\
        balanced = { model = 'default', effort = 'medium' }\n\
        deep = { model = 'default', effort = 'high' }\n",
    )
    .unwrap();
    for text in [
        "model = 'other'\nmodel_reasoning_effort = 'medium'",
        "model = 'pinned'\nmodel_reasoning_effort = 'low'",
        "model = 'pinned'\nmodel_reasoning_effort = 'medium'\n[broken",
    ] {
        fs::write(&path, text).unwrap();
        let v = r.json(&["doctor"]);
        let c = host(&v, "codex");
        assert_eq!(c["ready"], false, "{text}");
        let profiles = cap(c, "tier profiles");
        assert_eq!(profiles["state"], "partial");
        let how = profiles["how"].as_str().unwrap();
        assert!(how.contains("fast") && how.contains("mismatched"), "{how}");
        assert!(!profiles.to_string().contains("--yes"));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
    let manual = "model = 'pinned'\nmodel_reasoning_effort = 'medium'\n[custom]\nkeep = true";
    fs::write(&path, manual).unwrap();
    assert_eq!(host(&r.json(&["doctor"]), "codex")["ready"], true);
    assert_eq!(fs::read_to_string(&path).unwrap(), manual);
    fs::remove_file(path).unwrap();
    let v = r.json(&["doctor"]);
    let c = host(&v, "codex");
    assert_eq!(c["ready"], false);
    let profiles = cap(c, "tier profiles");
    let how = profiles["how"].as_str().unwrap();
    assert!(how.contains("Missing") && how.contains("fast"), "{how}");
    assert!(
        profiles["fallback"]
            .as_str()
            .unwrap()
            .contains("user-level")
    );
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn an_uneditable_opencode_entry_needs_manual_repair_without_consent_flags() {
    let r = Repo::new("manual", "opencode");
    let path = ".opencode/opencode.json";
    fs::write(r.0.join("repo").join(path), "{bad").unwrap();
    r.stale();
    let shown = r.terminal("update --init");
    assert!(
        shown.contains(path) && shown.contains("add mcp.servers.ktesio by hand"),
        "{shown}"
    );
    assert!(!shown.contains("--yes"));
    assert_eq!(
        fs::read_to_string(r.0.join("repo").join(path)).unwrap(),
        "{bad"
    );
}

/// int-tp7b8n#ac2
#[test]
fn setup_guide_checks_the_host_in_json_within_budget() {
    let guide = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/static/install.md"
    ))
    .unwrap();
    assert!(ktesio_model::est_tokens(&guide) <= 1100);
    assert!(!guide.contains("Get explicit approval before adding it"));
    for term in [
        "ktb init --json",
        "ktb doctor --json",
        "hosts",
        "caps",
        "mcp client",
        "tier profiles",
    ] {
        assert!(guide.contains(term), "missing {term}");
    }
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn trusted_codex_distinguishes_manual_repairs_from_stale_arguments() {
    let r = Repo::ready_codex("transport");
    let entry = r.0.join("repo").join(ENTRY);
    for (fields, reason) in [
        (
            "command='ktb'\nargs=['mcp']\nurl='https://invalid.example/private'",
            "url",
        ),
        ("command='ktb'\nargs=['mcp']\ntransport='http'", "transport"),
        ("command='ktb'\nargs='mcp'", "args"),
        ("command='ktb'\nargs=['mcp', 1]", "args"),
        ("command=false\nargs=['mcp']", "command"),
        ("command='ktb'\nargs=['mcp']\ntype='stdio'", ""),
        ("command='ktb'\nargs=['mcp']\ntransport='local'", ""),
    ] {
        let text = format!("[mcp_servers.ktesio]\n{fields}\n");
        fs::write(&entry, &text).unwrap();
        let v = r.json(&["doctor"]);
        let c = host(&v, "codex");
        assert_eq!(c["ready"], reason.is_empty(), "{fields}");
        if !reason.is_empty() {
            let mcp = cap(c, "mcp client");
            assert_eq!(mcp["state"], "no");
            assert!(mcp["how"].as_str().unwrap().contains(reason), "{mcp}");
            assert!(mcp["fallback"].as_str().unwrap().contains("fix"), "{mcp}");
            assert!(!mcp.to_string().contains("private"));
        }
        assert_eq!(fs::read_to_string(&entry).unwrap(), text);
    }
}

/// int-tp7b8n#ac1 int-tp7b8n#ac2
#[test]
fn opencode_needs_the_local_mcp_command() {
    let r = Repo::new("opencode-launch", "opencode");
    exe::write_exe(r.0.join("bin/opencode"), "#!/bin/sh\necho 2.0.0\n");
    let file = r.0.join("repo/.opencode/opencode.json");
    for (kind, args, current) in [
        ("local", json!(["ktb", "mcp"]), true),
        ("local", json!(["ktb", "status"]), false),
        ("remote", json!(["ktb", "mcp"]), false),
        ("local", json!(["ktb"]), false),
    ] {
        let text = json!({"mcp":{"servers":{"ktesio":{"type":kind,"command":args}}}}).to_string();
        fs::write(&file, &text).unwrap();
        let v = r.json(&["doctor"]);
        let h = host(&v, "opencode");
        let mcp = cap(h, "mcp client");
        assert_eq!(mcp["state"], if current { "yes" } else { "no" }, "{text}");
        if !current {
            assert_eq!(h["ready"], false);
            assert!(mcp["how"].as_str().unwrap().contains("local"));
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
}
