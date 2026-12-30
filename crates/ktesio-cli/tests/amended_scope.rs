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
    for mode in ["commit", "manual", "stage"] {
        let r = Repo::new(&format!("protect-scope-{mode}"));
        let p = plan(&r);
        let name = path(&p);
        let file = r.root().join(&name);
        if mode == "manual" {
            r.put(
                &name,
                &std::fs::read_to_string(&file)
                    .unwrap()
                    .replace("old/a.rs", "custom.rs"),
            );
        } else {
            r.git(&["add", &name]);
            if mode == "commit" {
                r.git(&["commit", "-qm", "existing scope"]);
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
