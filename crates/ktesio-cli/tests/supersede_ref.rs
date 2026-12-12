//! `ktb record --supersedes` fills `ref`, `source` and `paths` from what it
//! replaces (dec-h3ahyt). The reply says which it took, and an empty
//! `--ref` writes none instead of taking the old one.

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A folder with `ktesio.toml` and `.ktesio/`: enough for `record`.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-supref-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        // No vectors are needed here, and no test may fetch a model.
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn cmd(&self, program: &str) -> Command {
        let mut c = Command::new(program);
        c.current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let mut child = self
            .cmd(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let o = self.run(args, "Body.\n");
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn file(&self, reply: &Value) -> String {
        std::fs::read_to_string(self.root().join(reply["path"].as_str().unwrap())).unwrap()
    }
    /// `ktb <args>` at a terminal: human output only prints to a TTY.
    fn human(&self, args: &[&str]) -> String {
        let ktb = env!("CARGO_BIN_EXE_ktb");
        let mut script = self.cmd("/usr/bin/script");
        if cfg!(target_os = "macos") {
            script.args(["-q", "/dev/null", ktb]).args(args);
        } else {
            let line: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
            script.args(["-qec", &format!("'{ktb}' {}", line.join(" ")), "/dev/null"]);
        }
        let o = script.stdin(Stdio::null()).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn old(r: &Repo, title: &str) -> String {
    let v = r.ok(&[
        "record", "intent", "--title", title, "--ref", "LIN-7", "--path", "src/a.rs", "--json",
    ]);
    assert!(
        v.get("inherited").is_none(),
        "a new record takes nothing: {v}"
    );
    v["id"].as_str().unwrap().to_string()
}

#[test]
fn reply_names_what_was_taken() {
    // int-mn8z2w#ac1: the reply lists each field taken, and only those.
    let r = Repo::new("took");
    let a = old(&r, "Fees are shown before payment");
    let b = r.ok(&[
        "record",
        "intent",
        "--title",
        "Fees are shown before checkout",
        "--supersedes",
        &a,
        "--json",
    ]);
    assert_eq!(b["inherited"]["ref"], "LIN-7", "{b}");
    assert_eq!(b["inherited"]["paths"], serde_json::json!(["src/a.rs"]));
    assert!(b["inherited"].get("source").is_none(), "{b}");
    assert!(r.file(&b).contains("ref = \"LIN-7\""));

    // What the call sets itself is not reported as taken.
    let id = b["id"].as_str().unwrap();
    let c = r.ok(&[
        "record",
        "intent",
        "--title",
        "Fees are shown on the cart",
        "--supersedes",
        id,
        "--ref",
        "LIN-9",
        "--path",
        "src/b.rs",
        "--json",
    ]);
    assert!(c.get("inherited").is_none(), "{c}");

    // `--fresh` takes nothing, so nothing is reported.
    let d = r.ok(&[
        "record",
        "intent",
        "--title",
        "Fees are shown in the basket",
        "--supersedes",
        c["id"].as_str().unwrap(),
        "--fresh",
        "--json",
    ]);
    assert!(d.get("inherited").is_none(), "{d}");
}

#[test]
fn reply_names_a_source_only_when_written() {
    // int-mn8z2w#ac1: `source` is listed when it was written, and not for a
    // second record that supersedes the same one (a split), which gets none.
    let r = Repo::new("source");
    let a = r.ok(&[
        "record",
        "intent",
        "--title",
        "Story 1.2: Sign in",
        "--source",
        "docs/stories/1-2.md#abc123",
        "--json",
    ]);
    let a = a["id"].as_str().unwrap();
    let b = r.ok(&[
        "record",
        "intent",
        "--title",
        "Sign in by email",
        "--supersedes",
        a,
        "--json",
    ]);
    assert_eq!(
        b["inherited"]["source"], "docs/stories/1-2.md#abc123",
        "{b}"
    );
    assert!(
        r.file(&b)
            .contains("source = \"docs/stories/1-2.md#abc123\"")
    );
    let c = r.ok(&[
        "record",
        "intent",
        "--title",
        "Sign in by phone",
        "--supersedes",
        a,
        "--json",
    ]);
    assert!(c.get("inherited").is_none(), "{c}");
    assert!(!r.file(&c).contains("source ="));
}

#[test]
fn empty_ref_writes_none() {
    // int-mn8z2w#ac2: `--ref ""` drops the ref; paths still carry.
    let r = Repo::new("empty");
    let a = old(&r, "Exports run nightly");
    let b = r.ok(&[
        "record",
        "intent",
        "--title",
        "Exports run hourly",
        "--supersedes",
        &a,
        "--ref",
        "",
        "--json",
    ]);
    let text = r.file(&b);
    assert!(!text.contains("ref ="), "{text}");
    assert!(text.contains("paths = [\"src/a.rs\"]"), "{text}");
    assert!(b["inherited"].get("ref").is_none(), "{b}");
    assert_eq!(b["inherited"]["paths"], serde_json::json!(["src/a.rs"]));
}

#[test]
fn empty_ref_over_mcp_writes_none() {
    // int-mn8z2w#ac2: `"ref": ""` in a tool call does the same.
    let r = Repo::new("mcp");
    let a = old(&r, "Invoices are numbered per year");
    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "record", "arguments": {
            "kind": "intent", "title": "Invoices are numbered per month",
            "body": "Body.", "supersedes": [a], "ref": ""
        }}
    });
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"test"}}}"#.to_string(),
        call.to_string(),
    ]
    .join("\n");
    let o = r.run(&["mcp"], &input);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let last: Value =
        serde_json::from_str(String::from_utf8(o.stdout).unwrap().lines().last().unwrap()).unwrap();
    let reply: Value =
        serde_json::from_str(last["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let text = r.file(&reply);
    assert!(!text.contains("ref ="), "{text}");
    assert_eq!(reply["inherited"]["paths"], serde_json::json!(["src/a.rs"]));
}

#[test]
fn terminal_says_what_was_taken() {
    // int-mn8z2w#ac3: one line names what was taken and how to drop it.
    let r = Repo::new("tty");
    let a = old(&r, "Search covers archived items");
    let text = r.human(&[
        "record",
        "intent",
        "--title",
        "Search covers archived posts",
        "--supersedes",
        &a,
    ]);
    let line = text
        .lines()
        .find(|l| l.starts_with("took from what it supersedes:"))
        .unwrap_or_else(|| panic!("no line naming what was taken: {text}"));
    assert!(line.contains("ref LIN-7"), "{line}");
    assert!(line.contains("paths src/a.rs"), "{line}");
    assert!(line.contains("--ref \"\""), "{line}");

    // With no ref taken, the line does not offer to drop one.
    let b = r.ok(&[
        "record",
        "intent",
        "--title",
        "Search covers drafts",
        "--path",
        "src/b.rs",
        "--json",
    ]);
    let text = r.human(&[
        "record",
        "intent",
        "--title",
        "Search covers saved drafts",
        "--supersedes",
        b["id"].as_str().unwrap(),
    ]);
    let line = text
        .lines()
        .find(|l| l.starts_with("took from what it supersedes:"))
        .unwrap_or_else(|| panic!("no line naming what was taken: {text}"));
    assert!(line.contains("paths src/b.rs"), "{line}");
    assert!(!line.contains("--ref"), "{line}");
}
