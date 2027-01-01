//! Observe an outcome through public commands, including a clean checkout.
#[cfg(unix)]
use reliability::exe;
mod reliability;
use reliability::Repo;
use serde_json::{Value, json};
use std::process::Command;

fn focus(r: &Repo) -> String {
    let v = r.ok(
        &["record", "intent", "--title", "Send a message"],
        "Both users see the reply.",
    );
    let id = v["id"].as_str().unwrap();
    r.ok(&["workflow", "focus", id], "");
    id.into()
}

#[test]
fn same_parent_across_a_fresh_linked_checkout() {
    // int-aq2z9s#ac1
    let r = Repo::new("linked-outcome");
    r.git(&["worktree", "add", "--detach", "../sibling", "HEAD"]);
    let parent = focus(&r);
    let task = r.task();
    let first = r.ok(&["workflow", "progress", &task], "");
    assert_eq!(first["progress"]["parent"], parent);
    assert_eq!(first["progress"]["condition"], "Both users see the reply.");
    let sibling = r.root().parent().unwrap().join("sibling");
    std::fs::create_dir_all(sibling.join(".ktesio")).unwrap();
    let run = |args: &[&str], input: &str| {
        use std::io::Write;
        use std::process::Stdio;
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(&sibling)
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", sibling.parent().unwrap().join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = c.wait_with_output().unwrap();
        assert!(out.status.success(), "{args:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    r.ok(&["workflow", "close", &parent, "handoff"], "");
    let moved = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            &parent,
            "--state",
            "in-progress",
        ],
        "",
    );
    r.git(&["add", ".ktesio/intents"]);
    r.git(&["commit", "-qm", "Move status"]);
    let head = ktesio_model::resolve_head(&r.root()).unwrap().unwrap();
    r.git(&["-C", "../sibling", "merge", "--ff-only", &head]);
    let resumed = run(&["workflow", "focus", moved["id"].as_str().unwrap()], "");
    assert_eq!(resumed["outcome"]["parent"], parent);
    let child = run(
        &["record", "intent", "--title", "Prepare mail server"],
        "Install settings.",
    );
    let plan=run(&["plan"],&json!({"intent":child["id"],"tasks":[{"goal":"Set mail","files":["src/x.rs"],"check":"git status --short"}]}).to_string());
    let other = plan["tasks"][0]["id"].as_str().unwrap();
    let second = run(&["workflow", "progress", other], "");
    assert_ne!(first["intent"], second["intent"]);
    for key in ["parent", "condition", "started_at", "pause_at"] {
        assert_eq!(second["progress"][key], first["progress"][key], "{key}");
    }
    assert_eq!(run(&["workflow", "focus"], "")["outcome"]["parent"], parent);
}

#[test]
fn missing_history_and_explicit_close() {
    // int-aq2z9s#ac2
    let r = Repo::new("no-observations");
    let t = r.task();
    let progress = || r.ok(&["workflow", "progress", &t], "");
    let p = progress();
    assert_eq!(p["state"], "unmeasured");
    let id = p["intent"].as_str().unwrap();
    assert!(r.ok(&["workflow", "focus"], "")["outcome"].is_null());
    assert!(
        !r.run(&["workflow", "focus", "int-zzzzzz"], "")
            .status
            .success()
    );
    let parent = focus(&r);
    let v = r.ok(&["workflow", "focus", &parent], "");
    assert_eq!(progress()["progress"]["observation"], "unmeasured");
    assert!(!r.run(&["workflow", "focus", id], "").status.success());
    assert!(
        !r.run(&["workflow", "close", id, "done"], "")
            .status
            .success()
    );
    assert!(
        !r.run(&["workflow", "close", &parent, " "], "")
            .status
            .success()
    );
    assert!(
        r.ok(&["workflow", "close", &parent, "deferred until Monday"], "")["outcome"].is_null()
    );
    let resumed = r.ok(&["workflow", "focus", &parent], "");
    assert_eq!(resumed["outcome"]["started_at"], v["outcome"]["started_at"]);
    assert_eq!(
        resumed["outcome"]["closure_log"][0][1],
        "deferred until Monday"
    );
    assert!(!r.root().join(".ktesio/ktb-outcomes.json").exists());
    r.put(".git/ktb-outcomes.json", "malformed");
    assert!(!r.run(&["workflow", "focus"], "").status.success());
    assert!(!r.run(&["workflow", "focus", id], "").status.success());
}

