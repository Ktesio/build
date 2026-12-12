//! End-to-end: a `recall` or `status --left` reply that holds only part of
//! what matched says it is a page, and `skip` gets the rest.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-paged-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::write(dir.join("repo/ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        Repo { dir }
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1");
        c
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self
            .cmd(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        o
    }
    /// What `ktb <args>` prints at a terminal.
    fn screen(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin)
                .chain(args.iter().copied())
                .map(|a| format!("'{}'", a.replace('\'', r"'\''")))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        c.current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1");
        let o = c
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
    }
    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_slice(&self.run(args, "").stdout).unwrap()
    }
    /// `n` intents with one check each; their ids.
    fn intents(&self, n: usize) -> Vec<String> {
        (0..n)
            .map(|i| {
                let o = self.run(
                    &[
                        "record",
                        "intent",
                        "--title",
                        &format!("Part {i}"),
                        "--json",
                    ],
                    &format!("Part {i} of the work.\n\nac1: part {i} works\n"),
                );
                let v: Value = serde_json::from_slice(&o.stdout).unwrap();
                v["id"].as_str().unwrap().to_string()
            })
            .collect()
    }
    /// One MCP tool call over `ktb mcp`.
    fn mcp(&self, tool: &str, args: Value) -> Value {
        let msgs = [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":args}}),
        ];
        let input: String = msgs.iter().map(|m| format!("{m}\n")).collect();
        let o = self.run(&["mcp"], &input);
        let reply = String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .find(|v| v["id"] == 2)
            .unwrap();
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ids_of(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn recall_by_ids_returns_every_id_and_pages_say_so() {
    let r = Repo::new("recall");
    let ids = r.intents(30);
    let mut args = vec!["recall"];
    args.extend(ids.iter().map(String::as_str));
    args.push("--json");

    // int-8g1vce#ac1: every id asked for comes back, not the first 20.
    let all = r.json(&args);
    assert_eq!(ids_of(&all, "records").len(), 30, "{all}");
    assert!(
        all.get("more").is_none() && all.get("page").is_none(),
        "{all}"
    );

    // int-8g1vce#ac2: a cut reply says it is a page and `skip` gets the rest.
    let mut first_args = args.clone();
    first_args.extend(["--limit", "20"]);
    let first = r.json(&first_args);
    assert_eq!(ids_of(&first, "records").len(), 20);
    assert_eq!(first["more"], 10);
    assert_eq!(first["total"], 30);
    assert_eq!(first["page"], "1-20 of 30, next skip 20", "{first}");
    let mut next_args = first_args.clone();
    next_args.extend(["--skip", "20"]);
    let next = r.json(&next_args);
    assert_eq!(next["page"], "21-30 of 30, last page", "{next}");
    assert!(next.get("more").is_none());
    let mut seen = ids_of(&first, "records");
    seen.extend(ids_of(&next, "records"));
    seen.sort();
    let mut want = ids.clone();
    want.sort();
    assert_eq!(seen, want, "the two pages hold every id once");

    // A listing by kind still stops at 20, and says so.
    let listed = r.json(&["recall", "--kind", "intent", "--json"]);
    assert_eq!(ids_of(&listed, "records").len(), 20);
    assert_eq!(listed["page"], "1-20 of 30, next skip 20");

    // int-8g1vce#ac4: the human output names the page and the next command.
    let text = r.screen(&["recall", "--kind", "intent"]);
    assert!(
        text.contains("records 1-20 of 30, next: --skip 20"),
        "{text}"
    );

    // int-8g1vce#ac5: the MCP tool pages the same way.
    let m = r.mcp("recall", json!({"kind": "intent", "skip": 20}));
    assert_eq!(ids_of(&m, "records").len(), 10, "{m}");
    assert_eq!(m["page"], "21-30 of 30, last page");
}

#[test]
fn status_left_pages_unfinished_intents() {
    let r = Repo::new("left");
    let ids = r.intents(25);

    // int-8g1vce#ac3: 25 unfinished, 20 listed: the reply says it is a page.
    let s = r.json(&["status", "--left", "--json"]);
    let left = &s["left"];
    assert_eq!(ids_of(left, "intents").len(), 20, "{left}");
    assert_eq!(left["total"], 25);
    assert_eq!(left["more"], 5);
    assert_eq!(left["page"], "1-20 of 25, next skip 20");
    let next = r.json(&["status", "--left", "--skip", "20", "--json"]);
    let rest = ids_of(&next["left"], "intents");
    assert_eq!(rest.len(), 5);
    assert_eq!(next["left"]["page"], "21-25 of 25, last page");
    let mut seen = ids_of(left, "intents");
    seen.extend(rest);
    seen.sort();
    let mut want = ids.clone();
    want.sort();
    assert_eq!(seen, want);

    // int-8g1vce#ac4: human output.
    let text = r.screen(&["status", "--left"]);
    assert!(text.contains("left      25 intent(s), 0 done"), "{text}");
    assert!(
        text.contains("intents 1-20 of 25, next: ktb status --left --skip 20"),
        "{text}"
    );

    // int-8g1vce#ac5: over MCP.
    let m = r.mcp("status", json!({"left": true, "skip": 20}));
    assert_eq!(ids_of(&m["left"], "intents").len(), 5, "{m}");

    // A list that fits is not a page.
    let small = Repo::new("left-small");
    small.intents(3);
    let s = small.json(&["status", "--left", "--json"]);
    assert_eq!(s["left"]["total"], 3);
    assert!(s["left"].get("page").is_none(), "{s}");
}

#[test]
fn text_search_says_when_more_matched() {
    let r = Repo::new("text");
    for i in 0..15 {
        r.run(
            &[
                "record",
                "decision",
                "--title",
                &format!("Zebra crossing rule {i}"),
                "--json",
            ],
            &format!("Zebra crossings get rule {i}.\n"),
        );
    }
    // int-8g1vce#ac2: the first page of a search says more matched.
    let first = r.json(&["recall", "--text", "zebra crossing", "--json"]);
    assert_eq!(ids_of(&first, "records").len(), 10, "{first}");
    assert_eq!(
        first["page"], "1-10 of more matches, next skip 10",
        "{first}"
    );
    let next = r.json(&[
        "recall",
        "--text",
        "zebra crossing",
        "--skip",
        "10",
        "--json",
    ]);
    assert_eq!(ids_of(&next, "records").len(), 5, "{next}");
    assert_eq!(next["page"], "11-15 of 15, last page", "{next}");
    let mut seen = ids_of(&first, "records");
    seen.extend(ids_of(&next, "records"));
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 15);
    let m = r.mcp("recall", json!({"text": "zebra crossing", "skip": 10}));
    assert_eq!(ids_of(&m, "records").len(), 5, "{m}");

    // A skip past everything is an empty page, not a crash.
    let far = r.json(&[
        "recall",
        "--text",
        "zebra",
        "--skip",
        "18446744073709551615",
        "--json",
    ]);
    assert_eq!(far["records"], json!([]), "{far}");
    let far = r.json(&[
        "recall",
        "--kind",
        "decision",
        "--skip",
        "18446744073709551615",
        "--json",
    ]);
    assert_eq!(ids_of(&far, "records").len(), 0, "{far}");

    // `--skip` pages `--left` only.
    let o = r.cmd(&["status", "--skip", "5"]).output().unwrap();
    assert_eq!(
        o.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
