//! New records should be safe to stage without rewriting their bodies.
#![cfg(unix)]
#[path = "support/verify_repo.rs"]
mod verify_repo;
use serde_json::{Value, json};
use verify_repo::Repo;

fn new(name: &str) -> Repo {
    let r = Repo::init("record-space", name, None);
    r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
    r.start()
}

const ARGS: &[&str] = &["record", "intent", "--title", "Guard input", "--json"];

/// int-y5jzbb#ac1 Reject the original body before a durable id is created.
#[test]
fn resubmit_after_editing_the_input() {
    let r = new("resubmit");
    for input in [
        "An example. \nac1: Check.\n",
        "An example.\t\r\nac1: Check.\r\n",
    ] {
        let out = r.run(ARGS, input);
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{err}");
        assert!(err.contains("line 1") && err.contains("resubmit"), "{err}");
        assert_eq!(r.git(&["status", "--porcelain"]), "");
    }
    let ok = r.ok(ARGS, "An example.\nac1: Check.  \n");
    assert!(ok["id"].as_str().unwrap().starts_with("int-"));
    r.git(&["add", ".ktesio"]);
    r.git(&["diff", "--cached", "--check"]);
}

/// int-y5jzbb#ac2 Refuse ambiguous whitespace without removing it, including in fenced code.
#[test]
fn intentional_spaces_are_not_silently_removed() {
    let r = new("literal");
    for input in ["a  \nb\n", "a\n```\nx \n```\n", "a\n    code\t\nmore"] {
        let out = r.run(ARGS, input);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(r.git(&["status", "--porcelain"]), "");
    }
    let ok = r.ok(ARGS, "a\\\nb\n```\n    x\n```");
    let file = r.root().join(ok["path"].as_str().unwrap());
    let before = std::fs::read_to_string(&file).unwrap();
    assert!(before.contains("a\\\nb\n```\n    x\n```"));
    r.git(&["add", ".ktesio"]);
    r.git(&["commit", "-qm", "existing"]);
    let same = r.ok(ARGS, "changed \ninput");
    assert_eq!(same["id"], ok["id"]);
    assert_eq!(std::fs::read_to_string(file).unwrap(), before);
}

/// int-y5jzbb#ac3 The tool reply gives a body line, not the content or a record id.
#[test]
fn mcp_preflights_the_same_input() {
    let r = new("mcp");
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
    let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"record","arguments":{"kind":"intent","title":"Test","body":"first\nsecond secret \nthird"}}});
    let out = r.run(&["mcp"], &format!("{init}\n{call}\n"));
    let reply = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|s| serde_json::from_str::<Value>(s).ok())
        .find(|v| v["id"] == 2)
        .unwrap();
    let text = reply["result"].to_string();
    assert!(
        reply["result"]["isError"] == true
            && text.contains("line 2")
            && !text.contains("second secret"),
        "{reply}"
    );
    assert_eq!(r.git(&["status", "--porcelain"]), "");
}

/// int-y5jzbb#ac1 Count the submitted lines, but check only stored text.
#[test]
fn rendered_whitespace() {
    let r = new("rendered");
    let bad = r.run(ARGS, "\n \t \nTitle\r\n \tinside\r\nend");
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("line 4"),
        "{bad:?}"
    );
    let out = r.ok(ARGS, " \t \n \tindented\r\nac1: Check.\r\n");
    let file = std::fs::read_to_string(r.root().join(out["path"].as_str().unwrap())).unwrap();
    assert!(file.ends_with("indented\nac1: Check.\n"), "{file}");
    r.git(&["add", ".ktesio"]);
    r.git(&["diff", "--cached", "--check"]);
}

/// int-y5jzbb#ac2 A hand-authored submission is distinct from a batch import.
#[test]
fn import_hard_breaks() {
    let r = new("import");
    r.put("_bmad-output/planning-artifacts/architecture.md",
        "# Architecture\n\n## Session database\n\nSave the hash.\nRequire a unique key.\n\n## Session lifetime\n\nRemember the session.  \nKeep this line.\n");
    r.ok(&["import", "--from", "bmad", "--json"], "");
    let bodies: Vec<_> = std::fs::read_dir(r.root().join(".ktesio/decisions"))
        .unwrap()
        .map(|p| std::fs::read_to_string(p.unwrap().path()).unwrap())
        .collect();
    assert!(
        bodies.len() >= 2
            && bodies
                .iter()
                .any(|b| b.contains("Remember the session.  \nKeep this line.")),
        "{bodies:?}"
    );
    let bad = r.run(
        &[
            "record", "intent", "--source", "custom", "--title", "Manual", "--json",
        ],
        "A  \nB",
    );
    assert_eq!(bad.status.code(), Some(2));
}