#[cfg(unix)]
#[test]
fn do_not_follow_an_outcome_symlink() {
    let r = Repo::new("unsafe-journal");
    std::os::unix::fs::symlink(
        r.root().join("src/x.rs"),
        r.root().join(".git/ktb-outcomes.json"),
    )
    .unwrap();
    assert!(!r.run(&["workflow", "focus"], "").status.success());
}

#[test]
fn either_elapsed_clock_holds_even_with_a_fresh_other_clock() {
    let r = Repo::new("both-clocks");
    let t = r.task();
    let progress = || r.ok(&["workflow", "progress", &t], "");
    let intent = progress()["intent"].as_str().unwrap().to_string();
    let db =
        ktesio_store::rusqlite::Connection::open(r.root().join(".ktesio/cache/index.db")).unwrap();
    db.execute("UPDATE slices SET at=at-6000", []).unwrap();
    r.operator("marker", "controlled");
    focus(&r);
    assert_eq!(progress()["state"], "review");
    r.operator(
        &format!("outcome-{intent}.json"),
        &json!({"started_at":ktesio_model::outcome::now()}).to_string(),
    );
    assert_eq!(progress()["state"], "tracking");
    let path = r.root().join(".git/ktb-outcomes.json");
    let mut j: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    j["outcomes"][0]["started_at"] = json!(ktesio_model::outcome::now() - 6000);
    std::fs::write(&path, j.to_string()).unwrap();
    assert_eq!(progress()["state"], "review");
    std::fs::write(&path, "bad").unwrap();
    assert_eq!(progress()["reasons"], json!(["observations"]));
}

#[test]
fn git_overrides_cannot_redirect_focus() {
    let r = Repo::new("own-focus");
    let other = Repo::new("foreign-focus");
    let parent = focus(&r);
    for key in ["GIT_DIR", "GIT_COMMON_DIR"] {
        let o = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(["workflow", "focus", &parent])
            .current_dir(r.root())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", r.root().parent().unwrap().join("home"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env(key, other.root().join(".git"))
            .output()
            .unwrap();
        assert!(!o.status.success(), "{key}");
    }
    assert!(!other.root().join(".git/ktb-outcomes.json").exists());
}

