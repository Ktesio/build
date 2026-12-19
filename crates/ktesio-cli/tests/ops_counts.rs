//! How many record files each command parses. Each command must parse
//! exactly its cap: over it fails as a regression; under it fails until the
//! change that cut the count lowers the cap here, as in `spawns.rs`.
//!
//! The index's counts (edges computed, vectors swept and scored) are unit
//! tests next to the code: `one_edit_counts` in ktesio-index and
//! `vectors_scored_per_search` in ktesio-context. `scripts/syscalls.py`
//! counts system calls on Linux.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use ktesio_mcp::Server;
use serde_json::{Value, json};

/// Record files each command parses in a repo of 40 records and of 400, in
/// a process that has parsed none yet. Lower a cap in the change that makes
/// the command parse fewer; never raise one without a measured reason.
const CAPS: &[(&str, [usize; 2])] = &[
    ("status", [0, 0]),
    ("recall <id>", [0, 0]),
    ("recall --text", [0, 0]),
    ("sync", [0, 0]),
    ("pack", [0, 0]),
    ("check", [0, 0]),
    ("digest --peek", [0, 0]),
    ("plan", [0, 0]),
    ("sync, one record edited", [1, 1]),
];

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    /// A repo with ten intents in every forty records, each of the other
    /// thirty a decision that implements one, and the index synced.
    fn new(records: usize) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-ops-{records}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let r = Repo(dir);
        fs::create_dir_all(&r.0).unwrap();
        r.git(&["init", "-q"]);
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.rs", "pub fn boil_kettle() {}\n");
        let intents = records / 4;
        for i in 0..intents {
            r.put(
                &format!(".ktesio/intents/int-{i:06}.md"),
                &format!(
                    "+++\nid = \"int-{i:06}\"\nkind = \"intent\"\ntitle = \"Kettle {i}\"\n\
                     created = \"2026-12-01\"\n+++\n\nBoil it.\n\n- ac1: it boils\n"
                ),
            );
        }
        for i in 0..records - intents {
            r.put(
                &format!(".ktesio/decisions/dec-{i:06}.md"),
                &format!(
                    "+++\nid = \"dec-{i:06}\"\nkind = \"decision\"\ntitle = \"Copper {i}\"\n\
                     created = \"2026-12-01\"\nlinks = [\"implements:int-{:06}\"]\n\
                     paths = [\"src/a.rs\"]\n+++\n\nCopper heats fast.\n",
                    i % intents
                ),
            );
        }
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        // Settled mtimes so a coarse clock boundary cannot mark a fixture file racy.
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        for dir in [".ktesio/intents", ".ktesio/decisions"] {
            for ent in fs::read_dir(r.0.join(dir)).unwrap().flatten() {
                let _ = fs::File::options()
                    .write(true)
                    .open(ent.path())
                    .and_then(|f| f.set_modified(old));
            }
        }
        r.call("sync", json!({}));
        r
    }
    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "commit.gpgsign=false", "-c", "user.name=t"])
            .args(["-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    /// One tool call in a session of its own: the record files it parsed.
    fn call(&self, tool: &str, args: Value) -> usize {
        let mut s = Server::new(self.0.clone());
        let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                         "params": {"name": tool, "arguments": args}});
        let out = s.handle(&msg).unwrap();
        assert_ne!(out["result"]["isError"], true, "{tool}: {out}");
        assert!(out["result"].is_object(), "{tool}: {out}");
        s.parsed()
    }
    /// What each command of [`CAPS`] parses.
    fn counts(&self) -> Vec<(&'static str, usize)> {
        let edited = ".ktesio/decisions/dec-000003.md";
        let plan = json!({"tasks": [{"goal": "Boil it", "files": ["src/a.rs"], "check": "true"}]});
        vec![
            ("status", self.call("status", json!({}))),
            (
                "recall <id>",
                self.call("recall", json!({"ids": ["dec-000003"]})),
            ),
            (
                "recall --text",
                self.call("recall", json!({"text": "copper kettle"})),
            ),
            ("sync", self.call("sync", json!({}))),
            (
                "pack",
                self.call("pack", json!({"task": "boil the kettle"})),
            ),
            ("check", self.call("check", json!({}))),
            ("digest --peek", self.call("digest", json!({"peek": true}))),
            ("plan", self.call("plan", plan)),
            ("sync, one record edited", {
                let text = fs::read_to_string(self.0.join(edited)).unwrap();
                self.put(edited, &format!("{text}\nIt dents.\n"));
                self.call("sync", json!({}))
            }),
        ]
    }
}

/// int-asf52b#ac7: each command parses exactly as many record files as its
/// cap, at two sizes, so a count that grows faster with the repo shows.
#[test]
fn commands_parse_exactly_as_many_records_as_their_cap() {
    let (small, large) = (Repo::new(40).counts(), Repo::new(400).counts());
    assert_eq!(small.len(), CAPS.len(), "each cap has a command");
    let off: Vec<String> = small
        .iter()
        .zip(&large)
        .map(|(s, l)| (s.0, [s.1, l.1]))
        .filter_map(|(name, got)| {
            let cap = CAPS.iter().find(|c| c.0 == name).expect("a cap").1;
            let said = format!("{name} parses {got:?} of [40, 400] records, cap {cap:?}");
            if got == cap {
                None
            } else if got[0] <= cap[0] && got[1] <= cap[1] {
                Some(format!("{said}: lower the cap"))
            } else {
                Some(said)
            }
        })
        .collect();
    assert!(off.is_empty(), "{}", off.join("\n"));
}
