//! The digest's `text` (int-zcfdj6): Markdown that also reads in a terminal.
//! A bold line per section with its count, a padded table under it, lists
//! cut short with the command that shows the rest, and suggested actions.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with Ktesio Build initialised and one commit.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-dtext-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // Off the network: no sync fetches the embedding model.
        let mut cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
        cfg.push_str("\n[index]\nmodel = \"off\"\n");
        r.put("ktesio.toml", &cfg);
        r.put("src/a.txt", "one\n");
        r.commit("start");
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
    fn git(&self, args: &[&str]) {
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
    }
    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", message]);
    }
    /// An empty commit a task made: `subject`, with its trailer.
    fn built(&self, n: usize, subject: &str) {
        let msg = format!("{subject}\n\nKtesio-Task: tsk-{n:06}");
        self.git(&["commit", "-q", "--allow-empty", "-m", &msg]);
    }
    /// Run, require success, parse stdout as JSON.
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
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
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
    }
    /// Write a record; its id.
    fn record(&self, kind: &str, title: &str, extra: &[&str]) -> String {
        let mut args = vec!["record", kind, "--title", title];
        args.extend(extra);
        args.push("--json");
        self.ok(&args, "Body.")["id"].as_str().unwrap().to_string()
    }
    fn digest(&self, args: &[&str]) -> Value {
        let mut v = vec!["digest", "--peek", "--json"];
        v.extend(args);
        self.ok(&v, "")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn text(d: &Value) -> String {
    d["text"].as_str().unwrap().to_string()
}

/// Every table in `text`: its lines, each as wide as the others.
fn tables(text: &str) -> Vec<Vec<&str>> {
    let mut out: Vec<Vec<&str>> = Vec::new();
    let mut open = false;
    for l in text.lines() {
        if l.starts_with('|') {
            if !open {
                out.push(Vec::new());
            }
            out.last_mut().unwrap().push(l);
        }
        open = l.starts_with('|');
    }
    for t in &out {
        let w = t[0].chars().count();
        assert!(
            t.iter()
                .all(|l| l.chars().count() == w && l.ends_with(" |")),
            "a table's lines are one width: {t:#?}"
        );
        assert!(t[1].starts_with("| ---"), "{t:#?}");
    }
    out
}

const ADR: &str = "docs/decision-records/adrs/0009-retire-bmad-for-ktesio-build.md";

/// int-zcfdj6#ac1, int-zcfdj6#ac2, int-zcfdj6#ac3, int-zcfdj6#ac4,
/// int-zcfdj6#ac5, int-zcfdj6#ac6, int-zcfdj6#ac7 on a repo like the one the old text failed on:
/// subjects that run to paragraphs, three records over one changed file, a
/// spent leash, a question, counted cost, and nothing to learn from.
#[test]
fn a_digest_reads_as_tables_then_actions() {
    let r = Repo::new("tables");
    r.put(ADR, "# ADR 0009\n");
    r.put("src/pay/ledger.rs", "pub fn post() {}\n");
    r.commit("code");
    let close = r.record(
        "decision",
        "Leftover slices are closed with ktb plan --close",
        &["--path", ADR],
    );
    let read_only = r.record(
        "decision",
        "BMAD story files stay read-only after the import; the records are the source of truth from then on",
        &["--path", ADR],
    );
    let deferred = r.record(
        "decision",
        "Deferred work is an intent tagged deferred",
        &["--path", ADR],
    );
    let round = r.record(
        "decision",
        "Fees round half up to whole cents",
        &["--path", "src/pay/"],
    );
    let sender = r.record(
        "assumption",
        "Fees are charged to the sender",
        &["--confidence", "0.6", "--leash", "1"],
    );
    let receipt = r.record(
        "assumption",
        "The receipt shows the fee on its own line",
        &["--confidence", "0.8", "--leash", "3"],
    );
    let question = r.record(
        "question",
        "Which currencies get the fee in the first release?",
        &[],
    );
    r.commit("records");
    for n in (4..=11).rev() {
        r.built(n, &format!("feat(pay): step {n} of the fee rollout"));
    }
    r.built(
        3,
        "Close the leftover slices of the migration with ktb plan --close and record why each one was dropped instead of built, so status stops listing them as open work",
    );
    r.built(
        2,
        "feat(pay): charge the transfer fee to the sender; the receiver sees the gross amount and the receipt lists the fee on its own line so support can read it back",
    );
    r.built(1, "Pin ktb 0.0.17 and take the 0.0.16 re-import");
    // A task built on the first assumption spends its leash of one.
    let plan = r.ok(
        &["plan", "--json"],
        &json!({
            "tasks": [{"goal": "Add transfer fees", "files": ["src/pay/fees.rs"]},
                      {"goal": "Show the fee", "files": ["src/pay/receipt.rs"]}],
            "calls": [{"text": "Charge the fee to the sender", "confidence": 0.9,
                       "depends": [0], "recommend": "Fees are charged to the sender"}]
        })
        .to_string(),
    );
    assert_eq!(plan["tasks"][0]["assumptions"], json!([sender]), "{plan}");
    let task = plan["tasks"][0]["id"].as_str().unwrap();
    r.put("src/pay/fees.rs", "pub fn fee() {}\n");
    let v = r.ok(
        &["verify", task, "--commit", "--tokens", "41250", "--json"],
        "",
    );
    assert_eq!(v["next"], "done", "{v}");
    // The change the records sit over, not committed.
    r.put(ADR, "# ADR 0009\n\nSuperseded in part by ADR 0012.\n");
    r.put("src/pay/ledger.rs", "pub fn post() {}\n// minor units\n");

    let d = r.digest(&["--since", "2000-01-01"]);
    // #ac7: the fields agents read are as they were.
    let mut keys: Vec<&str> = d.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "built",
            "cost",
            "drift",
            "estimated",
            "learn",
            "ms",
            "planning_share",
            "questions",
            "since",
            "text",
            "waiting",
            "wasted_share"
        ],
        "{d}"
    );
    let drift = d["drift"].as_array().unwrap();
    assert_eq!(drift.len(), 4, "{d}");
    assert!(
        drift.iter().any(|m| m
            == &json!(format!(
                "{close} (Leftover slices are closed with ktb plan --close) covers changed code: {ADR}; is it still true? If so: `ktb check --confirm {close}`"
            ))),
        "{d}"
    );
    assert_eq!(d["built"].as_array().unwrap().len(), 12, "{d}");

    // Ids and hashes differ per run: each gets a name of its own length.
    let mut got = text(&d);
    for (id, name) in [
        (&close, "dec-close1"),
        (&read_only, "dec-readon"),
        (&deferred, "dec-deferd"),
        (&round, "dec-round1"),
        (&sender, "asm-sender"),
        (&receipt, "asm-recpt1"),
        (&question, "qst-curncy"),
    ] {
        assert_eq!(id.len(), name.len());
        got = got.replace(id.as_str(), name);
    }
    for (i, b) in d["built"].as_array().unwrap().iter().enumerate() {
        let sha = b["sha"].as_str().unwrap();
        got = got.replace(sha, &format!("{:0>w$}", i, w = sha.len()));
    }
    let want = "\
**Built** · 12 commits since 2000-01-01

