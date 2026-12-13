//! Superseding a decision lists what was built on it (dec-cz1jfa): the
//! commits on HEAD since it was written that touch its paths, and this
//! checkout's unfinished tasks whose files fall under them. Since
//! int-66hah2 a commit is listed only when it also cites the decision, so
//! `decide` links each decision to `int-aaaaaa` and `commit` names it.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
    /// The git repo's folder under `dir`, and the folder with `ktesio.toml`
    /// under it (empty when they are the same).
    top: String,
    sub: String,
}

impl Repo {
    /// A git repo with one commit (`src/a.txt`), Ktesio Build initialised
    /// and one ready intent `int-aaaaaa`. The files the decision covers
    /// are made later, so only commits after it can build on it.
    fn new(name: &str) -> Repo {
        Repo::at(name, "")
    }
    /// Like `new`, with `ktesio.toml` in `sub` below the git root.
    fn at(name: &str, sub: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-impact-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo").join(sub)).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo {
            dir,
            top: "repo".into(),
            sub: sub.into(),
        };
        let o = Command::new("git")
            .args(["init", "-q"])
            .current_dir(r.dir.join("repo"))
            .output()
            .unwrap();
        assert!(o.status.success());
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        r.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\n",
        );
        r.put("src/a.txt", "one\n");
        r.put(
            ".ktesio/intents/int-aaaaaa.md",
            "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Work A\"\ncreated = \"2026-12-01\"\n+++\n\nWhy.\nac1: b works\n",
        );
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join(&self.top).join(&self.sub)
    }
    /// Work in a depth-1 clone of the repo from here on.
    fn shallow_clone(&mut self) {
        let from = format!("file://{}", self.dir.join("repo").display());
        let to = self.dir.join("clone");
        let o = Command::new("git")
            .args(["clone", "-q", "--depth", "1", &from])
            .arg(&to)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        self.top = "clone".into();
        self.git(&["config", "user.email", "t@example.com"]);
        self.git(&["config", "user.name", "T"]);
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self.cmd(args).spawn().unwrap();
        // A command may not read stdin.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    /// `ok` with `PATH` set to `path` alone.
    fn ok_path(&self, args: &[&str], stdin: &str, path: &str) -> Value {
        let mut child = self.cmd(args).env("PATH", path).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    /// `ktb` at a terminal (a pty from `script`): what the person sees.
    fn tty(&self, args: &[&str]) -> String {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null", bin]).args(args);
        } else {
            let line: Vec<String> = std::iter::once(bin.to_string())
                .chain(args.iter().map(|a| a.to_string()))
                .map(|a| format!("'{}'", a.replace('\'', r"'\''")))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        let o = c
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
            .wait_with_output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).replace('\r', "")
    }
    /// Record a decision about `paths`, implementing `int-aaaaaa`; its id.
    fn decide(&self, title: &str, paths: &[&str]) -> String {
        // int-66hah2#ac1: commits that name the decision's intent cite it.
        let mut args = vec![
            "record",
            "decision",
            "--title",
            title,
            "--link",
            "implements:int-aaaaaa",
        ];
        for p in paths {
            args.extend(["--path", p]);
        }
        args.push("--json");
        s(&self.ok(&args, "Because.\n")["id"]).to_string()
    }
    /// Commit `rel` with `msg`, whose body names `int-aaaaaa`.
    fn commit(&self, rel: &str, text: &str, msg: &str) -> String {
        self.put(rel, text);
        self.git(&["add", rel]);
        self.git(&["commit", "-qm", &citing(msg)]);
        self.git(&["rev-parse", "HEAD"])
    }
    /// Commit `rel` with `msg` as of `date`, as a clock that ran behind would.
    fn commit_at(&self, rel: &str, text: &str, msg: &str, date: &str) {
        self.put(rel, text);
        self.git(&["add", rel]);
        let o = Command::new("git")
            .args(["commit", "-qm", &citing(msg)])
            .env("GIT_COMMITTER_DATE", date)
            .env("GIT_AUTHOR_DATE", date)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    /// Commit what a decision file added, so it has a commit of its own.
    fn commit_records(&self, msg: &str) {
        self.git(&["add", ".ktesio"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// Plan one task on `files`, left unfinished; its id.
    fn plan_task(&self, files: &[&str]) -> String {
        self.plan_tasks(&[files])[0].clone()
    }
    /// Plan a task on each of `files`, all left unfinished; their ids.
    fn plan_tasks(&self, files: &[&[&str]]) -> Vec<String> {
        let tasks: Vec<Value> = files
            .iter()
            .map(|f| json!({"goal": format!("Change {}", f[0]), "files": f, "check": "true", "acs": ["ac1"]}))
            .collect();
        let p = self.ok(
            &["plan", "--json"],
            &json!({"intent": "int-aaaaaa", "tasks": tasks}).to_string(),
        );
        (0..files.len())
            .map(|i| s(&p["tasks"][i]["id"]).to_string())
            .collect()
    }
    /// Supersede `old`, as a person does.
    fn supersede(&self, old: &str) -> Value {
        self.ok(
            &[
                "record",
                "decision",
                "--supersedes",
                old,
                "--title",
                "Another way",
                "--json",
            ],
            "Instead.\n",
        )
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// `msg` with a paragraph naming `int-aaaaaa` after its subject, so the
/// last paragraph (where a task trailer is read) stays as it was.
fn citing(msg: &str) -> String {
    match msg.split_once("\n\n") {
        Some((subject, rest)) => format!("{subject}\n\nBuilds int-aaaaaa.\n\n{rest}"),
        None => format!("{msg}\n\nBuilds int-aaaaaa."),
    }
}

fn names(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(s).collect()
}

#[test]
fn the_reply_lists_the_commits_and_unfinished_tasks_built_on_the_decision() {
    // int-nsn91y#ac1, int-66hah2#ac1: the commits that touch its paths and
    // cite it, with their task.
    // int-nsn91y#ac2: the unfinished tasks whose files fall under them.
    let r = Repo::new("json");
    let old = r.decide("Money is integer cents", &["src/money.rs"]);
    let money = r.commit(
        "src/money.rs",
        "cents\n",
        "Count in cents\n\nWhy.\n\nKtesio-Task: tsk-abc123\nKtesio-Intent: int-aaaaaa\n",
    );
    r.commit("src/other.rs", "x\n", "Elsewhere");
    let plain = r.commit("src/money.rs", "cents v2\n", "Round to cents");
    let task = r.plan_tasks(&[&["src/money.rs"], &["src/other.rs"]])[0].clone();

    let out = r.supersede(&old);
    let b = &out["built_on"];
    assert_eq!(b.as_array().unwrap().len(), 1, "{out}");
    assert_eq!(b[0]["id"], old.as_str(), "{out}");
    let commits = b[0]["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 2, "newest first, not src/other.rs: {out}");
    assert_eq!(commits[0]["sha"], plain.as_str(), "{out}");
    assert_eq!(commits[0]["subject"], "Round to cents", "{out}");
    assert_eq!(commits[0]["task"], "", "{out}");
    assert_eq!(commits[1]["sha"], money.as_str(), "{out}");
    assert_eq!(commits[1]["subject"], "Count in cents", "{out}");
    assert_eq!(commits[1]["task"], "tsk-abc123", "{out}");
    assert!(b[0].get("more").is_none(), "{out}");
    assert_eq!(names(&b[0]["tasks"]), [task.as_str()], "{out}");
}

#[test]
fn a_folder_or_glob_path_covers_what_is_below_it() {
    // int-nsn91y#ac1, int-nsn91y#ac2: the same path rule as `plan`'s.
    let r = Repo::new("globs");
    let folder = r.decide("Money lives in src/pay", &["src/pay"]);
    let glob = r.decide("Handlers are ts", &["web/**/*.ts"]);
    let a = r.commit("src/pay/deep/m.rs", "x\n", "Pay");
    let b = r.commit("web/a/b/h.ts", "x\n", "Handler");
    r.commit("web/a/b/h.css", "x\n", "Style");
    let t = r.plan_task(&["./web/a/h.ts"]);

    let f = r.supersede(&folder);
    assert_eq!(f["built_on"][0]["commits"][0]["sha"], a.as_str(), "{f}");
    assert_eq!(f["built_on"][0]["commits"].as_array().unwrap().len(), 1);
    assert_eq!(f["built_on"][0]["tasks"], json!([]), "{f}");

    let g = r.supersede(&glob);
    let commits = g["built_on"][0]["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 1, "{g}");
    assert_eq!(commits[0]["sha"], b.as_str(), "{g}");
    assert_eq!(names(&g["built_on"][0]["tasks"]), [t.as_str()], "{g}");
}

#[test]
fn a_broad_path_is_capped_and_says_how_many_more() {
    // int-nsn91y#ac1, int-66hah2#ac1: the list stays short; `more` counts
    // the rest.
    let r = Repo::new("cap");
    let old = r.decide("The counter is one file", &["src/n.txt"]);
    for i in 0..53 {
        r.commit("src/n.txt", &format!("{i}\n"), &format!("Change {i}"));
    }
    let out = r.supersede(&old);
    let b = &out["built_on"][0];
    assert_eq!(b["commits"].as_array().unwrap().len(), 50, "{out}");
    assert_eq!(b["commits"][0]["subject"], "Change 52", "{out}");
    assert_eq!(b["more"], 3, "{out}");
}

#[test]
fn a_terminal_prints_a_line_per_commit_and_changes_nothing() {
    // int-nsn91y#ac3: the lines under `Built on DEC:`; the tree, the
    // index and HEAD stay as they were.
    let r = Repo::new("tty");
    let old = r.decide("Money is integer cents", &["src/money.rs"]);
    let sha = r.commit("src/money.rs", "cents\n", "Count in cents");
    let task = r.plan_task(&["src/money.rs"]);
    let (head, index, tree) = (
        r.git(&["rev-parse", "HEAD"]),
        r.git(&["diff", "--cached", "--name-only"]),
        r.git(&["status", "--porcelain", "-uall"]),
    );

    let text = r.tty(&[
        "record",
        "decision",
        "--supersedes",
        &old,
        "--title",
        "Another way",
    ]);
    assert!(text.contains(&format!("Built on {old}:")), "{text}");
    assert!(
        text.contains(&format!("{}  Count in cents", &sha[..12])),
        "{text}"
    );
    assert!(text.contains(&task), "tasks listed: {text}");

    assert_eq!(r.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]), index);
    // Only the new record is added to the tree.
    let now = r.git(&["status", "--porcelain", "-uall"]);
    let added: Vec<&str> = now.lines().filter(|l| !tree.contains(l)).collect();
    assert!(
        added.len() == 1 && added[0].contains(".ktesio/decisions/dec-"),
        "{now}"
    );
}

#[test]
fn nothing_to_list_is_no_error_and_other_kinds_get_no_built_on() {
    // int-nsn91y#ac4: no paths gives empty lists; an intent gives none.
    let r = Repo::new("none");
    let bare = r.decide("No paths at all", &[]);
    r.commit("src/money.rs", "x\n", "Something");
    r.plan_task(&["src/money.rs"]);
    let out = r.supersede(&bare);
    assert_eq!(
        out["built_on"],
        json!([{"id": bare, "commits": [], "tasks": []}]),
        "{out}"
    );
    // No line for it at a terminal either.
    let again = r.decide("Also no paths", &[]);
    let text = r.tty(&[
        "record",
        "decision",
        "--supersedes",
        &again,
        "--title",
        "Third",
    ]);
    assert!(!text.contains("Built on"), "{text}");

    let intent = r.ok(
        &[
            "record",
            "intent",
            "--supersedes",
            "int-aaaaaa",
            "--title",
            "Work A, again",
            "--json",
        ],
        "Other words.\nac1: x\n",
    );
    assert!(intent.get("built_on").is_none(), "{intent}");
    // A first decision supersedes nothing.
    let first = r.ok(
        &["record", "decision", "--title", "Fresh", "--json"],
        "Body.\n",
    );
    assert!(first.get("built_on").is_none(), "{first}");
}

#[test]
fn the_mcp_record_reply_carries_built_on() {
    // int-nsn91y#ac1, int-nsn91y#ac2 over MCP: the same reply as the CLI's.
    let r = Repo::new("mcp");
    let old = r.decide("Money is integer cents", &["src/money.rs"]);
    let sha = r.commit("src/money.rs", "cents\n", "Count in cents");
    let task = r.plan_task(&["src/money.rs"]);

    let mut child = r.cmd(&["mcp"]).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut call = |id: u64, method: &str, params: Value| -> Value {
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        loop {
            line.clear();
            assert!(out.read_line(&mut line).unwrap() > 0, "ktb mcp exited");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == id {
                return v;
            }
        }
    };
    call(1, "initialize", json!({}));
    let v = call(
        2,
        "tools/call",
        json!({"name": "record", "arguments": {
            "kind": "decision", "title": "Another way", "body": "Instead.",
            "supersedes": [old],
        }}),
    );
    let _ = child.kill();
    let _ = child.wait();
    let text = v["result"]["content"][0]["text"].as_str().unwrap_or("");
    assert_ne!(v["result"]["isError"], true, "{text}");
    let reply: Value = serde_json::from_str(text).unwrap();
    let b = &reply["built_on"][0];
    assert_eq!(b["id"], old.as_str(), "{reply}");
    assert_eq!(b["commits"][0]["sha"], sha.as_str(), "{reply}");
    assert_eq!(names(&b["tasks"]), [task.as_str()], "{reply}");
}

#[test]
fn a_repo_below_the_git_root_reads_its_paths_from_its_own_folder() {
    // Record paths are relative to the folder with ktesio.toml, which can
    // be below the git root (review of dec-cz1jfa).
    let r = Repo::at("mono", "mono/sub");
    let old = r.decide("Money is integer cents", &["src/m.rs"]);
    let sha = r.commit("src/m.rs", "cents\n", "Count in cents");
    let glob = r.decide("Everything in src is rs", &["src/*.rs"]);
    let t = r.plan_task(&["src/m.rs"]);
    assert_eq!(
        r.git(&["rev-parse", "--show-prefix"]),
        "mono/sub/",
        "the test sits below the git root"
    );

    let out = r.supersede(&old);
    let b = &out["built_on"][0];
    assert_eq!(b["commits"][0]["sha"], sha.as_str(), "{out}");
    assert_eq!(names(&b["tasks"]), [t.as_str()], "{out}");
    let g = r.supersede(&glob);
    assert_eq!(g["built_on"][0]["commits"][0]["sha"], sha.as_str(), "{g}");
}

#[test]
fn the_range_starts_after_the_commit_that_added_the_decision() {
    // A commit before the decision on the same day is not built on it.
    let r = Repo::new("added");
    r.commit("src/money.rs", "before\n", "Before the decision");
    let old = r.decide("Money is integer cents", &["src/money.rs"]);
    r.commit_records("Decide");
    let after = r.commit("src/money.rs", "after\n", "After the decision");
    let out = r.supersede(&old);
    let commits = out["built_on"][0]["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 1, "{out}");
    assert_eq!(commits[0]["sha"], after.as_str(), "{out}");
    assert!(out["built_on"][0].get("note").is_none(), "{out}");
}

#[test]
fn a_skewed_committer_date_does_not_hide_later_history() {
    // A decision not committed yet is read by committer date, commit by
    // commit: a run of commits dated before it does not stop the walk.
    let r = Repo::new("skew");
    let old = r.decide("The counter is one file", &["src/n.txt"]);
    let first = r.commit("src/n.txt", "first\n", "First, today");
    for i in 0..6 {
        r.commit_at(
            "src/n.txt",
            &format!("old {i}\n"),
            &format!("Old clock {i}"),
            "2020-01-01T00:00:00Z",
        );
    }
    let last = r.commit("src/n.txt", "last\n", "Last, today");
    let out = r.supersede(&old);
    let shas: Vec<&str> = out["built_on"][0]["commits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| s(&c["sha"]))
        .collect();
    assert_eq!(shas, [last.as_str(), first.as_str()], "{out}");
    assert!(out["built_on"][0].get("more").is_none(), "{out}");
}

#[test]
fn a_reply_stays_small_and_a_commit_message_cannot_dress_it_up() {
    // Subjects are clipped and cleaned, the task trailer must be a task id,
    // commits are capped over all the decisions, and so are the tasks.
    let r = Repo::new("size");
    let a = r.decide("A is one file", &["src/pa.txt"]);
    let b = r.decide("B is one file", &["./src/pb.txt/", "src/pb.txt"]);
    let long = format!("{}\u{202e}{}", "x".repeat(150), "y\u{200f}");
    r.commit(
        "src/pa.txt",
        "0\n",
        &format!("{long}\n\nKtesio-Task: tsk-abc123\u{202e}\n"),
    );
    for i in 1..30 {
        r.commit("src/pa.txt", &format!("{i}\n"), &format!("A {i}"));
    }
    for i in 0..30 {
        r.commit("src/pb.txt", &format!("{i}\n"), &format!("B {i}"));
    }
    let files: Vec<String> = (0..52).map(|i| format!("src/t{i}.txt")).collect();
    let groups: Vec<[&str; 1]> = files.iter().map(|f| [f.as_str()]).collect();
    let refs: Vec<&[&str]> = groups.iter().map(|g| &g[..]).collect();
    for f in &files {
        r.put(f, "x\n");
    }
    r.plan_tasks(&refs);
    let c = r.decide("T is a folder of tasks", &["src"]);

    // `a` twice counts once.
    let out = r.ok(
        &[
            "record",
            "decision",
            "--supersedes",
            &a,
            "--supersedes",
            &b,
            "--supersedes",
            &a,
            "--supersedes",
            &c,
            "--title",
            "Another way",
            "--json",
        ],
        "Instead.\n",
    );
    let list = out["built_on"].as_array().unwrap();
    assert_eq!(list.len(), 3, "{out}");
    let (la, lb, lc) = (&list[0], &list[1], &list[2]);
    assert_eq!(la["commits"].as_array().unwrap().len(), 30, "{out}");
    assert!(la.get("more").is_none(), "{out}");
    assert_eq!(lb["commits"].as_array().unwrap().len(), 20, "{out}");
    assert_eq!(lb["more"], 10, "{out}");
    assert_eq!(lc["commits"], json!([]), "{out}");
    // int-66hah2#ac2: the first commit (src/a.txt) cites nothing.
    assert_eq!(lc["more"], 60, "{out}");
    assert_eq!(lc["path_only"], 1, "{out}");
    assert_eq!(lc["tasks"].as_array().unwrap().len(), 50, "{out}");
    assert_eq!(lc["tasks_more"], 2, "{out}");
    let oldest = la["commits"].as_array().unwrap().last().unwrap();
    let subject = s(&oldest["subject"]);
    assert_eq!(subject.chars().count(), 100, "{subject}");
    assert!(
        subject.starts_with("xxx") && subject.ends_with('…'),
        "{subject}"
    );
    assert_eq!(oldest["task"], "", "a trailer with a stray mark: {out}");
    assert!(
        !subject.contains('\u{202e}') && !subject.contains('\u{200f}'),
        "{subject}"
    );
}

#[test]
fn a_failing_git_is_said_in_a_note() {
    // Without git the lists are empty and the entry says why; a missing
    // run state says nothing.
    let r = Repo::new("note");
    let old = r.decide("Money is integer cents", &["src/money.rs"]);
    r.commit("src/money.rs", "cents\n", "Count in cents");
    let bin = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
    let out = r.ok_path(
        &[
            "record",
            "decision",
            "--supersedes",
            &old,
            "--title",
            "Another way",
            "--json",
        ],
        "Instead.\n",
        &bin.display().to_string(),
    );
    let b = &out["built_on"][0];
    assert_eq!(b["commits"], json!([]), "{out}");
    assert!(s(&b["note"]).contains("git"), "{out}");
    // No `.ktesio/cache`, no note about it.
    let r2 = Repo::new("note-none");
    let d = r2.decide("Plain", &["src/money.rs"]);
    let _ = std::fs::remove_dir_all(r2.root().join(".ktesio/cache"));
    let out = r2.supersede(&d);
    assert!(out["built_on"][0].get("note").is_none(), "{out}");
    // A cache that is not a database is said.
    r2.put(".ktesio/cache/index.db", "not a database at all\n");
    let d2 = r2.decide("Plain two", &["src/money.rs"]);
    let out = r2.supersede(&d2);
    assert!(
        s(&out["built_on"][0]["note"]).contains("run state"),
        "{out}"
    );
}

#[test]
fn a_shallow_clone_does_not_list_its_grafted_root() {
    // The root of a shallow clone touches every path.
    let mut r = Repo::new("shallow");
    r.commit("src/money.rs", "cents\n", "Count in cents");
    r.commit("src/other.rs", "x\n", "Elsewhere");
    r.shallow_clone();
    let old = r.decide("Money is integer cents", &["src/money.rs"]);
    let out = r.supersede(&old);
    assert_eq!(out["built_on"][0]["commits"], json!([]), "{out}");
    assert!(out["built_on"][0].get("more").is_none(), "{out}");
    let sha = r.commit("src/money.rs", "cents v2\n", "Round to cents");
    let again = r.supersede(&r.decide("Money again", &["src/money.rs"]));
    assert_eq!(again["built_on"][0]["commits"][0]["sha"], sha.as_str());
    assert_eq!(again["built_on"][0]["commits"].as_array().unwrap().len(), 1);
}
