//! Observe an outcome through public commands, including a clean checkout.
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
