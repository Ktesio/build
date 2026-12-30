//! int-ca1bk4#ac1
#![cfg(unix)]
mod reliability;
use reliability::Repo;
use serde_json::{Value, json};

#[test]
fn different_failure_after_a_focused_fix_still_requires_authority() {
    let r = Repo::new("repair-stop");
    r.put("ktesio.toml","[index]\nmodel='off'\n[verify]\ncommands=['echo lint >> .git/ran && grep clean src/x.rs']\n");
    let i = r.ok(
        &["record", "intent", "--title", "Repair existing task"],
        "Implement the change.",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "fixture"]);
    let p=r.plan(json!({"intent":i["id"],"tasks":[{"goal":"Fix data","files":["src/x.rs"],"check":"grep fixed src/x.rs"}],"triage":[{"task":0,"tier":"deep"}]}));
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let verify = ["verify", t, "--commit"];
    let status = ["verify", t, "--status"];
    for (edit, next) in [("bad", "retry"), ("fixed", "stop")] {
        r.put("src/x.rs", edit);
        let result: Value = serde_json::from_slice(&r.run(&verify, "").stdout).unwrap();
        assert_eq!(result["next"], next, "{result}");
        if next == "stop" {
            assert!(
                !result["failure"]
                    .as_str()
                    .unwrap()
                    .contains("git commit -F"),
                "{result}"
            );
        }
    }
    let receipt = r.ok(&status, "");
    assert_eq!(receipt["safe_to_retry"], false);
    assert_eq!(receipt["failed_check"]["position"], 2);
    assert_eq!(receipt["failed_check"]["source"], "[verify] commands");
    assert!(!receipt.to_string().contains("grep clean"));
    let progress = r.ok(&["status", "--left"], "");
    assert!(progress["left"]["slice"].is_null(), "{progress}");
    assert_eq!(progress["next"]["cmd"], format!("ktb verify {t} --status"));
    let preview = r.ok(&["run", t, "--host", "codex", "--dry-run"], "");
    assert_eq!(preview["tasks"][0]["status"], "stopped");
    assert_eq!(preview["tasks"][0]["attempts"], json!([]));
    assert_eq!(r.ok(&status, ""), receipt);
    assert_eq!(
        std::fs::read_to_string(r.root().join(".git/ran")).unwrap(),
        "lint\n"
    );
    assert!(
        !r.run(
            &[
                "verify",
                t,
                "--acknowledge",
                receipt["id"].as_str().unwrap()
            ],
            ""
        )
        .status
        .success()
    );
    r.put("src/x.rs", "fixed clean");
    r.ok(&["tracker", "choose", "none"], "");
    r.runner();
    assert!(!r.run(&verify, "").status.success());
    let g = r.grant(t, "verify", "bounded-repair");
    assert_eq!(g["snapshot"]["task"]["attempts"], 2);
    assert_eq!(g["snapshot"]["verification"], receipt);
    r.ok(&["workflow", "execute", t, "verify", "staging"], "");
    let done = r.ok(&status, "");
    assert_eq!(done["pass"], true);
    assert!(done["outcome"].as_i64().unwrap() > receipt["outcome"].as_i64().unwrap());
    assert_eq!(r.ok(&["workflow", "inspect", t], "")["task"]["attempts"], 3);
}

#[test]
fn only_blocking_controls_identify_a_failed_check() {
    let r = Repo::new("repair-warning");
    for severity in ["warn", "error"] {
        r.ok(
            &[
                "record",
                "control",
                "--title",
                severity,
                "--severity",
                severity,
                "--check",
                &format!("echo {severity} && exit 1"),
            ],
            "Test guard.",
        );
    }
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "controls"]);
    let p=r.plan(json!({"tasks":[{"goal":"Fix data","files":["src/x.rs"],"check":"grep fixed src/x.rs"}],"triage":[{"task":0,"tier":"deep"}]}));
    let t = p["tasks"][0]["id"].as_str().unwrap();
    r.put("src/x.rs", "fixed");
    for next in ["retry", "stop"] {
        let v: Value = serde_json::from_slice(&r.run(&["verify", t], "").stdout).unwrap();
        assert_eq!(v["next"], next, "{v}");
        if next == "stop" {
            let receipt = r.ok(&["verify", t, "--status"], "");
            assert!(!receipt["recovery"].to_string().contains("workflow inspect"));
            let pos = receipt["failed_check"]["position"].as_u64().unwrap() as usize;
            assert_eq!(v["ran"][pos - 1]["cmd"], "echo error && exit 1", "{v}");
        }
    }
}
