//! A link with a relation ktb doesn't know is refused with the relations it
//! accepts, and `ktb record --help` names them (int-n15s4y).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ktesio_model::RELS;
use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-linkrels-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::write(dir.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        Repo { dir }
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that reads no stdin may close it first.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    /// `ktb record decision --link LINK` that must be refused as a usage
    /// error: its message from `link `, past the random record id.
    fn refused(&self, link: &str) -> String {
        let o = self.run(
            &["record", "decision", "--title", "Linked", "--link", link],
            "Body.\n",
        );
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(2), "{link}: {err}");
        from_link(&err)
    }
    /// The MCP `record` tool with one link: its error text, past the id.
    fn refused_over_mcp(&self, link: &str) -> String {
        let call = serde_json::json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "record", "arguments": {
                "kind": "decision", "title": "Linked", "body": "Body.",
                "links": [link]
            }}
        });
        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"test"}}}"#.to_string(),
            call.to_string(),
        ]
        .join("\n");
        let o = self.run(&["mcp"], &input);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let last: Value =
            serde_json::from_str(String::from_utf8(o.stdout).unwrap().lines().last().unwrap())
                .unwrap();
        assert_eq!(last["result"]["isError"], Value::Bool(true), "{last}");
        from_link(last["result"]["content"][0]["text"].as_str().unwrap())
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn from_link(m: &str) -> String {
    let at = m.find("link ").unwrap_or_else(|| panic!("no link in {m}"));
    m[at..].trim_end().to_string()
}

/// int-n15s4y#ac1: an unknown relation is named and every accepted one is
/// listed, in the same words from the CLI and from the MCP tool.
#[test]
fn an_unknown_relation_lists_the_accepted_ones() {
    let r = Repo::new("unknown");
    let m = r.refused("relates_to:int-abc123");
    assert!(
        m.starts_with(
            "link \"relates_to:int-abc123\": unknown relation \"relates_to\"; use one of "
        ),
        "{m}"
    );
    for rel in RELS {
        assert!(m.contains(rel), "{rel} missing from {m}");
    }
    assert!(!m.contains("closest"), "{m}");
    assert_eq!(r.refused_over_mcp("relates_to:int-abc123"), m);
    // Nothing was written.
    let written = std::fs::read_dir(r.dir.join("repo/.ktesio/decisions"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(written, 0);
}

/// int-n15s4y#ac2: a near miss of one relation is told that one.
#[test]
fn a_near_miss_names_the_closest_relation() {
    let r = Repo::new("near");
    for (given, closest) in [
        ("implement", "implements"),
        ("Depends-On", "depends_on"),
        ("depends", "depends_on"),
        ("touch", "touches"),
        ("verified", "verified_by"),
    ] {
        let m = r.refused(&format!("{given}:int-abc123"));
        assert!(
            m.contains(&format!(
                "unknown relation \"{given}\" (closest: {closest}); use one of "
            )),
            "{m}"
        );
    }
    // Too short to guess from.
    assert!(!r.refused("imp:int-abc123").contains("closest"));
}

/// int-n15s4y#ac3: a link that isn't `rel:id` keeps the shape refusal.
#[test]
fn a_malformed_link_keeps_the_shape_message() {
    let r = Repo::new("shape");
    for link in ["relates_to", ":int-abc123", "implements:nope"] {
        let m = r.refused(link);
        assert!(m.contains("must be rel:id"), "{link}: {m}");
        assert!(!m.contains("unknown relation"), "{link}: {m}");
    }
}

/// int-n15s4y#ac4: `ktb record --help` and `ktb help` name every relation.
#[test]
fn help_names_every_relation() {
    let r = Repo::new("help");
    for args in [&["record", "--help"][..], &["help"]] {
        let o = r.run(args, "");
        assert!(o.status.success(), "{args:?}");
        let h = String::from_utf8_lossy(&o.stdout);
        let line = h
            .lines()
            .find(|l| l.trim_start().starts_with("REL: "))
            .unwrap_or_else(|| panic!("{args:?}: no REL line in {h}"));
        let named: Vec<&str> = line.trim_start()["REL: ".len()..]
            .split_whitespace()
            .collect();
        assert_eq!(named, RELS, "{args:?}");
    }
}
