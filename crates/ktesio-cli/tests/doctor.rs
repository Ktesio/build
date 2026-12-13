//! `ktb doctor` and host detection end to end: the real binary in a temp
//! repo with an isolated HOME, PATH and apps folder. Each host is installed,
//! then broken one part at a time, and the row's state and fallback follow.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let dir = std::env::temp_dir().join(format!("ktesio-doctor-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        Sandbox { dir }
    }
    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn bin(&self) -> PathBuf {
        self.dir.join("bin")
    }
    /// The default PATH: the folder holding `ktb`, then the sandbox's `bin`.
    fn path(&self) -> String {
        let ktb = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        format!("{}:{}", ktb.display(), self.bin().display())
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .current_dir(self.repo())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", self.path())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut c = self.cmd(args);
        for (k, v) in env {
            c.env(k, v);
        }
        c.output().unwrap()
    }
    fn init(&self, hosts: &str) -> Value {
        let o = self.run(&["init", "--host", hosts, "--json"], &[]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// `ktb doctor --json` with extra env: the reply and the exit code.
    fn doctor(&self, env: &[(&str, &str)]) -> (Value, i32) {
        let o = self.run(&["doctor", "--json"], env);
        let v = serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stderr)));
        (v, o.status.code().unwrap())
    }
    /// `ktb doctor` at a terminal: the human report only prints to a TTY, so
    /// `script` gives it a pseudo-terminal. The text and the exit code.
    fn human(&self, env: &[(&str, &str)]) -> (String, i32) {
        let ktb = env!("CARGO_BIN_EXE_ktb");
        let base = self.cmd(&[]);
        let mut script = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            script.args(["-q", "/dev/null", ktb, "doctor"]);
        } else {
            script.args(["-qec", &format!("'{ktb}' doctor"), "/dev/null"]);
        }
        script
            .current_dir(self.repo())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .envs(base.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            script.env(k, v);
        }
        let o = script.output().unwrap();
        // The pty turns \n into \r\n, and macOS `script` echoes the ^D it
        // sends when stdin ends.
        let text = String::from_utf8_lossy(&o.stdout)
            .replace("\r\n", "\n")
            .replace("^D", "")
            .replace('\u{8}', "");
        (text, o.status.code().unwrap())
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.repo().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.repo().join(rel)).unwrap()
    }
    /// A stand-in host CLI in the sandbox's `bin`: a shell script.
    fn fake(&self, name: &str, body: &str) {
        let p = self.bin().join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn host<'a>(v: &'a Value, key: &str) -> &'a Value {
    v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["host"] == key)
        .unwrap_or_else(|| panic!("no host {key}: {v}"))
}

fn find<'a>(rows: &'a Value, name: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no row {name}: {rows}"))
}

fn cap<'a>(h: &'a Value, name: &str) -> &'a Value {
    find(&h["caps"], name)
}

fn own<'a>(v: &'a Value, name: &str) -> &'a Value {
    find(&v["ktesio"], name)
}

fn how(row: &Value) -> &str {
    row["how"].as_str().unwrap()
}

fn fallback(row: &Value) -> &str {
    row["fallback"].as_str().unwrap_or("")
}

/// Set the `ktesio` MCP entry's command in a JSON MCP file.
fn set_mcp_cmd(s: &Sandbox, rel: &str, cmd: &str) {
    let mut v: Value = serde_json::from_str(&s.read(rel)).unwrap();
    v["mcpServers"]["ktesio"]["command"] = Value::from(cmd);
    s.put(rel, &v.to_string());
}

#[test]
fn no_repo_and_no_host_reads_as_problems() {
    let s = Sandbox::new("empty");
    let (text, code) = s.human(&[]);
    assert_eq!(code, 3, "{text}");
    assert!(text.contains("(no repo)"), "{text}");
    assert!(
        text.contains(
            "  no      config              no ktesio.toml here or above  -> run `ktb init`"
        ),
        "{text}"
    );
    assert!(
        text.contains("no host found or configured; run `ktb init --host"),
        "{text}"
    );
    assert!(
        text.trim_end().ends_with("problems found (exit 3)"),
        "{text}"
    );
}

