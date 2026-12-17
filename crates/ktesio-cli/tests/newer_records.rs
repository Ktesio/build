//! Records a newer ktb wrote, read by this one: with a front matter field,
//! a kind or a link it does not know. They count when `.ktesio/installed`
//! names a newer ktb, and are never written anew; without that stamp they
//! are invalid, as a typo is (int-755psf).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Output, Stdio};

use serde_json::{Value, json};

const OURS: &str = env!("CARGO_PKG_VERSION");

/// A git repo with an old decision, one a newer ktb wrote that supersedes
/// it, and an intent to build next.
struct Repo {
    dir: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn record(id: &str, kind: &str, extra: &str, body: &str) -> String {
    format!(
        "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"Title of {id}\"\ncreated = \"2026-12-01\"\n{extra}+++\n\n{body}\n"
    )
}

const OLD: &str = ".ktesio/decisions/dec-aaaaaa.md";
const NEW: &str = ".ktesio/decisions/dec-bbbbbb.md";

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-newer-rec-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put("src/a.rs", "pub fn alpha() {}\n");
        r.put(OLD, &record("dec-aaaaaa", "decision", "", "Oranges."));
        r.put(
            ".ktesio/intents/int-aaaaaa.md",
            &record("int-aaaaaa", "intent", "", "ac1: it works"),
        );
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    /// What a newer ktb wrote: a field more, over the old decision.
    fn field(&self) {
        self.put(
            NEW,
            &record(
                "dec-bbbbbb",
                "decision",
                "links = [\"implements:int-aaaaaa\"]\nsupersedes = [\"dec-aaaaaa\"]\nreview_by = \"2027-01-01\"\n",
                "Lemons.",
            ),
        );
    }
    fn stamp(&self, version: &str) {
        self.put(".ktesio/installed", &format!("{version} 00000000\n"));
    }
    fn records(&self) -> Vec<(PathBuf, String)> {
        let mut out = Vec::new();
        for d in std::fs::read_dir(self.root().join(".ktesio")).unwrap() {
            let d = d.unwrap().path();
            if d.is_dir() && !d.ends_with("cache") {
                for f in std::fs::read_dir(d).unwrap() {
                    let f = f.unwrap().path();
                    let text = std::fs::read_to_string(&f).unwrap();
                    out.push((f, text));
                }
            }
        }
        out.sort();
        out
    }
    /// The record as a ktb that knows its new field reads it.
    fn known(&self, id: &str) {
        let rel = format!(".ktesio/intents/{id}.md");
        let text = std::fs::read_to_string(self.root().join(&rel)).unwrap();
        self.put(&rel, &text.replace("owner = \"x\"\n", ""));
    }
    fn git_out(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-config"))
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-config"))
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "work"]);
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/.ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self.cmd(args).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    /// The reply, whatever the exit code.
    fn json(&self, args: &[&str]) -> Value {
        let mut args = args.to_vec();
        args.push("--json");
        let o = self.run(&args, "");
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{args:?}: {e}: {o:?}"))
    }
    /// Run, expect `code`, and return stderr.
    fn fails(&self, code: i32, args: &[&str], stdin: &str) -> String {
        let o = self.run(args, stdin);
        assert_eq!(o.status.code(), Some(code), "{args:?}: {o:?}");
        String::from_utf8_lossy(&o.stderr).into_owned()
    }
    fn superseded(&self, id: &str) -> bool {
        self.json(&["recall", id])["records"][0]["superseded"] == true
    }
    fn found(&self, text: &str) -> Vec<String> {
        self.json(&["recall", "--text", text])["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_string())
            .collect()
    }
    fn findings(&self, kind: &str) -> Vec<Value> {
        let v = self.json(&["check", "--all"]);
        let all = v["findings"].as_array().unwrap();
        all.iter().filter(|f| f["kind"] == kind).cloned().collect()
    }
}

