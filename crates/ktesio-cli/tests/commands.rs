//! Every command's two faces: the JSON a pipe gets and the screen a person
//! at a terminal gets, plus the usage errors (exit 2) a typo hits. The
//! terminal runs go through `script`, which gives `ktb` a pseudo-terminal.
#![cfg(unix)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::Value;

struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    /// A repo folder (with a real git repo when `git` is true), a HOME, and
    /// a bin folder holding only `ktb` and `git`, which is the whole PATH.
    fn new(name: &str, git: bool) -> Sandbox {
        let dir = std::env::temp_dir().join(format!("ktesio-cmds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "bin", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let bin = dir.join("bin");
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_ktb"), bin.join("ktb")).unwrap();
        let real_git = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("git"))
            .find(|p| p.is_file())
            .expect("git on PATH");
        std::os::unix::fs::symlink(real_git, bin.join("git")).unwrap();
        // verify runs its commands with `sh -c`.
        std::os::unix::fs::symlink("/bin/sh", bin.join("sh")).unwrap();
        let s = Sandbox { dir };
        if git {
            s.git(&["init", "-q"]);
            s.git(&["config", "user.email", "t@example.com"]);
            s.git(&["config", "user.name", "T"]);
            s.git(&["config", "commit.gpgsign", "false"]);
            s.git(&["config", "tag.gpgsign", "false"]);
        } else {
            std::fs::create_dir_all(s.repo().join(".git")).unwrap();
        }
        s
    }
    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }
    fn env(&self, c: &mut Command) {
        // int-1kneyg#ac1: the profile path survives env_clear.
        c.current_dir(self.repo())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.home())
            .env("PATH", self.dir.join("bin"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1");
    }
    fn git(&self, args: &[&str]) -> String {
        self.git_at(args, "2026-01-01T00:00:00Z")
    }
    fn git_at(&self, args: &[&str], date: &str) -> String {
        let mut c = Command::new(self.dir.join("bin/git"));
        self.env(&mut c);
        let o = c
            .args(args)
            .env("GIT_COMMITTER_DATE", date)
            .env("GIT_AUTHOR_DATE", date)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    /// `ktb` with stdout piped: JSON.
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        self.env(&mut c);
        c.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn json(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&o.stdout)))
    }
    /// The exit code and stderr of a run that must fail.
    fn fail(&self, args: &[&str], stdin: &str) -> (i32, String) {
        let o = self.run(args, stdin);
        assert!(o.stdout.is_empty() || !o.status.success(), "{args:?}");
        (
            o.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    }
    /// `ktb` at a terminal: the exit code and what the person sees (stdout
    /// and stderr together, `\r` dropped).
    fn tty(&self, args: &[&str], input: &str) -> (i32, String) {
        self.tty_answer(args, "", input)
    }
    /// Like [`Sandbox::tty`], typing `input` once `prompt` is on the screen.
    fn tty_answer(&self, args: &[&str], prompt: &str, input: &str) -> (i32, String) {
        let ktb = self.dir.join("bin/ktb");
        let mut c = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            c.args(["-q", "/dev/null"]).arg(&ktb).args(args);
        } else {
            let line: Vec<String> = std::iter::once(ktb.display().to_string())
                .chain(args.iter().map(|a| a.to_string()))
                .map(|a| format!("'{}'", a.replace('\'', r"'\''")))
                .collect();
            c.args(["-qec", &line.join(" "), "/dev/null"]);
        }
        self.env(&mut c);
        c.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = {
            let seen = seen.clone();
            std::thread::spawn(move || {
                use std::io::Read;
                let mut buf = [0u8; 4096];
                while let Ok(n) = stdout.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    seen.lock().unwrap().extend_from_slice(&buf[..n]);
                }
            })
        };
        // Typed too early, a pty can drop the answer: wait for the question.
        let start = std::time::Instant::now();
        while !prompt.is_empty()
            && !String::from_utf8_lossy(&seen.lock().unwrap()).contains(prompt)
            && start.elapsed() < std::time::Duration::from_secs(20)
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // A run that never asked has ended and closed its input.
        let _ = stdin.write_all(input.as_bytes());
        // An end of input right behind an answer can cost the answer, so a
        // run that answers a question keeps the terminal open until it ends.
        let held = (!prompt.is_empty()).then_some(stdin);
        let status = child.wait().unwrap();
        drop(held);
        reader.join().unwrap();
        let text = String::from_utf8_lossy(&seen.lock().unwrap())
            .replace('\r', "")
            .replace("^D\u{8}\u{8}", "");
        (status.code().unwrap_or(-1), text)
    }
    fn write(&self, rel: &str, text: &str) {
        let p = self.repo().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    /// `ktb init` for one host, then the model off so nothing is fetched.
    fn init(&self, host: &str) {
        self.json(&["init", "--host", host], "");
        let cfg = self.repo().join("ktesio.toml");
        let mut t = std::fs::read_to_string(&cfg).unwrap();
        t.push_str("\n[index]\nmodel = \"off\"\n");
        std::fs::write(&cfg, t).unwrap();
    }
    fn id(&self, args: &[&str], body: &str) -> String {
        self.json(args, body)["id"].as_str().unwrap().to_string()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn help_version_and_command_help() {
    let s = Sandbox::new("help", false);
    for args in [&[][..], &["help"], &["--help"], &["-h"]] {
        let o = s.run(args, "");
        assert!(o.status.success(), "{args:?}");
        let h = String::from_utf8_lossy(&o.stdout);
        assert!(h.starts_with("ktb: memory, context"), "{args:?}: {h}");
        assert!(h.contains("Commands\n") && h.contains("  ktb mcp"), "{h}");
    }
    for v in ["--version", "-V", "version"] {
        let o = s.run(&[v], "");
        assert!(o.status.success());
        assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            format!("ktb {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
    // `-h` after a command is that command's help; record and recall keep
    // the kinds line in their footer.
    let o = s.run(&["status", "-h"], "");
    let h = String::from_utf8_lossy(&o.stdout);
    assert!(h.starts_with("  ktb status [--left [--skip N]]"), "{h}");
    assert!(
        h.contains("Output is JSON when piped") && !h.contains("Kinds:"),
        "{h}"
    );
    let o = s.run(&["record", "--help"], "");
    let h = String::from_utf8_lossy(&o.stdout);
    assert!(h.starts_with("  ktb record KIND"), "{h}");
    assert!(h.contains("Kinds: intent decision"), "{h}");
    assert!(!h.contains("ktb recall"), "{h}");
}

#[test]
fn usage_errors_exit_2_and_name_the_problem() {
    let s = Sandbox::new("usage", false);
    s.init("codex");
    let cases: &[(&[&str], &str)] = &[
        (
            &["frobnicate"],
            "unknown command \"frobnicate\"; see `ktb help`",
        ),
        (&["status", "--bogus"], "unknown option --bogus"),
        (&["sync", "extra"], "unexpected argument \"extra\""),
        (&["recall", "--limit", "many"], "--limit takes a number"),
        (&["recall", "--depth", "deep"], "--depth takes a number"),
        (
            &["recall", "--kind", "memo"],
            "kind must be one of intent, decision",
        ),
        (&["record", "decision"], "--title is required"),
        (&["record", "decision", "--title"], "--title needs a value"),
        (
            &["record", "decision", "--title", "a", "--title=b"],
            "--title given twice",
        ),
        (&["record", "--title", "T"], "usage: ktb record <kind>"),
        (&["record", "memo", "--title", "T"], "kind must be one of"),
        (
            &[
                "record",
                "assumption",
                "--title",
                "T",
                "--confidence",
                "high",
            ],
            "--confidence takes 0..1",
        ),
        (
            &["record", "assumption", "--title", "T", "--leash", "long"],
            "--leash takes a number",
        ),
        (&["verify"], "usage: ktb verify <task-id or text>"),
        (
            &["verify", "x", "--tokens", "lots"],
            "--tokens takes a number",
        ),
        (
            &["digest", "extra"],
            "usage: ktb digest [--since D] [--peek]",
        ),
        (&["accept"], "usage: ktb accept <asm-id> [--note T]"),
        (&["reject", "a", "b"], "usage: ktb reject <asm-id>"),
        (
            &["run", "--max-usd", "-1"],
            "--max-usd: \"-1\" is not a positive amount",
        ),
        (&["run", "--max-usd", "inf"], "is not a positive amount"),
        (
            &["run", "--max-tokens", "0"],
            "--max-tokens: \"0\" is not a positive whole number",
        ),
        (
            &["run", "--answer", "keep", "--dry-run"],
            "ktb run --answer WORD [RUN] takes no other options",
        ),
        (
            &["run", "--intent", "int-aaaaaa", "slc-aaaaaa"],
            "takes a slice, a task or --intent, not both",
        ),
        (
            &["run", "--max-tokens", "10"],
            "--max-usd, --max-tokens and --reset-spend go with --intent",
        ),
        (&["run", "--reset-spend"], "go with --intent"),
        (&["init", "--host", "vim"], "unknown host \"vim\""),
        (
            &["import"],
            "no BMAD or SpecKit files found; pass --from bmad|speckit",
        ),
    ];
    for (args, needle) in cases {
        let (code, err) = s.fail(args, "");
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(err.starts_with(&format!("ktb {}: ", args[0])), "{err}");
        assert!(err.contains(needle), "{args:?}: {err}");
    }
    let (code, err) = s.fail(&["plan"], "{not json");
    assert_eq!(code, 2);
    assert!(
        err.contains("plan JSON: ") && err.contains("0-based index"),
        "{err}"
    );
    // After `--` everything is an id, even what looks like an option.
    let v = s.json(&["recall", "--", "--kind"], "");
    assert_eq!(v["records"], serde_json::json!([]), "{v}");
}

#[test]
fn init_keeps_configured_hosts_and_names_detected_ones() {
    let s = Sandbox::new("init-auto", false);
    // Nothing configured and no host in sight: an environment problem.
    let (code, err) = s.fail(&["init"], "");
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("no supported host found"), "{err}");
    assert!(!s.repo().join("ktesio.toml").exists());

    // A host named twice is set up once.
    let v = s.json(&["init", "--host", "codex,codex"], "");
    let hosts: Vec<&str> = v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["host"].as_str().unwrap())
        .collect();
    assert_eq!(hosts, ["codex"], "{v}");

    // auto in a set-up repo: the configured host only; one the repo shows
    // signs of is named, not added (int-6hpybg#ac1, #ac2).
    s.write("CLAUDE.md", "# Repo\n");
    std::fs::create_dir_all(s.repo().join("_bmad/core")).unwrap();
    let v = s.json(&["init", "--json"], "");
    let names = |key: &str| -> Vec<(String, String)> {
        v[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|h| {
                        let s = |k: &str| h[k].as_str().unwrap().to_string();
                        (s("host"), s("signals"))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let hosts = names("hosts");
    assert_eq!(hosts.len(), 1, "{v}");
    assert_eq!(hosts[0].0, "codex", "{v}");
    let left = names("not_added");
    assert_eq!(left.len(), 1, "{v}");
    assert_eq!(left[0].0, "claude", "{v}");
    assert!(!left[0].1.is_empty(), "claude was detected: {v}");
    assert!(v["hints"].to_string().contains("BMAD layout found"), "{v}");
    assert!(
        !s.repo().join(".mcp.json").exists(),
        "claude got no MCP entry"
    );

    // The person's screen says the same.
    let (code, out) = s.tty(&["init", "--dry-run"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("ktb init --dry-run  "), "{out}");
    assert!(
        out.contains(
            "hint: found claude (repo files), not set up here: add with `ktb init --host codex,claude`"
        ),
        "claude's signals: {out}"
    );
    assert!(out.contains("codex (repo files)"), "{out}");
    assert!(out.contains(" unchanged\n"), "{out}");
    assert!(out.contains("hint: BMAD layout found"), "{out}");
    assert!(out.ends_with("next: ktb doctor\n"), "{out}");
}

#[test]
fn init_at_a_terminal_asks_before_user_level_files() {
    let s = Sandbox::new("init-ask", false);
    let codex = s.home().join(".codex");
    let profiles = || std::fs::read_dir(&codex).map(|d| d.count()).unwrap_or(0);
    // "n": the repo is set up, the Codex home is left alone.
    let ask = "[y/N] ";
    let (code, out) = s.tty_answer(&["init", "--host", "codex"], ask, "n\n");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("tier profiles in your Codex home folder (user-level)? [y/N]"),
        "{out}"
    );
    assert!(out.contains("ktb init  codex"), "{out}");
    assert!(out.contains("  created  ktesio.toml\n"), "{out}");
    assert!(out.contains("  skipped  "), "{out}");
    assert!(out.contains("next: ktb doctor"), "{out}");
    assert!(s.repo().join("ktesio.toml").is_file());
    assert_eq!(profiles(), 0, "{out}");

    // "y": the profiles are written, and only they change.
    let (code, out) = s.tty_answer(&["init", "--host", "codex"], ask, "y\n");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  created  "), "{out}");
    assert!(out.contains(" unchanged\n"), "{out}");
    assert!(profiles() > 0, "{out}");

    // Nothing left to write: everything unchanged. Answered without waiting,
    // since an init with no profile to change may not ask at all.
    let (code, out) = s.tty_answer(&["init", "--host", "codex"], "", "n\n");
    assert_eq!(code, 0, "{out}");
    assert!(
        !out.contains("created") && out.contains(" unchanged\n"),
        "{out}"
    );

    // A pipe never asks, even with user-level files to write.
    let t = Sandbox::new("init-pipe", false);
    let v = t.json(&["init", "--host", "codex"], "y\n");
    assert!(v["steps"].to_string().contains("skipped"), "{v}");
    assert!(!t.home().join(".codex").exists());
}

#[test]
fn stale_skills_are_named_only_at_a_terminal() {
    let s = Sandbox::new("stale", false);
    s.init("codex");
    let (_, out) = s.tty(&["recall"], "");
    assert!(!out.contains("ktb: skills"), "fresh stamp: {out}");
    s.write(".ktesio/installed", "0.0.1 00000000\n");
    let (code, out) = s.tty(&["recall"], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("ktb: skills and agents here are from ktb 0.0.1;")
            && out.contains("Run `ktb init`"),
        "{out}"
    );
    // status shows it in its own screen, not twice.
    let (_, out) = s.tty(&["status"], "");
    assert!(
        out.contains("skills    skills and agents here are from ktb 0.0.1"),
        "{out}"
    );
    assert!(!out.contains("ktb: skills"), "{out}");
    // A pipe stays clean.
    let o = s.run(&["recall"], "");
    assert!(o.status.success());
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn status_at_a_terminal() {
    let s = Sandbox::new("status", false);
    s.init("codex");
    s.json(
        &[
            "record",
            "assumption",
            "--title",
            "Cents are i64",
            "--confidence",
            "0.8",
            "--leash",
            "2",
        ],
        "Money is whole cents.",
    );
    s.json(
        &["record", "question", "--title", "Which locales?"],
        "Asked.",
    );
    let intent = s.id(
        &["record", "intent", "--title", "Export CSV"],
        "Why.\nac1: a file downloads\n",
    );
    s.write(".ktesio/decisions/dec-zzzzzz.md", "garbage\n");
    let (code, out) = s.tty(&["status", "--left"], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains(
            "host      codex  fast default/low · balanced default/medium · deep default/high"
        ),
        "{out}"
    );
    assert!(out.contains("synced    "), "{out}");
    assert!(
        out.contains("open      1 assumptions · 1 questions\n"),
        "{out}"
    );
    assert!(
        out.contains("  invalid .ktesio/decisions/dec-zzzzzz.md"),
        "{out}"
    );
    assert!(out.contains("left      1 intent(s), 0 done"), "{out}");
    assert!(
        out.contains(&format!("  {intent} ")) && out.contains("Export CSV"),
        "{out}"
    );
    assert!(out.contains("checks "), "{out}");
    assert!(out.contains("  no README"), "{out}");
    assert!(out.contains("next      "), "{out}");

    // A repo with no host configured says what to run.
    let t = Sandbox::new("status-bare", false);
    t.write("ktesio.toml", "[index]\nmodel = \"off\"\n");
    let (code, out) = t.tty(&["status"], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("host      none configured; run `ktb init`"),
        "{out}"
    );
    assert!(out.contains("synced    never"), "{out}");
}

#[test]
fn record_and_recall_at_a_terminal() {
    let s = Sandbox::new("recall", false);
    s.init("codex");
    let old = s.id(
        &["record", "decision", "--title", "Store money as floats"],
        "Simple.",
    );
    let new = s.id(
        &[
            "record",
            "decision",
            "--title",
            "Store money as cents",
            "--supersedes",
            &old,
            "--link",
            &format!("touches:{old}"),
        ],
        "Floats round.\nCents do not.",
    );
    for t in ["Ledger is append-only", "Fees round down"] {
        s.json(&["record", "decision", "--title", t], "Why.");
    }

    // A record typed at a terminal reads no body; a long title is cut.
    let (code, out) = s.tty(&["record", "question", "--title", "Which locales?"], "");
    assert_eq!(code, 0, "{out}");
    let line = out.lines().find(|l| l.starts_with("qst-")).unwrap();
    let (id, path) = line.split_once("  ").unwrap();
    assert_eq!(path, format!(".ktesio/questions/{id}.md"));
    assert!(s.repo().join(path).is_file());
    let long = "word ".repeat(40);
    let (code, out) = s.tty(&["record", "question", "--title", long.trim()], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("title cut to fit: ") && out.contains(" bytes moved into the body"),
        "{out}"
    );

    let (code, out) = s.tty(&["recall", "--full", &new], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with(&format!("{new}  Store money as cents\n")),
        "{out}"
    );
    assert!(
        out.contains("    Floats round.\n    Cents do not.\n"),
        "{out}"
    );
    assert!(out.contains(&format!("    link touches:{old}\n")), "{out}");
    assert!(out.contains(&format!("    supersedes {old}\n")), "{out}");
    let (_, out) = s.tty(&["recall", &old], "");
    assert!(
        out.contains(&format!("{old}  Store money as floats  (superseded)")),
        "{out}"
    );
    assert!(
        out.contains("            "),
        "one-line summary under it: {out}"
    );
    let (_, out) = s.tty(&["recall", "--kind", "decision", "--limit", "1"], "");
    assert_eq!(
        out.lines().filter(|l| l.starts_with("dec-")).count(),
        1,
        "{out}"
    );
    assert!(out.contains("records 1-1 of 3, next: --skip 1"), "{out}");
    let (_, out) = s.tty(&["recall", "dec-zzzzzz"], "");
    assert!(out.contains("no records\nmissing dec-zzzzzz\n"), "{out}");

    // Text that matches nothing is an empty answer, not every record.
    let v = s.json(&["recall", "--text", "zeppelin quokka"], "");
    assert_eq!(v["records"], serde_json::json!([]), "{v}");
}

#[test]
fn sync_and_pack_at_a_terminal() {
    let s = Sandbox::new("sync", false);
    s.init("codex");
    s.write(
        "src/lib.rs",
        "/// Post a transfer.\npub fn post_transfer() {}\n",
    );
    let (code, out) = s.tty(&["sync"], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("synced 1 changed, 0 removed · 1 symbols"),
        "{out}"
    );
    assert!(out.contains("\nembeddings off"), "{out}");
    assert!(!out.contains("affected"), "{out}");
    let dec = s.id(
        &[
            "record",
            "decision",
            "--title",
            "Transfers post twice",
            "--path",
            "src/lib.rs",
        ],
        "Double entry.",
    );
    s.write("src/lib.rs", "pub fn post_transfer(cents: i64) {}\n");
    let (_, out) = s.tty(&["sync"], "");
    assert!(out.contains(&format!("affected  {dec}\n")), "{out}");

    let (code, out) = s.tty(&["pack", "post", "transfer", "--tier", "fast"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("pub fn post_transfer"), "{out}");
    assert!(
        out.contains("tokens (estimated) of ") && out.contains(" files · "),
        "{out}"
    );
    assert!(!out.contains("cached"), "{out}");
    let (_, out) = s.tty(&["pack", "post", "transfer", "--tier", "fast"], "");
    assert!(out.trim_end().ends_with(" · cached"), "{out}");
}

#[test]
fn verify_and_check_at_a_terminal() {
    let s = Sandbox::new("verify", true);
    s.init("codex");
    let cfg = s.repo().join("ktesio.toml");
    let base = std::fs::read_to_string(&cfg).unwrap();
    std::fs::write(&cfg, format!("{base}\n[verify]\ncommands = [\"true\"]\n")).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "start"]);
    let head = s.git(&["rev-parse", "HEAD"]);
    let (code, out) = s.tty(&["verify", "tidy the notes"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  ok   true "), "{out}");
    assert!(
        out.contains("pass · next ") && out.contains(" · review "),
        "{out}"
    );
    std::fs::write(&cfg, format!("{base}\n[verify]\ncommands = [\"false\"]\n")).unwrap();
    let (code, out) = s.tty(&["verify", "tidy the notes"], "");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("  FAIL false "), "{out}");
    assert!(out.contains("fail · next "), "{out}");
    assert_eq!(s.git(&["rev-parse", "HEAD"]), head, "nothing committed");

    let (code, out) = s.tty(&["check", "--all"], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("ok · ") && out.contains(" 0 finding(s) · "),
        "{out}"
    );
    s.write(".ktesio/decisions/dec-zzzzzz.md", "garbage\n");
    let (code, out) = s.tty(&["check", "--scope", "all"], "");
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("error invalid       .ktesio/decisions/dec-zzzzzz.md"),
        "{out}"
    );
    assert!(
        out.contains("FAILED · ") && out.contains(" 1 finding(s) · "),
        "{out}"
    );
    let v: Value = serde_json::from_slice(&s.run(&["check", "--all"], "").stdout).unwrap();
    assert_eq!(v["ok"], false, "{v}");
}

#[test]
fn plan_run_and_digest_at_a_terminal() {
    let s = Sandbox::new("plan", false);
    s.init("codex");
    let plan = serde_json::json!({
        "tasks": [{"goal": "Add a fee to transfers", "files": ["src/pay.rs"]},
                  {"goal": "Document the fee", "files": ["docs/fees.md"], "depends": [0]}],
        "calls": [{"text": "Who pays the transfer fee: sender or receiver?", "confidence": 0.3,
                   "direction": true, "recommend": "sender", "options": ["sender", "receiver"]},
                  {"text": "Fees are whole cents", "confidence": 0.9}]
    });
    s.write("plan.json", &plan.to_string());
    let (code, out) = s.tty(&["plan", "--file", "plan.json"], "");
    assert_eq!(code, 0, "{out}");
    let slice = out
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("slice "))
        .unwrap_or_else(|| panic!("{out}"))
        .to_string();
    assert!(slice.starts_with("slc-"), "{out}");
    assert!(
        out.contains("  g0 tsk-") && out.contains("Add a fee to transfers"),
        "{out}"
    );
    assert!(out.contains("Who pays the transfer fee"), "{out}");
    assert!(out.contains("Fees are whole cents"), "{out}");
    let p: Value =
        serde_json::from_slice(&s.run(&["plan", "--file", "plan.json"], "").stdout).unwrap();
    let card = p["card"].as_str().unwrap();
    assert!(!card.is_empty(), "{p}");
    assert!(
        out.contains(card.lines().next().unwrap()),
        "the card is shown: {out}"
    );

    let (code, out) = s.tty(&["run", &slice, "--dry-run"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("tsk-"), "{out}");

    let asm = s.id(
        &[
            "record",
            "assumption",
            "--title",
            "Fees round down",
            "--confidence",
            "0.7",
            "--leash",
            "1",
        ],
        "Assumed.",
    );
    let (code, out) = s.tty(&["digest", "--peek"], "");
    assert_eq!(code, 0, "{out}");
    // The same Markdown as the JSON `text`, its tables padded for the terminal.
    assert!(
        out.contains("**Assumptions** · ") && out.contains("| Assumption   | Says "),
        "{out}"
    );
    assert!(
        out.lines()
            .any(|l| l.starts_with(&format!("| `{asm}` | Fees round down "))),
        "{out}"
    );
    assert!(out.contains("**Suggested actions**"), "{out}");
    let (code, out) = s.tty(&["accept", &asm, "--note", "checked"], "");
    assert_eq!(code, 0, "{out}");
    // Accepting writes the decision that settles it.
    let dec = out.split_whitespace().next().unwrap();
    assert!(dec.starts_with("dec-"), "{out}");
    assert!(
        out.starts_with(&format!(
            "{dec}  .ktesio/decisions/{dec}.md  (0 commit(s) built on it)"
        )),
        "{out}"
    );
    assert!(
        std::fs::read_to_string(s.repo().join(format!(".ktesio/decisions/{dec}.md")))
            .unwrap()
            .contains(&asm)
    );
    let other = s.id(
        &[
            "record",
            "assumption",
            "--title",
            "Fees show on receipts",
            "--confidence",
            "0.5",
            "--leash",
            "1",
        ],
        "Assumed.",
    );
    let (code, out) = s.tty(&["reject", &other], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  (0 commit(s) built on it)\n"), "{out}");
}

#[test]
fn share_and_report_cost_per_change() {
    let s = Sandbox::new("report", true);
    s.init("codex");
    let (code, out) = s.tty(&["report"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("no merged changes with outcomes yet"), "{out}");
    let (code, out) = s.tty(&["share"], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("wrote .ktesio/learned/mbr-")
            && out.contains("(0 rows); commit it to share"),
        "{out}"
    );
    let (_, out) = s.tty(&["share"], "");
    assert!(
        out.starts_with("unchanged .ktesio/learned/mbr-") && !out.contains("commit it"),
        "{out}"
    );

    let commit = |msg: &str, date: &str| {
        s.git_at(&["commit", "-q", "--allow-empty", "-m", msg], date);
        s.git(&["rev-parse", "HEAD"])
    };
    let a = commit("a", "2026-01-01T00:00:00Z");
    s.git_at(&["tag", "v1"], "2026-01-01T00:00:00Z");
    let b = commit("b", "2026-01-02T00:00:00Z");
    s.git_at(&["tag", "v2"], "2026-01-02T00:00:00Z");
    let store = ktesio_store::Store::open(&s.repo()).unwrap();
    let add = |task: &str, pass: bool, sha: &str, usd: f64, tokens: i64, host: &str| {
        store
            .conn
            .execute(
                "INSERT INTO outcomes(at, task, kind, tier, pass, first_try, tokens, estimated, ms,
                 retries, slice, sha, planning, usd, host) VALUES(0, ?1, 'feature', 'fast', ?2, 0, ?3, 0, 1, 0, '', ?4, 0, ?5, ?6)",
                ktesio_store::rusqlite::params![task, pass, tokens, sha, usd, host],
            )
            .unwrap();
    };
    add("tsk-aaaaaa", true, &a, 0.2, 100, "claude");
    add("tsk-bbbbbb", false, "", 0.1, 100, "claude");
    add("tsk-bbbbbb", true, &b, 0.3, 100, "claude");
    add("tsk-cccccc", false, "", 0.25, 100, "claude");
    let v = s.json(&["report"], "");
    assert_eq!(v["trend"], "rising", "{v}");
    assert_eq!(v["unmerged_tasks"], 1, "{v}");
    assert_eq!(v["releases"][1]["attempts"], 2, "{v}");

    // A change on a host with no price: compared by tokens, and marked.
    let c = commit("c", "2026-01-03T00:00:00Z");
    add("tsk-dddddd", true, &c, 0.0, 200, "codex");
    let v = s.json(&["report"], "");
    let names: Vec<&str> = v["releases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["release"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["v1", "v2", "unreleased"], "{v}");
    assert_eq!(v["trend"], "flat", "same tokens per change: {v}");
    assert_eq!(v["releases"][2]["usd_partial"], true, "{v}");

    let (code, out) = s.tty(&["report"], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("release      changes  attempts  usd/change  tokens/change\n"),
        "{out}"
    );
    assert!(
        out.contains("v1                 1         1     $0.200            100\n"),
        "{out}"
    );
    assert!(
        out.contains("v2                 1         2     $0.400            200\n"),
        "{out}"
    );
    assert!(
        out.contains("unreleased         1         1     $0.000*           200\n"),
        "{out}"
    );
    assert!(out.contains("unmerged: 1 tasks, $0.250\n"), "{out}");
    assert!(out.contains("cost per change is flat\n"), "{out}");
    assert!(
        out.contains("* some attempts ran on a host that reports no price\n"),
        "{out}"
    );

    // share now writes this clone's outcome rows.
    let v = s.json(&["share"], "");
    assert_eq!(v["changed"], true, "{v}");
    assert!(v["rows"].as_u64().unwrap() > 0, "{v}");
}

#[test]
fn import_speckit_at_a_terminal() {
    let s = Sandbox::new("import-sk", true);
    s.write(
        "AGENTS.md",
        "# Repo\n\nMine.\n\n<!-- SPECKIT START -->\nRead the current plan.\n<!-- SPECKIT END -->\n",
    );
    s.write(
        ".specify/memory/constitution.md",
        "# C\n\n## Core Principles\n\n### I. Test first\n\nAlways.\nReally.\n",
    );
    s.write(".specify/templates/spec.md", "# Template\n");
    s.write(
        "specs/001-csv/spec.md",
        "# Feature Specification: CSV export\n\n## Summary\n\nExport rows.\n",
    );
    // Nine tracked scripts still use the templates: eight are named.
    for i in 0..9 {
        s.write(
            &format!("scripts/s{i}.sh"),
            "cat .specify/templates/spec.md\n",
        );
    }
    s.init("codex");
    s.git(&["add", "-A"]);
    let (code, out) = s.tty(&["import", "--dry-run"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("(dry run)  intent    CSV export"), "{out}");
    assert!(
        out.contains("speckit: ") && out.contains("intent:new"),
        "{out}"
    );
    assert!(out.contains("by type: "), "{out}");
    assert!(
        out.contains("scaffolding (remove with --cleanup): .specify/templates"),
        "{out}"
    );
    assert!(
        out.contains("still mentioned: .specify/templates in scripts/s0.sh")
            && out.contains(" and 1 more\n"),
        "{out}"
    );
    assert!(
        out.contains("rules block in AGENTS.md (--cleanup removes it)"),
        "{out}"
    );
    assert!(
        !s.repo().join(".ktesio/intents").exists()
            || std::fs::read_dir(s.repo().join(".ktesio/intents"))
                .unwrap()
                .count()
                == 0
    );

    let (code, out) = s.tty(&["import", "--from", "speckit", "--cleanup"], "");
    assert_eq!(code, 0, "{out}");
    let id = out
        .lines()
        .find(|l| l.contains("CSV export"))
        .and_then(|l| l.split_whitespace().next())
        .unwrap();
    assert!(id.starts_with("int-"), "{out}");
    assert!(s.repo().join(format!(".ktesio/intents/{id}.md")).is_file());
    assert!(out.contains("removed: .specify/templates"), "{out}");
    assert!(out.contains("rules block: removed from AGENTS.md"), "{out}");
    assert!(!s.repo().join(".specify/templates").exists());
    // Nothing new on a second run: only the counts line and by type.
    let (_, out) = s.tty(&["import", "--from", "speckit"], "");
    assert!(!out.contains("CSV export"), "{out}");
    assert!(out.contains("speckit: ") && out.contains(":same"), "{out}");
}

#[test]
fn import_bmad_at_a_terminal() {
    let s = Sandbox::new("import-bmad", false);
    s.init("codex");
    let story = "# Story X-1.1: Sign in\n\n## Acceptance Criteria\n\n### AC1 — Home\n\n**Given** a user\n**When** they sign in\n**Then** they see home\n";
    s.write(
        "_bmad-output/implementation-artifacts/1-1-sign-in.md",
        story,
    );
    s.write("_bmad/core/x.md", "# x\n");
    s.json(&["import", "--from", "bmad"], "");
    std::fs::remove_dir_all(s.repo().join("_bmad-output")).unwrap();
    s.write(
        "_bmad/bmm/config.yaml",
        "implementation_artifacts: \"{project-root}/docs/_bmad/implementation-artifacts\"\noutput_folder: \"{project-root}/docs/_bmad\"\n",
    );
    s.write(
        "_bmad/custom/bmad-build.toml",
        "[workflow]\nreview = \"always\"\n",
    );
    let ia = "docs/_bmad/implementation-artifacts";
    s.write(&format!("{ia}/1-1-sign-in.md"), story);
    s.write(
        &format!("{ia}/sprint-status.yaml"),
        "development_status:\n  1-1-sign-in: done\n  1-2-later: backlog\n",
    );
    s.write(
        &format!("{ia}/1-1-review-matrix.md"),
        "# Review matrix\n\n## Rows\n\n- a\n",
    );
    // A BMAD block someone cut the end marker off.
    let agents = std::fs::read_to_string(s.repo().join("AGENTS.md")).unwrap();
    s.write(
        "AGENTS.md",
        &format!("{agents}\n<!-- bmad:context -->\nWorkflows live in _bmad.\n"),
    );
    let (code, out) = s.tty(&["import", "--from", "bmad", "--dry-run"], "");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("(dry run)  intent    ") && out.contains("  supersedes int-"),
        "{out}"
    );
    assert!(out.contains("folders: docs/_bmad"), "{out}");
    assert!(
        out.contains(&format!(
            "tracker {ia}/sprint-status.yaml: 1 keys matched, 1 without a file, 0 story files not tracked"
        )),
        "{out}"
    );
    assert!(
        out.contains("skipped 1 non-story files (see --json)"),
        "{out}"
    );
    assert!(out.contains("kept by cleanup: _bmad/custom"), "{out}");
    assert!(
        out.contains("scaffolding (remove with --cleanup): "),
        "{out}"
    );
    assert!(
        out.contains(
            "rules block without an end marker in AGENTS.md: delete it by hand, then run `ktb init`"
        ),
        "{out}"
    );
}

#[test]
fn mcp_lists_its_tools() {
    let s = Sandbox::new("mcp", false);
    s.init("codex");
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"t"}}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"recall","arguments":{"ids":["dec-zzzzzz"]}}}"#,
    ]
    .join("\n");
    let o = s.run(&["mcp"], &input);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let lines: Vec<Value> = String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    let names: Vec<&str> = lines[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for n in [
        "status", "recall", "record", "sync", "pack", "plan", "verify", "check", "digest",
    ] {
        assert!(names.contains(&n), "{names:?}");
    }
    let recall: Value =
        serde_json::from_str(lines[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        recall["missing"],
        serde_json::json!(["dec-zzzzzz"]),
        "{recall}"
    );
    // `mcp` takes no arguments.
    let (code, err) = s.fail(&["mcp", "extra"], "");
    assert_eq!(code, 2, "{err}");
}
