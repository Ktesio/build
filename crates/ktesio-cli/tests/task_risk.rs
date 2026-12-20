//! Explicit review for tasks without a graph or path history.
#![cfg(unix)]
#[path = "support/verify_repo.rs"]
mod verify_repo;

use serde_json::{Value, json};
use verify_repo::Repo;

fn new(name: &str) -> Repo {
    let r = Repo::init("task-risk", name, None);
    r.put("ktesio.toml", "[index]\nmodel='off'\n");
    r.start()
}

fn task() -> Value {
    json!({"goal":"Implement code sign-in for invitations","files":["src/accounts/new.rs"],"kind":"custom-security"})
}

fn plan(r: &Repo, data: Value) -> Value {
    r.ok(&["plan", "--json"], &data.to_string())
}

/// int-5vh17v#ac1 A new directory has no indexed lines or past outcomes.
#[test]
fn explicit_risk_gets_its_own_verdict() {
    let r = new("explicit");
    let mut t = task();
    t["risk"] = json!(true);
    let a = plan(&r, json!({"tasks":[t]}));
    let task = &a["tasks"][0];
    assert_eq!(task["needs_triage"], true, "{a}");
    assert_ne!(task["tier"], "fast");
    assert!(task["why"].to_string().contains("explicit risk"));
    let b = plan(
        &r,
        json!({"slice":a["slice"],"triage":[{"task":0,"tier":"deep","effort":"high"}]}),
    );
    assert_eq!(b["tasks"][0]["tier"], "deep", "{b}");
    assert_ne!(b["tasks"][0]["needs_triage"], true);
    let c = plan(
        &r,
        json!({"slice":a["slice"],"amend":true,"tasks":[{"id":task["id"],"check":"cargo test sign_in"}]}),
    );
    assert_eq!(c["tasks"][0]["needs_triage"], true, "{c}");
    assert_ne!(c["tasks"][0]["tier"], "fast");
    let d = plan(
        &r,
        json!({"slice":a["slice"],"triage":[{"task":0,"tier":"fast"}]}),
    );
    assert_ne!(d["tasks"][0]["tier"], "fast", "{d}");
}

/// int-5vh17v#ac2 Unflagged new files and documentation keep ordinary routing.
#[test]
fn explicit_review_is_local_and_survives_replanning() {
    let r = new("mixed");
    let mut t = task();
    let plain =
        json!({"goal":"Add a text helper","files":["src/plain.rs"],"kind":"custom-security"});
    let docs =
        json!({"goal":"Explain security and sign-in","files":["docs/auth.md"],"kind":"docs"});
    let a = plan(&r, json!({"tasks":[t,plain,docs]}));
    let b = plan(
        &r,
        json!({"slice":a["slice"],"triage":[{"task":0,"tier":"fast"}]}),
    );
    assert_eq!(b["tasks"][0]["tier"], "fast");
    t["risk"] = json!(true);
    let c = plan(&r, json!({"slice":a["slice"],"tasks":[t,plain,docs]}));
    assert_eq!(c["tasks"][0]["needs_triage"], true, "{c}");
    for i in [1, 2] {
        assert_eq!(c["tasks"][i]["tier"], "fast", "{c}");
        assert_ne!(c["tasks"][i]["needs_triage"], true);
    }
    let d = plan(&r, json!({"slice":a["slice"],"tasks":[task(),plain,docs]}));
    assert_eq!(d["tasks"][0]["needs_triage"], true, "{d}");
}

