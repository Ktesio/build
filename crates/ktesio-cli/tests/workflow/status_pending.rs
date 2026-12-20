//! Observe a real verify in another process, with no timing assumptions.
use super::verify_repo::Repo;
use serde_json::json;
use std::time::{Duration, Instant};

/// int-y08bmz#ac1 int-y08bmz#ac2 int-y08bmz#ac3
#[test]
fn pending_then_failed_then_committed() {
    observe(false);
}

/// int-y08bmz#ac1 int-y08bmz#ac2 A resumed slice can still be marked stopped.
#[test]
fn resumed_verify() {
    observe(true);
}

fn observe(stopped: bool) {
    let r = Repo::init("pending", if stopped { "resumed" } else { "status" }, None);
    r.put("ktesio.toml", "[index]\nmodel='off'\n");
    r.put(
        "gate.sh",
        r#"touch ../started
for i in $(seq 1 400); do
    if test -f ../ready; then test -f ../pass; exit $?; fi
    sleep .05
done
exit 2
"#,
    );
    let r = r.start();
    let id = r.ok(
        &["record", "intent", "--title", "Check rows", "--json"],
        "Load rows\n\nac1: first\nac2: second\n",
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let parent = r.ok(
        &[
            "record",
            "intent",
            "--title",
            "Parent",
            "--link",
            &format!("depends_on:{id}"),
            "--json",
        ],
        "Depends on rows\n",
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let dry = || {
        r.ok(
            &[
                "run",
                "--intent",
                &parent,
                "--max-tokens",
                "100",
                "--host",
                "claude",
                "--dry-run",
                "--json",
            ],
            "",
        )
    };
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "records"]);
    let head = || r.git(&["rev-parse", "HEAD"]);
    let base = head();
    let a=r.ok(&["plan","--json"], &json!({"intent":id,"tasks":[{"goal":"Add checks","files":["checks.rs"],"check":"sh gate.sh","acs":["ac1","ac2"]}]}).to_string());
    let task = a["tasks"][0]["id"].as_str().unwrap();
    r.put("checks.rs", &format!("// {id}#ac1 {id}#ac2\n"));
    r.git(&["add", "-A"]);
    let status = || r.ok(&["status", "--left", "--json"], "");
    if stopped {
        let conn =
            ktesio_store::rusqlite::Connection::open(r.root().join(".ktesio/cache/index.db"))
                .unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        conn.execute(
            "INSERT OR REPLACE INTO meta(k,v) VALUES('stopped_slice',?1)",
            [format!("{} {now}", a["slice"].as_str().unwrap())],
        )
        .unwrap();
        conn.execute(
            "UPDATE slices SET status='stopped' WHERE id=?1",
            [a["slice"].as_str().unwrap()],
        )
        .unwrap();
    }
    let before = status();
    let verify = || r.run(&["verify", task, "--commit", "--json"], "");
    let during = std::thread::scope(|s| {
        let job = s.spawn(verify);
        let start = Instant::now();
        while !r.dir.join("started").exists()
            && !job.is_finished()
            && start.elapsed() < Duration::from_secs(15)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        let during = status();
        let same = head() == base;
        std::fs::write(r.dir.join("ready"), "").unwrap();
        let out = job.join().unwrap();
        assert!(same && r.dir.join("started").exists(), "{out:?}");
        during
    });
    let failed = status();
    assert_eq!(base, head());
    for x in [&before, &during, &failed] {
        assert_eq!(x["left"]["done"], 0, "{x}");
        assert_eq!(x["left"]["intents"][0]["id"], id, "{x}");
        if !stopped {
            assert_eq!(x["left"]["slice"]["id"], a["slice"], "{x}");
        }
    }
    assert_eq!(
        during["left"]["intents"][0]["uncommitted"],
        json!(["ac1", "ac2"])
    );
    assert_eq!(during["left"]["intents"][0]["acs"], "2/2");
    assert_eq!(during["left"]["slice"]["verifying"], json!([task]));
    assert_eq!(during["next"]["cmd"], "ktb status --left");
    if stopped {
        assert!(before["stopped"].is_string(), "{before}");
        assert!(during["stopped"].is_null(), "{during}");
        assert!(failed["stopped"].is_string(), "{failed}");
    }
    if !stopped {
        assert_eq!(failed["left"]["slice"]["failed"], 1);
    }
    let view = dry();
    assert_eq!(view["pass"], false, "{view}");
    assert!(view["order"][0].as_str().unwrap().contains(&id), "{view}");
    let plan = r.run(
        &["plan", "--json"],
        &json!({"intent":parent,"tasks":[{"goal":"Build goal","files":["parent.rs"]}]}).to_string(),
    );
    assert!(!plan.status.success(), "{plan:?}");
    assert!(
        format!(
            "{}{}",
            String::from_utf8_lossy(&plan.stderr),
            String::from_utf8_lossy(&plan.stdout)
        )
        .contains(&id),
        "{plan:?}"
    );
    assert!(failed["left"]["slice"]["verifying"].is_null());
    std::fs::write(r.dir.join("pass"), "").unwrap();
    let ok = verify();
    assert_ne!(base, head(), "{ok:?}");
    assert_eq!(status()["left"]["done"], 2);
    assert_eq!(dry()["pass"], true);
}