/// int-755psf#ac11: with a newer stamp the record counts: what it
/// supersedes is superseded, its links are walked, search finds it, `next`
/// is the one a repo without it has, and check warns.
#[test]
fn a_record_with_a_newer_field_counts() {
    let r = Repo::new("field");
    r.stamp("99.0.0");
    let next = r.json(&["status"])["next"].clone();
    assert!(next.to_string().contains("int-aaaaaa"), "{next}");
    r.field();
    let st = r.json(&["status"]);
    assert_eq!(st["next"], next, "{st}");
    assert_eq!(st["findings"], 0, "{st}");
    assert!(st["invalid"].is_null(), "{st}");
    assert!(r.superseded("dec-aaaaaa"));
    assert!(!r.superseded("dec-bbbbbb"));
    let walk = r.json(&["recall", "--from", "int-aaaaaa"]).to_string();
    assert!(walk.contains("dec-bbbbbb"), "{walk}");
    assert_eq!(r.found("lemons"), ["dec-bbbbbb"]);

    let o = r.run(&["check", "--all", "--json"], "");
    assert_eq!(o.status.code(), Some(0), "a warning: {o:?}");
    let f = r.findings("newer-ktb");
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0]["severity"], "warn");
    let msg = f[0]["msg"].as_str().unwrap();
    for s in [
        "dec-bbbbbb (field `review_by`)",
        &format!("this ktb ({OURS})"),
        "ktb 99.0.0 last set this repo up",
        "`ktb update`",
    ] {
        assert!(msg.contains(s), "{s}: {msg}");
    }
}

/// int-755psf#ac11: a kind this ktb does not have, in a folder of its own,
/// and a record of a known kind that links to it.
#[test]
fn a_record_of_a_newer_kind_counts() {
    let r = Repo::new("kind");
    r.stamp("99.0.0");
    let next = r.json(&["status"])["next"].clone();
    r.put(
        ".ktesio/plans/pln-aaaaaa.md",
        &record(
            "pln-aaaaaa",
            "plan",
            "links = [\"implements:int-aaaaaa\"]\nsupersedes = [\"dec-aaaaaa\"]\n",
            "Limes.",
        ),
    );
    r.put(
        ".ktesio/lessons/les-aaaaaa.md",
        &record(
            "les-aaaaaa",
            "lesson",
            "links = [\"implements:pln-aaaaaa\"]\n",
            "Wash them.",
        ),
    );
    // No record: not this ktb's to judge.
    r.put(".ktesio/plans/README.md", "Plans.\n");
    let st = r.json(&["status"]);
    assert_eq!((&st["next"], &st["findings"]), (&next, &json!(0)), "{st}");
    assert!(r.superseded("dec-aaaaaa"));
    let it = r.json(&["recall", "pln-aaaaaa"])["records"][0].clone();
    assert_eq!(it["kind"], "unknown", "{it}");
    assert_eq!(it["path"], ".ktesio/plans/pln-aaaaaa.md");
    let walk = r.json(&["recall", "--from", "int-aaaaaa"]).to_string();
    assert!(
        walk.contains("pln-aaaaaa") && walk.contains("les-aaaaaa"),
        "{walk}"
    );
    let f = r.findings("newer-ktb");
    let msg = f[0]["msg"].as_str().unwrap();
    assert!(
        msg.contains("pln-aaaaaa (kind `plan`)")
            && msg.contains("les-aaaaaa (link `implements:pln-aaaaaa`)"),
        "{msg}"
    );
    assert!(r.findings("broken-link").is_empty());
    assert!(r.findings("invalid").is_empty());
}

/// int-755psf#ac11: a link to a newer kind's record is no broken link, also
/// where this ktb does not find the record; one to a known kind still is.
#[test]
fn a_link_to_a_newer_kind_is_not_broken() {
    let r = Repo::new("link");
    r.stamp("99.0.0");
    r.put(
        ".ktesio/plans/2026/pln-aaaaaa.md",
        &record("pln-aaaaaa", "plan", "", "Limes."),
    );
    let lesson = |links: &str| {
        r.put(
            ".ktesio/lessons/les-aaaaaa.md",
            &record(
                "les-aaaaaa",
                "lesson",
                &format!("links = [{links}]\nsupersedes = [\"pln-bbbbbb\"]\n"),
                "Wash them.",
            ),
        );
    };
    lesson("\"implements:pln-aaaaaa\"");
    let o = r.run(&["check", "--all", "--json"], "");
    assert_eq!(o.status.code(), Some(0), "a warning: {o:?}");
    assert!(r.findings("broken-link").is_empty());
    let f = r.findings("newer-ktb");
    let msg = f[0]["msg"].as_str().unwrap();
    assert!(
        msg.contains("link `implements:pln-aaaaaa`") && msg.contains("pln-bbbbbb"),
        "{msg}"
    );
    lesson("\"implements:pln-aaaaaa\", \"implements:int-zzzzzz\"");
    let f = r.findings("broken-link");
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0]["msg"].as_str().unwrap().contains("int-zzzzzz"));
}

