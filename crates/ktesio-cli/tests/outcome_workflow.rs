//! Offline tests for controlled progress. int-act5c8#ac1
#![cfg(unix)]
mod reliability;
use reliability::Repo;
use serde_json::{Value, json};
fn tick() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}
fn records(r: &Repo, t: &str, e: Value) {
    let intent = r.ok(&["workflow", "inspect", t], "")["task"]["intent"]
        .as_str()
        .unwrap()
        .to_string();
    r.operator(&format!("outcome-{intent}.json"), &e.to_string());
}
fn review() -> Value {
    json!({"diagnostic":"replay locally","investment":"change environment","defer":"leave paused","estimated_seconds":20,"cost":"no spend","decision":"replay"})
}
#[test]
fn action_requires_scope_review_after_two_misses() {
    let r = Repo::new("outcome-review");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.runner();
    let now = tick();
    records(
        &r,
        &t,
        json!({"started_at":now-2400,"condition":"wake twice","next_proof":"exchange","events":[{"kind":"proof","at":now-2300,"id":"auth","stage":1},{"kind":"attempt","at":now-40,"id":"a","stage":2},{"kind":"attempt","at":now-30,"id":"b","stage":2}]}),
    );
    let p = r.ok(&["workflow", "progress", &t], "");
    assert_eq!(p["state"], "review");
    assert_eq!(p["reasons"], json!(["misses"]));
    assert_eq!(p["progress"]["proof"], "auth");
    let mut grant = r.grant(&t, "edit", "bounded");
    let args = ["workflow", "execute", &t, "edit", "staging"];
    assert!(!r.run(&args, "").status.success());
    assert!(!r.control().join("pending-action").exists());
    grant["review"] = review();
    r.operator("approval.json", &grant.to_string());
    r.ok(&args, "");
    assert!(!r.run(&args, "").status.success());
}
#[test]
fn only_new_proof_advances_the_clock() {
    let r = Repo::new("outcome-clock");
    let t = r.task();
    let now = tick();
    for (seconds, state) in [(0, "tracking"), (1850, "warning"), (5450, "review")] {
        records(&r, &t, json!({"started_at":now-seconds}));
        assert_eq!(r.ok(&["workflow", "progress", &t], "")["state"], state);
    }
    let mut e = json!({"started_at":now-6000,"events":[{"kind":"prerequisite","id":"pr1","at":now-10},{"kind":"prerequisite","id":"pr2","at":now-5}]});
    records(&r, &t, e.clone());
    assert_eq!(
        r.ok(&["workflow", "progress", &t], "")["reasons"],
        json!(["elapsed", "prerequisites"])
    );
    e["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"at":now,"id":"first","kind":"proof","stage":1}));
    records(&r, &t, e.clone());
    assert_eq!(r.ok(&["workflow", "progress", &t], "")["state"], "tracking");
    e["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"at":now,"id":"first","kind":"proof","stage":2}));
    records(&r, &t, e);
    assert!(!r.run(&["workflow", "inspect", &t], "").status.success());
}

// int-act5c8#ac2
#[test]
fn preview_deduplicates_intervals_and_reserves_cleanup() {
    let r = Repo::new("outcome-cost");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.runner();
    let now = tick();
    let mut e = json!({"costs":{"limit_usd_micro":100,"model_usd_micro":60,"infrastructure_usd_micro":25,"next_usd_micro":10,"cleanup_usd_micro":8,
 "intervals":[{"kind":"ci","start":now-70,"end":now-20},{"kind":"human_wait","start":now-40,"end":now}]}});
    records(&r, &t, e.clone());
    let p = r.ok(&["workflow", "progress", &t], "");
    assert_eq!(p["usage"]["combined_elapsed_ms"], 70000);
    assert_eq!(p["usage"]["total_usd_micro"], 85);
    assert_eq!(p["usage"]["remaining_usd_micro"], 7);
    assert!(p["usage"]["per_accepted_usd_micro"].is_null());
    assert!(p["forecast"]["median_ms"].is_null());
    assert_eq!(p["state"], "budget_hold");
    let mut g = r.grant(&t, "edit", "limited");
    g["review"] = review();
    r.operator("approval.json", &g.to_string());
    assert!(
        !r.run(&["workflow", "execute", &t, "edit", "staging"], "")
            .status
            .success()
    );
    let mut missing = e.clone();
    missing["costs"]["cleanup_usd_micro"] = Value::Null;
    records(&r, &t, missing);
    assert_eq!(
        r.ok(&["workflow", "progress", &t], "")["state"],
        "budget_hold"
    );
    e["costs"]["model_usd_micro"] = Value::Null;
    records(&r, &t, e);
    let p = r.ok(&["workflow", "progress", &t], "");
    assert!(p["usage"]["total_usd_micro"].is_null());
    assert_eq!(p["state"], "budget_hold");
}

#[test]
fn metered_grants_require_reconciliation_before_more_spending() {
    let r = Repo::new("outcome-reconcile");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.runner();
    let mut e = json!({"costs":{"limit_usd_micro":100,"model_usd_micro":60,"infrastructure_usd_micro":20,"next_usd_micro":10,"cleanup_usd_micro":5}});
    records(&r, &t, e.clone());
    let run = ["workflow", "execute", &t, "edit", "staging"];
    r.grant(&t, "edit", "first");
    r.ok(&run, "");
    let report = r.ok(&["workflow", "progress", &t], "");
    assert_eq!(report["progress"]["last_metered"], "first");
    assert_eq!(report["state"], "budget_hold");
    r.grant(&t, "edit", "second");
    assert!(!r.run(&run, "").status.success());
    e["costs"]["reconciled"] = json!("first");
    e["costs"]["model_usd_micro"] = json!(65);
    records(&r, &t, e);
    r.grant(&t, "edit", "second");
    r.ok(&run, "");
}

#[test]
fn metered_verification_reinspects_before_dispatch_and_follows_the_status_move() {
    let r = Repo::new("metered-status");
    r.put("ktesio.toml","[index]\nmodel='off'\n[[status]]\nname='working'\nactive=true\non={built='review'}\n[[status]]\nname='review'\nnext=false\n[[status]]\nname='done'\ndone=true\n");
    r.put(".ktesio/intents/int-b00001.md","+++\nid = \"int-b00001\"\nkind = \"intent\"\ntitle = \"Metered\"\ncreated = \"2026-01-01\"\ntags = [\"status-working\"]\n+++\n\nCheck the result.\nac1: it works\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "fixture"]);
    r.ok(&["tracker", "choose", "none"], "");
    let plan = r.plan(json!({"intent":"int-b00001","tasks":[{"goal":"Add test","files":["tests/b.rs"],"acs":["ac1"],"check":"git status --short"}]}));
    let t = plan["tasks"][0]["id"].as_str().unwrap();
    r.operator(
        "runner",
        include_str!("../../../scripts/controlled-runner.py"),
    );
    r.operator("policy.json",&json!({"root":r.root(),"ktb":env!("CARGO_BIN_EXE_ktb"),"actions":{"verify":{"staging":["verify"]}},"trusted_disposable_fixture":true}).to_string());
    r.put("tests/b.rs", "// int-b00001#ac1\n");
    records(
        &r,
        t,
        json!({"costs":{"limit_usd_micro":100,"model_usd_micro":5,"infrastructure_usd_micro":1,"next_usd_micro":3,"cleanup_usd_micro":0}}),
    );
    r.grant(t, "verify", "metered");
    r.ok(&["workflow", "execute", t, "verify", "staging"], "");
    let p = r.ok(&["workflow", "progress", t], "");
    assert_ne!(p["intent"], "int-b00001", "{p}");
    assert_eq!(p["progress"]["ledger"], "int-b00001");
    assert_eq!(p["progress"]["last_metered"], "metered");
    assert_eq!(p["state"], "budget_hold");
    // A second ledger on another equivalent ID must not hide a prior hold.
    r.operator(
        &format!("outcome-{}.json", p["intent"].as_str().unwrap()),
        "{}",
    );
    let p = r.ok(&["workflow", "progress", t], "");
    assert_eq!(
        p["progress"]["conflicting_ledgers"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(p["state"], "budget_hold");
}

// int-act5c8#ac3
#[test]
fn retry_resumes_passes_and_preserves_receipts() {
    let r = Repo::new("recover-history");
    r.put("ktesio.toml","[index]\nmodel='off'\n[verify]\ncommands=['echo check >> .git/count','test -f .git/ready']\n");
    let t = r.task();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "fixture"]);
    r.put("src/x.rs", "pub fn changed() {}");
    let args = ["verify", &t, "--commit"];
    assert!(!r.run(&args, "").status.success());
    let first = r.ok(&["verify", &t, "--status"], "");
    assert_eq!(first["failure_kind"], "check");
    r.put(".git/ready", "yes");
    let v = r.ok(&args, "");
    assert_eq!(v["ran"][1]["cached"], true, "{v}");
    let h = r.ok(&["workflow", "attempts", &t], "");
    assert_eq!(h["receipts"][1], first);
    assert_eq!(h["receipts"][0]["reused"], 2);
    let p = r.ok(&["workflow", "progress", &t], "");
    assert!(p["forecast"]["samples"].as_u64().unwrap() >= 1);
    // Hosted outcomes report worker time. Only the receipt times verification.
    let conn =
        ktesio_store::rusqlite::Connection::open(r.root().join(".ktesio/cache/index.db")).unwrap();
    conn.execute(
        "UPDATE outcomes SET host='fixture',ms=9999999 WHERE task=?1",
        [&t],
    )
    .unwrap();
    drop(conn);
    let p = r.ok(&["workflow", "progress", &t], "");
    assert_eq!(p["usage"]["unknown_durations"], 0);
    assert_eq!(
        p["usage"]["verify_ms"].as_u64().unwrap(),
        h["receipts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["duration_ms"].as_u64().unwrap())
            .sum::<u64>()
    );
    assert!(p["forecast"]["p90_ms"].as_u64().unwrap() < 9999999);
    assert_eq!(
        std::fs::read_to_string(r.root().join(".git/count")).unwrap(),
        "check\n"
    );
}

#[test]
fn full_verification_runs_even_unaffected_lanes_and_ignores_cache() {
    for full in [false, true] {
        let r = Repo::new(&format!("full-{full}"));
        r.put("ktesio.toml",&format!("[index]\nmodel='off'\n[verify]\nfull={full}\ncommands=[{{run='echo web >> .git/web',paths=['web']}}, 'echo ran >> .git/all']\n"));
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "fixture"]);
        r.put("src/x.rs", "pub fn changed() {}");
        for _ in 0..2 {
            r.ok(&["verify", "test files"], "");
        }
        assert_eq!(r.root().join(".git/web").exists(), full);
        assert_eq!(
            std::fs::read_to_string(r.root().join(".git/all"))
                .unwrap()
                .lines()
                .count(),
            if full { 2 } else { 1 }
        );
    }
}

#[test]
fn forced_failure_invalidates_the_earlier_pass() {
    let r = Repo::new("forced-failure");
    r.put(
        "ktesio.toml",
        "[index]\nmodel='off'\n[verify]\ncommands=['test ! -f .git/broken']\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "fixture"]);
    r.put("src/x.rs", "pub fn changed() {}");
    let run = |full| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.env_clear()
            .env("HOME", r.root().parent().unwrap().join("home"))
            .env("KTESIO_APPS_DIR", r.root().parent().unwrap().join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .current_dir(r.root())
            .args(["verify", "test files", "--json"]);
        if full {
            c.env("KTESIO_RECHECK_ALL", "1");
        }
        let out = c.output().unwrap();
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    assert_eq!(run(false)["pass"], true);
    let conn =
        ktesio_store::rusqlite::Connection::open(r.root().join(".ktesio/cache/index.db")).unwrap();
    let pass: i64 = conn
        .query_row("SELECT key FROM verify_cache LIMIT 1", [], |row| row.get(0))
        .unwrap();
    r.put(".git/broken", "true");
    assert_eq!(run(true)["pass"], false);
    // Simulate a sibling that finished after the forced run invalidated it.
    conn.execute("INSERT INTO verify_cache(key,at) VALUES(?1,0)", [pass])
        .unwrap();
    drop(conn);
    assert_eq!(run(false)["pass"], false);
}

#[test]
fn environment_change_invalidates_a_pass_without_recording_the_value() {
    let r = Repo::new("repair-environment");
    r.put(
        "ktesio.toml",
        "[index]\nmodel='off'\n[verify]\ncommands=['test -z \"$KTESIO_ACTIVE_ACTION\" && echo ran >> .git/count']\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "fixture"]);
    r.put("src/x.rs", "pub fn changed() {}");
    for (value, action, cached) in [
        ("fixture-a", "one", false),
        ("fixture-a", "two", true),
        ("fixture-b", "three", false),
    ] {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.env_clear()
            .env("HOME", r.root().parent().unwrap().join("home"))
            .env("KTESIO_APPS_DIR", r.root().parent().unwrap().join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("FIXTURE_INPUT", value)
            .env("KTESIO_ACTIVE_ACTION", action)
            .current_dir(r.root())
            .args(["verify", "test files", "--json"]);
        let out = c.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["ran"][0]["cached"] == true, cached);
        assert!(!v.to_string().contains(value));
    }
}

// int-act5c8#ac4
#[test]
fn live_readiness_stops_before_a_receipt_or_token_reservation() {
    let r = Repo::new("live-readiness");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "fixture"]);
    r.runner();
    r.put("src/x.rs", "pub fn fresh() {}");
    r.grant(&t, "verify", "v");
    r.ok(&["workflow", "execute", &t, "verify", "staging"], "");
    let mut grant = r.grant(&t, "deploy", "live");
    grant["deployment"] = json!({"environment":"staging","method":"pipeline","approval":"fixture","effect":"test","rollback":"clean"});
    let check = ["workflow", "readiness", &t, "deploy", "staging"];
    let run = ["workflow", "execute", &t, "deploy", "staging"];
    let ready = grant["readiness"].clone();
    for (key, bad) in [
        ("revision", json!("old")),
        ("permissions", json!(false)),
        ("credentials_until", json!(1)),
        ("first_failure", json!("")),
        ("dns", json!(false)),
        ("network", json!(false)),
        ("cleanup_authorized", json!(false)),
        ("cleanup_s", json!(20)),
        ("run_s", json!(u64::MAX)),
        ("expected_usd_micro", json!(u64::MAX)),
        ("reviewer", json!("operator")),
    ] {
        grant["readiness"] = ready.clone();
        grant["readiness"][key] = bad;
        r.operator("approval.json", &grant.to_string());
        let p = r.ok(&check, "");
        assert_eq!(p["ready"], false, "{key} {p}");
        assert!(!r.run(&run, "").status.success(), "{key}");
        assert!(!r.control().join("action-live.json").exists());
    }
    grant["readiness"] = Value::Null;
    r.operator("approval.json", &grant.to_string());
    assert!(!r.run(&run, "").status.success());
    grant["readiness"] = ready;
    r.operator("approval.json", &grant.to_string());
    assert_eq!(r.ok(&check, "")["ready"], true);
    assert_eq!(r.ok(&run, "")["receipt"]["action"], "deploy");
}

#[test]
fn shared_receipts_survive_the_merge_and_an_unconfirmed_dispatch() {
    let r = Repo::new("shared-managed");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.git(&["add", "."]);
    r.git(&["commit", "-qm", "scope"]);
    r.runner();
    let i = r.ok(&["workflow", "progress", &t], "")["intent"]
        .as_str()
        .unwrap()
        .to_string();
    r.ok(&["workflow", "focus", &i], "");
    r.put("src/x.rs", "fn changed() {}\n");
    r.grant(&t, "verify", "checked");
    r.ok(&["workflow", "execute", &t, "verify", "staging"], "");
    let approve = |action: &str, id: &str| {
        let mut g = r.grant(&t, action, id);
        g["deployment"] = json!({"environment":"staging","method":"pipeline","approval":"user approved","effect":"update","rollback":"revert"});
        r.operator("approval.json", &g.to_string());
    };
    approve("merge", "merged");
    r.ok(&["workflow", "execute", &t, "merge", "staging"], "");
    let progress = || r.ok(&["workflow", "progress", &t], "");
    assert_eq!(progress()["progress"]["shared"]["prerequisites"], 1);
    assert_eq!(
        progress()["progress"]["shared"]["last_event"]["kind"],
        "merge"
    );
    approve("deploy", "unsure");
    r.operator("failed-deployment", "");
    assert!(
        !r.run(&["workflow", "execute", &t, "deploy", "staging"], "")
            .status
            .success()
    );
    let p = progress();
    assert_eq!(p["progress"]["shared"]["last_event"]["kind"], "unconfirmed");
    assert_eq!(p["progress"]["shared"]["misses"], 1);
    assert!(r.control().join("pending-action").exists());
}

#[test]
fn shared_capture_error_cannot_strand_a_confirmed_merge() {
    let r = Repo::new("shared-collision");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.git(&["add", "."]);
    r.git(&["commit", "-qm", "scope"]);
    r.runner();
    let i = r.ok(&["workflow", "progress", &t], "")["intent"]
        .as_str()
        .unwrap()
        .to_string();
    r.ok(&["workflow", "focus", &i], "");
    r.ok(
        &["workflow", "observe", &t, "attempt", "action-example"],
        "",
    );
    r.put("src/x.rs", "fn changed() {}\n");
    r.grant(&t, "verify", "ready");
    r.ok(&["workflow", "execute", &t, "verify", "staging"], "");
    let mut g = r.grant(&t, "merge", "example");
    g["deployment"] = json!({"environment":"staging","method":"pipeline","approval":"user approved","effect":"update","rollback":"revert"});
    r.operator("approval.json", &g.to_string());
    let merged = r.ok(&["workflow", "execute", &t, "merge", "staging"], "");
    assert_eq!(merged["state"], "merged");
    assert!(merged["observation_error"].is_string());
    assert!(!r.control().join("pending-action").exists());
    assert_eq!(
        r.ok(&["workflow", "status", "example"], "")["outcome"],
        merged
    );
}

#[test]
fn mismatched_runner_reply_is_unconfirmed() {
    let r = Repo::new("mismatched-runner");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    let i = r.ok(&["workflow", "progress", &t], "")["intent"]
        .as_str()
        .unwrap()
        .to_string();
    r.ok(&["workflow", "focus", &i], "");
    r.operator("runner", "#!/bin/sh\ncat >/dev/null\necho '{}'\n");
    r.grant(&t, "edit", "missing");
    assert!(
        !r.run(&["workflow", "execute", &t, "edit", "staging"], "")
            .status
            .success()
    );
    assert_eq!(
        r.ok(&["workflow", "progress", &t], "")["progress"]["shared"]["last_event"]["kind"],
        "unconfirmed"
    );
}

#[test]
fn local_decisions_never_replace_a_grant_and_approved_rollback_survives_a_hold() {
    // int-qpydxq#ac3
    let r = Repo::new("rollback-hold");
    r.ok(&["tracker", "choose", "none"], "");
    let t = r.task();
    r.git(&["add", "."]);
    r.git(&["commit", "-qm", "scope"]);
    r.runner();
    let p = r.ok(&["workflow", "progress", &t], "");
    r.ok(&["workflow", "focus", p["intent"].as_str().unwrap()], "");
    r.put("src/x.rs", "fn changed() {}\n");
    for id in ["first", "second"] {
        r.ok(&["workflow", "observe", &t, "attempt", id], "");
    }
    let mut decision = review();
    decision["decision"] = json!("diagnostic");
    assert!(
        !r.run(
            &["workflow", "review", &t, "verify", "local"],
            &decision.to_string()
        )
        .status
        .success()
    );
    let mut g = r.grant(&t, "verify", "checked");
    let check = ["workflow", "execute", &t, "verify", "staging"];
    assert!(!r.run(&check, "").status.success());
    g["review"] = decision;
    r.operator("approval.json", &g.to_string());
    r.ok(&check, "");
    assert_eq!(r.ok(&["workflow", "progress", &t], "")["state"], "review");
    let mut g = r.grant(&t, "rollback", "restore");
    let rollback = ["workflow", "execute", &t, "rollback", "staging"];
    assert!(!r.run(&rollback, "").status.success());
    g["deployment"] = json!({"environment":"staging","method":"pipeline","approval":"user approved","effect":"restore","rollback":"cleanup"});
    r.operator("approval.json", &g.to_string());
    assert_eq!(r.ok(&rollback, "")["receipt"]["action"], "rollback");
}
