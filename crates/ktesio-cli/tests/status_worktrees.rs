//! Supplemental evidence stays separate from the current checkout's status.
#![cfg(unix)]
#[path = "support/verify_repo.rs"]
mod verify_repo;
use serde_json::{Value, json};
use std::process::Command;
use verify_repo::Repo;

fn setup(name: &str) -> (Repo, String) {
    let r = Repo::init("siblings", name, None);
    r.put("ktesio.toml", "[index]\nmodel='off'\n");
    let id = r.ok(
        &["record", "intent", "--title", "Check rows", "--json"],
        "Load rows\n\nac1: first\nac2: second\n",
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = r.start();
    r.git(&["branch", "-M", "trial"]);
    r.git(&["worktree", "add", "-qb", "integration", "../integration"]);
    (r, id)
}
fn status(r: &Repo, extra: &[&str]) -> String {
    status_at(r, extra, "integration")
}

fn status_at(r: &Repo, extra: &[&str], project: &str) -> String {
    let bin = env!("CARGO_BIN_EXE_ktb");
    let mut cmd = if extra.contains(&"--json") {
        let mut c = Command::new(bin);
        c.args(["status", "--left"]).args(extra);
        c
    } else {
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin, "status", "--left", "--worktrees"]);
        } else {
            c.args([
                "-qec",
                r#""$KTB_BIN" status --left --worktrees"#,
                "/dev/null",
            ]);
        }
        c
    };
    let mut child = cmd
        .current_dir(r.dir.join(project))
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", r.dir.join("home"))
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("KTB_BIN", bin)
        .env("KTESIO_APPS_DIR", &r.dir)
        .env("KTESIO_NO_UPDATE_CHECK", "1")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take();
    let out = child.wait_with_output().unwrap();
    drop(stdin);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn view(r: &Repo) -> Value {
    serde_json::from_str(&status(r, &["--json", "--worktrees"])).unwrap()
}

/// int-9t65dk#ac1 Two real checked citations and a commit on the other branch.
#[test]
fn distinguishes_local_verification() {
    let (r, id) = setup("verified");
    let p=r.ok(&["plan","--json"],&json!({"intent":id,"tasks":[{"goal":"Load rows","files":["tests/rows.txt"],"acs":["ac1","ac2"],"check":"test -s tests/rows.txt"}]}).to_string());
    r.put("tests/rows.txt", &format!("{id}#ac1 {id}#ac2\n"));
    let v = r.ok(
        &[
            "verify",
            p["tasks"][0]["id"].as_str().unwrap(),
            "--commit",
            "--json",
        ],
        "",
    );
    assert_eq!(v["pass"], true, "{v}");
    let base: Value = serde_json::from_str(&status(&r, &["--json"])).unwrap();
    let cache = r.root().join(".ktesio/cache");
    let snapshot = || {
        let mut items = std::fs::read_dir(&cache)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (e.file_name(), e.metadata().unwrap().modified().unwrap())
            })
            .collect::<Vec<_>>();
        items.sort();
        items
    };
    let before = snapshot();
    let mut s = view(&r);
    let evidence = s.as_object_mut().unwrap().remove("worktrees").unwrap();
    assert_eq!(s, base);
    assert_eq!(
        evidence,
        json!([{"branch":"trial","commit":v["sha"],"criteria":[format!("{id}#ac1"),format!("{id}#ac2")],"verified":true}])
    );
    let human = status(&r, &["--worktrees"]);
    assert!(
        human.contains("trial")
            && human.contains("verified")
            && human.contains(&format!("{id}#ac2")),
        "{human}"
    );
    assert_eq!(before, snapshot());
    let marker = cache.join("index.db.vetted");
    let original = cache.join("original-marker");
    std::fs::rename(&marker, &original).unwrap();
    std::os::unix::fs::symlink(&original, &marker).unwrap();
    assert_eq!(view(&r)["worktrees"][0]["verified"], false);
    std::fs::remove_file(&marker).unwrap();
    std::fs::rename(original, marker).unwrap();
    assert_eq!(r.git(&["status", "--porcelain"]), "");
    r.git(&["-C", "../integration", "merge", "--ff-only", "trial"]);
    assert_eq!(view(&r)["worktrees"], json!([]));
}

