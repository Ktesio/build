//! End-to-end: the real binary in a temp repo with an isolated HOME.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("home/.codex")).unwrap();
        Sandbox { dir }
    }
    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn run(&self, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin);
        // int-1kneyg#ac1: the profile path survives env_clear, so `cargo llvm-cov`
        // counts this ktb and writes no profile into the test repo.
        c.args(args)
            .current_dir(self.repo())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn json(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin, &[]);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn states(v: &Value) -> Vec<(String, String)> {
    v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["path"].as_str().unwrap().to_string(),
                s["state"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn init_is_idempotent_and_merges() {
    let s = Sandbox::new("init");
    std::fs::remove_dir(s.dir.join("home/.codex")).unwrap();
    let o = s.run(&["init"], "", &[]);
    assert_eq!(
        o.status.code(),
        Some(3),
        "auto with no host signals is an env error"
    );
    std::fs::create_dir(s.dir.join("home/.codex")).unwrap();
    std::fs::write(
        s.repo().join(".mcp.json"),
        r#"{"mcpServers":{"other":{"command":"x"}}}"#,
    )
    .unwrap();
    std::fs::write(s.repo().join("AGENTS.md"), "# Team notes\n\nUse tabs.\n").unwrap();

    let dry = s.json(&["init", "--host", "claude,codex", "--dry-run"], "");
    assert!(
        !s.repo().join("ktesio.toml").exists(),
        "dry run writes nothing"
    );
    assert!(states(&dry).iter().any(|(_, st)| st == "created"));

    let first = s.json(&["init", "--host", "claude,codex"], "");
    let st = states(&first);
    assert!(
        st.iter()
            .any(|(p, st)| p.ends_with("ktb-fast.config.toml") && st == "skipped"),
        "user-level needs --yes"
    );
    let mcp: Value =
        serde_json::from_str(&std::fs::read_to_string(s.repo().join(".mcp.json")).unwrap())
            .unwrap();
    assert_eq!(
        mcp["mcpServers"]["other"]["command"], "x",
        "existing entries kept"
    );
    assert_eq!(mcp["mcpServers"]["ktesio"]["args"][0], "mcp");
    let agents = std::fs::read_to_string(s.repo().join("AGENTS.md")).unwrap();
    assert!(
        agents.starts_with("# Team notes\n\nUse tabs.\n\n<!-- ktesio-build:begin"),
        "user text kept, block appended: {agents}"
    );
    assert!(agents.contains("`ktb-build` skill"));
    let claude_md = std::fs::read_to_string(s.repo().join("CLAUDE.md")).unwrap();
    assert!(claude_md.contains("\n@AGENTS.md\n"), "{claude_md}");
    assert!(std::fs::read_link(s.repo().join(".claude/skills/ktb-help")).is_ok());
    assert!(s.repo().join(".claude/skills/ktb-help/SKILL.md").is_file());
    let codex = std::fs::read_to_string(s.repo().join(".codex/config.toml")).unwrap();
    assert!(
        codex.contains("default_tools_approval_mode = \"approve\""),
        "codex exec needs pre-approved tools"
    );
    let cfg = std::fs::read_to_string(s.repo().join("ktesio.toml")).unwrap();
    assert!(
        cfg.contains("fast = { model = \"default\", effort = \"low\" }"),
        "no machine model names in git"
    );

    let again = s.json(&["init", "--host", "claude,codex", "--yes"], "");
    for (p, st) in states(&again) {
        if p.starts_with('~') {
            assert_eq!(st, "created", "{p}");
        } else {
            assert_eq!(st, "unchanged", "{p} rewritten on rerun");
        }
    }
    // User edits to ktesio.toml survive a rerun.
    let cfg = s.repo().join("ktesio.toml");
    let edited = std::fs::read_to_string(&cfg)
        .unwrap()
        .replace("\"haiku\"", "\"sonnet\"");
    std::fs::write(&cfg, &edited).unwrap();
    s.json(&["init", "--host", "claude"], "");
    assert_eq!(std::fs::read_to_string(&cfg).unwrap(), edited);
    let agent = std::fs::read_to_string(s.repo().join(".claude/agents/ktb-fast.md")).unwrap();
    assert!(
        agent.contains("\nmodel: sonnet\n"),
        "agents follow ktesio.toml"
    );
}

#[test]
fn init_copilot_and_zcode() {
    let s = Sandbox::new("init-more");
    let first = s.json(&["init", "--host", "claude,copilot,zcode"], "");
    let st = states(&first);
    assert_eq!(
        st.iter().filter(|(p, _)| p == ".mcp.json").count(),
        1,
        "one .mcp.json step for Claude and Copilot"
    );
    let r = s.repo();
    let agent = std::fs::read_to_string(r.join(".github/agents/ktb-fast.agent.md")).unwrap();
    assert!(agent.contains("\neffort: low\n") && !agent.contains("model:"));
    assert!(r.join(".zcode/agents/ktb-deep.md").is_file());
    let mcp: Value =
        serde_json::from_str(&std::fs::read_to_string(r.join(".agents/mcp.json")).unwrap())
            .unwrap();
    assert_eq!(mcp["mcpServers"]["ktesio"]["command"], "ktb");
    let again = s.json(&["init", "--host", "claude,copilot,zcode"], "");
    for (p, st) in states(&again) {
        assert_eq!(st, "unchanged", "{p} rewritten on rerun");
    }
}

#[test]
fn record_recall_status_roundtrip() {
    let s = Sandbox::new("rrs");
    s.json(&["init", "--host", "claude"], "");
    let a = s.json(
        &[
            "record",
            "assumption",
            "--title",
            "CSV only",
            "--confidence",
            "0.6",
            "--leash",
            "2",
        ],
        "Assumed.",
    );
    let aid = a["id"].as_str().unwrap();
    let st = s.json(&["status"], "");
    assert_eq!(st["open"]["assumptions"], 1);
    s.json(
        &[
            "record",
            "decision",
            "--title",
            "CSV only",
            "--supersedes",
            aid,
        ],
        "Confirmed.",
    );
    let st = s.json(&["status"], "");
    assert_eq!(st["open"]["assumptions"], 0);
    let r = s.json(&["recall", aid, "--full"], "");
    assert_eq!(r["records"][0]["superseded"], true);
    assert_eq!(r["records"][0]["body"], "Assumed.");

    let bad = s.run(&["record", "assumption", "--title", "no leash"], "", &[]);
    assert_eq!(bad.status.code(), Some(2));
    let bad = s.run(&["recall", "--kind", "nope"], "", &[]);
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn outside_a_repo_is_env_error() {
    let s = Sandbox::new("norepo");
    assert_eq!(s.run(&["status"], "", &[]).status.code(), Some(3));
    let d = s.run(&["doctor", "--json"], "", &[]);
    assert_eq!(d.status.code(), Some(3));
    let v: Value = serde_json::from_slice(&d.stdout).unwrap();
    assert_eq!(v["ok"], false);
}

/// A repo set up before skills and agents moved from `kb-` to `ktb-`:
/// doctor names what is left, init removes only what it wrote.
#[cfg(unix)]
#[test]
fn init_removes_old_kb_names() {
    let s = Sandbox::new("oldnames");
    let r = s.repo();
    s.json(&["init", "--host", "claude,codex"], "");
    let skill = |name: &str| format!("---\nname: {name}\ndescription: x\n---\n");
    for (dir, body) in [
        ("kb-help", skill("kb-help")),
        ("kb-build", skill("kb-build")),
        ("kb-mine", skill("kb-mine")),
    ] {
        std::fs::create_dir_all(r.join(".agents/skills").join(dir)).unwrap();
        std::fs::write(r.join(".agents/skills").join(dir).join("SKILL.md"), body).unwrap();
    }
    std::fs::write(r.join(".agents/skills/kb-build/notes.md"), "mine\n").unwrap();
    std::fs::create_dir_all(r.join(".claude/skills")).unwrap();
    std::os::unix::fs::symlink(
        "../../.agents/skills/kb-help",
        r.join(".claude/skills/kb-help"),
    )
    .unwrap();
    std::fs::create_dir_all(r.join(".claude/agents")).unwrap();
    std::fs::write(r.join(".claude/agents/kb-fast.md"), skill("kb-fast")).unwrap();
    std::fs::write(r.join(".claude/agents/kb-other.md"), skill("kb-other")).unwrap();
    let profile = s.dir.join("home/.codex/kb-fast.config.toml");
    std::fs::write(
        &profile,
        "# Ktesio Build fast tier. Written by `ktb init`.\n",
    )
    .unwrap();

    let v: Value = serde_json::from_slice(&s.run(&["doctor", "--json"], "", &[]).stdout).unwrap();
    let old = v["ktesio"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "old names")
        .expect("old names row")
        .clone();
    assert_eq!(old["state"], "partial", "{old}");
    let how = old["how"].as_str().unwrap();
    assert!(how.contains(".claude/agents/kb-fast.md"), "{how}");
    assert!(
        !how.contains("kb-mine") && !how.contains("kb-other"),
        "{how}"
    );

    let first = s.json(&["init", "--host", "claude,codex"], "");
    let st = states(&first);
    assert!(
        st.iter()
            .any(|(p, st)| p.ends_with("kb-fast.config.toml") && st == "skipped"),
        "user-level needs --yes: {st:?}"
    );
    assert!(profile.is_file());
    assert!(!r.join(".agents/skills/kb-help").exists());
    assert!(std::fs::symlink_metadata(r.join(".claude/skills/kb-help")).is_err());
    assert!(!r.join(".claude/agents/kb-fast.md").exists());
    assert!(
        r.join(".agents/skills/kb-build/notes.md").is_file()
            && !r.join(".agents/skills/kb-build/SKILL.md").exists(),
        "a folder keeps files init did not write"
    );
    assert!(r.join(".agents/skills/kb-mine/SKILL.md").is_file());
    assert!(r.join(".claude/agents/kb-other.md").is_file());
    assert!(r.join(".agents/skills/ktb-help/SKILL.md").is_file());

    s.json(&["init", "--host", "claude,codex", "--yes"], "");
    assert!(!profile.exists());
    let v: Value = serde_json::from_slice(&s.run(&["doctor", "--json"], "", &[]).stdout).unwrap();
    assert!(
        !v["ktesio"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "old names"),
        "{v}"
    );
}

/// int-3zrxat#ac1, int-3zrxat#ac2: `init --host claude` in a repo that also
/// runs Copilot moves only Claude's own files off the `kb-` names. Copilot
/// keeps its old agents and the old skills they belong to until a run covers
/// every host.
#[cfg(unix)]
#[test]
fn init_for_one_host_keeps_the_other_hosts_old_names() {
    let s = Sandbox::new("oldnames-host");
    let r = s.repo();
    s.json(&["init", "--host", "claude,copilot"], "");
    let named = |name: &str| format!("---\nname: {name}\ndescription: x\n---\n");
    std::fs::create_dir_all(r.join(".agents/skills/kb-help")).unwrap();
    std::fs::write(r.join(".agents/skills/kb-help/SKILL.md"), named("kb-help")).unwrap();
    std::os::unix::fs::symlink(
        "../../.agents/skills/kb-help",
        r.join(".claude/skills/kb-help"),
    )
    .unwrap();
    for f in [
        ".claude/agents/kb-fast.md",
        ".github/agents/kb-fast.agent.md",
    ] {
        std::fs::write(r.join(f), named("kb-fast")).unwrap();
    }
    for f in [
        ".claude/agents/ktb-fast.md",
        ".github/agents/ktb-fast.agent.md",
    ] {
        std::fs::remove_file(r.join(f)).unwrap();
    }

    let one = s.json(&["init", "--host", "claude"], "");
    let step = |path: &str| {
        one["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|st| st["path"] == path)
            .unwrap_or_else(|| panic!("no step for {path}: {one}"))
            .clone()
    };
    assert_eq!(step(".claude/agents/kb-fast.md")["state"], "removed");
    assert_eq!(step(".claude/skills/kb-help")["state"], "removed");
    assert!(r.join(".claude/agents/ktb-fast.md").is_file());
    for kept in [".github/agents/kb-fast.agent.md", ".agents/skills/kb-help"] {
        let st = step(kept);
        assert_eq!(st["state"], "skipped", "{st}");
        assert_eq!(st["note"], WAITS, "{st}");
    }
    assert!(r.join(".github/agents/kb-fast.agent.md").is_file());
    assert!(r.join(".agents/skills/kb-help/SKILL.md").is_file());
    assert!(
        !r.join(".github/agents/ktb-fast.agent.md").exists(),
        "--host claude installs nothing for Copilot"
    );

    // No --host: every host in ktesio.toml, so the rest moves.
    s.json(&["init"], "");
    assert!(!r.join(".github/agents/kb-fast.agent.md").exists());
    assert!(r.join(".github/agents/ktb-fast.agent.md").is_file());
    assert!(!r.join(".agents/skills/kb-help").exists());
}

const WAITS: &str = "waits for a run that covers every host in ktesio.toml";

/// int-3zrxat#ac1, int-3zrxat#ac3: a run without Claude and Codex keeps
/// Claude's old link and its folder, the run's own old agent (the old skills
/// still name it) and the Codex profiles in the home folder, with `--yes`
/// and in a repo that has no Codex.
#[cfg(unix)]
#[test]
fn init_keeps_old_names_of_hosts_left_out() {
    let s = Sandbox::new("oldnames-out");
    let r = s.repo();
    s.json(&["init", "--host", "claude,codex,copilot"], "");
    let named = |name: &str| format!("---\nname: {name}\ndescription: x\n---\n");
    std::fs::create_dir_all(r.join(".agents/skills/kb-help")).unwrap();
    std::fs::write(r.join(".agents/skills/kb-help/SKILL.md"), named("kb-help")).unwrap();
    let link = r.join(".claude/skills/kb-help");
    std::os::unix::fs::symlink("../../.agents/skills/kb-help", &link).unwrap();
    let agent = r.join(".github/agents/kb-fast.agent.md");
    std::fs::write(&agent, named("kb-fast")).unwrap();
    let header = "# Ktesio Build fast tier. Written by `ktb init`.\n";
    let profile = s.dir.join("home/.codex/kb-fast.config.toml");
    std::fs::write(&profile, header).unwrap();

    let skipped = |v: &Value| -> Vec<(String, String)> {
        v["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|st| st["state"] == "skipped")
            .map(|st| {
                (
                    st["path"].as_str().unwrap().to_string(),
                    st["note"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let want = [
        (".claude/skills/kb-help", WAITS),
        (".agents/skills/kb-help", WAITS),
        (".github/agents/kb-fast.agent.md", WAITS),
        ("~/.codex/kb-fast.config.toml", "codex is not in this run"),
    ];
    for args in [
        &["init", "--host", "copilot", "--yes", "--dry-run"][..],
        &["init", "--host", "copilot", "--yes"],
    ] {
        let got = skipped(&s.json(args, ""));
        for (path, note) in want {
            assert!(
                got.iter().any(|(p, n)| p == path && n == note),
                "{args:?}: no {path} ({note}) in {got:?}"
            );
        }
        assert!(link.join("SKILL.md").is_file(), "the link still resolves");
        assert!(agent.is_file() && profile.is_file());
    }

    // Codex in a run for some hosts: the old skills still name its profile.
    let got = skipped(&s.json(&["init", "--host", "codex", "--yes"], ""));
    assert!(
        got.contains(&("~/.codex/kb-fast.config.toml".into(), WAITS.into())),
        "{got:?}"
    );
    assert!(profile.is_file());

    // The profile serves every repo on this machine: a repo without Codex
    // leaves it alone, even in a run for all of its hosts.
    let other = Sandbox::new("oldnames-nocodex");
    let profile = other.dir.join("home/.codex/kb-fast.config.toml");
    std::fs::write(&profile, header).unwrap();
    let got = skipped(&other.json(&["init", "--host", "claude", "--yes"], ""));
    assert!(
        got.contains(&(
            "~/.codex/kb-fast.config.toml".into(),
            "codex is not in this run".into()
        )),
        "{got:?}"
    );
    assert!(profile.is_file());
}

/// int-3zrxat#ac1, int-3zrxat#ac2: with `.claude/skills` a link to
/// `.agents/skills`, an old skill is one folder, not also a file of Claude's.
#[cfg(unix)]
#[test]
fn init_sees_one_old_skill_through_a_linked_skills_folder() {
    let s = Sandbox::new("oldnames-linked");
    let r = s.repo();
    std::fs::create_dir_all(r.join(".claude")).unwrap();
    std::fs::create_dir_all(r.join(".agents/skills/kb-help")).unwrap();
    std::os::unix::fs::symlink("../.agents/skills", r.join(".claude/skills")).unwrap();
    let old = r.join(".agents/skills/kb-help/SKILL.md");
    std::fs::write(&old, "---\nname: kb-help\ndescription: x\n---\n").unwrap();
    s.json(&["init", "--host", "claude,copilot"], "");
    assert!(!old.exists(), "a run for every host removes it");

    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "---\nname: kb-help\ndescription: x\n---\n").unwrap();
    let one = s.json(&["init", "--host", "claude"], "");
    let about: Vec<&Value> = one["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|st| st["path"].as_str().unwrap().ends_with("/kb-help"))
        .collect();
    assert_eq!(about.len(), 1, "{about:?}");
    assert_eq!(about[0]["path"], ".agents/skills/kb-help");
    assert_eq!(about[0]["note"], WAITS);
    assert!(old.is_file(), "Copilot still reads it");
}

#[test]
fn doctor_reports_inside_host() {
    let s = Sandbox::new("doctor");
    s.json(&["init", "--host", "claude,codex"], "");
    let o = s.run(&["doctor", "--json"], "", &[("CLAUDECODE", "1")]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let claude = v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["host"] == "claude")
        .unwrap();
    assert_eq!(claude["active"], true);
    let cap = |h: &Value, n: &str| {
        h["caps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()["state"]
            .clone()
    };
    assert_eq!(cap(claude, "skills"), "yes");
    assert_eq!(cap(claude, "mcp client"), "yes");
    let own = |n: &str| {
        v["ktesio"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()["state"]
            .clone()
    };
    assert_eq!(own("rules"), "yes");
    assert_eq!(own("other workflows"), "yes");
    assert!(
        claude["caps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["name"] != "rules import")
    );
    // A stale block and a competing framework both show up.
    let agents = s.repo().join("AGENTS.md");
    let t = std::fs::read_to_string(&agents)
        .unwrap()
        .replace("`ktb-build` skill", "old text");
    std::fs::write(&agents, t).unwrap();
    std::fs::create_dir_all(s.repo().join(".claude/skills/bmad-build")).unwrap();
    let o = s.run(&["doctor", "--json"], "", &[("CLAUDECODE", "1")]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let own = |n: &str| {
        v["ktesio"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()["state"]
            .clone()
    };
    assert_eq!(own("rules"), "partial");
    assert_eq!(own("other workflows"), "partial");
    let codex = v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["host"] == "codex")
        .unwrap();
    assert_eq!(cap(codex, "mcp client"), "partial", "untrusted project");
    assert_eq!(cap(codex, "tier profiles"), "partial");
}

#[test]
fn old_ktesio_mcp_entries_are_flagged_then_rewritten() {
    let s = Sandbox::new("rename");
    s.json(&["init", "--host", "claude,codex"], "");
    let r = s.repo();
    for f in [".mcp.json", ".codex/config.toml"] {
        let t = std::fs::read_to_string(r.join(f)).unwrap();
        std::fs::write(r.join(f), t.replace("\"ktb\"", "\"ktesio\"")).unwrap();
    }
    let v: Value = serde_json::from_slice(&s.run(&["doctor", "--json"], "", &[]).stdout).unwrap();
    for host in ["claude", "codex"] {
        let h = v["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["host"] == host)
            .unwrap();
        let c = h["caps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "mcp client")
            .unwrap();
        assert_eq!(c["state"], "no", "{host}");
        assert!(c["how"].as_str().unwrap().contains("still starts `ktesio`"));
    }
    s.json(&["init", "--host", "claude,codex"], "");
    let mcp: Value =
        serde_json::from_str(&std::fs::read_to_string(r.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(mcp["mcpServers"]["ktesio"]["command"], "ktb");
    let codex = std::fs::read_to_string(r.join(".codex/config.toml")).unwrap();
    assert!(codex.contains("command = \"ktb\"") && !codex.contains("\"ktesio\""));
}

/// A BMAD repo: AGENTS.md already says "never work outside a BMAD
/// workflow". Init must not add the opposite rule next to it.
#[test]
fn init_defers_to_an_existing_bmad_block() {
    let s = Sandbox::new("bmad-block");
    let agents = s.repo().join("AGENTS.md");
    let bmad = "# Repo\n\n<!-- bmad:context -->\n## Workflow\n\n- Never plan, implement or review outside a BMAD workflow.\n<!-- /bmad:context -->\n";
    std::fs::write(&agents, bmad).unwrap();
    let out = s.json(&["init", "--host", "claude", "--json"], "");
    assert!(
        out["hints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h.as_str().unwrap().contains("defers")),
        "{out}"
    );
    let text = std::fs::read_to_string(&agents).unwrap();
    assert!(text.starts_with(bmad), "the BMAD block is left alone");
    assert!(
        text.contains("BMAD block in AGENTS.md stays in charge"),
        "{text}"
    );
    assert!(
        !text.contains("Don't run other workflow frameworks"),
        "{text}"
    );
    let o = s.run(&["doctor", "--json"], "", &[("CLAUDECODE", "1")]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let own = |n: &str| {
        v["ktesio"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .map(|c| c["state"].clone())
    };
    assert_eq!(own("rules"), Some("yes".into()), "{v}");
    assert_eq!(own("rules conflict"), Some("partial".into()), "{v}");
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"x"}}}"#;
    let o = s.run(&["mcp"], init, &[]);
    let first: Value =
        serde_json::from_slice(o.stdout.split(|b| *b == b'\n').next().unwrap()).unwrap();
    let ins = first["result"]["instructions"].as_str().unwrap();
    assert!(
        ins.contains("While AGENTS.md holds this repo's BMAD workflow block"),
        "{ins}"
    );
    // After the move the block goes, and init writes the normal rules.
    let t = std::fs::read_to_string(&agents).unwrap();
    let b = t.find("<!-- bmad:context -->").unwrap();
    let e = t.find("<!-- /bmad:context -->\n").unwrap() + "<!-- /bmad:context -->\n".len();
    std::fs::write(&agents, format!("{}{}", &t[..b], &t[e..])).unwrap();
    s.json(&["init", "--host", "claude", "--json"], "");
    let text = std::fs::read_to_string(&agents).unwrap();
    assert!(
        text.contains("Don't run other workflow frameworks"),
        "{text}"
    );
    assert!(!text.contains("stays in charge"), "{text}");
    let o = s.run(&["doctor", "--json"], "", &[("CLAUDECODE", "1")]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(
        v["ktesio"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["name"] != "rules conflict"),
        "{v}"
    );
}

#[test]
fn mcp_over_stdio() {
    let s = Sandbox::new("mcp");
    s.json(&["init", "--host", "codex"], "");
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"codex-mcp-client"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"record","arguments":{"kind":"question","title":"Which locales?","body":"Asked by shape."}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status"}}"#,
    ]
    .join("\n");
    let o = s.run(&["mcp"], &input, &[]);
    assert!(o.status.success());
    let lines: Vec<Value> = String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3, "no reply to the notification");
    assert!(
        lines[0]["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("ktb-build")
    );
    let status: Value =
        serde_json::from_str(lines[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(status["host"], "codex");
    assert_eq!(status["open"]["questions"], 1);
}

#[test]
fn sync_pack_and_recall_text() {
    let s = Sandbox::new("pack");
    s.json(&["init", "--host", "claude", "--json"], "");
    let src = s.repo().join("src/pay");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("ledger.rs"),
        "//! Double-entry ledger.\n\n/// Post a transfer between two accounts.\npub fn post_transfer(from: u64, to: u64, cents: i64) -> Result<(), Error> { todo!() }\nfn helper() {}\n",
    )
    .unwrap();
    std::fs::write(
        s.repo().join("src/api.rs"),
        "pub fn handle_payment() { post_transfer(1, 2, 3); }\n",
    )
    .unwrap();
    let d = s.json(
        &[
            "record",
            "decision",
            "--title",
            "Amounts are integer cents",
            "--path",
            "src/pay",
            "--subject",
            "money-type",
            "--json",
        ],
        "Never use floats for money; store i64 cents.",
    );
    let dec = d["id"].as_str().unwrap().to_string();

    let out = s.json(&["sync", "--json"], "");
    assert_eq!(out["files"], 2);
    assert!(out["embeddings"].as_str().unwrap().starts_with("off"));
    assert_eq!(out["edges"], 1, "api.rs uses ledger.rs");
    let again = s.json(&["sync", "--json"], "");
    assert_eq!(
        (again["files"].as_u64(), again["records"].as_u64()),
        (Some(0), Some(0))
    );

    // A task naming the ledger gets the decision without being told its id.
    let p = s.json(&["pack", "Add refunds to post_transfer", "--json"], "");
    let ids: Vec<&str> = p["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(ids.contains(&dec.as_str()), "{p}");
    let text = p["pack"].as_str().unwrap();
    assert!(text.contains("pub fn post_transfer"), "{text}");
    assert!(
        text.contains("src/api.rs"),
        "neighbour module listed: {text}"
    );
    assert!(p["tokens"].as_u64().unwrap() <= 12_000);
    let p2 = s.json(&["pack", "Add refunds to post_transfer", "--json"], "");
    assert_eq!(p2["cached"], true);

    let r = s.json(&["recall", "--text", "floats for money", "--json"], "");
    assert_eq!(r["records"][0]["id"], dec.as_str());

    // Editing a covered file marks the decision affected.
    std::fs::write(src.join("ledger.rs"), "pub fn post_transfer() {}\n").unwrap();
    let out = s.json(&["sync", "--json"], "");
    assert_eq!(out["affected"][0], dec.as_str());
}

/// A second feature reuses the first one's decisions without
/// being told their ids, and a wrong assumption rolls back exactly its commits.
#[test]
fn second_feature_reuses_decisions() {
    let s = Sandbox::new("m2");
    let path = format!(
        "{}:{}",
        Path::new(env!("CARGO_BIN_EXE_ktb"))
            .parent()
            .unwrap()
            .display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let env = [("PATH", path.as_str())];
    let sh = |args: &[&str]| {
        let o = s.run(args, "", &env);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice::<Value>(&o.stdout).unwrap_or(Value::Null)
    };
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .args(args)
            .current_dir(s.repo())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    std::fs::remove_dir_all(s.repo().join(".git")).unwrap();
    git(&["init", "-q"]);
    git(&["config", "user.email", "t@example.com"]);
    git(&["config", "user.name", "T"]);
    sh(&["init", "--host", "claude", "--json"]);
    std::fs::create_dir_all(s.repo().join("src/pay")).unwrap();
    std::fs::write(
        s.repo().join("src/pay/ledger.rs"),
        "pub fn post_transfer(cents: i64) {}\n",
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "start"]);

    // Feature 1: the planner assumes integer cents; verify commits with trailers.
    let plan1 = serde_json::json!({
        "tasks": [{"goal": "Add transfer fees to post_transfer", "files": ["src/pay/ledger.rs"], "check": "test -f src/pay/ledger.rs"}],
        "calls": [{"text": "Store amounts as integer cents", "confidence": 0.9, "recommend": "Store amounts as integer cents"}]
    });
    let p1 = {
        let o = s.run(&["plan", "--json"], &plan1.to_string(), &env);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap()
    };
    assert_eq!(p1["calls"][0]["policy"], "assume", "{p1}");
    let asm = p1["calls"][0]["id"].as_str().unwrap().to_string();
    let t1 = p1["tasks"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(p1["tasks"][0]["assumptions"][0], asm.as_str());
    std::fs::write(
        s.repo().join("src/pay/ledger.rs"),
        "pub fn post_transfer(cents: i64, fee: i64) {}\n",
    )
    .unwrap();
    let v1 = sh(&["verify", &t1, "--commit", "--json"]);
    assert_eq!(
        (v1["pass"].as_bool(), v1["next"].as_str()),
        (Some(true), Some("done")),
        "{v1}"
    );
    let body = git(&["log", "-1", "--format=%B"]);
    assert!(
        body.contains(&format!("Ktesio-Task: {t1}"))
            && body.contains(&format!("Ktesio-Assumption: {asm}")),
        "{body}"
    );
    // Verifying a done task again adds no outcome and no attempt.
    let again = sh(&["verify", &t1, "--commit", "--json"]);
    assert_eq!(
        (again["pass"].as_bool(), again["outcome"].as_i64()),
        (Some(true), Some(0)),
        "{again}"
    );
    // A review fix on that done task is committed but not counted.
    std::fs::write(
        s.repo().join("src/pay/ledger.rs"),
        "pub fn post_transfer(cents: i64) { let _ = cents; }\n",
    )
    .unwrap();
    let fix = sh(&["verify", &t1, "--commit", "--json"]);
    assert_eq!(
        (fix["pass"].as_bool(), fix["outcome"].as_i64()),
        (Some(true), Some(0)),
        "{fix}"
    );
    assert!(git(&["status", "--porcelain"]).trim().is_empty());

    let d = sh(&["digest", "--peek", "--json"]);
    assert_eq!(d["waiting"][0]["id"], asm.as_str(), "{d}");
    // The task's commit and the review fix's.
    assert_eq!(d["built"].as_array().unwrap().len(), 2, "{d}");
    let acc = sh(&["accept", &asm, "--json"]);
    let dec = acc["id"].as_str().unwrap().to_string();
    assert!(dec.starts_with("dec-"));

    // Feature 2 never names dec: plan settles the same call from it, and
    // the task and its pack carry it.
    let plan2 = serde_json::json!({
        "tasks": [{"goal": "Add refunds that post through post_transfer", "files": ["src/pay/ledger.rs", "src/pay/refund.rs"]}],
        "calls": [
            {"text": "Should refund amounts be stored as integer cents?", "confidence": 0.6},
            {"text": "Refunds post as negative transfers", "confidence": 0.9, "recommend": "Refunds post as negative transfers"}
        ]
    });
    let p2 = {
        let o = s.run(&["plan", "--json"], &plan2.to_string(), &env);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap()
    };
    assert_eq!(p2["calls"][0]["policy"], "settled", "{p2}");
    assert_eq!(p2["calls"][0]["id"], dec.as_str());
    assert_eq!(p2["tasks"][0]["decisions"][0], dec.as_str(), "{p2}");
    let pk = sh(&[
        "pack",
        "Add refunds that post through post_transfer",
        "--file",
        "src/pay/ledger.rs",
        "--json",
    ]);
    assert!(
        pk["ids"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i == dec.as_str()),
        "{pk}"
    );

    // The second assumption turns out wrong: reject reverts exactly its commit.
    let asm2 = p2["calls"][1]["id"].as_str().unwrap().to_string();
    let t2 = p2["tasks"][0]["id"].as_str().unwrap().to_string();
    std::fs::write(
        s.repo().join("src/pay/refund.rs"),
        "pub fn refund(cents: i64) { super::ledger::post_transfer(-cents, 0) }\n",
    )
    .unwrap();
    let v2 = sh(&["verify", &t2, "--commit", "--json"]);
    assert_eq!(v2["pass"], true, "{v2}");
    let rj = sh(&[
        "reject",
        &asm2,
        "--note",
        "Refunds are their own entry type",
        "--revert",
        "--json",
    ]);
    assert_eq!(rj["commits"].as_array().unwrap().len(), 1, "{rj}");
    assert_eq!(rj["reverted"], true);
    assert!(!s.repo().join("src/pay/refund.rs").exists());
    assert!(s.repo().join("src/pay/ledger.rs").exists());
    assert!(
        s.repo()
            .join(format!(".ktesio/assumptions/{asm2}.md"))
            .exists(),
        "records survive the revert"
    );
    assert!(git(&["log", "-1", "--format=%B"]).contains(&format!("Ktesio-Rejected: {asm2}")));

    let c = sh(&["check", "--all", "--json"]);
    assert_eq!(c["ok"], true, "{c}");
    let d = sh(&["digest", "--json"]);
    assert!(d["waiting"].as_array().unwrap().is_empty(), "{d}");
    assert!(d["wasted_share"].as_f64().unwrap() > 0.0, "{d}");
}

#[test]
fn import_speckit_is_idempotent() {
    let s = Sandbox::new("import");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    std::fs::create_dir_all(r.join(".specify/memory")).unwrap();
    std::fs::create_dir_all(r.join(".specify/templates")).unwrap();
    std::fs::create_dir_all(r.join("specs/001-csv/contracts")).unwrap();
    std::fs::write(
        r.join(".specify/memory/constitution.md"),
        "# Constitution\n\n## Core Principles\n\n### I. Library first\nEvery feature starts as a library.\nLibraries are tested alone.\n\n### II. Test first\nTests are written before code.\nRed, green, refactor.\n",
    )
    .unwrap();
    let spec = "# Feature Specification: CSV export\n\n## User Scenarios & Testing\n\nUsers export rows as CSV.\n\n### Acceptance Scenarios\n\n1. **Given** rows, **When** export, **Then** a CSV downloads\n";
    std::fs::write(r.join("specs/001-csv/spec.md"), spec).unwrap();
    std::fs::write(
        r.join("specs/001-csv/contracts/export.yaml"),
        "openapi: 3.0.0\npaths: {}\n",
    )
    .unwrap();
    let dry = s.json(&["import", "--dry-run", "--json"], "");
    assert_eq!(dry["from"], "speckit");
    assert_eq!(dry["counts"]["decision:new"], 2, "{dry}");
    assert_eq!(dry["counts"]["intent:new"], 1);
    assert_eq!(dry["counts"]["contract:new"], 1);
    assert_eq!(dry["scaffolding"][0], ".specify/templates");
    s.json(&["import", "--json"], "");
    let again = s.json(&["import", "--json"], "");
    assert_eq!(again["counts"]["intent:same"], 1, "{again}");
    std::fs::write(
        r.join("specs/001-csv/spec.md"),
        spec.replace("a CSV downloads", "a CSV with headers downloads"),
    )
    .unwrap();
    let changed = s.json(&["import", "--json"], "");
    assert_eq!(changed["counts"]["intent:changed"], 1, "{changed}");
    let intents = s.json(&["recall", "--kind", "intent", "--full", "--json"], "");
    let recs = intents["records"].as_array().unwrap();
    assert_eq!(recs.len(), 1, "the old intent is superseded");
    // int-5n5848#ac4: a reworded check is a new one, so it takes a number
    // the old record never held, and the old `ac1` is listed as dropped.
    assert!(
        recs[0]["body"]
            .as_str()
            .unwrap()
            .contains("ac2: Given rows, When export, Then a CSV with headers downloads")
    );
    let it = changed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["state"] == "changed")
        .unwrap();
    assert_eq!(
        it["changes"]["checks_removed"][0], "Given rows, When export, Then a CSV downloads",
        "{changed}"
    );
}

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// BMAD with its output moved by config, a tracker, ADRs outside docs/adr,
/// a stale SpecKit plan next to it, and cleanup that keeps customisations.
#[test]
fn import_bmad_from_configured_folders() {
    let s = Sandbox::new("import-bmad");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    // First import from the default folder, as a symlink workaround did.
    let story = "# Story X-1.1: Sign in\n\n## Acceptance Criteria\n\n### AC1 — Home\n\n**Given** a user\n**When** they sign in\n**Then** they see home\n";
    put(
        &r,
        "_bmad-output/implementation-artifacts/1-1-sign-in.md",
        story,
    );
    put(&r, "_bmad/core/x.md", "# x\n");
    let first = s.json(&["import", "--from", "bmad", "--json"], "");
    assert_eq!(first["counts"]["intent:new"], 1, "{first}");
    // Then the real layout: output in docs/_bmad, named by the config.
    std::fs::remove_dir_all(r.join("_bmad-output")).unwrap();
    put(
        &r,
        "_bmad/bmm/config.yaml",
        "planning_artifacts: \"{project-root}/docs/_bmad/planning-artifacts\"\nimplementation_artifacts: \"{project-root}/docs/_bmad/implementation-artifacts\"\noutput_folder: \"{project-root}/docs/_bmad\"\n",
    );
    put(
        &r,
        "_bmad/custom/bmad-build.toml",
        "[workflow]\nreview = \"always\"\n",
    );
    let ia = "docs/_bmad/implementation-artifacts";
    put(&r, &format!("{ia}/1-1-sign-in.md"), story);
    put(
        &r,
        &format!("{ia}/sprint-status.yaml"),
        "development_status:\n  1-1-sign-in: done\n  1-2-later: backlog\n",
    );
    put(
        &r,
        &format!("{ia}/1-1-review-matrix.md"),
        "# Review matrix\n\n## Rows\n\n- a\n",
    );
    put(
        &r,
        "docs/decision-records/adrs/0001-old.md",
        "# ADR 0001: Old\n\nStatus: Superseded by ADR 0002\n",
    );
    put(
        &r,
        "docs/decision-records/adrs/0002-new.md",
        "# ADR 0002: New\n\nStatus: Accepted\n",
    );
    put(
        &r,
        "specs/001-old/spec.md",
        "# Feature Specification: Old plan\n\n**Status**: Superseded by ADR 0001\n\nOld.\n",
    );
    // Both frameworks and no --from: name both, ask which.
    let o = s.run(&["import", "--dry-run", "--json"], "", &[]);
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr).to_string() + &String::from_utf8_lossy(&o.stdout);
    assert!(err.contains("BMAD (") && err.contains("SpecKit ("), "{err}");
    assert!(err.contains("newest 20"), "{err}");
    assert!(err.contains("--from bmad or --from speckit"), "{err}");

    let dry = s.json(&["import", "--from", "bmad", "--dry-run", "--json"], "");
    assert_eq!(dry["folders"][0], "docs/_bmad", "{dry}");
    assert_eq!(dry["tracker"]["matched"], 1, "{dry}");
    assert_eq!(dry["tracker"]["keys_without_file"][0], "1-2-later");
    assert_eq!(dry["skipped"][0], format!("{ia}/1-1-review-matrix.md"));
    assert_eq!(dry["kept"][0], "_bmad/custom");
    assert_eq!(dry["by_type"]["adr"], 2, "{dry}");
    // The moved story supersedes its old record instead of duplicating it.
    assert_eq!(dry["counts"]["intent:changed"], 1, "{dry}");
    assert!(dry["counts"].get("intent:new").is_none(), "{dry}");

    let out = s.json(&["import", "--from", "bmad", "--cleanup", "--json"], "");
    assert_eq!(out["removed"], true);
    assert!(!r.join("_bmad/core").exists());
    assert!(r.join("_bmad/custom/bmad-build.toml").is_file());
    let intents = s.json(&["recall", "--kind", "intent", "--full", "--json"], "");
    let recs = intents["records"].as_array().unwrap();
    assert_eq!(recs.len(), 1, "{intents}");
    let body = recs[0]["body"].as_str().unwrap();
    assert!(
        body.contains("ac1: Home — Given a user When they sign in Then they see home"),
        "{body}"
    );
    assert!(
        recs[0]["tags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == "status-done"),
        "{intents}"
    );
    let decs = s.json(&["recall", "--kind", "decision", "--json"], "");
    let titles: Vec<&str> = decs["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["title"].as_str().unwrap())
        .collect();
    assert!(titles.contains(&"ADR 0002: New"), "{titles:?}");
    assert!(!titles.contains(&"ADR 0001: Old"), "superseded: {titles:?}");
    assert!(
        titles.contains(&"BMAD customisation bmad-build: workflow"),
        "{titles:?}"
    );
    let c = s.json(&["check", "--all", "--json"], "");
    assert_eq!(c["ok"], true, "{c}");
    // Re-imports keep the superseded ADR settled instead of reviving it.
    for _ in 0..2 {
        let again = s.json(&["import", "--from", "bmad", "--json"], "");
        let counts = again["counts"].as_object().unwrap();
        assert!(counts.keys().all(|k| k.ends_with(":same")), "{again}");
    }
    let decs = s.json(&["recall", "--kind", "decision", "--json"], "");
    assert!(
        !decs.to_string().contains("ADR 0001: Old"),
        "revived: {decs}"
    );
}

/// Re-imports follow edits that only change a status, and a generic file
/// name in another folder is a new document, not a move.
#[test]
fn reimport_follows_status_edits_and_not_name_clashes() {
    let s = Sandbox::new("reimport");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    let dw = "_bmad-output/implementation-artifacts/deferred-work.md";
    // Two entries with the same title stay two records.
    let twin = "- Add retry to the uploader. The API too.\n";
    put(
        &r,
        dw,
        &format!("# Deferred Work\n\n- Add retry to the uploader\n{twin}"),
    );
    put(&r, "_bmad/core/x.md", "# x\n");
    s.json(&["import", "--from", "bmad", "--json"], "");
    let same = s.json(&["import", "--from", "bmad", "--dry-run", "--json"], "");
    assert_eq!(same["counts"]["intent:same"], 2, "{same}");
    put(
        &r,
        dw,
        &format!("# Deferred Work\n\n- ~~Add retry to the uploader~~\n{twin}"),
    );
    let out = s.json(&["import", "--from", "bmad", "--json"], "");
    assert_eq!(out["counts"]["intent:changed"], 1, "{out}");
    let rec = s.json(&["recall", "--kind", "intent", "--full", "--json"], "");
    assert!(rec.to_string().contains("status-done"), "{rec}");

    let t = Sandbox::new("reimport-speckit");
    t.json(&["init", "--host", "claude", "--json"], "");
    let r = t.repo();
    let spec = |name: &str| {
        format!(
            "# Feature Specification: {name}\n\n## Requirements\n\n- **FR-001**: System MUST {name}.\n"
        )
    };
    put(
        &r,
        ".specify/memory/constitution.md",
        "# C\n\n## Principles\n\nTests first.\n",
    );
    put(&r, "specs/001-a/spec.md", &spec("Export"));
    put(&r, "specs/002-b/spec.md", &spec("Import"));
    t.json(&["import", "--from", "speckit", "--json"], "");
    std::fs::remove_dir_all(r.join("specs/001-a")).unwrap();
    put(&r, "specs/003-c/spec.md", &spec("Billing"));
    let dry = t.json(&["import", "--from", "speckit", "--dry-run", "--json"], "");
    assert_eq!(dry["counts"]["intent:new"], 1, "{dry}");
    assert!(dry["counts"].get("intent:changed").is_none(), "{dry}");
}

/// Without an install manifest, cleanup removes only BMAD's own folders and
/// config, never files the person added.
#[test]
fn cleanup_keeps_files_bmad_did_not_install() {
    let s = Sandbox::new("cleanup");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    put(
        &r,
        "_bmad-output/planning-artifacts/prd.md",
        "# PRD\n\n## Goals\n\n- Fast\n",
    );
    put(&r, "_bmad/core/x.md", "# x\n");
    put(&r, "_bmad/config.yaml", "x: 1\n");
    put(&r, "_bmad/myscripts/deploy.sh", "echo\n");
    put(&r, "_bmad/NOTES.txt", "mine\n");
    let out = s.json(&["import", "--from", "bmad", "--cleanup", "--json"], "");
    assert_eq!(
        out["kept"],
        serde_json::json!(["_bmad/NOTES.txt", "_bmad/myscripts"]),
        "{out}"
    );
    assert!(!r.join("_bmad/core").exists() && !r.join("_bmad/config.yaml").exists());
    assert!(r.join("_bmad/myscripts/deploy.sh").is_file());
    assert!(r.join("_bmad/NOTES.txt").is_file());
}

#[test]
fn answering_a_card_and_planning_again_reuses_the_slice() {
    let s = Sandbox::new("card");
    s.json(&["init", "--host", "claude"], "");
    let plan = serde_json::json!({
        "tasks": [{"goal": "Add a fee to transfers", "files": ["src/pay.rs"]},
                  {"goal": "Document the fee", "files": ["docs/fees.md"], "depends": [0]}],
        "calls": [{"text": "Who pays the transfer fee: sender or receiver?", "confidence": 0.3,
                   "direction": true, "recommend": "sender", "options": ["sender", "receiver"]}]
    })
    .to_string();
    let p1 = s.json(&["plan"], &plan);
    assert!(!p1["card"].as_str().unwrap_or("").is_empty(), "{p1}");
    let subject = p1["calls"][0]["subject"].as_str().unwrap().to_string();
    assert!(!subject.is_empty(), "{p1}");
    s.json(
        &[
            "record",
            "decision",
            "--title",
            "The sender pays the fee",
            "--subject",
            &subject,
        ],
        "The person chose the sender.",
    );
    // No slice given: the same open slice is re-planned, not copied.
    let p2 = s.json(&["plan"], &plan);
    assert_eq!(p2["slice"], p1["slice"], "{p2}");
    assert_eq!(p2["calls"][0]["policy"], "settled", "{p2}");
    assert!(p2.get("card").is_none(), "{p2}");
    let slice = p2["slice"].as_str().unwrap();
    let dry = s.json(&["run", slice, "--dry-run"], "");
    assert_eq!(dry["tasks"].as_array().unwrap().len(), 2, "{dry}");

    // A plan input mistake names the rule it broke.
    let bad = s.run(
        &["plan"],
        r#"{"tasks":[{"goal":"x","depends":["t1"]}]}"#,
        &[],
    );
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("\"t1\", which is not an earlier task"));
    let bad = s.run(&["plan"], r#"{"tasks":[{"goal":"x","depends":0}]}"#, &[]);
    assert!(String::from_utf8_lossy(&bad.stderr).contains("0-based index or by id"));
}

/// Learning on a fixture: a kind that keeps failing on fast is
/// routed to balanced from what the router learned, so the next release's
/// changes take fewer attempts and cost less per merged change.
#[test]
fn cost_per_change_falls_release_over_release() {
    let s = Sandbox::new("m5");
    let path = format!(
        "{}:{}",
        Path::new(env!("CARGO_BIN_EXE_ktb"))
            .parent()
            .unwrap()
            .display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let git = |args: &[&str], date: &str| {
        let o = Command::new("git")
            .args(args)
            .current_dir(s.repo())
            .env("GIT_COMMITTER_DATE", date)
            .env("GIT_AUTHOR_DATE", date)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    };
    let d0 = "2026-01-01T00:00:00Z";
    std::fs::remove_dir_all(s.repo().join(".git")).unwrap();
    git(&["init", "-q"], d0);
    git(&["config", "user.email", "t@example.com"], d0);
    git(&["config", "user.name", "T"], d0);
    let sh = |args: &[&str], stdin: &str, date: &str| {
        let env = [
            ("PATH", path.as_str()),
            ("GIT_COMMITTER_DATE", date),
            ("GIT_AUTHOR_DATE", date),
        ];
        let o = s.run(args, stdin, &env);
        serde_json::from_slice::<Value>(&o.stdout).unwrap_or(Value::Null)
    };
    sh(&["init", "--host", "claude", "--json"], "", d0);
    std::fs::create_dir_all(s.repo().join("src")).unwrap();
    std::fs::write(s.repo().join("src/lib.rs"), "\n").unwrap();
    git(&["add", "-A"], d0);
    git(&["commit", "-qm", "start"], d0);

    // One change: fast attempts fail until verify escalates; balanced passes.
    let change = |n: usize, date: &str| -> String {
        let f = format!("src/f{n}.rs");
        let plan = serde_json::json!({"tasks": [{
            "goal": format!("Add feature {n}"), "files": [f], "kind": "feature",
            "check": format!("grep -q ok {f}")
        }]});
        let p = sh(&["plan", "--json"], &plan.to_string(), date);
        let id = p["tasks"][0]["id"].as_str().unwrap().to_string();
        let first = p["tasks"][0]["tier"].as_str().unwrap().to_string();
        let mut tier = first.clone();
        for _ in 0..5 {
            let (body, tokens) = match tier.as_str() {
                "fast" => ("bad", "500"),
                "balanced" => ("ok", "1000"),
                _ => ("ok", "3000"),
            };
            std::fs::write(s.repo().join(&f), body).unwrap();
            let v = sh(
                &["verify", &id, "--commit", "--tokens", tokens, "--json"],
                "",
                date,
            );
            if v["pass"].as_bool() == Some(true) {
                return first;
            }
            if let Some(t) = v["tier"].as_str() {
                tier = t.to_string();
            }
        }
        panic!("change {n} never passed");
    };
    let d1 = "2026-02-01T00:00:00Z";
    assert_eq!(change(1, d1), "fast");
    assert_eq!(change(2, d1), "fast");
    git(&["tag", "v1"], d1);
    // The router has learned: features fail on fast here.
    let d2 = "2026-03-01T00:00:00Z";
    assert_eq!(change(3, d2), "balanced");
    assert_eq!(change(4, d2), "balanced");
    git(&["tag", "v2"], d2);

    let r = sh(&["report", "--json"], "", d2);
    let rel = r["releases"].as_array().unwrap();
    assert_eq!(rel.len(), 2, "{r}");
    assert_eq!(
        (
            rel[0]["release"].as_str(),
            rel[0]["changes"].as_i64(),
            rel[0]["attempts"].as_i64()
        ),
        (Some("v1"), Some(2), Some(6)),
        "{r}"
    );
    assert_eq!(
        (
            rel[1]["release"].as_str(),
            rel[1]["changes"].as_i64(),
            rel[1]["attempts"].as_i64()
        ),
        (Some("v2"), Some(2), Some(2)),
        "{r}"
    );
    assert!(
        rel[1]["tokens_per_change"].as_u64() < rel[0]["tokens_per_change"].as_u64(),
        "{r}"
    );
    assert_eq!(r["trend"], "falling", "{r}");
}

/// int-0kt6cz#ac2: a clone inside a Ktesio Build repo is its own repo.
#[test]
fn nested_clone_is_its_own_repo() {
    let s = Sandbox::new("nested");
    s.json(&["init", "--host", "claude"], "");
    let clone = s.repo().join("vendor/clone");
    std::fs::create_dir_all(clone.join(".git")).unwrap();
    let bin = env!("CARGO_BIN_EXE_ktb");
    let run = |args: &[&str]| {
        Command::new(bin)
            .args(args)
            .current_dir(&clone)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", s.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", s.dir.join("apps"))
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let o = run(&["status", "--json"]);
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("ktb init"));
    let o = run(&["init", "--host", "claude", "--json"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["root"].as_str().unwrap().ends_with("vendor/clone"), "{v}");
    assert!(clone.join("ktesio.toml").is_file());
}

/// int-3naq4k#ac4: a command's --help is that command's help.
#[test]
fn command_help_is_its_own() {
    let s = Sandbox::new("help");
    let o = s.run(&["run", "--help"], "", &[]);
    assert!(o.status.success());
    let h = String::from_utf8_lossy(&o.stdout);
    assert!(
        h.starts_with("  ktb run ") && h.contains("--reset-spend"),
        "{h}"
    );
    assert!(!h.contains("ktb-help") && !h.contains("ktb init"), "{h}");
    let o = s.run(&["frobnicate", "--help"], "", &[]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("ktb-help"));
}

/// int-0sv1ab#ac4: cleanup removes SpecKit's own block from AGENTS.md, the
/// Ktesio Build block stops deferring, and init no longer hints a layout
/// because of the specs and constitution an import keeps.
#[test]
fn speckit_cleanup_removes_its_rules_block() {
    let s = Sandbox::new("sk-cleanup");
    let r = s.repo();
    let write = |rel: &str, text: &str| {
        let p = r.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write(
        "AGENTS.md",
        "# Repo\n\nMine.\n\n<!-- SPECKIT START -->\nRead the current plan.\n<!-- SPECKIT END -->\n\n## Notes\n\nKeep.\n",
    );
    write(
        ".specify/memory/constitution.md",
        "# C\n\n## Core Principles\n\n### I. Test first\n\nAlways.\nReally.\n",
    );
    write(".specify/scripts/bash/common.sh", "#!/bin/sh\n");
    write(
        "specs/001-csv/spec.md",
        "# Feature Specification: CSV export\n\n## Summary\n\nExport rows.\n",
    );
    let hints = |v: &Value| v["hints"].to_string();
    let out = s.json(&["init", "--host", "claude", "--json"], "");
    assert!(hints(&out).contains("SpecKit layout found"), "{out}");
    assert!(hints(&out).contains("defers"), "{out}");
    let dry = s.json(&["import", "--dry-run", "--json"], "");
    assert_eq!(
        dry["rules_block"],
        serde_json::json!(["AGENTS.md"]),
        "{dry}"
    );
    s.json(&["import", "--json"], "");
    let agents = || std::fs::read_to_string(r.join("AGENTS.md")).unwrap();
    assert!(agents().contains("SPECKIT START"), "import alone leaves it");
    let out = s.json(&["import", "--cleanup", "--json"], "");
    assert_eq!(out["removed"], true, "{out}");
    assert_eq!(
        out["rules_block"],
        serde_json::json!(["AGENTS.md"]),
        "{out}"
    );
    let text = agents();
    assert!(
        text.starts_with("# Repo\n\nMine.\n\n## Notes\n\nKeep.\n"),
        "{text}"
    );
    assert!(!text.contains("SPECKIT"), "{text}");
    assert!(
        text.contains("Don't run other workflow frameworks"),
        "{text}"
    );
    assert!(!text.contains("stays in charge"), "{text}");
    assert!(r.join(".specify/memory/constitution.md").is_file());
    assert!(!r.join(".specify/scripts").exists());
    // The kept constitution and specs no longer read as a layout to import.
    let out = s.json(&["init", "--host", "claude", "--json"], "");
    assert_eq!(out["hints"], Value::Null, "{out}");
    let again = s.json(&["import", "--cleanup", "--json"], "");
    assert_eq!(again["rules_block"], Value::Null, "{again}");
}

/// int-0sv1ab#ac5: a dry run names the tracked files that still mention a
/// path cleanup removes, so a script that runs a framework file is seen
/// before it breaks.
#[test]
fn import_dry_run_lists_references_to_scaffolding() {
    let s = Sandbox::new("refs");
    let r = s.repo();
    std::fs::remove_dir_all(r.join(".git")).unwrap();
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t.t"])
            .args(args)
            .current_dir(&r)
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}");
    };
    let write = |rel: &str, text: &str| {
        let p = r.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    git(&["init", "-q"]);
    write("_bmad/core/config.yaml", "output_folder: _bmad-output\n");
    write("_bmad/custom/review.toml", "[review]\nstrict = true\n");
    write(
        ".claude/skills/bmad-sprint-status/scripts/check.mjs",
        "// reads _bmad-output\n",
    );
    write(".claude/skills/bmad-sprint/SKILL.md", "x\n");
    write(
        "_bmad-output/planning-artifacts/prd.md",
        "# PRD: Ledger\n\n## Overview\n\nA ledger. Config in _bmad/core/config.yaml.\n",
    );
    write(
        "package.json",
        "{\"scripts\":{\"check:sprint-status\":\"node .claude/skills/bmad-sprint-status/scripts/check.mjs\"}}\n",
    );
    write(
        ".github/workflows/ci.yml",
        "run: cat _bmad/core/config.yaml\n",
    );
    write(
        "README.md",
        "See `_bmad/core` and the _bmad-output folder.\n",
    );
    write("notes.txt", "my_bmad/core is not it, nor _bmad-output/x\n");
    write("scripts/ktb-notes.sh", "cat _bmad/core/config.yaml\n");
    // Cleanup removes this block, so its own mention is not a broken use.
    write(
        "AGENTS.md",
        "# Repo\n\n<!-- bmad:context -->\nWorkflows live in `_bmad/core`.\n<!-- /bmad:context -->\n",
    );
    s.json(&["init", "--host", "claude"], "");
    git(&["add", "-A"]);
    // The sandbox PATH holds only ktb; the search needs git.
    let path = format!(
        "{}:{}",
        Path::new(env!("CARGO_BIN_EXE_ktb"))
            .parent()
            .unwrap()
            .display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let json = |args: &[&str]| -> Value {
        let o = s.run(args, "", &[("PATH", path.as_str())]);
        assert!(o.status.success(), "{args:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    };
    let dry = json(&["import", "--dry-run", "--json"]);
    let refs = dry["references"].as_array().unwrap();
    let files = |path: &str| {
        refs.iter()
            .find(|m| m["path"] == path)
            .map(|m| m["files"].clone())
    };
    assert_eq!(
        files(".claude/skills/bmad-sprint-status"),
        Some(serde_json::json!(["package.json"])),
        "{dry}"
    );
    // Code and config first, Markdown last; the PRD and `_bmad/` itself are
    // not counted, nor is a longer name.
    assert_eq!(
        files("_bmad/core"),
        Some(serde_json::json!([
            ".github/workflows/ci.yml",
            "scripts/ktb-notes.sh",
            "README.md"
        ])),
        "{dry}"
    );
    assert_eq!(files(".claude/skills/bmad-sprint"), None, "{dry}");
    // A plain import does not pay for the search.
    let out = json(&["import", "--json"]);
    assert_eq!(out["references"], Value::Null, "{out}");
    let out = json(&["import", "--cleanup", "--json"]);
    assert_eq!(out["references"].as_array().map(Vec::len), Some(2), "{out}");
}

/// int-0sv1ab#ac7: a task that cut the managed block out of AGENTS.md
/// fails verify and nothing is committed; with the block back it passes.
#[test]
fn verify_fails_when_the_rules_block_is_removed() {
    let s = Sandbox::new("lost-rules");
    let r = s.repo();
    let path = format!(
        "{}:{}",
        Path::new(env!("CARGO_BIN_EXE_ktb"))
            .parent()
            .unwrap()
            .display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let env = [("PATH", path.as_str())];
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t.t"])
            .args(args)
            .current_dir(&r)
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}");
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    std::fs::remove_dir_all(r.join(".git")).unwrap();
    git(&["init", "-q"]);
    git(&["config", "user.email", "t@t.t"]);
    git(&["config", "user.name", "t"]);
    std::fs::write(r.join("AGENTS.md"), "# Repo\n\nMine.\n").unwrap();
    s.json(&["init", "--host", "claude"], "");
    std::fs::write(r.join("ktesio.toml"), "[verify]\ncommands = [\"true\"]\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "start"]);
    let head = git(&["rev-parse", "HEAD"]);
    let with_block = std::fs::read_to_string(r.join("AGENTS.md")).unwrap();
    std::fs::write(r.join("AGENTS.md"), "# Repo\n\nMine, tidied.\n").unwrap();
    let verify = || -> Value {
        let o = s.run(
            &["verify", "tidy the agent notes", "--commit", "--json"],
            "",
            &env,
        );
        serde_json::from_slice(&o.stdout).unwrap()
    };
    let v = verify();
    assert_eq!(v["pass"], false, "{v}");
    assert!(
        v["failure"]
            .as_str()
            .unwrap()
            .contains("AGENTS.md lost its Ktesio Build block"),
        "{v}"
    );
    assert_eq!(
        v["ran"].as_array().map(Vec::len),
        Some(0),
        "no command runs first: {v}"
    );
    assert_eq!(git(&["rev-parse", "HEAD"]), head, "nothing committed");
    std::fs::write(
        r.join("AGENTS.md"),
        with_block.replace("Mine.", "Mine, tidied."),
    )
    .unwrap();
    let v = verify();
    assert_eq!(v["pass"], true, "{v}");
    assert_ne!(git(&["rev-parse", "HEAD"]), head);
}

/// int-0sv1ab#ac3: text recall answers with the record that holds now,
/// never the one it superseded (a dropped spec's decisions, say).
#[test]
fn recall_by_text_skips_superseded_records() {
    let s = Sandbox::new("recall-active");
    s.json(&["init", "--host", "claude"], "");
    std::fs::write(s.repo().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
    let old = s.json(
        &["record", "decision", "--title", "Sync storage is Mongo"],
        "Poll the sync storage every minute.",
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let new = s.json(
        &[
            "record",
            "decision",
            "--title",
            "Dropped: old sync",
            "--supersedes",
            &old,
        ],
        "The sync storage plan is history.",
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let out = s.json(&["recall", "--text", "sync storage", "--json"], "");
    let ids: Vec<&str> = out["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [new.as_str()], "{out}");
    // By id it is still there, marked superseded.
    let out = s.json(&["recall", &old, "--json"], "");
    assert_eq!(out["records"][0]["superseded"], true, "{out}");
}

/// int-0sv1ab#ac3: a record its source marks rejected or superseded, still
/// active here, is a `dropped` finding; a history record is not.
#[test]
fn check_flags_active_records_marked_dropped() {
    let s = Sandbox::new("dropped");
    s.json(&["init", "--host", "claude"], "");
    let rec = |title: &str, tag: &str| {
        s.json(
            &["record", "decision", "--title", title, "--tag", tag],
            "Why.",
        )["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let rejected = rec("ADR 3: Use Kafka", "status-rejected");
    rec("ADR 4: Use Postgres", "status-accepted");
    rec("Dropped: Old sync", "history");
    let v = s.json(&["check", "--all", "--json"], "");
    let found: Vec<&Value> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "dropped")
        .collect();
    assert_eq!(found.len(), 1, "{v}");
    assert_eq!(found[0]["id"], rejected.as_str());
    assert_eq!(found[0]["severity"], "warn");
    assert_eq!(v["ok"], true, "a warning does not fail the check");
    s.json(
        &[
            "record",
            "decision",
            "--title",
            "No Kafka",
            "--supersedes",
            &rejected,
        ],
        "Rejected in ADR 3.",
    );
    let v = s.json(&["check", "--all", "--json"], "");
    assert!(!v["findings"].to_string().contains("dropped"), "{v}");
}

/// int-3naq4k#ac5: decisions on one subject that extend each other through
/// depends_on are fine; an independent one is a contradiction.
#[test]
fn subject_chains_are_not_contradictions() {
    let s = Sandbox::new("chain");
    s.json(&["init", "--host", "claude"], "");
    let dec = |title: &str, link: Option<&str>| {
        let mut a = vec![
            "record",
            "decision",
            "--title",
            title,
            "--subject",
            "release",
        ];
        let l;
        if let Some(id) = link {
            l = format!("depends_on:{id}");
            a.extend(["--link", l.as_str()]);
        }
        s.json(&a, "Why.")["id"].as_str().unwrap().to_string()
    };
    let a = dec("Native runners", None);
    let b = dec("Publish to crates.io", Some(&a));
    let has = |v: &Value| v["findings"].to_string().contains("contradiction");
    let c = s.json(&["check", "--all"], "");
    assert!(!has(&c), "{c}");
    let x = dec("Ship with GoReleaser", None);
    let c = s.run(&["check", "--all", "--json"], "", &[]);
    let v: Value = serde_json::from_slice(&c.stdout).unwrap();
    let f = v["findings"].to_string();
    assert!(
        f.contains(&format!("{b}, {x}")) || f.contains(&format!("{x}, {b}")),
        "{f}"
    );
    assert!(!f.contains(&format!("{a},")), "{f}");
}
