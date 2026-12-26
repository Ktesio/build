//! int-gad63z#ac1
mod reliability;
use reliability::Repo;
#[test]
fn remember_none_without_tools() {
    let r = Repo::new("none");
    r.ok(&["tracker", "choose", "none"], "");
    r.ok(&["tracker", "queue", "abc", "planned", "none"], "");
    r.ok(&["tracker", "sync"], "");
    assert_eq!(r.ok(&["status"], "")["work_items"]["provider"], "none");
    assert!(
        !r.run(&["tracker", "push", "--repo", "org/repo"], "")
            .status
            .success()
    );
}
#[cfg(unix)]
#[test]
fn read_back_after_an_outage() {
    for provider in ["github", "linear", "azdo", "fibery"] {
        let r = Repo::new(provider);
        r.ok(&["tracker", "choose", provider, "team/project"], "");
        assert!(
            r.ok(&["tracker", "guide"], "")["guide"]
                .as_str()
                .unwrap()
                .contains("Bind")
        );
        for _ in 0..2 {
            assert_eq!(
                r.ok(&["tracker", "queue", "key", "planned", "link"], "")["pending"],
                1
            );
        }
        assert!(!r.run(&["tracker", "sync"], "").status.success());
        assert!(!r.run(&["tracker", "choose", "none"], "").status.success());
        r.runner();
        r.operator("revoked", "");
        assert!(!r.run(&["tracker", "sync"], "").status.success());
        assert!(!r.control().join("database").exists());
        std::fs::remove_file(r.control().join("revoked")).unwrap();
        r.operator("lose-reply", "");
        assert!(!r.run(&["tracker", "sync"], "").status.success());
        assert_eq!(r.ok(&["status"], "")["work_items"]["pending"], 1);
        assert_eq!(r.ok(&["tracker", "sync"], "")["pending"], 0);
        let link = r.ok(&["tracker", "status"], "")["items"]["links"]["key"].clone();
        assert_eq!(link["id"], "42");
        assert_eq!(link["version"], "1");
        std::fs::remove_file(r.control().join("lose-reply")).unwrap();
        r.operator("database", r#"{"id":"42","version":"2","note":"human"}"#);
        r.ok(&["tracker", "queue", "key", "verified", "PR"], "");
        assert!(!r.run(&["tracker", "sync"], "").status.success());
        r.ok(&["tracker", "bind", "key", "42", "2"], "");
        r.ok(&["tracker", "sync"], "");
        let db = std::fs::read_to_string(r.control().join("database")).unwrap();
        assert!(db.contains("human") && db.contains("verified"));
    }
}

#[cfg(unix)]
#[test]
fn an_uncommitted_pivot_blocks_replay() {
    let r = Repo::new("stale-plan");
    let task = r.task();
    r.ok(&["tracker", "choose", "github", "org/repo"], "");
    let snap = r.ok(&["workflow", "inspect", &task], "");
    let key = snap["task"]["intent"].as_str().unwrap();
    r.ok(&["tracker", "queue", key, "planned", "proposal"], "");
    r.runner();
    r.operator("reject-write", "");
    assert!(!r.run(&["tracker", "sync"], "").status.success());
    r.ok(
        &[
            "record",
            "intent",
            "--title",
            "Replacement",
            "--supersedes",
            key,
        ],
        "User redirected the work.",
    );
    let pending = r.ok(&["tracker", "status"], "");
    let attempted = &pending["items"]["pending"][0];
    assert_eq!(attempted["attempted"], true);
    assert!(
        !r.run(
            &[
                "tracker",
                "retire",
                attempted["operation"].as_str().unwrap()
            ],
            ""
        )
        .status
        .success()
    );
    r.operator("absence", "");
    let result = r.run(&["tracker", "sync"], "");
    assert!(!result.status.success());
    assert!(!r.control().join("database").exists());
    assert_eq!(r.ok(&["tracker", "status"], "")["summary"]["pending"], 1);
    let status = r.ok(&["tracker", "status"], "");
    let change = &status["items"]["pending"][0];
    assert_eq!(change["attempted"], false);
    let op = change["operation"].as_str().unwrap();
    let retire = ["tracker", "retire", op];
    assert!(!r.run(&retire, "").status.success());
    let mut approval = serde_json::json!({"root":r.root().canonicalize().unwrap(),"destination":status["items"]["destination"],"change":change,"reason":"superseded","expires":0});
    r.operator("retire.json", &approval.to_string());
    assert!(!r.run(&retire, "").status.success());
    approval["expires"] = 4102444800u64.into();
    r.operator("retire.json", &approval.to_string());
    assert_eq!(r.ok(&retire, "")["pending"], 0);
    assert!(r.control().join(format!("retired-{op}.json")).is_file());
    assert!(!r.run(&retire, "").status.success());
    assert!(!r.control().join("database").exists());
}