/// int-755psf#ac11: a control runs without the field this ktb does not
/// know, and the reply says so: in `flags`, and in the failure it causes.
#[test]
fn a_control_with_a_newer_field_runs_and_says_so() {
    let r = Repo::new("control");
    r.stamp("99.0.0");
    let says =
        format!("control ctl-aaaaaa holds what this ktb ({OURS}) does not know: field `when`. ");
    for (check, pass) in [("exit 1", false), ("exit 0", true)] {
        r.put(
            ".ktesio/controls/ctl-aaaaaa.md",
            &record(
                "ctl-aaaaaa",
                "control",
                &format!("check = \"{check}\"\nseverity = \"error\"\nwhen = \"ci\"\n"),
                "Only in CI.",
            ),
        );
        let v = r.json(&["verify", "Change a"]);
        assert_eq!(v["pass"], pass, "{v}");
        let flags = v["flags"].as_array().unwrap();
        let n = flags
            .iter()
            .filter(|f| f.as_str().unwrap().starts_with(&says));
        assert_eq!(n.count(), 1, "{v}");
        let failure = v["failure"].as_str().unwrap_or("");
        assert_eq!(failure.contains(&says), !pass, "{v}");
        assert_eq!(failure.contains("`ktb update`"), !pass, "{v}");
    }
}

/// int-755psf#ac13: without a newer stamp an unknown field or kind is an
/// error that says where it may come from, and counts for nothing.
#[test]
fn without_a_newer_stamp_it_is_invalid_with_a_hint() {
    let r = Repo::new("strict");
    r.field();
    r.put(
        ".ktesio/lessons/les-aaaaaa.md",
        &record("les-aaaaaa", "advice", "", "Wash them."),
    );
    for stamp in [None, Some(OURS), Some("0.0.1"), Some("junk")] {
        if let Some(v) = stamp {
            r.stamp(v);
        }
        let hint = format!(
            "; a newer ktb than this one ({OURS}) may have written it: if so, run `ktb update`"
        );
        let f = r.findings("invalid");
        assert_eq!(f.len(), 2, "{stamp:?}: {f:?}");
        for (f, what) in f
            .iter()
            .zip(["unknown field `review_by`", "unknown variant `advice`"])
        {
            let msg = f["msg"].as_str().unwrap();
            assert!(msg.contains(what) && msg.ends_with(&hint), "{msg}");
        }
        assert!(!r.superseded("dec-aaaaaa"), "{stamp:?}");
        assert_eq!(r.json(&["status"])["findings"], 2);
    }
    // Any other error stays as it was.
    r.put(NEW, &record("dec-bbbbbb", "decision", "leash = 1\n", "x"));
    let f = r.findings("invalid");
    assert!(
        !f[0]["msg"].as_str().unwrap().contains("newer ktb"),
        "{f:?}"
    );
}

/// int-755psf#ac11: the stamp alone changed, no record did: the index and a
/// running server follow it.
#[test]
fn a_stamp_that_changes_is_followed() {
    let r = Repo::new("follow");
    r.field();
    r.commit();
    let mut m = Mcp::start(&r);
    let mut seen = |want: bool| {
        // A listing younger than 2 s in whole seconds is read afresh anyway.
        assert_eq!(r.found("lemons").len(), usize::from(want));
        assert_eq!(r.found("oranges").len(), usize::from(!want));
        let v = m.call("recall", json!({"ids": ["dec-aaaaaa"]}));
        assert_eq!(v["records"][0]["superseded"] == true, want, "{v}");
    };
    seen(false);
    r.stamp("99.0.0");
    seen(true);
    seen(true);
    r.stamp(OURS);
    seen(false);
}

/// int-755psf#ac12: nothing restates such a record, or copies it into
/// another. One that takes nothing from it may replace it.
#[test]
fn such_a_record_is_not_written_anew() {
    let r = Repo::new("rewrite");
    r.stamp("99.0.0");
    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[[status]]\nname = \"todo\"\nnext = true\n\n[[status]]\nname = \"done\"\ndone = true\n",
    );
    let field = "owner = \"x\"\n";
    r.put(
        ".ktesio/intents/int-bbbbbb.md",
        &record(
            "int-bbbbbb",
            "intent",
            &format!("tags = [\"status-later\"]\n{field}"),
            "ac1: x",
        ),
    );
    r.put(
        ".ktesio/intents/int-cccccc.md",
        &record("int-cccccc", "intent", "tags = [\"status-later\"]\n", "x"),
    );
    r.put(
        ".ktesio/assumptions/asm-aaaaaa.md",
        &record(
            "asm-aaaaaa",
            "assumption",
            &format!("confidence = 0.5\nleash = 1\n{field}"),
            "Salt.",
        ),
    );
    r.field();
    r.commit();
    let before = r.records();
    for args in [
        &[
            "record",
            "intent",
            "--supersedes",
            "int-bbbbbb",
            "--state",
            "done",
        ][..],
        &["record", "intent", "--map-status", "later=todo", "--write"],
        &[
            "record",
            "decision",
            "--title",
            "T",
            "--supersedes",
            "dec-bbbbbb",
        ],
        &["accept", "asm-aaaaaa"],
    ] {
        let err = r.fails(3, args, "Body.\n");
        assert!(
            err.contains("holds what this ktb (") && err.contains("`ktb update`"),
            "{args:?}: {err}"
        );
        assert_eq!(r.records(), before, "{args:?}");
    }
    // It drops the assumption and takes nothing from the decision.
    r.json(&["reject", "asm-aaaaaa"]);
    let fresh = [
        "record",
        "decision",
        "--title",
        "T",
        "--supersedes",
        "dec-bbbbbb",
        "--fresh",
        "--json",
    ];
    let o = r.run(&fresh, "Grapefruit.\n");
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert!(r.superseded("dec-bbbbbb"));
    for (p, text) in before {
        assert_eq!(std::fs::read_to_string(&p).unwrap(), text, "{p:?}");
    }
}

