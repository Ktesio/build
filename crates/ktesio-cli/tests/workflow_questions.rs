//! int-xm6pp5#ac1
mod reliability;
use reliability::Repo;
use serde_json::json;

#[test]
fn workflow_reports_only_applicable_questions_with_reasons() {
    let r = Repo::new("scope-workflow-questions");
    let t = r.task();
    let inspect = || r.ok(&["workflow", "inspect", &t], "");
    let intent = inspect()["task"]["intent"].as_str().unwrap().to_owned();
    let ask = |title: &str, opts: &[&str]| {
        let mut args = vec!["record", "question", "--title", title];
        args.extend_from_slice(opts);
        r.ok(&args, "Pending.")["id"].clone()
    };
    let other = ask("Pricing", &["--path", "business/pricing.md"]);
    let recursive = ask("Other pricing", &["--path", "**/pricing.md"]);
    let staged = ask("Docs", &["--path", "docs/**"]);
    let global = ask("All work", &[]);
    let linked = ask(
        "Direct",
        &["--path", "other", "--link", &format!("depends_on:{intent}")],
    );
    let local = ask("Source", &["--path", "src"]);
    let v = inspect();
    let blocked = v["blockers"].as_array().unwrap();
    assert!(
        !blocked.contains(&other) && !blocked.contains(&staged),
        "{v}"
    );
    assert!(!blocked.contains(&recursive));
    assert_eq!(blocked.len(), 3);
    for (id, why) in [(&global, "global"), (&linked, "intent"), (&local, "path")] {
        assert!(blocked.contains(id));
        assert!(
            v["questions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|q| q["id"] == *id && q["reason"] == why),
            "{v}"
        );
    }
    r.put("docs/a.md", "x");
    r.git(&["add", "docs/a.md"]);
    let v = inspect();
    assert!(
        v["questions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["id"] == staged && q["path"] == json!("docs/a.md"))
    );
    r.put("business/pricing.md", "changed");
    assert!(inspect()["blockers"].as_array().unwrap().contains(&other));
    assert!(
        inspect()["blockers"]
            .as_array()
            .unwrap()
            .contains(&recursive)
    );
}

#[test]
fn clean_plans_match_normalized_and_intersecting_scopes() {
    let r = Repo::new("scope-workflow-patterns");
    let i = r.ok(
        &["record", "intent", "--title", "Scope test"],
        "Test paths.",
    );
    let plan = r.plan(json!({"intent":i["id"], "tasks":[{"goal":"Check files","files":["./src/x.rs","lib/private/*.rs","web/pay/*.rs"]}]}));
    let task = plan["tasks"][0]["id"].as_str().unwrap();
    let mut ids = Vec::new();
    for path in [
        "src",
        "./lib/*/auth.rs",
        "web/**/foo.rs",
        "lib/public/*.rs",
        "web/pay/*.ts",
    ] {
        ids.push(
            r.ok(
                &["record", "question", "--title", path, "--path", path],
                "Pending.",
            )["id"]
                .clone(),
        );
    }
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "questions"]);
    let snapshot = r.ok(&["workflow", "inspect", task], "");
    assert_eq!(snapshot["changed"], json!([]));
    let blockers = snapshot["blockers"].as_array().unwrap();
    for (index, id) in ids.iter().enumerate() {
        assert_eq!(blockers.contains(id), index < 3, "{snapshot}");
    }
}