/// int-9t65dk#ac2 A footer without a matching outcome is a reference. Ignore removed citations.
#[test]
fn references_grant_no_credit() {
    let (r, id) = setup("reference");
    let message = format!("Try rows\n\nKtesio-Intent: {id}\nKtesio-Task: tsk-aaaaaa");
    r.put("tests/sample", &format!("{id}#ac1\n{id}#ac2\n"));
    r.git(&["add", "tests/sample"]);
    r.git(&["commit", "-qm", &message]);
    let sha = r.git(&["rev-parse", "HEAD"]);
    r.put("tests/sample", &format!("{id}#ac1\n"));
    r.git(&["commit", "-qam", "Remove the second check"]);
    r.put(".agents/note", &format!("{id}#ac2\n"));
    r.put("tests/other", "int-aaaaaa#ac1\n");
    r.git(&["add", "-f", ".agents/note", "tests/other"]);
    r.git(&["commit", "-qm", "Unrelated"]);
    let s = view(&r);
    assert_eq!(s["left"]["intents"][0]["acs"], "0/2");
    assert_eq!(
        s["worktrees"],
        json!([{"branch":"trial","commit":sha.trim(),"criteria":[format!("{id}#ac1")],"verified":false}])
    );
    assert!(status(&r, &["--worktrees"]).contains("reference"));
    r.git(&["-C", "../integration", "merge", "--ff-only", "trial"]);
    assert_eq!(view(&r)["worktrees"], json!([]));
}

/// int-9t65dk#ac3 Stale worktree metadata and a leftover branch are insufficient.
#[test]
fn removed_checkouts_are_excluded() {
    let (r, id) = setup("removed");
    assert!(!r.run(&["status", "--worktrees"], "").status.success());
    r.git(&["worktree", "add", "-qb", "experiment", "../other"]);
    let other = r.dir.join("other");
    std::fs::write(other.join("check.txt"), format!("test {id}#ac1\n")).unwrap();
    r.git(&["-C", "../other", "add", "check.txt"]);
    r.git(&["-C", "../other", "commit", "-qm", "Check one"]);
    let args = &["status", "--left", "--worktrees", "--json"];
    assert_eq!(r.ok(args, "")["worktrees"][0]["branch"], "experiment");
    std::fs::remove_dir_all(other).unwrap();
    assert_eq!(r.ok(args, "")["worktrees"], json!([]));
}

/// int-9t65dk#ac2 Ignore personal blame and grep presentation settings.
#[test]
fn configured_blame_and_color() {
    let (r, id) = setup("ignored");
    r.put("checks.rs", "// no evidence\n");
    r.git(&["add", "checks.rs"]);
    r.git(&["commit", "-qm", "seed"]);
    r.put("checks.rs", &format!("// {id}#ac1\n"));
    r.git(&["commit", "-qam", "check"]);
    let sha = r.git(&["rev-parse", "HEAD"]);
    let path = r.dir.join("ignored");
    std::fs::write(&path, &sha).unwrap();
    r.git(&["config", "blame.ignoreRevsFile", path.to_str().unwrap()]);
    assert_eq!(view(&r)["worktrees"][0]["commit"], sha.trim());
    r.git(&["config", "color.grep", "always"]);
    assert_eq!(view(&r)["worktrees"][0]["commit"], sha.trim());
}

/// int-9t65dk#ac3 A nested project sees only citations within its directory.
#[test]
fn nested_checkout() {
    let (r, id) = setup("nested");
    r.put("app/.keep", "");
    r.git(&["add", "app/.keep"]);
    r.git(&["mv", "ktesio.toml", ".ktesio", "app"]);
    r.git(&["commit", "-qm", "project"]);
    r.git(&["-C", "../integration", "merge", "--ff-only", "trial"]);
    r.put("app/checks.rs", &format!("// {id}#ac1\n"));
    r.put("outside.rs", &format!("// {id}#ac2\n"));
    r.git(&["add", "app/checks.rs", "outside.rs"]);
    r.git(&["commit", "-qm", "check"]);
    let s: Value = serde_json::from_str(&status_at(
        &r,
        &["--json", "--worktrees"],
        "integration/app",
    ))
    .unwrap();
    assert_eq!(
        s["worktrees"][0]["criteria"],
        json!([format!("{id}#ac1")]),
        "{s}"
    );
}