/// int-755psf#ac12: a status move leaves such an intent as it is, moves the
/// others, and says which it did not move.
#[test]
fn a_status_move_leaves_it_and_says_so() {
    let r = Repo::new("moves");
    r.stamp("99.0.0");
    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n\n[[status]]\nname = \"todo\"\non = { committed = \"doing\" }\n\n[[status]]\nname = \"doing\"\nactive = true\n",
    );
    for (id, field) in [("int-bbbbbb", "owner = \"x\"\n"), ("int-cccccc", "")] {
        r.put(
            &format!(".ktesio/intents/{id}.md"),
            &record(
                id,
                "intent",
                &format!("tags = [\"status-todo\"]\n{field}"),
                "ac1: x",
            ),
        );
    }
    r.commit();
    r.json(&["sync"]);
    let before = r.records();
    r.put("src/a.rs", "pub fn beta() {}\n");
    r.git(&["add", "-A"]);
    let msg = "wip\n\nKtesio-Intent: int-bbbbbb\nKtesio-Intent: int-cccccc";
    r.git(&["commit", "-qm", msg]);
    let s = r.json(&["sync"]);
    let moved = s["moved"].as_array().unwrap();
    assert_eq!(moved.len(), 1, "{s}");
    assert_eq!(moved[0]["from_id"], "int-cccccc", "{s}");
    let w = s["warning"].as_str().unwrap();
    assert!(
        w.contains("int-bbbbbb (todo -> doing)") && w.contains("`ktb update`"),
        "{w}"
    );
    assert_eq!(r.records().len(), before.len() + 1);
    assert!(!r.superseded("int-bbbbbb"));
    // Said again by each sync, until a ktb that knows all of it runs one.
    let again = r.json(&["sync"]);
    assert_eq!(again["warning"], s["warning"], "{again}");
    r.git(&["commit", "-q", "--allow-empty", "-m", "more"]);
    assert_eq!(r.json(&["sync"])["warning"], s["warning"]);
    r.known("int-bbbbbb");
    let s = r.json(&["sync"]);
    assert_eq!(s["moved"][0]["from_id"], "int-bbbbbb", "{s}");
    assert_eq!(s["moved"][0]["to"], "doing", "{s}");
    assert!(s["warning"].is_null(), "{s}");
    assert!(r.json(&["sync"])["warning"].is_null());
}

