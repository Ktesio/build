//! `ktb init --host opencode` writes OpenCode's V2 config under `.opencode/`
//! and doctor checks it (int-qgbqyf).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str, toml: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!(
            "ktesio-opencode-init-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::write(dir.join("repo/ktesio.toml"), toml).unwrap();
        Repo { dir }
    }
    fn path(&self, rel: &str) -> PathBuf {
        self.dir.join("repo").join(rel)
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.path(rel)).unwrap()
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        Command::new(bin)
            .args(args)
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    fn init(&self) -> Value {
        let o = self.run(&["init", "--host", "opencode", "--json"]);
        assert!(
            o.status.success(),
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

const OFF: &str = "[index]\nmodel = \"off\"\n";
const AGENTS: [&str; 5] = [
    "ktb-fast",
    "ktb-balanced",
    "ktb-deep",
    "ktb-triage",
    "ktb-review",
];

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn step<'a>(v: &'a Value, path: &str) -> &'a Value {
    v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["path"] == path)
        .unwrap_or_else(|| panic!("no step {path}: {v}"))
}

fn entry() -> Value {
    serde_json::json!({ "type": "local", "command": ["ktb", "mcp"] })
}

/// int-qgbqyf#ac1: a fresh init writes the V2 MCP entry; int-qgbqyf#ac4: skills are
/// read from `.agents/skills`, with no copy under `.opencode/`.
#[test]
fn fresh_init_writes_the_mcp_entry_and_no_skill_copies() {
    let r = Repo::new("fresh", OFF);
    let v = r.init();
    let cfg = json(&r.read(".opencode/opencode.json"));
    assert_eq!(cfg["mcp"]["servers"]["ktesio"], entry(), "{cfg}");
    assert_eq!(
        step(&v, ".opencode/opencode.json")["state"],
        "created",
        "{v}"
    );
    // ac4
    assert_eq!(
        step(&v, ".agents/skills/ktb-build/SKILL.md")["state"],
        "created"
    );
    assert!(r.path(".agents/skills/ktb-build/SKILL.md").is_file());
    assert!(!r.path(".opencode/skills").exists());
    assert!(!r.path(".opencode/skill").exists());
    assert!(!r.path("opencode.json").exists());
    assert!(r.path(".ktesio/installed").is_file());
}

/// int-qgbqyf#ac1: an existing `.opencode/opencode.json` keeps every other key.
#[test]
fn init_merges_into_an_existing_json_and_keeps_other_keys() {
    let r = Repo::new("merge", OFF);
    r.put(
        ".opencode/opencode.json",
        "{\n  \"theme\": \"dark\",\n  \"mcp\": {\n    \"servers\": {\n      \"other\": { \"type\": \"remote\", \"url\": \"https://example.com/mcp\" }\n    },\n    \"timeout\": 30\n  },\n  \"share\": \"manual\"\n}\n",
    );
    r.init();
    let cfg = json(&r.read(".opencode/opencode.json"));
    assert_eq!(cfg["mcp"]["servers"]["ktesio"], entry(), "{cfg}");
    assert_eq!(
        cfg["mcp"]["servers"]["other"]["url"],
        "https://example.com/mcp"
    );
    assert_eq!(cfg["mcp"]["timeout"], 30);
    assert_eq!(cfg["theme"], "dark");
    assert_eq!(cfg["share"], "manual");
    let keys: Vec<&String> = cfg.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["theme", "mcp", "share"]);
    assert!(!r.path(".opencode/opencode.jsonc").exists());
}

