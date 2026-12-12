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

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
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
/// mcp client and subagents are yes (int-qgbqyf); headless runs and token
/// usage are yes, parallel runs partial (int-rxnxk1#ac4).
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
    let c = row(&v, "caps", "headless runs");
    assert_eq!(
        (&c["state"], &c["how"]),
        (&"yes".into(), &"opencode run".into())
    );
    assert_eq!(row(&v, "caps", "token usage")["state"], "yes", "{v}");
    assert_eq!(row(&v, "caps", "parallel subagents")["state"], "partial");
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

/// The config text as JSON: BOM, comments and trailing commas dropped (the
/// small configs these tests write have no `//` inside a string).
fn plain(text: &str) -> Value {
    let t = text.trim_start_matches('\u{feff}');
    let mut out = String::new();
    let mut it = t.chars().peekable();
    let mut in_str = false;
    while let Some(c) = it.next() {
        match c {
            '"' => {
                in_str = !in_str;
                out.push(c);
            }
            '\\' if in_str => {
                out.push(c);
                out.extend(it.next());
            }
            '/' if !in_str && it.peek() == Some(&'/') => {
                while it.next_if(|c| *c != '\n').is_some() {}
            }
            '/' if !in_str && it.peek() == Some(&'*') => {
                it.next();
                while let Some(c) = it.next() {
                    if c == '*' && it.next_if_eq(&'/').is_some() {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    // A comma before a closing bracket is a trailing one.
    let mut s = String::new();
    let chars: Vec<char> = out.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if *c == ','
            && chars[i + 1..]
                .iter()
                .find(|c| !c.is_whitespace())
                .is_some_and(|c| matches!(c, '}' | ']'))
        {
            continue;
        }
        s.push(*c);
    }
    json(&s)
}

/// int-qgbqyf#ac1: a stale `ktesio` entry gets only its `type` and `command`
/// changed; every other member and comment of it, and every byte around the
/// two values, stays (dec: opencode-ktesio-entry).
#[test]
fn a_stale_entry_changes_only_its_type_and_command() {
    let r = Repo::new("stale", OFF);
    let own = "{\n  \"mcp\": {\n    \"servers\": {\n      \"ktesio\": {\n        \"type\": \"remote\", // was remote\n        \"enabled\": false, // keep\n        \"command\": [\"node\", \"old.js\"],\n        \"environment\": { \"KTB_DEBUG\": \"1\" },\n        \"timeout\": 5000, // mine\n      },\n    },\n  },\n}\n";
    r.put(".opencode/opencode.jsonc", own);
    r.init();
    let text = r.read(".opencode/opencode.jsonc");
    let (pre, post) = own.split_once("[\"node\", \"old.js\"]").unwrap();
    let (pre_a, pre_b) = pre.split_once("\"remote\"").unwrap();
    let rest = text.strip_prefix(pre_a).expect(&text);
    let rest = rest.strip_prefix("\"local\"").expect(&text);
    let rest = rest.strip_prefix(pre_b).expect(&text);
    assert!(rest.ends_with(post), "{text}");
    let doc = plain(&text);
    let ent = &doc["mcp"]["servers"]["ktesio"];
    assert_eq!(ent["command"], serde_json::json!(["ktb", "mcp"]), "{text}");
    assert_eq!(ent["type"], "local");
    assert_eq!(ent["enabled"], false);
    assert_eq!(ent["environment"]["KTB_DEBUG"], "1");
    assert_eq!(ent["timeout"], 5000);
    // A one-line entry with a member missing keeps its other members too.
    let r = Repo::new("stale1", OFF);
    r.put(
        ".opencode/opencode.json",
        "{\"mcp\":{\"servers\":{\"ktesio\":{\"enabled\":false,\"command\":[\"x\"]}}}}",
    );
    r.init();
    let doc = json(&r.read(".opencode/opencode.json"));
    let ent = &doc["mcp"]["servers"]["ktesio"];
    assert_eq!(ent["enabled"], false, "{doc}");
    assert_eq!(ent["type"], "local", "{doc}");
    assert_eq!(ent["command"], serde_json::json!(["ktb", "mcp"]), "{doc}");
}

/// int-qgbqyf#ac1: init and doctor read a config through a symlink only where
/// a write would go: a dangling `.jsonc` does not shadow a valid `.json`, and
/// a link out of the repo is not read.
#[cfg(unix)]
#[test]
fn a_dangling_or_outside_link_is_not_read() {
    let r = Repo::new("dangle", OFF);
    std::os::unix::fs::symlink(r.dir.join("nowhere.jsonc"), {
        std::fs::create_dir_all(r.path(".opencode")).unwrap();
        r.path(".opencode/opencode.jsonc")
    })
    .unwrap();
    r.put(".opencode/opencode.json", "{ \"theme\": \"dark\" }\n");
    let v = r.init();
    assert_eq!(
        step(&v, ".opencode/opencode.json")["state"],
        "updated",
        "{v}"
    );
    let cfg = json(&r.read(".opencode/opencode.json"));
    assert_eq!(cfg["mcp"]["servers"]["ktesio"], entry(), "{cfg}");
    assert_eq!(cfg["theme"], "dark");

    // A link out of the repo holding a current entry is not read by doctor.
    let r = Repo::new("outside", OFF);
    let outside = r.dir.join("outside.json");
    std::fs::write(
        &outside,
        "{\"mcp\":{\"servers\":{\"ktesio\":{\"type\":\"local\",\"command\":[\"ktb\",\"mcp\"]}}}}",
    )
    .unwrap();
    std::fs::create_dir_all(r.path(".opencode")).unwrap();
    std::os::unix::fs::symlink(&outside, r.path(".opencode/opencode.json")).unwrap();
    let o = r.run(&["doctor", "--json"]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let mcp = v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["host"] == "opencode")
        .map(|h| h["caps"].as_array().unwrap().clone())
        .and_then(|c| c.into_iter().find(|c| c["name"] == "mcp client"))
        .unwrap_or_else(|| panic!("no mcp client row: {v}"));
    assert_eq!(mcp["state"], "no", "{mcp}");
}

/// int-qgbqyf#ac1: a read-only config is reported before anything is written;
/// the run does not stop part way.
#[cfg(unix)]
#[test]
fn a_read_only_config_is_reported_not_failed() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new("ro", OFF);
    r.put(".opencode/opencode.json", "{ \"theme\": \"dark\" }\n");
    let p = r.path(".opencode/opencode.json");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o444)).unwrap();
    // A process that can write anyway (root) cannot show this.
    if std::fs::OpenOptions::new().write(true).open(&p).is_ok() {
        return;
    }
    let v = r.init();
    let s = step(&v, ".opencode/opencode.json");
    assert_eq!(s["state"], "skipped", "{v}");
    let note = s["note"].as_str().unwrap();
    assert!(
        note.contains("not writable") && note.contains("by hand"),
        "{note}"
    );
    assert_eq!(
        r.read(".opencode/opencode.json"),
        "{ \"theme\": \"dark\" }\n"
    );
    assert!(r.path(".opencode/agents/ktb-fast.md").is_file());
}

/// int-qgbqyf#ac1: in a CRLF file, what init inserts uses CRLF and sits
/// before the line's `\r`.
#[test]
fn a_crlf_config_stays_crlf() {
    let check = |name: &str, text: &str| {
        assert!(
            !text.replace("\r\n", "").contains(['\r', '\n']),
            "{name}: a lone line break in {text:?}"
        );
        let doc = plain(&text.replace("\r\n", "\n"));
        assert_eq!(doc["mcp"]["servers"]["ktesio"], entry(), "{name}: {text:?}");
    };
    let r = Repo::new("crlf", OFF);
    r.put(
        ".opencode/opencode.json",
        "{\r\n  \"theme\": \"dark\"\r\n}\r\n",
    );
    r.init();
    check("no mcp", &r.read(".opencode/opencode.json"));
    // Last member with a trailing comma and a comment: the member goes after it.
    let r = Repo::new("crlf2", OFF);
    r.put(
        ".opencode/opencode.jsonc",
        "{\r\n  \"theme\": \"dark\", // mine\r\n  \"mcp\": {\r\n    \"servers\": {\r\n      \"other\": { \"type\": \"local\", \"command\": [\"o\"] }, // o\r\n    },\r\n  },\r\n}\r\n",
    );
    r.init();
    let text = r.read(".opencode/opencode.jsonc");
    check("servers", &text);
    assert!(text.contains("}, // o\r\n"), "{text:?}");
    // A stale entry's command is re-rendered with CRLF too.
    let r = Repo::new("crlf3", OFF);
    r.put(
        ".opencode/opencode.json",
        "{\r\n  \"mcp\": {\r\n    \"servers\": {\r\n      \"ktesio\": {\r\n        \"type\": \"local\",\r\n        \"command\": [\"x\"]\r\n      }\r\n    }\r\n  }\r\n}\r\n",
    );
    r.init();
    check("stale", &r.read(".opencode/opencode.json"));
}

/// int-qgbqyf#ac1: with both files, init uses the one that already holds the
/// entry, else `.jsonc`, and the other file's step says so.
#[test]
fn with_both_files_init_uses_the_one_holding_the_entry() {
    let stale = "{\"mcp\":{\"servers\":{\"ktesio\":{\"type\":\"local\",\"command\":[\"old\"]}}}}";
    let r = Repo::new("both1", OFF);
    r.put(".opencode/opencode.json", stale);
    r.put(".opencode/opencode.jsonc", "{ \"theme\": \"dark\" }\n");
    let v = r.init();
    assert_eq!(
        step(&v, ".opencode/opencode.json")["state"],
        "updated",
        "{v}"
    );
    let other = step(&v, ".opencode/opencode.jsonc");
    assert_eq!(other["state"], "skipped", "{v}");
    assert!(
        other["note"]
            .as_str()
            .unwrap()
            .contains(".opencode/opencode.json"),
        "{v}"
    );
    assert_eq!(
        r.read(".opencode/opencode.jsonc"),
        "{ \"theme\": \"dark\" }\n"
    );
    // Neither holds it: `.jsonc`.
    let r = Repo::new("both2", OFF);
    r.put(".opencode/opencode.json", "{}\n");
    r.put(".opencode/opencode.jsonc", "{}\n");
    let v = r.init();
    assert_eq!(
        step(&v, ".opencode/opencode.jsonc")["state"],
        "updated",
        "{v}"
    );
    let other = step(&v, ".opencode/opencode.json");
    assert!(
        other["note"]
            .as_str()
            .unwrap()
            .contains(".opencode/opencode.jsonc"),
        "{v}"
    );
    assert_eq!(r.read(".opencode/opencode.json"), "{}\n");
}

/// int-qgbqyf#ac1: a file with only a BOM, blanks or comments counts as empty:
/// init writes the entry and keeps the comments.
#[test]
fn a_config_of_only_a_bom_blanks_or_comments_counts_as_empty() {
    for (i, own) in [
        "\u{feff}",
        "  \n\n",
        "// nothing yet\n",
        "\u{feff}/* none */\n",
    ]
    .into_iter()
    .enumerate()
    {
        let r = Repo::new(&format!("empty{i}"), OFF);
        r.put(".opencode/opencode.jsonc", own);
        let v = r.init();
        assert_eq!(
            step(&v, ".opencode/opencode.jsonc")["state"],
            "updated",
            "{own:?}: {v}"
        );
        let text = r.read(".opencode/opencode.jsonc");
        assert!(text.starts_with(own.trim_end()), "{own:?}: {text:?}");
        let doc = plain(&text);
        assert_eq!(doc["mcp"]["servers"]["ktesio"], entry(), "{own:?}: {text}");
    }
}

/// int-qgbqyf#ac2: a tier model or effort with a control character or a
/// newline is an init error naming the tier, for OpenCode and for the other
/// hosts' agents.
#[test]
fn a_tier_value_with_a_newline_is_an_init_error() {
    for (host, key) in [
        ("opencode", "fast"),
        ("claude", "balanced"),
        ("zcode", "deep"),
    ] {
        let toml = format!(
            "{OFF}\n[tiers.{host}]\nfast = {{ model = \"default\", effort = \"low\" }}\nbalanced = {{ model = \"default\", effort = \"medium\" }}\ndeep = {{ model = \"default\", effort = \"high\" }}\n"
        );
        let toml = toml.replace(
            &format!("{key} = {{ model = \"default\""),
            &format!("{key} = {{ model = \"a\\nmode: evil\""),
        );
        let r = Repo::new(&format!("ctl-{host}"), &toml);
        let o = r.run(&["init", "--host", host]);
        assert!(!o.status.success(), "{host}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(
            err.contains(&format!("[tiers.{host}] {key}")) && err.contains("control character"),
            "{host}: {err}"
        );
        assert!(!r.path(&format!(".{host}/agents/ktb-fast.md")).exists());
    }
}

/// An extra key on the `ktesio` entry (an `environment`, `enabled: false`)
/// makes doctor's MCP row partial and names the key.
#[test]
fn doctor_names_extra_keys_on_the_ktesio_entry() {
    let r = Repo::new("extra", OFF);
    r.put(
        ".opencode/opencode.json",
        "{\"mcp\":{\"servers\":{\"ktesio\":{\"type\":\"local\",\"command\":[\"ktb\",\"mcp\"],\"environment\":{\"A\":\"1\"},\"enabled\":false}}}}",
    );
    r.init();
    let o = r.run(&["doctor", "--json"]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let mcp = v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["host"] == "opencode")
        .map(|h| h["caps"].as_array().unwrap().clone())
        .and_then(|c| c.into_iter().find(|c| c["name"] == "mcp client"))
        .unwrap_or_else(|| panic!("no mcp client row: {v}"));
    assert_eq!(mcp["state"], "partial", "{mcp}");
    let how = mcp["how"].as_str().unwrap();
    assert!(
        how.contains("environment") && how.contains("enabled"),
        "{how}"
    );
    assert!(!how.contains("type") && !how.contains("command"), "{how}");
}