/// int-755psf#ac12: the commands that cause a move say when it was not
/// made, and the next sync says it too: plan, verify, plan --close and
/// record --state. One whose intent was moved by hand is forgotten.
#[test]
fn each_command_names_a_move_it_did_not_make() {
    let r = Repo::new("commands");
    r.stamp("99.0.0");
    let on = |event: &str| {
        r.put(
            "ktesio.toml",
            &format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [\"true\"]\n\n[[status]]\nname = \"todo\"\nnext = true\non = {{ {event} = \"done\" }}\n\n[[status]]\nname = \"done\"\ndone = true\n"),
        );
    };
    let field = "owner = \"x\"\n";
    let tag = "tags = [\"status-todo\"]\n";
    let write = |id: &str, extra: &str| {
        r.put(
            &format!(".ktesio/intents/{id}.md"),
            &record(id, "intent", &format!("{tag}{extra}"), "Text."),
        );
    };
    write("int-bbbbbb", field);
    write("int-cccccc", "");
    let dep = format!("links = [\"depends_on:int-cccccc\"]\n{field}");
    write("int-dddddd", &dep);
    on("planned");
    r.commit();
    r.json(&["sync"]);
    let names = |v: &Value, id: &str| {
        let all = format!("{} {} {}", v["warn"], v["flags"], v["warning"]);
        all.contains(&format!("{id} (todo -> done)")) && all.contains("`ktb update`")
    };
    let plan = |text: &str| {
        let tasks =
            json!({"intent": "int-bbbbbb", "tasks": [{"goal": text, "files": ["src/a.rs"]}]});
        let o = r.run(&["plan", "--json"], &tasks.to_string());
        serde_json::from_slice::<Value>(&o.stdout).unwrap_or_else(|e| panic!("{e}: {o:?}"))
    };
    // Each starts with no move kept: the mark names HEAD alone.
    let forget = || {
        let head = r.git_out(&["rev-parse", "HEAD"]);
        r.put(".ktesio/cache/moved", &head);
        assert!(r.json(&["sync"])["warning"].is_null());
    };

    let v = plan("one");
    assert!(names(&v, "int-bbbbbb"), "plan: {v}");
    assert!(names(&r.json(&["sync"]), "int-bbbbbb"));

    on("slice-closed");
    r.commit();
    forget();
    r.put("src/a.rs", "pub fn beta() {}\n");
    let task = v["tasks"][0]["id"].as_str().unwrap();
    let v = r.json(&["verify", task, "--commit"]);
    assert!(
        v["sha"].is_string() && names(&v, "int-bbbbbb"),
        "verify: {v}"
    );
    assert!(names(&r.json(&["sync"]), "int-bbbbbb"));

    forget();
    let slice = plan("two")["slice"].as_str().unwrap().to_string();
    let v = r.json(&["plan", "--close", &slice]);
    assert!(v["status"] == "closed" && names(&v, "int-bbbbbb"), "{v}");
    assert!(names(&r.json(&["sync"]), "int-bbbbbb"));

    on("deps-done");
    r.commit();
    forget();
    let v = r.json(&[
        "record",
        "intent",
        "--supersedes",
        "int-cccccc",
        "--state",
        "done",
    ]);
    assert!(names(&v, "int-dddddd"), "record --state: {v}");
    let s = r.json(&["sync"]);
    assert!(names(&s, "int-dddddd"), "{s}");
    let path = ".ktesio/intents/int-dddddd.md";
    let text = std::fs::read_to_string(r.root().join(path)).unwrap();
    r.put(path, &text.replace("status-todo", "status-done"));
    assert!(r.json(&["sync"])["warning"].is_null());
}

/// int-755psf#ac12: a re-import of a document that changed restates its
/// record: refused before anything is written, also with `--force`.
#[test]
fn a_re_import_does_not_write_it_anew() {
    let r = Repo::new("import");
    let doc = |what: &str| {
        format!("# Feature Specification: CSV export\n\n## Summary\n\nExport {what}.\n")
    };
    r.put("specs/001-csv/spec.md", &doc("rows"));
    r.commit();
    r.json(&["import", "--from", "speckit"]);
    let (path, text) = r
        .records()
        .into_iter()
        .find(|(_, t)| t.contains("CSV export"))
        .unwrap();
    std::fs::write(path, text.replacen("+++\n", "+++\nowner = \"x\"\n", 1)).unwrap();
    r.stamp("99.0.0");
    r.put("specs/001-csv/spec.md", &doc("columns"));
    r.commit();
    let before = r.records();
    let err = r.fails(3, &["import", "--from", "speckit", "--force"], "");
    assert!(err.contains("does not know: field `owner`"), "{err}");
    assert_eq!(r.records(), before);
}

/// A `ktb mcp` session kept open across calls, killed when the test ends.
struct Mcp {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<std::process::ChildStdout>,
    id: u64,
}

impl Mcp {
    fn start(r: &Repo) -> Mcp {
        let mut child = r.cmd(&["mcp"]).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let mut m = Mcp {
            child,
            stdin,
            out,
            id: 0,
        };
        m.send("initialize", json!({}));
        m
    }
    fn send(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let msg = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
        writeln!(self.stdin, "{msg}").unwrap();
        let mut line = String::new();
        loop {
            line.clear();
            assert!(self.out.read_line(&mut line).unwrap() > 0, "ktb mcp exited");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == self.id {
                return v;
            }
        }
    }
    fn call(&mut self, tool: &str, args: Value) -> Value {
        let v = self.send("tools/call", json!({"name": tool, "arguments": args}));
        let text = v["result"]["content"][0]["text"].as_str().unwrap_or("");
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{tool}: {e}: {v}"))
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