/// int-5vh17v#ac3 Only a boolean is valid. The MCP schema and tool agree.
#[test]
fn tool_input_is_typed() {
    let r = new("schema");
    let bad = r.run(
        &["plan", "--json"],
        r#"{"tasks":[{"goal":"A","risk":"yes"}]}"#,
    );
    assert!(!bad.status.success());
    let mut t = task();
    t["risk"] = json!(true);
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
    let list = json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}});
    let call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"plan","arguments":{"tasks":[t]}}});
    let out = r.run(&["mcp"], &format!("{init}\n{list}\n{call}\n"));
    let rows: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|s| serde_json::from_str(s).ok())
        .collect();
    let get = |id: i32| &rows.iter().find(|r| r["id"] == id).unwrap()["result"];
    let schema = &get(2)["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "plan")
        .unwrap()["inputSchema"];
    assert_eq!(
        schema["properties"]["tasks"]["items"]["properties"]["risk"]["type"],
        "boolean"
    );
    let v: Value = serde_json::from_str(get(3)["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v["tasks"][0]["needs_triage"], true, "{v}");
}

/// int-5vh17v#ac2 A cache written before the flag keeps the same task and verdict.
#[test]
fn older_tasks_default_to_unflagged() {
    let r = new("migration");
    let a = plan(&r, json!({"tasks":[task()]}));
    let b = plan(
        &r,
        json!({"slice":a["slice"],"triage":[{"task":0,"tier":"fast"}]}),
    );
    {
        let store = ktesio_store::Store::open(&r.root()).unwrap();
        store
            .conn
            .execute_batch("ALTER TABLE tasks DROP COLUMN risk")
            .unwrap();
    }
    let c = plan(&r, json!({"slice":a["slice"],"tasks":[task()]}));
    assert_eq!(b["tasks"][0]["id"], c["tasks"][0]["id"]);
    assert_eq!(c["tasks"][0]["tier"], "fast");
    assert_ne!(c["tasks"][0]["needs_triage"], true);
    let mut t = task();
    t["risk"] = json!(true);
    let d = plan(&r, json!({"slice":a["slice"],"tasks":[t]}));
    assert_eq!(d["tasks"][0]["needs_triage"], true);
}

/// int-5vh17v#ac1 A caller may still inspect context. Only an explicit
/// verdict permits a flagged task to run checks or launch a worker.
#[test]
fn wait_for_review() {
    let r = new("gated");
    r.put(
        "ktesio.toml",
        "[index]\nmodel='off'\n[run]\ncmd='echo started > worker.txt'\n",
    );
    r.git(&["commit", "-qam", "Local worker"]);
    let t = json!({"goal":"Check authentication","files":["worker.txt","check.txt"],"kind":"check","risk":true,"check":"echo checked > check.txt"});
    let a = plan(&r, json!({"tasks":[t]}));
    let id = a["tasks"][0]["id"].as_str().unwrap();
    let slice = a["slice"].as_str().unwrap();
    r.ok(&["pack", id, "--json"], "");
    r.ok(&["run", slice, "--dry-run", "--json"], "");
    for args in [["verify", id, "--json"], ["run", slice, "--json"]] {
        let o = r.run(&args, "");
        assert!(
            !o.status.success() && String::from_utf8_lossy(&o.stderr).contains("triage"),
            "{o:?}"
        );
        for file in ["worker.txt", "check.txt"] {
            assert!(!r.root().join(file).exists());
        }
    }
    plan(
        &r,
        json!({"slice":slice,"triage":[{"task":0,"tier":"balanced"}]}),
    );
    r.ok(&["run", slice, "--json"], "");
    for file in ["worker.txt", "check.txt"] {
        assert!(r.root().join(file).exists(), "{file}");
    }
}

/// int-5vh17v#ac1 The verdict still applies if a retry raised the tier.
#[test]
fn escalation_survives_review() {
    let r = new("escalation");
    let mut t = task();
    t["risk"] = json!(true);
    let a = plan(&r, json!({"tasks":[t]}));
    let verdict =
        json!({"slice":a["slice"],"triage":[{"task":0,"tier":"balanced","effort":"medium"}]});
    plan(&r, verdict.clone());
    {
        let store = ktesio_store::Store::open(&r.root()).unwrap();
        store
            .conn
            .execute("UPDATE tasks SET tier='deep',attempts=2", [])
            .unwrap();
    }
    let b = plan(&r, json!({"slice":a["slice"],"tasks":[t]}));
    assert_ne!(b["tasks"][0]["needs_triage"], true, "{b}");
    for v in [b, plan(&r, verdict)] {
        assert_eq!(v["tasks"][0]["tier"], "deep", "{v}");
    }
}

/// int-5vh17v#ac2 A lower stored verdict cannot erase a newly learned tier.
#[test]
fn keep_higher_learned_tier() {
    let r = new("learned");
    let mut t = task();
    t["risk"] = json!(true);
    let a = plan(&r, json!({"tasks":[t]}));
    plan(
        &r,
        json!({"slice":a["slice"],"triage":[{"task":0,"tier":"balanced","effort":"medium"}]}),
    );
    {
        let store = ktesio_store::Store::open(&r.root()).unwrap();
        for tier in ["fast", "balanced", "deep"] {
            for i in 0..4 {
                store.conn.execute(
                    "INSERT INTO outcomes(at,task,kind,tier,pass,first_try,tokens,estimated,ms,retries,slice,sha,planning,usd,host)
                     VALUES(1,?1,'custom-security',?2,?3,?3,0,0,1,0,'','',0,0,'codex')",
                    ktesio_store::rusqlite::params![format!("prior-{tier}-{i}"),tier,tier=="deep"]).unwrap();
            }
        }
    }
    let b = plan(&r, json!({"slice":a["slice"],"tasks":[t]}));
    assert_ne!(b["tasks"][0]["needs_triage"], true, "{b}");
    assert_eq!(b["tasks"][0]["tier"], "deep", "{b}");
}

/// int-5vh17v#ac1 A verdict submitted while a check runs belongs to the new plan.
#[test]
fn amendment_during_verification_does_not_inherit_the_old_result() {
    for (name, code) in [("slow-pass", 0), ("slow-fail", 1)] {
        let r = new(name);
        r.put("gate.sh",&format!("set -e\ntouch ../started\ni=0\nwhile ! test -f ../ready; do i=$((i+1)); test $i -lt 600; sleep .05; done\nexit {code}\n"));
        r.git(&["add", "gate.sh"]);
        r.git(&["commit", "-qm", "Gate"]);
        let t = json!({"goal":"Check change","files":["gate.sh","work.txt"],"kind":"check","check":"sh gate.sh"});
        let a = plan(&r, json!({"tasks":[t],"triage":[{"task":0,"tier":"fast"}]}));
        let id = a["tasks"][0]["id"].as_str().unwrap();
        let head = r.git(&["rev-parse", "HEAD"]);
        r.put("work.txt", "pending\n");
        let o = std::thread::scope(|s| {
            let job = s.spawn(|| r.run(&["verify", id, "--commit", "--json"], ""));
            for _ in 0..600 {
                if r.dir.join("started").exists() || job.is_finished() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            if r.dir.join("started").exists() {
                let mut change =
                    json!({"slice":a["slice"],"amend":true,"tasks":[{"id":id,"risk":true}]});
                if code != 0 {
                    change["triage"] = json!([{"task":0,"tier":"balanced"}]);
                }
                plan(&r, change);
            }
            std::fs::write(r.dir.join("ready"), "").unwrap();
            job.join().unwrap()
        });
        assert!(
            !o.status.success()
                && String::from_utf8_lossy(&o.stderr).contains("changed while verifying"),
            "{o:?}"
        );
        assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
        let b = plan(&r, json!({"slice":a["slice"]}));
        assert_eq!(b["tasks"][0]["tier"], "balanced", "{b}");
        assert_eq!(b["tasks"][0]["needs_triage"] == true, code == 0, "{b}");
        let store = ktesio_store::Store::open(&r.root()).unwrap();
        let n: i64 = store
            .conn
            .query_row("SELECT attempts FROM tasks WHERE id=?1", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
}

/// int-5vh17v#ac2 Learning takes over effort without discarding review evidence.
#[test]
fn learned_effort_wins_after_review() {
    let r = new("learned-effort");
    let mut t = task();
    t["risk"] = json!(true);
    let a = plan(
        &r,
        json!({"tasks":[t],"triage":[{"task":0,"tier":"balanced","effort":"low"}]}),
    );
    {
        let store = ktesio_store::Store::open(&r.root()).unwrap();
        for i in 0..4 {
            store.conn.execute("INSERT INTO outcomes(at,task,kind,tier,pass,first_try,tokens,estimated,ms,retries,slice,sha,planning,usd,host) VALUES(1,?1,'custom-security','balanced',1,1,0,0,1,0,'','',0,0,'codex')",[format!("prior-{i}")]).unwrap();
        }
    }
    let b = plan(&r, json!({"slice":a["slice"]}));
    assert_ne!(b["tasks"][0]["needs_triage"], true, "{b}");
    assert_eq!(b["tasks"][0]["tier"], "balanced", "{b}");
    let store = ktesio_store::Store::open(&r.root()).unwrap();
    let effort: String = store
        .conn
        .query_row(
            "SELECT effort FROM triaged WHERE task=?1",
            [a["tasks"][0]["id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(effort, "", "{b}");
}

/// int-5vh17v#ac1 A new verdict does not retroactively change who did the work.
#[test]
fn amendment_during_worker_cannot_claim_a_higher_tier() {
    let r = new("slow-worker");
    r.put(
        "ktesio.toml",
        "[index]\nmodel='off'\n[run]\ncmd='sh worker.sh'\n",
    );
    r.put("worker.sh","set -e\necho work > work.txt\ntouch ../started\ni=0\nwhile ! test -f ../ready; do i=$((i+1)); test $i -lt 600; sleep .05; done\n");
    r.git(&["add", "worker.sh", "ktesio.toml"]);
    r.git(&["commit", "-qm", "Worker"]);
    let t = json!({"goal":"Check change","files":["work.txt"],"kind":"check","check":"test -s work.txt"});
    let a = plan(&r, json!({"tasks":[t],"triage":[{"task":0,"tier":"fast"}]}));
    let id = a["tasks"][0]["id"].as_str().unwrap();
    let slice = a["slice"].as_str().unwrap();
    let head = r.git(&["rev-parse", "HEAD"]);
    let o = std::thread::scope(|s| {
        let job = s.spawn(|| r.run(&["run", slice, "--json"], ""));
        for _ in 0..600 {
            if r.dir.join("started").exists() || job.is_finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if r.dir.join("started").exists() {
            plan(
                &r,
                json!({"slice":slice,"amend":true,"tasks":[{"id":id,"risk":true}],"triage":[{"task":0,"tier":"balanced"}]}),
            );
        }
        std::fs::write(r.dir.join("ready"), "").unwrap();
        job.join().unwrap()
    });
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(
        text.contains("changed while the worker was running"),
        "{o:?}"
    );
    assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
    assert!(r.root().join("work.txt").exists());
    let store = ktesio_store::Store::open(&r.root()).unwrap();
    let n: i64 = store
        .conn
        .query_row(
            "SELECT attempts FROM tasks WHERE id=?1 AND tier='balanced'",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
}
