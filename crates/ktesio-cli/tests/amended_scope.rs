//! int-3e37da#ac1
mod reliability;
use reliability::Repo;
use serde_json::{Value, json};

fn plan(r: &Repo) -> Value {
    r.plan(json!({"tasks":[{"goal":"Store rows","files":["old/a.rs","old/b.rs"]},{"goal":"Read rows","files":["shared.rs"]}],"calls":[{"text":"Keep rows in arrival order","confidence":0.99,"recommend":"Rows keep arrival order"}]}))
}
fn amend(r: &Repo, p: &Value, files: Value) -> Value {
    r.plan(
        json!({"slice":p["slice"],"amend":true,"tasks":[{"id":p["tasks"][0]["id"],"files":files}]}),
    )
}
fn path(p: &Value) -> String {
    format!(
        ".ktesio/assumptions/{}.md",
        p["calls"][0]["id"].as_str().unwrap()
    )
}
#[test]
fn refresh_unpublished_scope_only_for_the_tasks_using_it() {
    let r = Repo::new("scope-amend");
    let p = plan(&r);
    let file = r.root().join(path(&p));
    let q = amend(&r, &p, json!(["new/x.rs", "new/test.rs", "CHANGELOG.md"]));
    assert_eq!(q["tasks"][0]["id"], p["tasks"][0]["id"]);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("new/test.rs")
            && text.contains("shared.rs")
            && !text.contains("old/")
            && !text.contains("CHANGELOG"),
        "{text}"
    );
    amend(&r, &p, json!(["new/x.rs"]));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("new/x.rs") && !text.contains("new/test.rs"),
        "{text}"
    );
    r.put("new/x.rs", "pub fn example() {}\n");
    let result = r.ok(
        &["verify", p["tasks"][0]["id"].as_str().unwrap(), "--commit"],
        "",
    );
    assert_eq!(result["pass"], true, "{result}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}
#[test]
fn committed_or_edited_scope_requires_reconciliation() {
    for mode in [
        "commit",
        "manual",
        "stage",
        "sibling",
        "linked",
        "attempted",
    ] {
        let r = Repo::new(&format!("protect-scope-{mode}"));
        let p = plan(&r);
        let name = path(&p);
        let file = r.root().join(&name);
        if mode == "linked" {
            let id = p["calls"][0]["id"].as_str().unwrap();
            r.ok(
                &[
                    "record",
                    "decision",
                    "--title",
                    "Keep ordering",
                    "--link",
                    &format!("depends_on:{id}"),
                ],
                "This decision relies on the draft.",
            );
        } else if mode == "attempted" {
            let t = p["tasks"][0]["id"].as_str().unwrap();
            let out: Value = serde_json::from_slice(&r.run(&["verify", t], "").stdout).unwrap();
            assert_eq!(out["pass"], false, "{out}");
        } else if mode == "manual" {
            r.put(
                &name,
                &std::fs::read_to_string(&file)
                    .unwrap()
                    .replace("old/a.rs", "custom.rs"),
            );
        } else {
            r.git(&["add", &name]);
            if mode == "commit" || mode == "sibling" {
                r.git(&["commit", "-qm", "existing scope"]);
                if mode == "sibling" {
                    r.git(&["switch", "--detach", "HEAD~1"]);
                    r.git(&["restore", "--source", "@{-1}", "--worktree", "--", &name]);
                }
            }
        }
        let before = std::fs::read_to_string(&file).unwrap();
        let q = amend(&r, &p, json!(["new/x.rs"]));
        assert_eq!(before, std::fs::read_to_string(&file).unwrap());
        let warn = q["warn"].to_string();
        assert!(
            warn.contains(p["calls"][0]["id"].as_str().unwrap()) && warn.contains("supersede"),
            "{q}"
        );
    }
}

#[test]
fn an_invalid_record_path_never_damages_the_existing_draft() {
    let r = Repo::new("scope-amend-invalid");
    let p = plan(&r);
    let name = r.root().join(path(&p));
    let before = std::fs::read(&name).unwrap();
    let result = amend(&r, &p, json!([r"src\new.rs"]));
    assert!(result["warn"].to_string().contains("supersede"), "{result}");
    assert_eq!(std::fs::read(name).unwrap(), before);
}

#[test]
fn closing_a_failed_plan_cannot_make_a_used_assumption_editable() {
    let r = Repo::new("scope-amend-closed");
    let p = plan(&r);
    let name = r.root().join(path(&p));
    let before = std::fs::read(&name).unwrap();
    let t = p["tasks"][0]["id"].as_str().unwrap();
    let out: Value = serde_json::from_slice(&r.run(&["verify", t], "").stdout).unwrap();
    assert_eq!(out["pass"], false, "{out}");
    r.ok(&["plan", "--close", p["slice"].as_str().unwrap()], "");
    let next = plan(&r);
    assert_eq!(path(&p), path(&next));
    let amended = amend(&r, &next, json!(["new/x.rs"]));
    assert_eq!(std::fs::read(name).unwrap(), before);
    assert!(
        amended["warn"].to_string().contains("supersede"),
        "{amended}"
    );
}
