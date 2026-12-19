//! `verify --commit` leaves untracked tool droppings out of the commit
//! and names them: a `node_modules` link that a `node_modules/` ignore
//! rule doesn't match (int-aat1cp).
#![cfg(unix)]

#[path = "support/verify_repo.rs"]
mod verify_repo;

use serde_json::Value;
use verify_repo::Repo;

impl Repo {
    fn new(name: &str) -> Repo {
        let r = Repo::init("merge-junk", name, None);
        // No vectors are needed here, and no test may fetch a model.
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.txt", "one\n");
        r.start()
    }
    /// The paths the last commit changed.
    fn committed(&self) -> Vec<String> {
        self.git(&[
            "show",
            "-m",
            "--first-parent",
            "--name-only",
            "--format=",
            "HEAD",
        ])
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
    }
    /// A link at `rel` to a folder outside the repo, as a worktree's
    /// `node_modules` points at the main checkout's.
    fn link_out(&self, rel: &str) {
        let target = self.dir.join("elsewhere/node_modules");
        std::fs::create_dir_all(&target).unwrap();
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, p).unwrap();
    }
    fn untracked(&self) -> String {
        self.git(&["ls-files", "--others", "--exclude-standard"])
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_merge_leaves_untracked_links_and_files_out_and_names_them() {
    // int-aat1cp#ac1
    let r = Repo::new("merge");
    r.put(".gitignore", "node_modules/\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "ignore"]);
    r.git(&["checkout", "-q", "-b", "side"]);
    r.put("src/c.txt", "side\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "side work"]);
    r.git(&["checkout", "-q", "-"]);
    r.put("src/a.txt", "main\n");
    r.git(&["commit", "-qam", "main work"]);
    r.git(&["merge", "-q", "--no-commit", "--no-ff", "side"]);
    r.link_out("apps/web/node_modules");
    r.put("notes.txt", "mine\n");
    r.put("src/a.txt", "resolved\n");

    let v = r.ok(&["verify", "merge", "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(
        r.git(&["rev-list", "--parents", "-n1", "HEAD"])
            .split_whitespace()
            .count(),
        3,
        "a merge commit"
    );
    let committed = r.committed();
    assert!(
        committed.contains(&"src/c.txt".to_string()),
        "{committed:?}"
    );
    assert!(
        committed.contains(&"src/a.txt".to_string()),
        "{committed:?}"
    );
    assert!(
        !committed.iter().any(|f| f.contains("node_modules")),
        "{committed:?}"
    );
    assert!(
        !committed.contains(&"notes.txt".to_string()),
        "{committed:?}"
    );
    let left = strings(&v["left_out"]);
    assert!(left.contains(&"apps/web/node_modules".to_string()), "{v}");
    assert!(left.contains(&"notes.txt".to_string()), "{v}");
    let flags = v["flags"].to_string();
    assert!(flags.contains("apps/web/node_modules"), "{v}");
    assert!(flags.contains("notes.txt"), "{v}");
    let still = r.untracked();
    assert!(still.contains("apps/web/node_modules"), "{still}");
    assert!(still.contains("notes.txt"), "{still}");
}

#[test]
fn tracked_leaves_an_untracked_link_out() {
    // int-aat1cp#ac2
    let r = Repo::new("tracked");
    // int-etgjf4#ac1 Direct Git and ktb must use the same private HOME.
    let probe = r.git(&[
        "config",
        "--path",
        "--default",
        "~/probe",
        "--get",
        "test.home",
    ]);
    assert_eq!(
        std::path::Path::new(probe.trim_end()),
        r.dir.join("home/probe")
    );
    r.put(".gitignore", "node_modules/\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "ignore"]);
    r.link_out("node_modules");
    r.link_out("packages/contracts/node_modules");
    r.put("src/a.txt", "two\n");

    let v = r.ok(
        &["verify", "change a", "--commit", "--tracked", "--json"],
        "",
    );
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(r.committed(), vec!["src/a.txt".to_string()], "{v}");
    let left = strings(&v["left_out"]);
    assert!(left.contains(&"node_modules".to_string()), "{v}");
    assert!(
        left.contains(&"packages/contracts/node_modules".to_string()),
        "{v}"
    );

    // int-etgjf4#ac2 Repeated runs must leave no repo, home or link target.
    let dir = r.dir.clone();
    drop(r);
    assert!(!dir.exists(), "fixture left behind: {}", dir.display());
}

#[test]
fn an_unignored_dropping_folder_is_named_once() {
    // int-aat1cp#ac3
    let r = Repo::new("folder");
    r.put("pkg/node_modules/a/b.js", "x\n");
    r.put("pkg/node_modules/c.js", "y\n");
    r.put("src/a.txt", "two\n");

    let v = r.ok(
        &["verify", "change a", "--commit", "--tracked", "--json"],
        "",
    );
    assert_eq!(v["pass"], true, "{v}");
    assert_eq!(r.committed(), vec!["src/a.txt".to_string()], "{v}");
    let left = strings(&v["left_out"]);
    assert_eq!(
        left.iter()
            .filter(|f| f.contains("node_modules"))
            .collect::<Vec<_>>(),
        vec!["pkg/node_modules"],
        "{v}"
    );
}

#[test]
fn droppings_are_no_change_and_never_staged() {
    // int-aat1cp#ac3: droppings alone are no change for a planned task, and
    // once it changes its file they stay out, named, with no link hint
    // when no `node_modules` is among them.
    let r = Repo::new("planned");
    let plan = serde_json::json!({"tasks": [
        {"goal": "Change a", "files": ["src/a.txt"], "check": "true"}
    ]});
    let p = r.ok(&["plan", "--json"], &plan.to_string());
    let t = p["tasks"][0]["id"].as_str().unwrap().to_string();
    r.put("src/__pycache__/a.cpython-312.pyc", "x");
    r.put(".DS_Store", "x");
    let o = r.run(&["verify", &t, "--commit", "--json"], "");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    assert_eq!(v["pass"], false, "{v}");
    assert!(v["failure"].to_string().contains("no changes"), "{v}");

    r.put("src/a.txt", "two\n");
    let v = r.ok(&["verify", &t, "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    let committed = r.committed();
    assert!(
        committed.contains(&"src/a.txt".to_string()),
        "{committed:?}"
    );
    assert!(
        !committed
            .iter()
            .any(|f| f.contains("pycache") || f.contains("DS_Store")),
        "{committed:?}"
    );
    let left = strings(&v["left_out"]);
    assert!(left.contains(&".DS_Store".to_string()), "{v}");
    assert!(left.contains(&"src/__pycache__".to_string()), "{v}");
    let flags = v["flags"].to_string();
    assert!(flags.contains("doesn't ignore"), "{v}");
    assert!(!flags.contains("also matches a link"), "{v}");
}
