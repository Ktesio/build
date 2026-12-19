//! `verify --commit` holds a planned task's commit when it would leave out
//! a new file its own lines name (an import), or a change citing the
//! task's checks (int-j8j0f3, #290).

#[path = "support/verify_repo.rs"]
mod verify_repo;

use serde_json::{Value, json};
use verify_repo::Repo;

impl Repo {
    fn new(name: &str) -> Repo {
        let r = Repo::init("held-new", name, Some("apps"));
        let cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap_or_default();
        r.put(
            "ktesio.toml",
            &format!("{cfg}\n[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"true\"]\n"),
        );
        r.put("src/a.txt", "one\n");
        r.put("docs/design.md", "a design\n");
        r.start()
    }
    /// Run and parse stdout as JSON, whatever the exit code.
    fn out(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
            panic!(
                "{args:?}: {}{}",
                String::from_utf8_lossy(&o.stderr),
                String::from_utf8_lossy(&o.stdout)
            )
        })
    }
    fn record(&self, args: &[&str]) -> String {
        let mut a = vec!["record"];
        a.extend(args);
        a.push("--json");
        let v = self.ok(&a, "Why.");
        v["path"].as_str().unwrap().to_string()
    }
    fn plan(&self, v: Value) -> Vec<String> {
        let p = self.ok(&["plan", "--json"], &v.to_string());
        p["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect()
    }
    /// The paths HEAD's commit changed.
    fn committed(&self) -> Vec<String> {
        self.git(&["show", "--name-only", "--format=", "HEAD"])
            .lines()
            .map(str::to_string)
            .collect()
    }
}

fn left_out(v: &Value) -> Vec<String> {
    v["left_out"]
        .as_array()
        .map(|a| a.iter().map(|p| p.as_str().unwrap().to_string()).collect())
        .unwrap_or_default()
}

fn head(r: &Repo) -> String {
    r.git(&["rev-parse", "HEAD"])
}

fn failure(v: &Value) -> String {
    v["failure"].as_str().unwrap_or_default().to_string()
}

/// An intent with two checks, and a planned task under it.
fn intent_task(r: &Repo, kind: &str, files: &[&str]) -> (String, Vec<String>) {
    let v = r.ok(
        &["record", "intent", "--title", "Settle rows", "--json"],
        "Rows settle.\nac1: a row settles.\nac2: a settled row stays.\n",
    );
    let id = v["id"].as_str().unwrap().to_string();
    let t = r.plan(json!({"intent": id, "tasks": [
        {"goal": "Settle rows", "kind": kind, "files": files, "acs": ["ac1", "ac2"], "check": "true"}
    ]}));
    (id, t)
}

/// int-j8j0f3#ac1: a new helper that a changed file imports holds the
/// commit like a tracked change; staging it commits both.
#[test]
fn a_new_file_the_commit_imports_holds_it() {
    let r = Repo::new("import");
    r.put("src/app.ts", "export const a = 1;\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "app"]);
    let t = r.plan(json!({"tasks": [{"goal": "Settle", "files": ["src/app.ts"]}]}));
    r.put(
        "src/app.ts",
        "import { settle } from \"./test-body-settle\";\nexport const a = settle(1);\n",
    );
    r.put(
        "src/test-body-settle.ts",
        "export const settle = (x) => x;\n",
    );
    let before = head(&r);

    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["pass"], false, "{v}");
    assert_eq!(v["next"], "pause", "{v}");
    assert_eq!(v["outcome"], 0, "a hold is no attempt: {v}");
    assert_eq!(head(&r), before, "nothing committed");
    assert_eq!(
        r.git(&["diff", "--cached", "--name-only"]),
        "",
        "nothing staged"
    );
    assert!(failure(&v).contains("src/test-body-settle.ts"), "{v}");

    r.git(&["add", "src/test-body-settle.ts"]);
    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(
        r.committed(),
        ["src/app.ts", "src/test-body-settle.ts"],
        "{v}"
    );
}

/// int-j8j0f3#ac1: a new task file names a new folder's entry file by the
/// folder's name.
#[test]
fn a_new_folder_module_named_by_a_new_file_holds_it() {
    let r = Repo::new("folder");
    let t = r.plan(json!({"tasks": [{"goal": "Add the page", "files": ["src/page.ts"]}]}));
    r.put("src/page.ts", "import { rows } from './rowset';\n");
    r.put("src/rowset/index.ts", "export const rows = [];\n");
    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "pause", "{v}");
    assert!(failure(&v).contains("src/rowset/index.ts"), "{v}");
}

/// int-j8j0f3#ac2: a records commit that leaves out a test citing the
/// task's checks is held, and takes the test once it is staged.
#[test]
fn a_records_commit_leaving_out_its_citing_tests_is_held() {
    let r = Repo::new("cites");
    r.put("tests/rows.test.ts", "test('rows', () => {});\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "tests"]);
    let (id, t) = intent_task(&r, "docs", &[".ktesio/decisions"]);
    r.record(&["decision", "--title", "Rows settle once"]);
    r.put(
        "tests/rows.test.ts",
        &format!("// {id}#ac1\ntest('rows', () => {{}});\n"),
    );
    let before = head(&r);

    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "pause", "{v}");
    assert_eq!(head(&r), before, "nothing committed");
    assert!(failure(&v).contains("tests/rows.test.ts"), "{v}");

    r.git(&["add", "tests/rows.test.ts"]);
    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert!(
        r.committed().contains(&"tests/rows.test.ts".to_string()),
        "{v}"
    );
}