| Commit    | Subject                                                           |
| --------- | ----------------------------------------------------------------- |
| `0000000` | feat: add transfer fees                                           |
| `0000001` | Pin ktb 0.0.17 and take the 0.0.16 re-import                      |
| `0000002` | feat(pay): charge the transfer fee to the sender…                 |
| `0000003` | Close the leftover slices of the migration with ktb plan --close… |
| `0000004` | feat(pay): step 4 of the fee rollout                              |
| `0000005` | feat(pay): step 5 of the fee rollout                              |
| `0000006` | feat(pay): step 6 of the fee rollout                              |
| `0000007` | feat(pay): step 7 of the fee rollout                              |
| `0000008` | feat(pay): step 8 of the fee rollout                              |
| `0000009` | feat(pay): step 9 of the fee rollout                              |

… 2 more: `git log --oneline -F --grep=Ktesio-Task: --since='@946684800 +0000'`

**Assumptions** · 2 to settle: accept or reject each

| Assumption   | Says                                      | Confidence | Leash used | Commits |
| ------------ | ----------------------------------------- | ---------: | ---------: | ------: |
| `asm-sender` | Fees are charged to the sender            |        60% |        1/1 |       1 |
| `asm-recpt1` | The receipt shows the fee on its own line |        80% |        0/3 |       0 |

**Drift** · 4 records cover files that changed. Are they still true?

| Changed file                                                      | Record       | Says                                              |
| ----------------------------------------------------------------- | ------------ | ------------------------------------------------- |
| `docs/decision-records/adrs/0009-retire-bmad-for-ktesio-build.md` | `dec-readon` | BMAD story files stay read-only after the import… |
|                                                                   | `dec-deferd` | Deferred work is an intent tagged deferred        |
|                                                                   | `dec-close1` | Leftover slices are closed with ktb plan --close  |
| `src/pay/ledger.rs`                                               | `dec-round1` | Fees round half up to whole cents                 |

**Open questions** · 1 waiting for an answer

| Question     | Asks                                               |
| ------------ | -------------------------------------------------- |
| `qst-curncy` | Which currencies get the fee in the first release? |

**Cost** · 41,250 tokens in 1 task; planning 0%, rolled back 0%

| Tier | Tasks | First try | Tokens |
| ---- | ----: | --------: | -----: |
| fast |     1 |         1 | 41,250 |

