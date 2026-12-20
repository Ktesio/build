#![cfg(unix)]
#[path = "support/verify_repo.rs"]
mod verify_repo;
use serde_json::{Value, json};
use verify_repo::Repo;

fn make(name: &str) -> Repo {
    let r = Repo::init("diagnostic", name, None);
    r.put("ktesio.toml", "[index]\nmodel='off'\n");
    r.put("gate.sh", "cat input.txt\nexit 1\n");
    r.put("input.txt", "setup");
    r.start()
}

fn fail(r: &Repo, goal: &str, log: &str) -> String {
    let plan=r.ok(&["plan","--json"],&json!({"tasks":[{"goal":goal,"kind":"check","files":["input.txt","gate.sh"],"check":"sh gate.sh"}]}).to_string());
    let id = plan["tasks"][0]["id"].as_str().unwrap();
    r.put("input.txt", log);
    let output = r.run(&["verify", id, "--json"], "");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let v: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        v["failure"]
            .as_str()
            .unwrap()
            .contains(log.lines().last().unwrap()),
        "{v}"
    );
    id.into()
}
fn learn(r: &Repo) -> Vec<Value> {
    r.ok(&["digest", "--peek", "--json"], "")["learn"]
        .as_array()
        .unwrap()
        .clone()
}

/// int-pj3cbk#ac1 The same script can report two causes, one on two tasks.
#[test]
fn separate_and_repeated_diagnostics_survive_a_retry() {
    let r = make("repeat");
    let banner = "> app@1.2.3 test:local\n> node tests/browser.js\n\nnode:internal/process/promises:289\n triggerUncaughtException(err, true /* fromPromise */);\n";
    let log = |why: &str| {
        format!(
            "{banner}AssertionError [ERR_ASSERTION]: {why}\n    at open (file://{}/tests/browser.js:42:7)\n    at node:internal/main:12:3",
            r.root().display()
        )
    };
    let first = fail(&r, "First browser check", &log("missing form"));
    fail(&r, "Second browser check", &log("unexpected redirect"));
    let third = fail(&r, "Third browser check", &log("missing form"));
    r.put("gate.sh", "test -s input.txt\n");
    let yes = r.ok(&["verify", &third, "--json"], "");
    assert_eq!(yes["pass"], true, "{yes}");
    let rows = learn(&r);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["times"], 2);
    let text = rows[0]["failure"].as_str().unwrap();
    assert!(
        text.contains("missing form")
            && text.contains("tests/browser.js:42")
            && !text.contains(r.root().to_str().unwrap()),
        "{text}"
    );
    for id in [first, third] {
        assert!(rows[0]["tasks"].as_array().unwrap().contains(&json!(id)));
    }
    assert!(
        rows[1]["failure"]
            .as_str()
            .unwrap()
            .contains("unexpected redirect")
    );
}

/// int-pj3cbk#ac2 Limit stored text, skip unsafe frames and don't copy credentials.
#[test]
fn keep_sensitive_data_out_of_group_keys() {
    let r = make("safe");
    fail(
        &r,
        "Check token",
        "> test:local\n> node test.js\nError: Authorization: Bearer abcdef-secret-42\n at /outside/private/file.ts:12:5",
    );
    fail(
        &r,
        "Check long",
        &format!(
            "> test:local\n> node test.js\nTypeError: {}\n    at ../../outside.js:12:1",
            "é".repeat(300)
        ),
    );
    let rows = learn(&r);
    let text = json!(rows).to_string();
    assert!(
        !text.contains("abcdef-secret-42")
            && !text.contains("outside")
            && !text.contains("test:local"),
        "{text}"
    );
    assert!(
        text.contains("TypeError") && text.contains("redacted"),
        "{text}"
    );
    assert!(
        rows.iter()
            .all(|v| v["failure"].as_str().unwrap().chars().count() <= 200)
    );
}

/// int-pj3cbk#ac3 Keep a useful unstructured fallback without preferring the invocation.
#[test]
fn keep_plain_failures() {
    let r = make("fallback");
    fail(&r, "Plain failure", "plain diagnostic\nmore detail");
    fail(
        &r,
        "Package failure",
        "> test:local\n> node check.js\npage never loaded",
    );
    let rows = learn(&r);
    for message in ["plain diagnostic", "page never loaded"] {
        assert!(rows.iter().any(|v| v["failure"] == message), "{rows:?}");
    }
}

/// int-pj3cbk#ac2 Strip color before choosing a diagnostic. Report a project
/// location but no framework or dependency frames.
#[test]
fn colored_vitest_frame() {
    let r = make("color");
    fail(
        &r,
        "Mixed runners",
        "> suite\n> node --test && vitest\nℹ fail 0\n FAIL src/app.ts\n\u{1b}[31mAssertionError: expected 2 to be 3\u{1b}[0m\n at node_modules/vitest/index.js:2:7\n ❯ tests/file.ts:21:1",
    );
    let rows = learn(&r);
    assert_eq!(
        rows[0]["failure"],
        "AssertionError: expected 2 to be 3 at tests/file.ts:21:1"
    );
}

/// int-pj3cbk#ac2 Distinguish parse errors from credential labels.
#[test]
fn syntax_diagnostics_and_credentials() {
    let r = make("syntax");
    fail(
        &r,
        "Syntax issue",
        "> test:local\nSyntaxError: Unexpected token '}' in JSON",
    );
    fail(
        &r,
        "Credential issue",
        "> test:local\nError: key=(sk-test-should-never-be-stored)",
    );
    let rows = learn(&r);
    assert!(
        rows.iter()
            .any(|v| v["failure"] == "SyntaxError: Unexpected token '}' in JSON"),
        "{rows:?}"
    );
    assert!(
        rows.iter().any(|v| v["failure"] == "[redacted diagnostic]"),
        "{rows:?}"
    );
}
