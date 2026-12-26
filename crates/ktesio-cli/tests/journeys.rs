//! int-41wshg#ac1 Exercise shared entry, evidence, and handoff rules.
mod reliability;
use reliability::Repo;
use serde_json::json;

#[test]
fn fresh_and_existing_install_preserve_the_project() {
    let r = Repo::new("adopt-workflow");
    r.put("src/x.rs", "work in progress");
    for host in ["claude", "codex", "opencode", "copilot"] {
        r.ok(&["init", "--host", host], "");
        let again = r.ok(&["init", "--host", host], "");
        assert!(
            !again["steps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["state"] == "created")
        );
        assert_eq!(
            std::fs::read_to_string(r.root().join("src/x.rs")).unwrap(),
            "work in progress"
        );
    }
    let guide =
        std::fs::read_to_string(r.root().join(".agents/skills/ktb-workflow/SKILL.md")).unwrap();
    for term in [
        "New product",
        "Existing product",
        "Pivot",
        "profile",
        "correctness",
        "copy alone",
        "keyboard",
        "RTL",
        "recovery",
        "approved decision",
        "why now",
        "controlled runner",
        "independent reversible work",
    ] {
        assert!(
            guide.to_lowercase().contains(&term.to_lowercase()),
            "{term}"
        );
    }
}
#[test]
fn changing_the_goal_invalidates_the_worker() {
    let r = Repo::new("pivot-worker");
    let task = r.task();
    let snapshot = r.ok(&["workflow", "inspect", &task], "");
    r.ok(
        &[
            "record",
            "intent",
            "--title",
            "New scope",
            "--supersedes",
            snapshot["task"]["intent"].as_str().unwrap(),
        ],
        "The user changed the outcome.",
    );
    assert!(!r.run(&["workflow", "inspect", &task], "").status.success());
}
#[test]
fn design_only_requires_an_answer_before_dependent_work() {
    let r = Repo::new("copy-alone");
    let p=r.plan(json!({"tasks":[{"goal":"Draft error copy","files":["error.md"],"kind":"docs"}],"calls":[{"text":"Change the error label?","direction":true,"confidence":1,"recommend":"Keep approved copy","context":"Voice guide","why_now":"Draft depends on approved text"}]}));
    assert!(p["card"].as_str().unwrap().contains("Voice guide"));
    let st = r.ok(&["status"], "");
    assert_eq!(st["open"]["questions"], 1);
    assert_eq!(st["next"]["action"], "resolve outstanding decisions");
    assert!(!r.root().join("error.md").exists());
}
#[cfg(unix)]
#[test]
fn keep_only_reversible_work_moving_until_sync() {
    let r = Repo::new("outage-workflow");
    let t = r.task();
    r.ok(&["tracker", "choose", "linear", "team/project"], "");
    r.ok(&["tracker", "queue", "other", "blocked", "evidence"], "");
    r.runner();
    r.operator("offline", "");
    let mut g = r.grant(&t, "edit", "isolated");
    let edit = ["workflow", "execute", &t, "edit", "staging"];
    assert!(!r.run(&edit, "").status.success());
    g["independent"] = true.into();
    r.operator("approval.json", &g.to_string());
    assert_eq!(r.ok(&edit, "")["tracker"]["pending"], 2);
    r.grant(&t, "complete", "finish");
    assert!(
        !r.run(&["workflow", "execute", &t, "complete", "staging"], "")
            .status
            .success()
    );
}

/// Each command reconnects in a new process. No live credentials or pipeline.
#[cfg(unix)]
#[test]
fn resume_after_lost_replies_and_an_external_edit() {
    let r = Repo::new("recover-release");
    let task = r.task();
    r.ok(&["tracker", "choose", "github", "owner/project"], "");
    r.git(&["add", "."]);
    r.git(&["commit", "-qm", "approved plan"]);
    r.runner();
    let plan = r.grant(&task, "plan", "initial");
    let key = plan["snapshot"]["task"]["intent"].as_str().unwrap();
    r.operator("lose-reply", "");
    r.ok(&["workflow", "execute", &task, "plan", "staging"], "");
    for _ in 0..2 {
        assert_eq!(r.ok(&["tracker", "sync"], "")["pending"], 0);
        assert_eq!(
            r.ok(&["tracker", "status"], "")["items"]["links"][key]["version"],
            "1"
        );
    }
    std::fs::remove_file(r.control().join("lose-reply")).unwrap();
    r.put("src/x.rs", "pub fn changed() {}");
    r.grant(&task, "verify", "verification");
    r.ok(&["workflow", "execute", &task, "verify", "staging"], "");
    let status = ["verify", &task, "--status"];
    let result = r.ok(&status, "");
    let run = ["workflow", "execute", &task, "merge", "staging"];
    let deployment = json!({"environment":"staging","method":"pipeline","effect":"update","approval":"user approved","rollback":"revert pipeline"});
    let mut stale = r.grant(&task, "merge", "stale");
    stale["deployment"] = deployment.clone();
    r.operator("approval.json", &stale.to_string());
    r.operator(
        "database",
        r#"{"id":"42","version":"3","note":"change requirement"}"#,
    );
    assert!(!r.run(&run, "").status.success());
    r.ok(&["tracker", "bind", key, "42", "3"], "");
    assert!(!r.run(&run, "").status.success());
    // Reviewing a new version cannot preserve old release evidence.
    let mut review = r.grant(&task, "merge", "review");
    review["deployment"] = deployment.clone();
    r.operator("approval.json", &review.to_string());
    assert!(!r.run(&run, "").status.success());
    r.ok(
        &[
            "tracker",
            "queue",
            key,
            "verified",
            result["sha"].as_str().unwrap(),
        ],
        "",
    );
    r.ok(&["tracker", "sync"], "");
    let mut fresh = r.grant(&task, "merge", "approved");
    assert!(!r.run(&run, "").status.success());
    fresh["deployment"] = deployment.clone();
    r.operator("approval.json", &fresh.to_string());
    assert_eq!(r.ok(&run, "")["state"], "merged");
    assert_eq!(r.ok(&status, ""), result);
    assert_eq!(
        r.ok(&["workflow", "status", "approved"], "")["outcome"]["state"],
        "merged"
    );
    let mut deploy = r.grant(&task, "deploy", "rollout");
    deploy["deployment"] = deployment.clone();
    r.operator("approval.json", &deploy.to_string());
    r.operator("failed-deployment", "");
    assert!(
        !r.run(&["workflow", "execute", &task, "deploy", "staging"], "")
            .status
            .success()
    );
    assert_eq!(
        r.ok(&["workflow", "status", "rollout"], "")["state"],
        "pending"
    );
    let mut rollback = r.grant(&task, "rollback", "restore");
    rollback["deployment"] = deployment;
    r.operator("approval.json", &rollback.to_string());
    let restore = ["workflow", "execute", &task, "rollback", "staging"];
    assert!(!r.run(&restore, "").status.success());
    // Operator confirmed the failure at the pipeline and archived the marker.
    std::fs::rename(
        r.control().join("pending-action"),
        r.control().join("failed-rollout"),
    )
    .unwrap();
    std::fs::remove_file(r.control().join("failed-deployment")).unwrap();
    assert_eq!(r.ok(&restore, "")["receipt"]["action"], "rollback");
    r.operator("lose-reply", "");
    r.grant(&task, "complete", "finish");
    assert_eq!(
        r.ok(&["workflow", "execute", &task, "complete", "staging"], "")["state"],
        "completion-pending"
    );
    assert_eq!(r.ok(&["tracker", "sync"], "")["pending"], 0);
    assert_eq!(
        r.ok(&["tracker", "status"], "")["items"]["links"][key]["event"],
        "closed"
    );
}