/// int-qgbqyf#ac1: an `.opencode/opencode.jsonc` is edited in place with its
/// comments kept, and no `.json` appears beside it (dec-hrwbwm).
#[test]
fn init_edits_a_jsonc_in_place_keeping_comments() {
    let r = Repo::new("jsonc", OFF);
    let own = "// my OpenCode setup\n{\n  /* the model */\n  \"model\": \"acme/big\", // keep this\n  \"mcp\": {\n    // servers below\n    \"servers\": {\n      \"other\": { \"type\": \"local\", \"command\": [\"other\"] }, // mine\n    },\n  },\n  \"share\": \"manual\", // last\n}\n";
    r.put(".opencode/opencode.jsonc", own);
    let v = r.init();
    let text = r.read(".opencode/opencode.jsonc");
    for keep in [
        "// my OpenCode setup",
        "/* the model */",
        "\"model\": \"acme/big\", // keep this",
        "// servers below",
        "\"other\": { \"type\": \"local\", \"command\": [\"other\"] }, // mine",
        "\"share\": \"manual\", // last",
    ] {
        assert!(text.contains(keep), "lost {keep:?}:\n{text}");
    }
    assert_eq!(step(&v, ".opencode/opencode.jsonc")["state"], "updated");
    assert!(!r.path(".opencode/opencode.json").exists());
    assert!(
        text.contains("\"ktesio\"") && text.contains("\"local\""),
        "{text}"
    );
    // The edited file still reads: a second run finds the entry current.
    let again = r.init();
    assert_eq!(
        step(&again, ".opencode/opencode.jsonc")["state"],
        "unchanged"
    );
    assert_eq!(r.read(".opencode/opencode.jsonc"), text);
}

/// An `.opencode/opencode.jsonc` that init cannot edit safely is reported and left alone.
#[test]
fn init_leaves_a_config_it_cannot_edit() {
    let r = Repo::new("broken", OFF);
    r.put(".opencode/opencode.jsonc", "{ \"mcp\": [1, 2] }\n");
    let v = r.init();
    let s = step(&v, ".opencode/opencode.jsonc");
    assert_eq!(s["state"], "skipped", "{v}");
    assert!(s["note"].as_str().unwrap().contains("not an object"), "{v}");
    assert_eq!(r.read(".opencode/opencode.jsonc"), "{ \"mcp\": [1, 2] }\n");
}

/// int-qgbqyf#ac1: init never writes through a symlink out of the repo.
#[cfg(unix)]
#[test]
fn init_does_not_write_through_a_symlink_out_of_the_repo() {
    let r = Repo::new("link", OFF);
    let outside = r.dir.join("outside.json");
    std::fs::write(&outside, "{}\n").unwrap();
    std::fs::create_dir_all(r.path(".opencode")).unwrap();
    std::os::unix::fs::symlink(&outside, r.path(".opencode/opencode.json")).unwrap();
    let v = r.init();
    assert_eq!(
        step(&v, ".opencode/opencode.json")["state"],
        "skipped",
        "{v}"
    );
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "{}\n");
}

