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
