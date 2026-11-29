//! End-to-end: `check` names imported records whose document changed.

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
        c.args(args)
            .current_dir(self.repo())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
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

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// int-4b0qe2: an imported record whose document changed is named by
/// `check`, as a command and as a tool call, until an import supersedes it.
#[test]
fn check_warns_source_changed_until_reimport() {
    let s = Sandbox::new("source-changed");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    let adr = "docs/decision-records/adrs/0001-use-sqlite.md";
    put(
        &r,
        adr,
        "# ADR 0001: Use SQLite\n\nStatus: Accepted\n\nWe use SQLite because it is small.\nIt ships in the binary.\n",
    );
    let arch = "docs/architecture.md";
    put(
        &r,
        arch,
        "# Architecture\n\n## Storage\n\nOne file per record.\nNo server.\n\n## Search\n\nStatic embeddings.\nIn the binary.\n\n## Sync\n\nIncremental.\nBy blob id.\n",
    );
    put(
        &r,
        "docs/stories/story-1.md",
        "# Story 1\n\n## Acceptance Criteria\n\n- AC1: it works\n",
    );
    let first = s.json(&["import", "--from", "bmad", "--json"], "");
    assert_eq!(first["counts"]["decision:new"], 4, "{first}");
    let id_of = |v: &Value, path: &str| -> Vec<String> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["source"].as_str().unwrap().starts_with(path))
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect()
    };
    let changed = |v: &Value| -> Vec<Value> {
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "source-changed")
            .cloned()
            .collect()
    };
    // int-4b0qe2#ac3: nothing changed, nothing to say.
    let clean = s.json(&["check", "--json"], "");
    assert!(changed(&clean).is_empty(), "{clean}");

    // An addendum to the ADR; two of the architecture's three sections.
    let t = std::fs::read_to_string(r.join(adr)).unwrap();
    put(&r, adr, &format!("{t}\n## Addendum\n\nWAL mode is on.\n"));
    let t = std::fs::read_to_string(r.join(arch)).unwrap();
    put(
        &r,
        arch,
        &t.replace("No server.", "No daemon.")
            .replace("By blob id.", "By blob."),
    );
    // And a story that is deleted: gone is not changed.
    std::fs::remove_file(r.join("docs/stories/story-1.md")).unwrap();

    // int-4b0qe2#ac1: the record, its document and the command.
    let out = s.json(&["check", "--json"], "");
    let found = changed(&out);
    // int-4b0qe2#ac4: one finding per document.
    assert_eq!(found.len(), 2, "{out}");
    assert_eq!(out["ok"], true, "a warning does not fail the check: {out}");
    let of = |path: &str| {
        found
            .iter()
            .find(|f| f["msg"].as_str().unwrap().contains(path))
            .unwrap_or_else(|| panic!("no finding for {path}: {out}"))
    };
    let a = of(adr);
    assert_eq!(a["severity"], "warn");
    assert_eq!(a["id"], id_of(&first, adr)[0].as_str(), "{out}");
    let msg = a["msg"].as_str().unwrap();
    assert!(
        msg.contains("ADR 0001: Use SQLite") && msg.contains("`ktb import --from bmad`"),
        "{msg}"
    );
    let msg = of(arch)["msg"].as_str().unwrap();
    let ids = id_of(&first, arch);
    assert_eq!(ids.len(), 3);
    assert_eq!(
        ids.iter().filter(|id| msg.contains(id.as_str())).count(),
        2,
        "the two changed sections, not the third: {msg}"
    );

    // int-4b0qe2#ac2: the tool call says the same.
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"check","arguments":{}}}"#,
    ]
    .join("\n");
    let o = s.run(&["mcp"], &input, &[]);
    assert!(o.status.success());
    let reply: Value = String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|l| l["id"] == 2)
        .unwrap();
    let tool: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(changed(&tool).len(), 2, "{tool}");

    // int-4b0qe2#ac3: the import supersedes them and the warning goes.
    let again = s.json(&["import", "--from", "bmad", "--json"], "");
    assert_eq!(again["counts"]["decision:changed"], 3, "{again}");
    let after = s.json(&["check", "--json"], "");
    assert!(changed(&after).is_empty(), "{after}");
}
