//! int-7pqvf3#ac1 #433
mod reliability;
use reliability::Repo;
use serde_json::json;

#[test]
fn recover_result_and_avoid_duplicate_commit() {
    let r = Repo::new("recover-verify");
    let p = r.plan(
        json!({"tasks":[{"goal":"Fix a typo","files":["src/x.rs"],"check":"git status --short"}]}),
    );
    let id = p["tasks"][0]["id"].as_str().unwrap();
    r.put("src/x.rs", "pub fn changed() {}\n");
    let result = r.ok(&["verify", id, "--commit"], "");
    let receipt = r.ok(&["verify", id, "--status"], "");
    assert_eq!(receipt["state"], "finished");
    assert_eq!(receipt["sha"], result["sha"]);
    assert!(!receipt["sha"].as_str().unwrap().is_empty());
    assert_eq!(receipt["files"], json!(["src/x.rs"]));
    assert_eq!(receipt["safe_to_retry"], false);
    assert_eq!(receipt, r.ok(&["verify", id, "--status"], ""));
    let mut mcp = ktesio_mcp::Server::new(r.root());
    assert_eq!(
        mcp.run("verify", json!({"task":id,"status":true})).unwrap(),
        receipt
    );
    assert!(
        mcp.run("verify", json!({"task":id,"status":true,"commit":true}))
            .is_err()
    );
}
#[cfg(unix)]
#[test]
fn inspect_running_then_interrupted() {
    use std::{process::Command, time::Duration};
    let r = Repo::new("inspect-attempt");
    let p = r.plan(
        json!({"tasks":[{"goal":"Inspect the edit","files":["src/x.rs"],"check":"sleep 2"}]}),
    );
    let id = p["tasks"][0]["id"].as_str().unwrap();
    r.put("src/x.rs", "pub fn a() {}");
    let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
        .args(["verify", id])
        .current_dir(r.root())
        .env("KTESIO_NO_UPDATE_CHECK", "1")
        .spawn()
        .unwrap();
    let mut v = json!(null);
    for _ in 0..80 {
        v = r.ok(&["verify", id, "--status"], "");
        if v["state"] == "running" {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(v["state"], "running", "{v}");
    assert!(!r.run(&["verify", id], "").status.success());
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(r.ok(&["verify", id, "--status"], "")["state"], "unknown");
    assert!(!r.run(&["verify", id], "").status.success());
    assert!(
        !r.run(&["verify", id, "--acknowledge", "wrong"], "")
            .status
            .success()
    );
    assert_eq!(
        r.ok(
            &["verify", id, "--acknowledge", v["id"].as_str().unwrap()],
            ""
        )["state"],
        "acknowledged"
    );
}
