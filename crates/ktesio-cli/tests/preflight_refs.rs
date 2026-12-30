//! int-jy02n1#ac1
mod reliability;
use reliability::Repo;
use serde_json::{Value, json};

#[test]
fn moved_test_must_cite_both_checks_before_the_suite() {
    let r = Repo::new("refs-early");
    r.put(
        "ktesio.toml",
        "[index]\nmodel='off'\n[verify]\ncommands=['echo ran > .git/slow']\nparallel=true\n",
    );
    r.put("old.test.js", "// int-older1#ac1\n");
    let i = r.ok(
        &["record", "intent", "--title", "Check moved tests"],
        "ac1: first\nac2: second\n",
    );
    let id = i["id"].as_str().unwrap();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "before"]);
    r.git(&["mv", "old.test.js", "new.test.js"]);
    let p=r.plan(json!({"intent":id,"tasks":[{"goal":"Move tests","files":["old.test.js","new.test.js"],"acs":["ac1","ac2"],"check":"echo yes > .git/focused"}]}));
    let task = p["tasks"][0]["id"].as_str().unwrap();
    let args = ["verify", task, "--commit"];
    let v: Value = serde_json::from_slice(&r.run(&args, "").stdout).unwrap();
    assert_eq!(v["pass"], false);
    assert!(r.root().join(".git/focused").exists());
    assert!(!r.root().join(".git/slow").exists(), "{v}");
    assert!(v["flags"].to_string().contains("new.test.js"), "{v}");
    for needle in ["#ac1", "#ac2"] {
        assert!(v["failure"].as_str().unwrap().contains(needle), "{v}");
    }
    r.put("new.test.js", &format!("// {id}#ac1 {id}#ac2\n"));
    let v = r.ok(&args, "");
    assert_eq!(v["pass"], true);
    assert!(r.root().join(".git/slow").exists());
}

#[test]
fn assigned_check_can_generate_evidence() {
    let r = Repo::new("refs-generate");
    r.put(
        "ktesio.toml",
        "[index]\nmodel='off'\n[verify]\ncommands=['echo ran > .git/slow']\n",
    );
    let i = r.ok(
        &["record", "intent", "--title", "Generate evidence"],
        "ac1: first\n",
    );
    let id = i["id"].as_str().unwrap();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "before"]);
    r.put("src/x.rs", "// stale\n");
    let p=r.plan(json!({"intent":id,"tasks":[{"goal":"Generate test","files":["src/x.rs"],"acs":["ac1"],"check":format!("echo '// {id}#ac1' > src/x.rs")}]}));
    let v = r.ok(
        &["verify", p["tasks"][0]["id"].as_str().unwrap(), "--commit"],
        "",
    );
    assert_eq!(v["pass"], true);
    assert!(r.root().join(".git/slow").exists());
}