#[test]
fn human_report_shows_hosts_versions_and_fallbacks() {
    let s = Sandbox::new("human");
    s.fake("claude", "echo 'claude 9.9.9 (stand-in)'");
    s.fake("codex", "exit 0");
    s.init("claude,codex");
    let (text, code) = s.human(&[("CLAUDECODE", "1")]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\nClaude Code  (running here)\n"), "{text}");
    assert!(text.contains("\nCodex\n"), "{text}");
    assert!(text.contains("  tiers   fast haiku/low"), "{text}");
    assert!(
        text.contains("  yes     cli                 claude 9.9.9 (stand-in)\n"),
        "{text}"
    );
    // A CLI that prints nothing for --version is there, but partial.
    assert!(text.contains("gave no version"), "{text}");
    // Partial rows carry their fallback; yes rows never do.
    assert!(
        text.contains("  partial token usage")
            && text.contains("-> numbers estimated from pack sizes and labelled"),
        "{text}"
    );
    assert!(
        text.lines()
            .filter(|l| l.starts_with("  yes "))
            .all(|l| !l.contains("  -> ")),
        "{text}"
    );
    assert!(text.trim_end().ends_with("ok"), "{text}");

    let (v, code) = s.doctor(&[("CLAUDECODE", "1")]);
    assert_eq!(code, 0);
    assert_eq!(v["ok"], true);
    let claude = host(&v, "claude");
    assert_eq!(claude["version"], "claude 9.9.9 (stand-in)");
    assert_eq!(cap(claude, "cli")["state"], "yes");
    let codex = host(&v, "codex");
    assert!(codex["version"].is_null());
    assert_eq!(cap(codex, "cli")["state"], "partial");
    assert!(
        how(cap(codex, "cli")).ends_with("codex gave no version"),
        "{codex}"
    );
}

#[test]
fn copilot_rows_follow_its_files() {
    let s = Sandbox::new("copilot");
    s.fake("copilot", "echo 1.0.40");
    s.init("copilot");
    let (v, _) = s.doctor(&[]);
    let c = host(&v, "copilot");
    assert_eq!(c["version"], "1.0.40");
    assert!(c["tiers"].as_str().unwrap().contains("fast default/low"));
    assert_eq!(cap(c, "cli")["state"], "yes");
    assert_eq!(cap(c, "skills")["state"], "yes");
    assert_eq!(cap(c, "mcp client")["state"], "yes");
    assert_eq!(how(cap(c, "mcp client")), ".mcp.json (workspace)");
    let agents = cap(c, "tier agents");
    assert_eq!(agents["state"], "yes");
    assert!(how(agents).ends_with(" in .github/agents/"), "{agents}");
    // Rows from the static table.
    assert_eq!(cap(c, "subagents")["state"], "partial");
    assert!(how(cap(c, "subagents")).contains(".github/agents/"));
    assert_eq!(cap(c, "per-task model")["state"], "partial");
    assert_eq!(
        fallback(cap(c, "per-task model")),
        "routing is advice inside a live session"
    );
    assert_eq!(how(cap(c, "headless runs")), "copilot -p");
    assert!(how(cap(c, "token usage")).contains("premium requests"));

    std::fs::remove_file(s.repo().join(".github/agents/ktb-fast.agent.md")).unwrap();
    set_mcp_cmd(&s, ".mcp.json", "node");
    let (v, _) = s.doctor(&[]);
    let c = host(&v, "copilot");
    let agents = cap(c, "tier agents");
    assert_eq!(agents["state"], "partial");
    assert!(how(agents).contains(" of "), "{agents}");
    assert_eq!(fallback(agents), "run `ktb init`");
    let mcp = cap(c, "mcp client");
    assert_eq!(mcp["state"], "no");
    assert_eq!(how(mcp), ".mcp.json starts `node`, not `ktb`");
    assert_eq!(fallback(mcp), "run `ktb init`");
}

#[test]
fn zcode_is_found_in_the_apps_folder_and_its_rows_follow_its_files() {
    let s = Sandbox::new("zcode");
    // No `zcode` on PATH: the CLI bundled in the app is found instead.
    let cjs = s
        .dir
        .join("apps/ZCode.app/Contents/Resources/glm/zcode.cjs");
    std::fs::create_dir_all(cjs.parent().unwrap()).unwrap();
    std::fs::write(&cjs, "// stand-in\n").unwrap();
    s.init("zcode");
    let (v, _) = s.doctor(&[]);
    let z = host(&v, "zcode");
    let cli = cap(z, "cli");
    assert_eq!(cli["state"], "partial", "{z}");
    assert!(how(cli).contains("zcode.cjs gave no version"), "{cli}");
    assert_eq!(cap(z, "mcp client")["state"], "yes");
    assert_eq!(how(cap(z, "mcp client")), ".agents/mcp.json");
    let agents = cap(z, "tier agents");
    assert_eq!(agents["state"], "yes");
    assert!(how(agents).ends_with(" in .zcode/agents/"), "{agents}");
    assert_eq!(cap(z, "parallel subagents")["state"], "yes");
    assert_eq!(how(cap(z, "parallel subagents")), "background agents");
    assert_eq!(how(cap(z, "headless runs")), "zcode -p --json");
    assert_eq!(
        fallback(cap(z, "per-task model")),
        "headless zcode -p has no model flag: one model per run"
    );

    std::fs::remove_file(s.repo().join(".zcode/agents/ktb-deep.md")).unwrap();
    set_mcp_cmd(&s, ".agents/mcp.json", "ktesio");
    let (v, _) = s.doctor(&[]);
    let z = host(&v, "zcode");
    assert_eq!(cap(z, "tier agents")["state"], "partial");
    assert!(how(cap(z, "tier agents")).ends_with(" in .zcode/agents/"));
    let mcp = cap(z, "mcp client");
    assert_eq!(mcp["state"], "no");
    assert_eq!(
        how(mcp),
        ".agents/mcp.json still starts `ktesio`, renamed to `ktb`"
    );
}

#[test]
fn a_zcode_home_folder_alone_lists_zcode_as_not_installed() {
    let s = Sandbox::new("zhome");
    s.init("claude");
    std::fs::create_dir_all(s.dir.join("home/.zcode")).unwrap();
    let (v, _) = s.doctor(&[]);
    let z = host(&v, "zcode");
    assert!(z["tiers"].is_null());
    assert_eq!(cap(z, "cli")["state"], "no");
    assert_eq!(how(cap(z, "cli")), "`zcode` not on PATH");
    let inst = cap(z, "installed");
    assert_eq!(inst["state"], "no");
    assert_eq!(fallback(inst), "run `ktb init --host zcode`");
}

#[test]
fn codex_trust_is_read_from_the_codex_home() {
    let s = Sandbox::new("codex");
    std::fs::create_dir_all(s.dir.join("home/.codex")).unwrap();
    let o = s.run(&["init", "--host", "codex", "--yes", "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let mcp_state = |env: &[(&str, &str)]| {
        let (v, _) = s.doctor(env);
        let c = host(&v, "codex");
        (
            cap(c, "mcp client")["state"].as_str().unwrap().to_string(),
            how(cap(c, "mcp client")).to_string(),
            cap(c, "tier profiles").clone(),
        )
    };
    let cfg = s.dir.join("home/.codex/config.toml");
    // Not TOML, then TOML with no projects: both read as untrusted.
    for text in ["[[[ not toml", "model = \"gpt-x\"\n"] {
        std::fs::write(&cfg, text).unwrap();
        let (st, h, profiles) = mcp_state(&[]);
        assert_eq!(st, "partial", "{text}");
        assert!(h.contains("project not trusted"), "{h}");
        assert_eq!(profiles["state"], "yes");
    }
    let root = s.repo().canonicalize().unwrap();
    std::fs::write(
        &cfg,
        format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            root.display()
        ),
    )
    .unwrap();
    let (st, h, _) = mcp_state(&[]);
    assert_eq!(st, "yes");
    assert_eq!(h, ".codex/config.toml, project trusted");

    // With no HOME there is no Codex home: untrusted, and no profiles found.
    let mut c = s.cmd(&["doctor", "--json"]);
    c.env_remove("HOME");
    let o = c.output().unwrap();
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let codex = host(&v, "codex");
    assert_eq!(cap(codex, "mcp client")["state"], "partial");
    let profiles = cap(codex, "tier profiles");
    assert_eq!(profiles["state"], "partial");
    assert_eq!(how(profiles), "0 of 3 in Codex home");
    assert_eq!(fallback(profiles), "run `ktb init --yes` (user-level)");
}

#[test]
fn ktesio_rows_follow_what_was_broken() {
    let s = Sandbox::new("broken");
    s.init("claude");
    let (v, code) = s.doctor(&[]);
    assert_eq!(code, 0);
    for n in [
        "config",
        "records",
        "cache ignored",
        "rules",
        "installed files",
    ] {
        assert_eq!(own(&v, n)["state"], "yes", "{n}: {v}");
    }
    let claude = host(&v, "claude");
    assert_eq!(cap(claude, "tier agents")["state"], "yes");
    assert!(
        claude["caps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["name"] != "rules import")
    );
    assert!(
        v["ktesio"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["name"] != "old names")
    );

    // Break every part at once; each row says so on its own.
    s.put("AGENTS.md", "# Notes\n\nNothing from Ktesio Build here.\n");
    std::fs::remove_file(s.repo().join(".ktesio/.gitignore")).unwrap();
    s.put(".ktesio/decisions/dec-zzzzzz.md", "not a record\n");
    let stamp = s.read(".ktesio/installed");
    let version = stamp.split_whitespace().next().unwrap().to_string();
    s.put(".ktesio/installed", &format!("{version} 00000000\n"));
    s.put("CLAUDE.md", "# Claude\n");
    std::fs::remove_file(s.repo().join(".claude/agents/ktb-fast.md")).unwrap();
    set_mcp_cmd(&s, ".mcp.json", "node");
    s.put(
        ".claude/agents/kb-fast.md",
        "---\nname: kb-fast\n---\nold\n",
    );

    let (v, code) = s.doctor(&[]);
    assert_eq!(code, 0, "none of these is critical");
    let rules = own(&v, "rules");
    assert_eq!(rules["state"], "no");
    assert!(how(rules).starts_with("no Ktesio Build block in AGENTS.md"));
    assert_eq!(fallback(rules), "run `ktb init`");
    let cache = own(&v, "cache ignored");
    assert_eq!(cache["state"], "no");
    assert_eq!(how(cache), ".ktesio/cache/ is not git-ignored");
    let records = own(&v, "records");
    assert_eq!(records["state"], "partial");
    assert!(how(records).contains("1 invalid"), "{records}");
    assert!(how(records).contains("dec-zzzzzz.md"), "{records}");
    assert_eq!(
        fallback(records),
        "invalid files are skipped; fix them by hand"
    );
    let installed = own(&v, "installed files");
    assert_eq!(installed["state"], "partial");
    assert!(
        how(installed).starts_with(&format!("not what ktb {version} installs")),
        "{installed}"
    );
    let old = own(&v, "old names");
    assert_eq!(old["state"], "partial");
    assert!(how(old).contains(".claude/agents/kb-fast.md"), "{old}");
    assert_eq!(fallback(old), "run `ktb init`; it removes them");

    let claude = host(&v, "claude");
    let import = cap(claude, "rules import");
    assert_eq!(import["state"], "no");
    assert_eq!(how(import), "CLAUDE.md does not import AGENTS.md");
    let agents = cap(claude, "tier agents");
    assert_eq!(agents["state"], "partial");
    assert!(how(agents).ends_with(" in .claude/agents/"), "{agents}");
    assert_eq!(fallback(agents), "run `ktb init`");
    let mcp = cap(claude, "mcp client");
    assert_eq!(mcp["state"], "no");
    assert_eq!(how(mcp), ".mcp.json starts `node`, not `ktb`");
}

#[test]
fn a_broken_config_is_critical() {
    let s = Sandbox::new("badcfg");
    s.init("claude");
    s.put("ktesio.toml", "[tiers\nnot = toml\n");
    let (v, code) = s.doctor(&[]);
    assert_eq!(code, 3);
    assert_eq!(v["ok"], false);
    let cfg = own(&v, "config");
    assert_eq!(cfg["state"], "no");
    assert_eq!(fallback(cfg), "fix ktesio.toml or delete it and rerun init");
    // No config, so no index rows; the repo's files still list Claude Code.
    assert!(
        v["ktesio"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["name"] != "index")
    );
    assert_eq!(cap(host(&v, "claude"), "installed")["state"], "no");
}

#[test]
fn other_workflows_are_named_with_where_bmad_keeps_documents() {
    let s = Sandbox::new("workflows");
    s.init("claude");
    // `_bmad/` with only customisations left is not BMAD installed.
    s.put("_bmad/custom/notes.md", "mine\n");
    let (v, _) = s.doctor(&[]);
    let w = own(&v, "other workflows");
    assert_eq!(w["state"], "yes", "{w}");
    assert_eq!(how(w), "none found");

    std::fs::create_dir_all(s.repo().join("_bmad/core")).unwrap();
    std::fs::create_dir_all(s.repo().join("_bmad-output/planning-artifacts")).unwrap();
    let (v, _) = s.doctor(&[]);
    let w = own(&v, "other workflows");
    assert_eq!(w["state"], "partial");
    assert!(
        how(w).starts_with("_bmad/ compete with the ktb skills"),
        "{w}"
    );
    assert!(
        how(w).contains("; BMAD documents in ")
            && how(w).contains("_bmad-output/planning-artifacts"),
        "{w}"
    );
    assert_eq!(fallback(w), "run /ktb-migrate, then remove or disable them");

    // A Claude Code plugin enabled for the user counts; a disabled one doesn't.
    let settings = s.dir.join("home/.claude/settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(
        &settings,
        r#"{"enabledPlugins":{"bmad-method@market":true,"speckit@other":false,"tidy@x":true}}"#,
    )
    .unwrap();
    std::fs::remove_dir_all(s.repo().join("_bmad")).unwrap();
    let (v, _) = s.doctor(&[]);
    let w = own(&v, "other workflows");
    assert_eq!(w["state"], "partial");
    assert_eq!(
        how(w),
        "Claude Code plugin bmad-method@market compete with the ktb skills"
    );
}

#[test]
fn ktb_missing_from_path_is_critical() {
    let s = Sandbox::new("nopath");
    s.init("claude");
    let only_bin = s.bin().display().to_string();
    s.fake("ktesio", "exit 0");
    let (v, code) = s.doctor(&[("PATH", &only_bin)]);
    assert_eq!(code, 3);
    assert_eq!(v["ok"], false);
    let p = own(&v, "on PATH");
    assert_eq!(p["state"], "no");
    assert!(
        how(p).starts_with("only the old `ktesio` at ")
            && how(p).ends_with("hosts now start `ktb mcp`"),
        "{p}"
    );
    assert_eq!(
        fallback(p),
        "install it on PATH: cargo install --path crates/ktesio-cli"
    );

    std::fs::remove_file(s.bin().join("ktesio")).unwrap();
    let (v, _) = s.doctor(&[("PATH", &only_bin)]);
    assert_eq!(
        how(own(&v, "on PATH")),
        "hosts start the MCP server as `ktb mcp`"
    );
    let (text, code) = s.human(&[("PATH", &only_bin)]);
    assert_eq!(code, 3);
    assert!(text.contains("  -> install it on PATH"), "{text}");
    assert!(
        text.trim_end().ends_with("problems found (exit 3)"),
        "{text}"
    );
}

#[test]
fn index_rows_read_the_cache() {
    let s = Sandbox::new("index");
    s.init("claude");
    let cfg = s.read("ktesio.toml");
    s.put("ktesio.toml", &format!("{cfg}\n[index]\nmodel = \"off\"\n"));
    s.put(
        "src/lib.rs",
        "/// Add two numbers.\npub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    );
    let (v, _) = s.doctor(&[]);
    let idx = own(&v, "index");
    assert_eq!(idx["state"], "no");
    assert_eq!(how(idx), "no index yet");

    let o = s.run(&["sync", "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let (v, code) = s.doctor(&[]);
    assert_eq!(code, 0);
    let idx = own(&v, "index");
    assert_eq!(idx["state"], "yes", "{idx}");
    assert!(
        how(idx).contains(" files, ") && how(idx).contains(" symbols, "),
        "{idx}"
    );
    assert!(how(idx).contains("; synced "), "{idx}");
    let emb = own(&v, "embeddings");
    assert_eq!(emb["state"], "no");
    assert_eq!(how(emb), "off in ktesio.toml");
    assert!(fallback(emb).starts_with("search uses full-text plus graph walks"));

    // A cache file that is not a database.
    let cache = s.repo().join(".ktesio/cache");
    for e in std::fs::read_dir(&cache).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("index.db") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    std::fs::write(cache.join("index.db"), vec![b'x'; 4096]).unwrap();
    // Made on this machine (int-nw16mw#ac2): this sandbox is no git
    // checkout, so a cache it did not vet would be moved aside instead.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(cache.join("index.db")).unwrap();
        std::fs::write(
            cache.join("index.db.vetted"),
            format!("{}:{}", m.dev(), m.ino()),
        )
        .unwrap();
    }
    let (v, code) = s.doctor(&[]);
    let idx = own(&v, "index");
    assert_eq!(idx["state"], "no", "{idx}");
    assert_eq!(
        how(idx),
        ".ktesio/cache/index.db is damaged (file is not a database)"
    );
    assert_eq!(fallback(idx), ktesio_store::DAMAGED_REMEDY);
    assert_eq!((v["ok"].as_bool(), code), (Some(false), 3));
}

/// A sandbox with 40 synced files and no model, its cache checkpointed so
/// every page is in `index.db` itself.
fn synced(name: &str) -> (Sandbox, PathBuf) {
    let s = Sandbox::new(name);
    s.init("claude");
    let cfg = s.read("ktesio.toml");
    s.put("ktesio.toml", &format!("{cfg}\n[index]\nmodel = \"off\"\n"));
    for i in 0..40 {
        s.put(
            &format!("src/m{i}.rs"),
            &format!("/// Part {i}.\npub fn part_{i}(a: i32) -> i32 {{ a + {i} }}\n"),
        );
    }
    let o = s.run(&["sync", "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let db = s.repo().join(".ktesio/cache/index.db");
    checkpoint(&db);
    (s, db)
}

fn checkpoint(db: &Path) {
    let c = ktesio_store::rusqlite::Connection::open(db).unwrap();
    c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
}

/// Garbage over the root page of table `name`.
fn smash(db: &Path, name: &str) {
    let (page, size) = {
        let c = ktesio_store::rusqlite::Connection::open(db).unwrap();
        let page: i64 = c
            .query_row(
                "SELECT rootpage FROM sqlite_master WHERE name=?1",
                [name],
                |r| r.get(0),
            )
            .unwrap();
        let size: i64 = c.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
        (page as u64, size as usize)
    };
    use std::io::{Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new().write(true).open(db).unwrap();
    f.seek(SeekFrom::Start((page - 1) * size as u64)).unwrap();
    f.write_all(&b"\xde\xad\xbe\xef".repeat(size / 4)).unwrap();
}

/// The command exits 3 and its error names the file, SQLite's reason and
/// the remedy.
fn names_damage(s: &Sandbox, args: &[&str]) {
    let o = s.run(args, &[]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{args:?}: {err}");
    assert!(
        err.contains(".ktesio/cache/index.db is damaged (") && err.contains("malformed"),
        "{args:?}: {err}"
    );
    assert!(
        err.trim_end().ends_with(ktesio_store::DAMAGED_REMEDY),
        "{args:?}: {err}"
    );
}

/// No folder the remedy makes: ktb moves nothing itself.
fn moved_aside(s: &Sandbox) -> Vec<PathBuf> {
    std::fs::read_dir(s.repo().join(".ktesio/cache"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("damaged-"))
        .map(|e| e.path())
        .collect()
}

/// int-gr9eha#ac5: a cache with a page of garbage still opens, and doctor's
/// counts can still answer, so doctor said ok while every command that
/// syncs failed with SQLite's bare "malformed". Now doctor reads every
/// page and says no, and the commands' error names the file and the
/// remedy. Nothing moves the file: it is still there, byte for byte.
#[test]
fn a_damaged_cache_is_named_with_its_remedy() {
    let (s, db) = synced("damaged");
    // The root page of `files`, which every sync reads.
    smash(&db, "files");
    let bytes = std::fs::read(&db).unwrap();

    let (v, code) = s.doctor(&[]);
    let idx = own(&v, "index");
    assert_eq!(idx["state"], "no", "{idx}");
    assert!(
        how(idx).starts_with(".ktesio/cache/index.db is damaged ("),
        "{idx}"
    );
    assert!(!how(idx).contains('\n'), "{idx}");
    assert_eq!(fallback(idx), ktesio_store::DAMAGED_REMEDY);
    assert_eq!((v["ok"].as_bool(), code), (Some(false), 3));

    s.put("src/m0.rs", "pub fn changed() {}\n");
    names_damage(&s, &["sync"]);
    names_damage(&s, &["pack", "part"]);
    assert_eq!(std::fs::read(&db).unwrap(), bytes, "left as it was");
    assert!(moved_aside(&s).is_empty());
}

/// int-gr9eha#ac5: a bad page that open and sync never read is named too:
/// run state read by `plan`, and the full-text index read by `pack` when no
/// file changed.
#[test]
fn a_damaged_state_or_search_page_is_named_too() {
    let (s, db) = synced("damaged-pages");
    let healthy = std::fs::read(&db).unwrap();
    let plan = r#"{"tasks": [{"goal": "Add a fee", "files": ["src/m1.rs"]}]}"#;
    s.put("plan.json", plan);
    for (table, args) in [
        ("tasks", &["plan", "--file", "plan.json"][..]),
        ("sym_fts_data", &["pack", "part"]),
    ] {
        for n in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(db.with_file_name(format!("index.db{n}")));
        }
        std::fs::write(&db, &healthy).unwrap();
        smash(&db, table);
        names_damage(&s, args);
    }
    assert!(moved_aside(&s).is_empty());
}

/// int-gr9eha#ac5: the remedy, run as printed, keeps run state that is
/// still in the write-ahead log (a crash, or a `ktb mcp` that never
/// checkpointed): the file and its log move together and pair again.
#[cfg(unix)]
#[test]
fn the_remedy_keeps_commits_still_in_the_log() {
    let (s, db) = synced("damaged-remedy");
    let c = ktesio_store::rusqlite::Connection::open(&db).unwrap();
    c.execute_batch(
        "PRAGMA wal_autocheckpoint=0;
         INSERT INTO slices(id, intent, at, base, status)
         VALUES('slc-inlog', 'int-x', 0, 'b', 'open');",
    )
    .unwrap();
    // Never closed, so never checkpointed: the slice is only in the log.
    std::mem::forget(c);
    let wal = db.with_file_name("index.db-wal");
    assert!(std::fs::metadata(&wal).unwrap().len() > 0);

    let step = format!("{} && ktb sync", ktesio_store::DAMAGED_MOVE);
    assert!(ktesio_store::DAMAGED_REMEDY.contains(&step));
    let docs = include_str!("../../../docs/content/docs/search.md");
    assert!(docs.contains(&step), "search.md shows the same step");
    let base = s.cmd(&[]);
    let o = Command::new("/bin/sh")
        .args(["-c", &step])
        .current_dir(s.repo())
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .envs(base.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .env("PATH", format!("{}:/bin:/usr/bin", s.path()))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));

    let moved = moved_aside(&s);
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert!(moved[0].join("index.db-wal").is_file());
    let slices = |p: &Path| -> i64 {
        ktesio_store::rusqlite::Connection::open(p)
            .unwrap()
            .query_row(
                "SELECT count(*) FROM slices WHERE id='slc-inlog'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(
        slices(&moved[0].join("index.db")),
        1,
        "kept in the moved files"
    );
    assert_eq!(slices(&db), 0, "a new cache");
}

#[test]
fn codex_sandbox_marks_codex_as_the_host_running_here() {
    let s = Sandbox::new("nested");
    s.init("claude,codex");
    // Both hosts' markers, no `ps` on PATH: CODEX_SANDBOX decides.
    let env = [("CLAUDECODE", "1"), ("CODEX_SANDBOX", "seatbelt")];
    let (v, _) = s.doctor(&env);
    assert_eq!(host(&v, "codex")["active"], true);
    assert_eq!(host(&v, "claude")["active"], false);
    let o = s.run(&["init", "--host", "claude,codex", "--json"], &env);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(
        host(&v, "codex")["signals"]
            .as_str()
            .unwrap()
            .starts_with("running here"),
        "{v}"
    );
    assert!(
        !host(&v, "claude")["signals"]
            .as_str()
            .unwrap()
            .contains("running here")
    );
}

#[test]
fn overlapping_markers_still_name_one_host() {
    let s = Sandbox::new("markers");
    s.init("claude,codex");
    // With `ps` on PATH the parent processes are walked; whichever host is
    // nearest (or the first marked, when none is), exactly one is active.
    let path = format!("{}:/bin:/usr/bin", s.path());
    let (v, _) = s.doctor(&[
        ("PATH", &path),
        ("CLAUDECODE", "1"),
        ("CODEX_THREAD_ID", "t-1"),
    ]);
    let active: Vec<&Value> = v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["active"] == true)
        .collect();
    assert_eq!(active.len(), 1, "{v}");
    assert!(active[0]["host"] == "claude" || active[0]["host"] == "codex");
}
