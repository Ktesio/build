#![cfg(unix)]
#[path = "support/verify_repo.rs"]
mod verify_repo;
use serde_json::{Value, json};
use verify_repo::Repo;

fn make(name: &str) -> Repo {
    let r = Repo::init("diagnostic", name, None);
    r.put("ktesio.toml", "[index]\nmodel='off'\n");
    r.put("gate.sh", "cat input.txt\nexit 1\n");
    r.put("input.txt", "setup");
    r.start()
}

fn fail(r: &Repo, goal: &str, log: &str) -> String {
    let plan=r.ok(&["plan","--json"],&json!({"tasks":[{"goal":goal,"kind":"check","files":["input.txt","gate.sh"],"check":"sh gate.sh"}]}).to_string());
    let id = plan["tasks"][0]["id"].as_str().unwrap();
    r.put("input.txt", log);
    let output = r.run(&["verify", id, "--json"], "");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let v: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        v["failure"]
            .as_str()
            .unwrap()
            .contains(log.lines().last().unwrap()),
        "{v}"
    );
    id.into()
}
fn learn(r: &Repo) -> Vec<Value> {
    r.ok(&["digest", "--peek", "--json"], "")["learn"]
        .as_array()
        .unwrap()
        .clone()
}

/// int-3m8q07#ac1 The Node suite passed but Vitest failed.
#[test]
fn selects_the_later_assertion() {
    let r = make("mixed");
    fail(
        &r,
        "Mixed test gate",
        "ℹ fail 0\nℹ pass 32\nℹ duration_ms 56\n FAIL  test/item.test.ts > handles empty\nAssertionError: expected 4 to be 5",
    );
    let rows = learn(&r);
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0]["failure"]
            .as_str()
            .unwrap()
            .contains("expected 4 to be 5"),
        "{rows:?}"
    );
}

/// int-3m8q07#ac2 A nonzero count can stand alone, a zero count cannot.
#[test]
fn counts_only_failures() {
    let r = make("counts");
    fail(&r, "Zero count", "ℹ fail 0");
    fail(&r, "Nonzero count", "ℹ fail 10");
    let rows = learn(&r);
    assert!(rows.iter().any(|v| v["failure"] == "ℹ fail 10"), "{rows:?}");
    assert!(!rows.iter().any(|v| v["failure"] == "ℹ fail 0"), "{rows:?}");
}