/// int-j8j0f3#ac2: a new, untracked test citing a code task's checks holds
/// its commit too, though the citation check passed on it.
#[test]
fn a_new_test_citing_the_checks_holds_a_code_commit() {
    let r = Repo::new("new-test");
    let (id, t) = intent_task(&r, "feature", &["src/a.txt"]);
    r.put("src/a.txt", "two\n");
    r.put("checks/rows.sh", &format!("# {id}#ac1, {id}#ac2\ntrue\n"));
    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "pause", "{v}");
    assert!(failure(&v).contains("checks/rows.sh"), "{v}");
}

/// int-j8j0f3#ac3: a new file no committed line names, a name under four
/// characters, and a change citing another check (`ac12`) or intent
/// leave the commit as before.
#[test]
fn near_misses_still_commit() {
    let r = Repo::new("near");
    let (id, t) = intent_task(&r, "chore", &["src/a.txt"]);
    r.put("src/a.txt", "uses ab and the notes\n");
    r.put("docs/draft.md", "new notes\n");
    r.put("src/ab.ts", "short\n");
    r.put(
        "checks/other.sh",
        &format!("# {id}#ac12 and int-zzzzzz#ac1\ntrue\n"),
    );
    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    let code: Vec<String> = r
        .committed()
        .into_iter()
        .filter(|f| !f.starts_with(".ktesio/"))
        .collect();
    assert_eq!(code, ["src/a.txt"], "{v}");
    let mut want = left_out(&v);
    want.sort();
    assert_eq!(
        want,
        ["checks/other.sh", "docs/draft.md", "src/ab.ts"],
        "{v}"
    );
}

/// int-j8j0f3#ac3: a records commit whose left-out change cites none of its
/// checks still commits.
#[test]
fn a_records_commit_with_unrelated_changes_still_commits() {
    let r = Repo::new("records");
    let (_, t) = intent_task(&r, "docs", &[".ktesio/decisions"]);
    r.record(&["decision", "--title", "Rows settle once"]);
    r.put("docs/design.md", "another session's, citing nothing\n");
    let v = r.ok(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(left_out(&v), ["docs/design.md"], "{v}");
}

/// int-j8j0f3#ac2: a tracked test with a space in its path that cites a
/// code task's checks holds the commit, under a diff config that drops
/// git's `a/` and `b/` prefixes, and the failure names the real path.
#[test]
fn a_spaced_tracked_test_citing_the_checks_holds_under_any_diff_config() {
    for cfg in ["diff.noprefix", "diff.mnemonicPrefix"] {
        let r = Repo::new(if cfg == "diff.noprefix" {
            "noprefix"
        } else {
            "mnemonic"
        });
        r.git(&["config", cfg, "true"]);
        r.put("tests/rows check.sh", "true\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "tests"]);
        let (id, t) = intent_task(&r, "chore", &["src/a.txt"]);
        r.put("src/a.txt", "two\n");
        r.put("tests/rows check.sh", &format!("# {id}#ac1\ntrue\n"));
        let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
        assert_eq!(v["next"], "pause", "{cfg}: {v}");
        let f = failure(&v);
        assert!(f.contains(": tests/rows check.sh."), "{cfg}: {v}");
        assert!(f.contains("cite its checks"), "{cfg}: {v}");
    }
}

/// int-j8j0f3#ac3: another session's new notes, plan and data files whose
/// names the commit uses only as words, and a running sibling's new file
/// the commit imports, do not hold it.
#[test]
fn common_words_and_a_siblings_new_file_do_not_hold() {
    let r = Repo::new("words");
    r.put("src/app.ts", "export const a = 1;\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "app"]);
    let t = r.plan(json!({"tasks": [
        {"goal": "Set up", "files": ["src/setup.ts"]},
        {"goal": "Change the app", "files": ["src/app.ts"]},
        {"goal": "Add rows", "files": ["src/rowset.ts"]}
    ]}));
    r.put(
        "src/app.ts",
        "// the plan: keep notes, load data\nimport { rows } from './rowset';\n",
    );
    r.put("plan.md", "another session's plan\n");
    r.put("notes/notes.txt", "notes\n");
    r.put("src/data.json", "{}\n");
    r.put("src/rowset.ts", "export const rows = [];\n");
    let v = r.ok(&["verify", &t[1], "--commit", "--json"], "");
    assert_eq!(v["next"], "done", "{v}");
    assert_eq!(r.committed(), ["src/app.ts"], "{v}");
}

/// int-j8j0f3#ac2: a follow-up fix on a done task that leaves out a new
/// test citing its checks is held as well.
#[test]
fn a_follow_up_leaving_out_a_citing_test_is_held() {
    let r = Repo::new("follow-up");
    let (id, t) = intent_task(&r, "chore", &["src/a.txt"]);
    r.put("src/a.txt", "two\n");
    r.ok(&["verify", &t[0], "--commit", "--json"], "");
    r.put("src/a.txt", "two, reviewed\n");
    r.put("checks/rows.sh", &format!("# {id}#ac2\ntrue\n"));
    let v = r.out(&["verify", &t[0], "--commit", "--json"], "");
    assert_eq!(v["next"], "pause", "{v}");
    assert!(failure(&v).contains("checks/rows.sh"), "{v}");
}