**Suggested actions**

1. Settle `asm-sender`: its leash is spent (1/1), so tasks built on it pause. `ktb accept asm-sender` if it holds, `ktb reject asm-sender --note \"why\"` if not (`--revert` undoes its 1 commit).
2. Run the `ktb-check` skill on the 4 records over changed files: it confirms each one that still holds (`ktb check --confirm <id>`) and supersedes each that does not (`ktb record <kind> --title \"…\" --supersedes <id>`).
3. Answer `qst-curncy`: record the answer with `ktb record decision --title \"…\" --supersedes qst-curncy`.
";
    assert_eq!(got, want, "\n{got}");
    // #ac2: five tables, each padded to one width; #ac1: nothing to learn
    // from, so no such section.
    assert_eq!(tables(&got).len(), 5, "{got}");
    assert!(!got.contains("To learn from"), "{got}");
    // #ac4: the file three records sit over shows once.
    assert_eq!(got.matches(ADR).count(), 1, "{got}");
    // #ac5: the command for the rest lists all twelve.
    let o = Command::new("git")
        .args([
            "log",
            "--oneline",
            "-F",
            "--grep=Ktesio-Task:",
            "--since=@946684800 +0000",
        ])
        .current_dir(r.root())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout).lines().count(), 12);
}

/// int-zcfdj6#ac1, #ac6: with nothing built and nothing waiting the digest
/// is its first line and one line that says so.
#[test]
fn a_digest_with_nothing_in_it_says_so() {
    let r = Repo::new("empty");
    let d = r.digest(&[]);
    assert_eq!(
        text(&d),
        "**Built** · no commits in the last week\n\n\
         **Suggested actions** · nothing here needs you; `ktb status` says what to build next\n"
    );
    // After a digest that moves the mark, the first line names it.
    r.ok(&["digest", "--json"], "");
    let t = text(&r.digest(&[]));
    assert!(
        t.starts_with("**Built** · no commits since the last digest (20"),
        "{t}"
    );
    let t = text(&r.digest(&["--since", "0"]));
    assert!(
        t.starts_with("**Built** · no commits in all history\n"),
        "{t}"
    );
}

/// int-zcfdj6#ac2, #ac5, #ac6: findings that are not about a changed file
/// get a table of their own, errors first; a long list of questions is cut
/// with the command for the rest; open assumptions get one action.
#[test]
fn other_findings_and_long_lists() {
    let r = Repo::new("other");
    let dropped = r.record("intent", "Story 8.4: Points — SUPERSEDED", &[]);
    for i in 0..7 {
        r.record(
            "question",
            &format!("Question {i}: does a | b hold for <tag> *all* rows?"),
            &[],
        );
    }
    let asm = r.record(
        "assumption",
        "Rows keep arrival order",
        &["--confidence", "0.9", "--leash", "2"],
    );
    r.commit("records");
    r.put(".ktesio/decisions/dec-broken.md", "not a record\n");

    let d = r.digest(&[]);
    let got = text(&d);
    assert_eq!(d["drift"].as_array().unwrap().len(), 2, "{d}");
    assert!(got.contains("**Drift** · 2 findings to fix\n"), "{got}");
    let t = tables(&got);
    assert_eq!(t.len(), 3, "assumptions, drift, questions: {got}");
    let drift = &t[1];
    assert!(drift[0].starts_with("| Finding "), "{got}");
    assert!(
        drift[2].starts_with("| `invalid` | `.ktesio/decisions/dec-broken.md` | "),
        "the error is first: {got}"
    );
    assert!(
        drift[3].starts_with(&format!("| `dropped` | `{dropped}`")),
        "{got}"
    );
    // The row has the id and the kind: the message starts after them.
    assert!(
        drift[3].contains("| is marked SUPERSEDED in its title but is still active… "),
        "{got}"
    );
    // Markup in a title is escaped, and a table's cell never ends early.
    assert!(
        got.contains("does a \\| b hold for \\<tag> \\*all\\* rows? |"),
        "{got}"
    );
    assert_eq!(t[2].len(), 2 + 5, "five questions shown: {got}");
    assert!(
        got.contains("\n\n… 2 more: `ktb recall --kind question`\n"),
        "{got}"
    );
    let actions = got.split("**Suggested actions**\n\n").nth(1).unwrap();
    assert_eq!(
        actions,
        format!(
            "1. Run the `ktb-check` skill: it fixes the 2 findings that `ktb check` lists.\n\
             2. Answer the 7 open questions: record each answer with `ktb record decision --title \"…\" --supersedes <id>`.\n\
             3. Settle `{asm}` when you know: `ktb accept {asm}` if it holds, `ktb reject {asm} --note \"why\"` if not.\n"
        )
    );
}