/// int-qgbqyf#ac2: the tier agents carry V2 frontmatter, and no `model` line
/// while the tier's model is `default`.
#[test]
fn agents_have_v2_frontmatter_without_a_model_line_by_default() {
    let r = Repo::new("agents", OFF);
    r.init();
    for name in AGENTS {
        let t = r.read(&format!(".opencode/agents/{name}.md"));
        let (head, body) = t
            .strip_prefix("---\n")
            .and_then(|t| t.split_once("\n---\n"))
            .unwrap_or_else(|| panic!("{name}: {t}"));
        let lines: Vec<&str> = head.lines().collect();
        assert!(lines[0].starts_with("description: "), "{name}: {head}");
        assert_eq!(lines[1], "mode: subagent", "{name}");
        assert_eq!(lines.len(), 2, "{name}: {head}");
        assert!(!t.contains("model:") && !t.contains("effort:"), "{name}");
        assert!(
            !body.trim().is_empty() && !body.starts_with("---"),
            "{name}"
        );
        let src = std::fs::read_to_string(format!(
            "{}/../ktesio-hosts/packages/agents/{name}.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert!(src.ends_with(body), "{name}: body differs from the package");
    }
}

/// int-qgbqyf#ac2: a tier set in `[tiers.opencode]` rides as `provider/model#effort`.
#[test]
fn agents_carry_a_set_model_and_effort() {
    let toml = format!(
        "{OFF}\n[tiers.opencode]\nfast = {{ model = \"acme/small\", effort = \"low\" }}\nbalanced = {{ model = \"acme/mid\", effort = \"medium\" }}\ndeep = {{ model = \"default\", effort = \"high\" }}\n"
    );
    let r = Repo::new("set", &toml);
    r.init();
    let has = |name: &str, line: &str| {
        let t = r.read(&format!(".opencode/agents/{name}.md"));
        let head = t.split("\n---\n").next().unwrap().to_string();
        assert!(head.lines().any(|l| l == line), "{name}: {head}");
    };
    has("ktb-fast", "model: acme/small#low");
    has("ktb-balanced", "model: acme/mid#medium");
    // Triage runs on the fast tier's model at medium effort; review on balanced.
    has("ktb-triage", "model: acme/small#medium");
    has("ktb-review", "model: acme/mid#medium");
    let deep = r.read(".opencode/agents/ktb-deep.md");
    assert!(!deep.contains("model:"), "{deep}");
}

/// int-qgbqyf#ac5: a second init reports every file unchanged.
#[test]
fn a_second_init_reports_everything_unchanged() {
    let r = Repo::new("again", OFF);
    let first = r.init();
    assert!(
        first["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["state"] == "created")
    );
    let before = r.read(".opencode/opencode.json");
    let second = r.init();
    for s in second["steps"].as_array().unwrap() {
        assert_eq!(s["state"], "unchanged", "{s} in {second}");
    }
    assert_eq!(r.read(".opencode/opencode.json"), before);
    for name in AGENTS {
        assert_eq!(
            step(&second, &format!(".opencode/agents/{name}.md"))["state"],
            "unchanged"
        );
    }
}

/// Doctor reports the OpenCode rows, and follows the files: skills,
/// mcp client and subagents are yes; headless and parallel runs are not
/// supported yet (int-qgbqyf).
#[test]
fn doctor_reports_the_opencode_rows() {
    let r = Repo::new("doctor", OFF);
    r.init();
    let doctor = |r: &Repo| -> Value {
        let o = r.run(&["doctor", "--json"]);
        serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stderr)))
    };
    let row = |v: &Value, host_rows: &str, name: &str| -> Value {
        let h = v["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["host"] == "opencode")
            .unwrap_or_else(|| panic!("no opencode: {v}"));
        h[host_rows]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("no {name}: {h}"))
            .clone()
    };
    let v = doctor(&r);
    for name in ["skills", "mcp client"] {
        assert_eq!(row(&v, "caps", name)["state"], "yes", "{name}: {v}");
    }
    for name in ["headless runs", "parallel subagents"] {
        let c = row(&v, "caps", name);
        assert_eq!(c["state"], "no", "{name}: {c}");
        assert_eq!(c["how"], "not supported yet", "{name}");
    }
    // plan runs OpenCode tasks inline, so `subagents` stays partial (caps_routing).
    let sub = row(&v, "caps", "subagents");
    assert_eq!(sub["state"], "partial", "{sub}");
    assert!(sub["how"].as_str().unwrap().contains(".opencode/agents/"));
    let agents = row(&v, "caps", "tier agents");
    assert_eq!(agents["state"], "yes", "{agents}");
    assert_eq!(agents["how"], "5 in .opencode/agents/");

    // Break it: one agent gone, the server pointed elsewhere.
    std::fs::remove_file(r.path(".opencode/agents/ktb-fast.md")).unwrap();
    r.put(
        ".opencode/opencode.json",
        "{\"mcp\":{\"servers\":{\"ktesio\":{\"type\":\"local\",\"command\":[\"node\"]}}}}",
    );
    let v = doctor(&r);
    let agents = row(&v, "caps", "tier agents");
    assert_eq!(agents["state"], "partial", "{agents}");
    assert_eq!(row(&v, "caps", "subagents")["state"], "partial");
    let mcp = row(&v, "caps", "mcp client");
    assert_eq!(mcp["state"], "no", "{mcp}");
    assert!(mcp["how"].as_str().unwrap().contains("`node`"), "{mcp}");

    // A .jsonc beside it is what OpenCode edits in place, and doctor reads it.
    std::fs::remove_file(r.path(".opencode/opencode.json")).unwrap();
    r.put(
        ".opencode/opencode.jsonc",
        "{\n  // ours\n  \"mcp\": { \"servers\": { \"ktesio\": { \"type\": \"local\", \"command\": [\"ktb\", \"mcp\"] } } }\n}\n",
    );
    let v = doctor(&r);
    assert_eq!(row(&v, "caps", "mcp client")["state"], "yes", "{v}");
}
