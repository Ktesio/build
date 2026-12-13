//! `verify --commit --message`: when the message already ends in a trailer
//! block by git's rules, verify's trailers join that block, so git reads
//! the caller's trailers and Ktesio's alike. Checked with
//! `git interpret-trailers --parse` on the real commit.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
    n: std::cell::Cell<u32>,
}

impl Repo {
    /// A git repo with one commit, Ktesio Build initialised and `true` as
    /// its only repo command.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-trblock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo {
            dir,
            n: std::cell::Cell::new(0),
        };
        r.git(&["init", "-q", "-b", "main"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        let cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap_or_default();
        r.put(
            "ktesio.toml",
            &format!(
                "{cfg}\n[index]\nmodel = \"off\"\n\n[verify]\ncommands = [\"true\"]\nrequire_ac_tests = false\n"
            ),
        );
        r.put("src/a.txt", "one\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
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
    fn git(&self, args: &[&str]) -> String {
        self.git_in(args, None)
    }
    fn git_in(&self, args: &[&str], stdin: Option<&str>) -> String {
        let mut child = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.unwrap_or("").as_bytes());
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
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
    /// An intent and one planned task under it that changes `src/a.txt`.
    fn task(&self) -> (String, String) {
        let v = self.ok(
            &["record", "intent", "--title", "Say what a holds", "--json"],
            "ac1: a says what it holds.\n",
        );
        let intent = v["id"].as_str().unwrap().to_string();
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "intent"]);
        let p = self.ok(
            &["plan", "--json"],
            &json!({"intent": intent, "tasks": [
                {"goal": "Change a", "files": ["src/a.txt"], "acs": ["ac1"], "check": "true"}
            ]})
            .to_string(),
        );
        (p["tasks"][0]["id"].as_str().unwrap().to_string(), intent)
    }
    /// Change `src/a.txt`, verify task `t` with `message` on stdin, and
    /// return HEAD's whole message.
    fn commit(&self, t: &str, message: &str) -> String {
        self.n.set(self.n.get() + 1);
        self.put("src/a.txt", &format!("change {}\n", self.n.get()));
        let v = self.ok(
            &["verify", t, "--commit", "--message", "-", "--json"],
            message,
        );
        assert_eq!(v["pass"], true, "{v}");
        self.git(&["log", "-1", "--format=%B"])
    }
    /// The trailers git reads in `message`, unfolded.
    fn parsed(&self, message: &str) -> Vec<String> {
        self.git_in(&["interpret-trailers", "--parse"], Some(message))
            .lines()
            .map(String::from)
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The keys of `trailers`, in order.
fn keys(trailers: &[String]) -> Vec<&str> {
    trailers
        .iter()
        .map(|l| l.split(':').next().unwrap())
        .collect()
}

/// int-kdeerq#ac1: a message whose last paragraph git reads as trailers,
/// though not every line is a plain `Key: value`, keeps one block: the
/// caller's trailers first, then verify's, all of them read by git.
#[test]
fn verify_trailers_join_the_message_s_trailer_block() {
    let r = Repo::new("join");
    let (t, intent) = r.task();
    // (message, the caller's trailer as git reads it)
    let cases = [
        // A trailer folded onto a second line.
        (
            "Say what a holds\n\nIt said one.\n\nCo-Authored-By: Claude Opus 5.5\n <noreply@anthropic.com>\n",
            "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>",
        ),
        // A sign-off beside a line that is no trailer: git's 25% rule.
        (
            "Say what a holds again\n\nCloses #193\nSigned-off-by: T <t@example.com>\n",
            "Signed-off-by: T <t@example.com>",
        ),
        // No space after the colon.
        (
            "Say it a third time\n\nCo-Authored-By:Claude <noreply@anthropic.com>\n",
            "Co-Authored-By: Claude <noreply@anthropic.com>",
        ),
        // A cherry-pick note and a line of spaces before the paragraph.
        (
            "Say it a fourth time\n\nWhy.\n  \n(cherry picked from commit 0123abc)\nCo-Authored-By: C <c@example.com>\n",
            "Co-Authored-By: C <c@example.com>",
        ),
        // A plain trailer block, as before.
        (
            "Say it a fifth time\n\nCo-Authored-By: C <c@example.com>\n",
            "Co-Authored-By: C <c@example.com>",
        ),
    ];
    for (message, theirs) in cases {
        let got = r.commit(&t, message);
        let parsed = r.parsed(&got);
        assert!(parsed.iter().any(|l| l == theirs), "{got}\n{parsed:?}");
        assert!(
            parsed.contains(&format!("Ktesio-Task: {t}")),
            "{got}\n{parsed:?}"
        );
        assert!(
            parsed.contains(&format!("Ktesio-Intent: {intent}")),
            "{got}\n{parsed:?}"
        );
        // The caller's message is kept as given (git strips trailing
        // spaces), verify's trailers after it in the same paragraph.
        let given: Vec<&str> = message.trim_end().lines().map(str::trim_end).collect();
        assert!(
            got.starts_with(&format!("{}\nKtesio-Task: ", given.join("\n"))),
            "{got}"
        );
        let k = keys(&parsed);
        let first_ktesio = k.iter().position(|k| k.starts_with("Ktesio-")).unwrap();
        assert!(
            k[..first_ktesio].iter().all(|k| !k.starts_with("Ktesio-")),
            "{k:?}"
        );
        // What `ktb status` reads: the commit's intent, through git's parser.
        let read = r.git(&[
            "log",
            "-1",
            "--format=%(trailers:key=Ktesio-Intent,valueonly)",
        ]);
        assert_eq!(read.trim(), intent, "{got}");
    }

    // `ktb digest` still finds the task's commits.
    let d = r.ok(&["digest", "--since", "2000-01-01", "--peek", "--json"], "");
    let built = d["built"].as_array().unwrap();
    assert_eq!(
        built.iter().filter(|b| b["task"] == t.as_str()).count(),
        cases.len(),
        "{d}"
    );
}

/// int-kdeerq#ac2: a last paragraph git does not read as trailers stays
/// prose: verify's trailers open a block of their own after it.
#[test]
fn a_paragraph_git_reads_as_prose_keeps_its_own_block() {
    let r = Repo::new("prose");
    let (t, _) = r.task();
    let message = "Say what a holds\n\nNote: the line moved\nand the test with it.\n";
    let got = r.commit(&t, message);
    assert!(
        got.starts_with(&format!("{}\n\nKtesio-Task: ", message.trim_end())),
        "{got}"
    );
    let parsed = r.parsed(&got);
    assert!(
        keys(&parsed).iter().all(|k| k.starts_with("Ktesio-")),
        "{parsed:?}"
    );
}

/// int-kdeerq#ac3: a merge whose prepared message ends in a trailer block
/// gains `Ktesio-Warn` in that block, read by git with the merge's own.
#[test]
fn a_merge_s_warn_trailer_joins_its_trailer_block() {
    let r = Repo::new("merge");
    let v = r.ok(
        &[
            "record",
            "control",
            "--title",
            "Build guard waits for the site key",
            "--check",
            "test -f key.txt",
            "--severity",
            "warn",
            "--json",
        ],
        "Red until the key is set at deploy time.\n",
    );
    let ctl = v["id"].as_str().unwrap().to_string();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "control"]);
    r.git(&["checkout", "-q", "-b", "side"]);
    r.put("src/c.txt", "side\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "side work"]);
    r.git(&["checkout", "-q", "main"]);
    r.put("src/d.txt", "main\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "main work"]);
    r.git(&["merge", "-q", "--no-commit", "--no-ff", "side"]);
    let msg = r.root().join(".git/MERGE_MSG");
    let prepared = std::fs::read_to_string(&msg).unwrap();
    std::fs::write(
        &msg,
        prepared.replacen('\n', "\n\nCo-Authored-By: C <c@example.com>\n", 1),
    )
    .unwrap();
    let v = r.ok(&["verify", "merge", "--commit", "--json"], "");
    assert_eq!(v["pass"], true, "{v}");
    let got = r.git(&["log", "-1", "--format=%B"]);
    let parsed = r.parsed(&got);
    assert_eq!(
        parsed,
        [
            "Co-Authored-By: C <c@example.com>".to_string(),
            format!("Ktesio-Warn: {ctl}")
        ],
        "{got}"
    );
}
