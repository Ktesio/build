//! int-ryz59p#ac1, #435
mod reliability;
use reliability::Repo;
use serde_json::json;
#[test]
fn verdict_round_trip_and_partial_reply() {
    let r = Repo::new("roundtrip");
    let p = r.plan(json!({"tasks":[{"goal":"Design checkout","files":["src/x.rs"],"risk":true}]}));
    let id = &p["tasks"][0]["id"];
    let slice = &p["slice"];
    let mut v = json!({"task":id,"tier":"balanced","effort":"medium","kind":"feature","calls":[]});
    r.plan(json!({"slice":slice,"triage":[v]}));
    v["calls"] = json!([{"text":"Offer guest checkout?","direction":true,"confidence":1,"context":"Login required","why_now":"API starts today","recommend":"Keep login"},{"text":"Migrate today?","risk":true,"subject":"migrate-today"}]);
    let q = r.plan(json!({"slice":slice,"triage":[v]}));
    let card = q["card"].as_str().unwrap();
    for part in [
        "1 of 2",
        "0 left",
        "API starts today",
        "Login required",
        "Keep login",
    ] {
        assert!(card.contains(part), "{card}");
    }
    assert!(
        !r.run(&["verify", id.as_str().unwrap()], "")
            .status
            .success()
    );
    r.ok(
        &[
            "record",
            "decision",
            "--title",
            "Wait",
            "--subject",
            "migrate-today",
            "--tag",
            "unattended",
        ],
        "Unapproved",
    );
    assert_eq!(
        r.plan(json!({"slice":slice}))["calls"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    r.ok(
        &[
            "record",
            "decision",
            "--title",
            "User confirmed migration",
            "--subject",
            "migrate-today",
        ],
        "User asked to migrate.",
    );
    let after = r.plan(json!({"slice":slice}));
    assert!(after["card"].as_str().unwrap().contains("1 of 1"));
    let again = r.plan(json!({"slice":slice}));
    assert_eq!(again["card"], after["card"]);
    assert!(
        again["card"]
            .as_str()
            .unwrap()
            .contains("2 total · 1 answered · 1 remaining")
    );
    assert!(!after["card"].as_str().unwrap().contains("Migrate today?"));
}

#[test]
fn a_question_blocks_descendants_and_keeps_a_portable_subject() {
    let r = Repo::new("downstream");
    let p = r.plan(json!({"tasks":[
        {"goal":"Choose the first label","files":["a.md"],"kind":"docs"},
        {"goal":"Draft the form","files":["b.md"],"kind":"docs","depends":[0]},
        {"goal":"Write the guide","files":["c.md"],"kind":"docs","depends":[1]}
    ],"calls":[{"text":"هل نغيّر الاسم؟","direction":true,"depends":[0]}]}));
    let subject = p["calls"][0]["subject"].as_str().unwrap();
    assert!(!subject.is_empty());
    let last = p["tasks"][2]["id"].as_str().unwrap();
    let result = r.run(&["verify", last], "");
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("needs an answer"),
        "{result:?}"
    );
    r.ok(
        &[
            "record",
            "decision",
            "--title",
            "Keep existing label",
            "--subject",
            subject,
        ],
        "Confirmed by user.",
    );
    let resolved = r.plan(json!({"slice":p["slice"]}));
    assert!(resolved.get("card").is_none());
    assert_eq!(resolved["calls"][0]["policy"], "settled");
}
