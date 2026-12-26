//! int-2q67b2#ac1 int-2q67b2#ac2 int-2q67b2#ac3
//! Link the workflow scenarios and their isolated Git fixture once.
#![cfg(unix)]
#[path = "workflow/drift_utc.rs"]
mod drift_utc;
#[path = "workflow/node_summary.rs"]
mod node_summary;
#[path = "workflow/npm_diagnostic.rs"]
mod npm_diagnostic;
#[path = "workflow/record_whitespace.rs"]
mod record_whitespace;
#[path = "workflow/review_decisions.rs"]
mod review_decisions;
#[path = "workflow/status_pending.rs"]
mod status_pending;
#[path = "workflow/status_worktrees.rs"]
mod status_worktrees;
#[path = "workflow/task_risk.rs"]
mod task_risk;
#[path = "support/verify_repo.rs"]
mod verify_repo;

// int-bz39sc#ac1
mod reliability;
use reliability::Repo;
#[test]
fn no_uncontrolled_writes() {
    let r = Repo::new("gates");
    let t = r.task();
    r.ok(&["tracker", "choose", "none"], "");
    r.ok(&["workflow", "inspect", &t], "");
    for args in [
        &["run", &t][..],
        &["verify", &t, "--commit"],
        &["workflow", "execute", &t, "deploy-local", "prod"],
    ] {
        assert!(!r.run(args, "").status.success(), "{args:?}");
    }
}
#[cfg(unix)]
#[test]
fn single_use_and_stale_grants() {
    let r = Repo::new("guarded");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.runner();
    let edit = ["workflow", "execute", &t, "edit", "staging"];
    r.grant(&t, "edit", "one");
    r.put("src/x.rs", "pub fn changed() {}");
    assert!(!r.run(&edit, "").status.success());
    r.grant(&t, "edit", "two");
    assert_eq!(r.ok(&edit, "")["remaining"], 900);
    assert!(!r.run(&edit, "").status.success());
    let mut v = r.grant(&t, "research", "three");
    let research = ["workflow", "execute", &t, "research", "staging"];
    assert!(!r.run(&research, "").status.success());
    v["research"] =
        serde_json::json!({"decision":"which path","check":"profile","stop":"identified"});
    v["tokens"] = 800.into();
    r.operator("approval.json", &v.to_string());
    assert!(!r.run(&research, "").status.success());
    v["tokens"] = 50.into();
    r.operator("approval.json", &v.to_string());
    assert_eq!(r.ok(&research, "")["spent"], 150);
}
#[cfg(unix)]
#[test]
fn pipeline_needs_explicit_review_even_on_merge() {
    let r = Repo::new("pipeline");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.git(&["add", "."]);
    r.git(&["commit", "-qm", "scope"]);
    r.runner();
    r.put("src/x.rs", "pub fn changed() {}");
    r.grant(&t, "verify", "check");
    assert_eq!(
        r.ok(&["workflow", "execute", &t, "verify", "staging"], "")["state"],
        "verified"
    );
    let mut g = r.grant(&t, "merge", "merge");
    let merge = ["workflow", "execute", &t, "merge", "staging"];
    assert!(!r.run(&merge, "").status.success());
    g["deployment"] = serde_json::json!({"environment":"staging","method":"pipeline","approval":"user approved","effect":"update","rollback":"revert"});
    r.operator("approval.json", &g.to_string());
    g["deployment"]["environment"] = "prod".into();
    r.operator("approval.json", &g.to_string());
    assert!(!r.run(&merge, "").status.success());
    g["deployment"]["environment"] = "staging".into();
    r.operator("approval.json", &g.to_string());
    assert_eq!(r.ok(&merge, "")["state"], "merged");
    g["action"] = "deploy-local".into();
    g["id"] = "local".into();
    r.operator("approval.json", &g.to_string());
    assert!(
        !r.run(&["workflow", "execute", &t, "deploy-local", "staging"], "")
            .status
            .success()
    );
}

#[test]
fn the_documented_runner_checks_the_snapshot_and_commits() {
    let r = Repo::new("reference-runner");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.git(&["add", "."]);
    r.git(&["commit", "-qm", "scope"]);
    r.runner();
    r.operator(
        "runner",
        include_str!("../../../scripts/controlled-runner.py"),
    );
    let policy = serde_json::json!({"trusted_disposable_fixture":true,"root":r.root().canonicalize().unwrap(),"ktb":env!("CARGO_BIN_EXE_ktb"),"actions":{"verify":{"staging":["verify"]}}});
    r.operator("policy.json", &policy.to_string());
    r.put("src/x.rs", "pub fn changed() {}");
    r.grant(&t, "verify", "check");
    let v = r.ok(&["workflow", "execute", &t, "verify", "staging"], "");
    assert_eq!(
        v["receipt"]["evidence"],
        r.ok(&["verify", &t, "--status"], "")["sha"]
    );
}