#[test]
fn older_checkout_recognizes_parent_first_selected_after_status_move() {
    let r = Repo::new("earlier-parent");
    let i = r.ok(
        &["record", "intent", "--title", "Parent on old main"],
        "Get a reply.",
    );
    let id = i["id"].as_str().unwrap();
    r.git(&["add", ".ktesio/intents"]);
    r.git(&["commit", "-qm", "original"]);
    r.git(&["worktree", "add", "--detach", "../older", "HEAD"]);
    let moved = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            id,
            "--state",
            "in-progress",
        ],
        "",
    );
    let live = moved["id"].as_str().unwrap();
    let focused = r.ok(&["workflow", "focus", live], "");
    r.ok(&["workflow", "close", live, "change checkout"], "");
    let out = Command::new(env!("CARGO_BIN_EXE_ktb"))
        .args(["workflow", "focus", id])
        .current_dir(r.root().parent().unwrap().join("older"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", r.root().parent().unwrap().join("home"))
        .env("KTESIO_NO_UPDATE_CHECK", "1")
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let resumed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(resumed["outcome"]["parent"], live);
    assert_eq!(resumed["outcome"]["closure_log"][0][1], "change checkout");
    assert_eq!(
        resumed["outcome"]["started_at"],
        focused["outcome"]["started_at"]
    );
}

fn support(r: &Repo, name: &str, check: &str) -> String {
    let i = r.ok(&["record", "intent", "--title", name], name);
    let p = r
        .plan(json!({"intent":i["id"],"tasks":[{"goal":name,"files":["src/x.rs"],"check":check}]}));
    p["tasks"][0]["id"].as_str().unwrap().into()
}
#[test]
fn direct_failures_follow_the_parent_and_proof_is_monotone() {
    // int-bzv1vs#ac1
    let r = Repo::new("evidence");
    focus(&r);
    let a = support(&r, "Prepare client", "git diff --exit-code");
    r.put("src/x.rs", "fn one() {}\n");
    let out = r.run(&["verify", &a], "");
    assert!(!out.status.success());
    let p = r.ok(&["workflow", "progress", &a], "");
    assert_eq!(p["progress"]["misses"], 1, "{p}");
    let receipt = r.ok(&["verify", &a, "--status"], "");
    assert_eq!(p["progress"]["shared"]["last_event"]["id"], receipt["id"]);
    let b = support(&r, "Prepare server", "git diff --exit-code");
    assert!(!r.run(&["verify", &b], "").status.success());
    let p = r.ok(&["workflow", "progress", &b], "");
    assert_eq!(p["state"], "review");
    assert_eq!(p["progress"]["misses"], 2);
    let proof = ["workflow", "observe", &b, "proof", "reply-check", "1"];
    let v = r.ok(&proof, "");
    assert_eq!(v["progress"]["proof"], "reply-check");
    assert_eq!(v["progress"]["misses"], 0);
    assert_eq!(v["state"], "tracking");
    assert!(
        !r.run(
            &["workflow", "observe", &b, "proof", "duplicate-stage", "1"],
            ""
        )
        .status
        .success()
    );
    assert!(
        !r.run(
            &["workflow", "observe", &b, "proof", "reply-check", "2"],
            ""
        )
        .status
        .success()
    );
    assert_eq!(r.ok(&proof, "")["progress"]["shared"]["observations"], 3);
}

#[test]
fn direct_prerequisites_and_receipts_are_distinct_from_proof() {
    // int-bzv1vs#ac2
    let r = Repo::new("supporting-work");
    let t = r.task();
    assert!(
        !r.run(&["workflow", "observe", &t, "attempt", "ref"], "")
            .status
            .success()
    );
    focus(&r);
    r.put("src/x.rs", "fn changed() {}\n");
    let v = r.ok(&["verify", &t, "--commit"], "");
    let p = r.ok(&["workflow", "progress", &t], "");
    assert_eq!(p["progress"]["shared"]["last_event"]["sha"], v["sha"]);
    assert_eq!(p["progress"]["prerequisites"], 1);
    let merge = ["workflow", "observe", &t, "merge", "pr-1"];
    r.ok(&merge, "");
    assert_eq!(r.ok(&merge, "")["progress"]["prerequisites"], 1);
    let attempt = ["workflow", "observe", &t, "attempt", "diagnostic"];
    r.ok(&attempt, "");
    assert_eq!(r.ok(&attempt, "")["progress"]["misses"], 1);
    let hold = r.ok(
        &["workflow", "observe", &t, "prerequisite", "external-check"],
        "",
    );
    assert_eq!(hold["state"], "review");
    assert_eq!(hold["progress"]["prerequisites"], 2);
    assert!(hold["progress"]["proof"].is_null());
    assert!(
        !r.run(&["workflow", "observe", &t, "attempt", "pr-1"], "")
            .status
            .success()
    );
}

#[cfg(unix)]
#[test]
fn current_prices_and_direct_import_are_idempotent() {
    // int-bzv1vs#ac3
    use std::{io::Write, process::Stdio};
    let r = Repo::new("priced-usage");
    let t = r.task();
    focus(&r);
    let base = r.root().parent().unwrap().to_path_buf();
    let bin = base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let curl = bin.join("curl");
    exe::write_exe(
        &curl,
        r#"#!/bin/sh
echo "$@" >> "$HOME/lookups"
cat "$HOME/rates"
"#,
    );
    let home = base.join("home");
    let rates = home.join("rates");
    let lookups = home.join("lookups");
    let thread = "10000000-0000-0000-0000-000000000022";
    let cmd = |args: &[&str], input: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(r.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", &home)
            .env("CODEX_THREAD_ID", thread)
            .env(
                "PATH",
                format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
            )
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = c.wait_with_output().unwrap();
        assert!(out.status.success(), "{args:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let page = "Prices per 1M tokens.\n### Standard pricing data\n| Model | Input | Output | Cached input |\n| measured-id | $2 | $10 | $0.5 |";
    std::fs::write(&rates, page).unwrap();
    let sample = json!({"id":"request-example","provider":"openai","model":"measured-id","input":10,"output":4,"cache_read":2,"cache_write":0});
    let report = || r.ok(&["workflow", "progress", &t], "");
    let usage = || cmd(&["workflow", "usage", &t], &sample.to_string());
    assert_eq!(usage()["estimated_usd_micro"], 61);
    assert_eq!(usage()["samples"], 1);
    assert_eq!(report()["usage"]["api_estimate_usd_micro"], 61);
    assert!(report()["usage"]["total_usd_micro"].is_null());
    let calls = std::fs::read_to_string(&lookups).unwrap();
    assert_eq!(calls.lines().count(), 1);
    assert!(calls.contains("https://developers.openai.com/api/docs/pricing.md"));
    assert!(!calls.contains("measured-id"));
    assert!(!r.run(&["workflow", "usage", &t], "{}").status.success());
    let dir = home.join(".codex/sessions/2026/12/01");
    std::fs::create_dir_all(&dir).unwrap();
    let trace = dir.join(format!("rollout-today-{thread}.jsonl"));
    let now = ktesio_model::outcome::now();
    let stamp = format!(
        "{}T{:02}:{:02}:{:02}Z",
        ktesio_model::date(now),
        now / 3600 % 24,
        now / 60 % 60,
        now % 60
    );
    let info = json!({"total_token_usage":{"total_tokens":999},"last_token_usage":{"input_tokens":12,"cached_input_tokens":2,"output_tokens":4}});
    let tick =
        json!({"timestamp":stamp,"type":"event_msg","payload":{"type":"token_count","info":info}});
    std::fs::write(&trace,format!("{}\n{}\n{tick}\n{tick}\n",json!({"type":"session_meta","payload":{"model_provider":"openai"}}),json!({"type":"turn_context","payload":{"model":"measured-id","message":"fixture-private"}}))).unwrap();
    let import = || cmd(&["workflow", "usage", &t, "codex"], "");
    assert_eq!(import()["estimated_usd_micro"], 122);
    assert_eq!(import()["added"], 0);
    assert_eq!(
        std::fs::read_to_string(&lookups).unwrap().lines().count(),
        1
    );
    assert!(
        !std::fs::read_to_string(r.root().join(".git/ktb-outcomes.json"))
            .unwrap()
            .contains("fixture-private")
    );
    std::fs::write(&rates, page.replace("$2 ", "$3 ")).unwrap();
    assert_eq!(
        cmd(&["workflow", "prices", &t], "")["estimated_usd_micro"],
        142
    );
    std::fs::write(&rates, "unavailable").unwrap();
    assert!(cmd(&["workflow", "prices", &t], "")["estimated_usd_micro"].is_null());
}

fn reassess(choice: &str) -> String {
    json!({"diagnostic":"replay locally","investment":"change environment","defer":"leave paused","estimated_seconds":20,"cost":"local, no API calls","decision":choice}).to_string()
}

fn pause(r: &Repo, t: &str) {
    for id in ["one", "two"] {
        r.ok(&["workflow", "observe", t, "attempt", id], "");
    }
    assert_eq!(r.ok(&["workflow", "progress", t], "")["state"], "review");
}

fn held(r: &Repo, args: &[&str]) {
    let result = r.run(args, "");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        !result.status.success() && text.contains("stalled"),
        "{args:?} {text}"
    );
}

#[test]
fn hold_precedes_receipt_and_only_the_scoped_launch_consumes_a_decision() {
    // int-qpydxq#ac1 int-qpydxq#ac2
    let r = Repo::new("one-reassessment");
    let parent = focus(&r);
    let t = r.task();
    let other = support(&r, "Wire client", "git status --short");
    let decision = reassess("diagnostic");
    let review = ["workflow", "review", &t, "verify", "agreement-1"];
    assert!(!r.run(&review, &decision).status.success());
    pause(&r, &t);
    r.put("src/x.rs", "fn changed() {}\n");
    let verify = ["verify", &t];
    held(&r, &verify);
    assert_eq!(r.ok(&["verify", &t, "--status"], "")["state"], "missing");
    assert!(!r.run(&review, "{}").status.success());
    assert!(!r.run(&review, &reassess("defer")).status.success());
    r.ok(&review, &decision);
    assert!(!r.run(&review, &decision).status.success());
    held(&r, &["verify", &other]);
    held(&r, &["workflow", "close", &parent, "not yet"]);
    let state = || r.ok(&["workflow", "focus"], "")["outcome"]["last_review"].clone();
    assert!(state()["used_at"].is_null());
    let v = r.ok(&verify, "");
    assert_eq!(v["pass"], true);
    assert!(state()["used_at"].is_number());
    let last = r.ok(&["verify", &t, "--status"], "");
    held(&r, &verify);
    assert_eq!(r.ok(&["verify", &t, "--status"], "")["id"], last["id"]);
    r.ok(
        &["workflow", "review", &parent, "close", "handoff"],
        &reassess("defer"),
    );
    r.ok(&["workflow", "close", &parent, "wait for access"], "");
    r.ok(&["workflow", "focus", &parent], "");
    held(&r, &verify);
    r.ok(&["workflow", "observe", &t, "proof", "reply-1", "1"], "");
    assert_eq!(r.ok(&verify, "")["pass"], true);
}

#[test]
fn changed_inputs_and_old_decisions_require_another_review() {
    // int-qpydxq#ac2
    let r = Repo::new("stale-reassessment");
    focus(&r);
    let t = r.task();
    pause(&r, &t);
    let review = |id: &str| {
        r.ok(
            &["workflow", "review", &t, "verify", id],
            &reassess("investment"),
        )
    };
    let verify = ["verify", &t];
    review("before-activity");
    r.ok(&["workflow", "observe", &t, "merge", "pr-9"], "");
    held(&r, &verify);
    review("before-revision");
    r.git(&["commit", "--allow-empty", "-qm", "new HEAD"]);
    held(&r, &verify);
    review("before-amend");
    let slice = r.ok(&["workflow", "inspect", &t], "")["task"]["slice"].clone();
    r.plan(json!({"slice":slice,"amend":true,"tasks":[{"id":t,"check":"git diff --stat"}]}));
    held(&r, &verify);
    review("past");
    let path = r.root().join(".git/ktb-outcomes.json");
    let mut j: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let last = j["outcomes"][0]["decisions"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    let now = ktesio_model::outcome::now();
    last["at"] = json!(now - 901);
    last["expires"] = json!(now - 1);
    std::fs::write(path, j.to_string()).unwrap();
    held(&r, &verify);
    let summary = ktesio_model::outcome::Summary {
        last_advanced_at: 60,
        ..Default::default()
    };
    assert!(!summary.stalled(5459));
    assert!(summary.stalled(5460));
}

#[test]
fn competing_launches_cannot_share_a_single_review() {
    let r = Repo::new("competing-review");
    focus(&r);
    let t = r.task();
    pause(&r, &t);
    r.ok(
        &["workflow", "review", &t, "verify", "once"],
        &reassess("diagnostic"),
    );
    r.put("src/x.rs", "fn changed() {}\n");
    let check = || r.run(&["verify", &t], "").status.success();
    std::thread::scope(|s| {
        let first = s.spawn(check);
        let second = s.spawn(check);
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });
    let receipts = r.ok(&["workflow", "attempts", &t], "");
    assert_eq!(receipts["receipts"].as_array().unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn direct_workers_and_goal_sessions_check_before_launch() {
    // int-qpydxq#ac1
    let r = Repo::new("before-worker");
    r.put("ktesio.toml","[index]\nmodel='off'\n[run]\ncmd = 'cat >/dev/null && echo ran >> ../calls && echo changed >> src/x.rs'\n");
    let parent = focus(&r);
    let t = r.task();
    r.git(&["add", "."]);
    r.git(&["commit", "-qm", "plan"]);
    pause(&r, &t);
    let log = r.root().parent().unwrap().join("calls");
    r.ok(&["run", &t, "--dry-run"], "");
    held(&r, &["run"]);
    held(&r, &["run", "--intent", &parent, "--max-tokens", "100"]);
    r.ok(
        &["workflow", "review", &t, "verify", "just-check"],
        &reassess("diagnostic"),
    );
    held(&r, &["run", &t]);
    assert!(!log.exists());
    r.ok(
        &["workflow", "review", &t, "run", "worker"],
        &reassess("diagnostic"),
    );
    let v = r.ok(&["run"], "");
    assert_eq!(v["tasks"][0]["status"], "done");
    assert_eq!(std::fs::read_to_string(log).unwrap(), "ran\n");
    let p = r.ok(&["workflow", "progress", &t], "");
    assert_eq!(p["progress"]["shared"]["prerequisites"], 1);
    assert!(p["progress"]["last_review"]["used_at"].is_number());
}

#[cfg(unix)]
#[test]
fn a_stop_still_requires_operator_recovery() {
    // int-qpydxq#ac2
    let r = Repo::new("held-stop");
    r.put(
        "ktesio.toml",
        "[index]\nmodel='off'\n[verify]\ncommands=['grep clean src/x.rs']\n",
    );
    focus(&r);
    let intent = r.ok(
        &["record", "intent", "--title", "Prepare message"],
        "Change a handler.",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "fixture"]);
    let p=r.plan(json!({"intent":intent["id"],"tasks":[{"goal":"Fix data","files":["src/x.rs"],"check":"grep fixed src/x.rs"}],"triage":[{"task":0,"tier":"deep"}]}));
    let t = p["tasks"][0]["id"].as_str().unwrap();
    for edit in ["bad", "fixed"] {
        r.put("src/x.rs", edit);
        assert!(!r.run(&["verify", t, "--commit"], "").status.success());
    }
    let status = || r.ok(&["verify", t, "--status"], "");
    let last = status();
    assert_eq!(last["next"], "stop");
    assert!(
        !r.run(
            &["workflow", "review", t, "verify", "retry"],
            &reassess("diagnostic")
        )
        .status
        .success()
    );
    assert_eq!(status()["id"], last["id"]);
    assert_eq!(
        r.ok(&["workflow", "attempts", t], "")["receipts"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[cfg(unix)]
#[test]
fn the_second_miss_holds_an_automatic_worker_retry_and_preserves_edits() {
    // int-qpydxq#ac1
    let r = Repo::new("pause-automatic");
    r.put("ktesio.toml","[index]\nmodel='off'\n[run]\ncmd = 'cat >/dev/null && echo ran >> ../calls && echo changed >> src/x.rs'\n");
    focus(&r);
    let intent = r.ok(
        &["record", "intent", "--title", "Prepare message"],
        "Change a handler.",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "fixture"]);
    let p=r.plan(json!({"intent":intent["id"],"tasks":[{"goal":"Fix data","files":["src/x.rs"],"check":"grep missing src/x.rs"}],"triage":[{"task":0,"tier":"deep"}]}));
    let t = p["tasks"][0]["id"].as_str().unwrap();
    r.ok(&["workflow", "observe", t, "attempt", "one"], "");
    held(&r, &["run", p["slice"].as_str().unwrap()]);
    held(&r, &["run"]);
    let log = r.root().parent().unwrap().join("calls");
    assert_eq!(std::fs::read_to_string(log).unwrap(), "ran\n");
    assert!(
        std::fs::read_to_string(r.root().join("src/x.rs"))
            .unwrap()
            .contains("changed")
    );
    assert_eq!(
        r.ok(&["workflow", "progress", t], "")["progress"]["misses"],
        2
    );
    assert_eq!(r.ok(&["verify", t, "--status"], "")["next"], "retry");
}

#[test]
fn the_decision_waits_without_holding_the_journal_and_rejects_intervening_changes() {
    // int-qpydxq#ac2
    let r = Repo::new("while-reading");
    focus(&r);
    let t = r.task();
    pause(&r, &t);
    let repo = ktesio_model::Repo::new(r.root());
    let decide = |id: &str, change: &dyn Fn()| {
        let v = ktesio_model::outcome::review(&repo, &t, "verify", id, None, || {
            change();
            Ok(serde_json::from_str(&reassess("diagnostic")).unwrap())
        });
        assert!(v.unwrap_err().to_string().contains("stale review"));
    };
    decide("during-event", &|| {
        r.ok(&["workflow", "observe", &t, "attempt", "external"], "");
    });
    decide("during-commit", &|| {
        r.git(&["commit", "--allow-empty", "-qm", "next revision"])
    });
    decide("during-mode-change", &|| {
        r.put(".ktesio/work-items.json", r#"{"provider":"none"}"#)
    });
    assert!(r.ok(&["workflow", "focus"], "")["outcome"]["last_review"].is_null());
}

#[cfg(unix)]
#[test]
fn a_change_only_to_triage_effort_invalidates_the_worker_decision() {
    let r = Repo::new("stale-effort");
    r.put(
        "ktesio.toml",
        "[index]\nmodel='off'\n[run]\ncmd = 'cat >/dev/null && echo ran >> ../calls'\n",
    );
    focus(&r);
    let i = r.ok(
        &["record", "intent", "--title", "Prepare request"],
        "Send a request.",
    );
    let p=r.plan(json!({"intent":i["id"],"tasks":[{"goal":"Fix data","files":["src/x.rs"],"check":"git status --short"}],"triage":[{"task":0,"tier":"deep","effort":"high"}]}));
    let t = p["tasks"][0]["id"].as_str().unwrap();
    pause(&r, t);
    r.ok(
        &["workflow", "review", t, "run", "before-effort"],
        &reassess("diagnostic"),
    );
    let v = r.plan(json!({"slice":p["slice"],"triage":[{"task":0,"tier":"deep","effort":"max"}]}));
    assert_eq!(v["tasks"][0]["effort"], "max");
    held(&r, &["run", t]);
    assert!(!r.root().parent().unwrap().join("calls").exists());
}

#[cfg(unix)]
#[test]
fn fresh_worktrees_populate_their_own_history() {
    // int-j3nsxh#ac1 int-j3nsxh#ac2
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/bench-outcomes.py");
    let run = Command::new("python3")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_ktb"))
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let result: Value = serde_json::from_slice(&run.stdout).unwrap();
    let sample = &result["runs"][0];
    assert_eq!(sample["linked_checkouts"], 5);
    assert_eq!(sample["unreviewed_launches_after_misses"], 0);
    assert_eq!(sample["after_merges"], "review");
    assert_eq!(sample["cleanup"], true);
}
