//! `built_on` lists only the commits that cite the superseded decision
//! (int-66hah2): a commit that only touches its paths is counted in
//! `path_only`, with the newest few shown.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
    sub: String,
}

impl Repo {
    /// A git repo with one commit, Ktesio Build initialised and one intent
    /// `int-aaaaaa`; `ktesio.toml` sits in `sub` below the git root.
    fn at(name: &str, sub: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cites-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo").join(sub)).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo {
            dir,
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
        r.put(
            ".ktesio/intents/int-aaaaaa.md",
            "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Work A\"\ncreated = \"2026-12-01\"\n+++\n\nWhy.\nac1: b works\n",
        );
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo").join(&self.sub)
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
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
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
    /// Record a record of `kind` with `extra` arguments; its id.
    fn record(&self, kind: &str, title: &str, extra: &[&str], body: &str) -> String {
        let mut args = vec!["record", kind, "--title", title];
        args.extend(extra);
        args.push("--json");
        self.ok(&args, body)["id"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
    /// Change `src/shared.rs` and commit everything with `msg`; its sha.
    fn commit(&self, msg: &str) -> String {
        let n = self.git(&["rev-list", "--count", "HEAD"]);
        self.put("src/shared.rs", &format!("{n}\n"));
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
        self.git(&["rev-parse", "HEAD"])
    }
    /// Change `rel` and commit only it with `msg`; its sha.
    fn commit_only(&self, rel: &str, msg: &str) -> String {
        let n = self.git(&["rev-list", "--count", "HEAD"]);
        self.put(rel, &format!("{n}\n"));
        self.git(&["add", rel]);
        self.git(&["commit", "-qm", msg]);
        self.git(&["rev-parse", "HEAD"])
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

fn shas(v: &Value) -> Vec<&str> {
    v.as_array()
        .map(|a| a.iter().map(|c| c["sha"].as_str().unwrap_or("")).collect())
        .unwrap_or_default()
}

/// A decision on `src/shared.rs` implementing `int-aaaaaa`, committed on
/// its own so the range starts after it.
fn decision(r: &Repo) -> String {
    let d = r.record(
        "decision",
        "The shared file holds one table",
        &["--path", "src/shared.rs", "--link", "implements:int-aaaaaa"],
        "Because.\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "Decide"]);
    d
}

#[test]
fn only_commits_that_cite_the_decision_are_listed() {
    // int-66hah2#ac1: a commit is listed when it changes a record citing
    // the decision, or its message names the decision, an intent it links
    // to, an intent citing it or one restating that.
    // int-66hah2#ac2: the rest are counted, the newest three shown.
    // int-66hah2#ac3: an id inside a longer word names nothing.
    let r = Repo::at("rules", "");
    let d = decision(&r);
    let unrelated = r.commit("Tidy the shared file");
    // A record citing it, made in the same commit as the code.
    let b = r.record(
        "intent",
        "Work B",
        &["--link", &format!("depends_on:{d}")],
        "Why.\nac1: b holds\n",
    );
    let by_record = r.commit("Build B");
    let by_name = r.commit(&format!("Follow the table\n\nAs {d} says."));
    let by_citing_intent = r.commit(&format!("More of B\n\nKtesio-Intent: {b}"));
    let longer = r.commit(&format!("Look alike\n\nNot {d}1, nor x{d}, nor {d}-x."));
    // A record that does not cite it: int-aaaaaa is linked from it, not to.
    r.put(
        ".ktesio/intents/int-aaaaaa.md",
        "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Work A\"\ncreated = \"2026-12-01\"\n+++\n\nWhy, again.\nac1: b works\n",
    );
    let other_record = r.commit("Reword A");
    let by_own_intent = r.commit("More of A\n\nKtesio-Intent: int-aaaaaa");
    // B restated, committed apart; a commit naming only the restatement.
    let b2 = r.record(
        "intent",
        "Work B, again",
        &["--supersedes", &b],
        "Why.\nac1: b holds\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "Restate B"]);
    let by_restated = r.commit(&format!("Finish B\n\nKtesio-Intent: {b2}"));

    let out = r.supersede(&d);
    let e = &out["built_on"][0];
    assert_eq!(
        shas(&e["commits"]),
        [
            by_restated.as_str(),
            by_own_intent.as_str(),
            by_citing_intent.as_str(),
            by_name.as_str(),
            by_record.as_str(),
        ],
        "{out}"
    );
    assert_eq!(e["path_only"], 3, "{out}");
    assert_eq!(
        shas(&e["path_only_newest"]),
        [other_record.as_str(), longer.as_str(), unrelated.as_str()],
        "{out}"
    );
    assert_eq!(e["path_only_newest"][0]["subject"], "Reword A", "{out}");
    assert!(e.get("more").is_none(), "{out}");
}

#[test]
fn only_the_newest_three_are_shown_and_none_leaves_the_fields_out() {
    // int-66hah2#ac2: `path_only` counts them all; nothing to count leaves
    // both fields out.
    let r = Repo::at("count", "");
    let d = decision(&r);
    let mut plain = Vec::new();
    for i in 0..5 {
        plain.push(r.commit(&format!("Plain {i}")));
    }
    let out = r.supersede(&d);
    let e = &out["built_on"][0];
    assert_eq!(e["commits"], serde_json::json!([]), "{out}");
    assert_eq!(e["path_only"], 5, "{out}");
    assert_eq!(
        shas(&e["path_only_newest"]),
        [plain[4].as_str(), plain[3].as_str(), plain[2].as_str()],
        "{out}"
    );

    let d2 = decision(&r);
    let cited = r.commit(&format!("Use it\n\nPer {d2}."));
    let out = r.supersede(&d2);
    let e = &out["built_on"][0];
    assert_eq!(shas(&e["commits"]), [cited.as_str()], "{out}");
    assert!(e.get("path_only").is_none(), "{out}");
    assert!(e.get("path_only_newest").is_none(), "{out}");
}

#[test]
fn a_terminal_prints_the_count_and_the_newest() {
    // int-66hah2#ac2: under `Built on DEC:`, after the cited commits.
    let r = Repo::at("tty", "");
    let d = decision(&r);
    let plain = r.commit("Plain change");
    let cited = r.commit(&format!("Cited change\n\nPer {d}."));
    let text = r.tty(&[
        "record",
        "decision",
        "--supersedes",
        &d,
        "--title",
        "Another way",
    ]);
    let head = text.find(&format!("Built on {d}:")).expect(&text);
    let mine = text
        .find(&format!("  {}  Cited change", &cited[..12]))
        .expect(&text);
    let count = text
        .find("  1 other commit touches its paths without citing it, newest:")
        .expect(&text);
    let other = text
        .find(&format!("    {}  Plain change", &plain[..12]))
        .expect(&text);
    assert!(head < mine && mine < count && count < other, "{text}");
}

#[test]
fn a_citing_record_below_the_git_root_counts() {
    // int-66hah2#ac1: record files are read from the folder with
    // ktesio.toml, which can be below the git root.
    let r = Repo::at("mono", "mono/sub");
    let d = decision(&r);
    r.record(
        "decision",
        "Rests on the table",
        &["--link", &format!("depends_on:{d}")],
        "Because.\n",
    );
    let by_record = r.commit("Rest on it");
    let out = r.supersede(&d);
    assert_eq!(
        shas(&out["built_on"][0]["commits"]),
        [by_record.as_str()],
        "{out}"
    );
}

#[test]
fn an_uncommitted_decision_is_read_by_date_and_still_cited() {
    // int-66hah2#ac1, int-66hah2#ac2: a decision not committed yet has no
    // range to start from; its day's commits are split the same way.
    let r = Repo::at("bydate", "");
    let d = r.record(
        "decision",
        "The shared file holds one table",
        &["--path", "src/shared.rs"],
        "Because.\n",
    );
    let plain = r.commit_only("src/shared.rs", "Plain change");
    let cited = r.commit_only("src/shared.rs", &format!("Use it\n\nPer {d}."));
    let out = r.supersede(&d);
    let e = &out["built_on"][0];
    assert_eq!(shas(&e["commits"]), [cited.as_str()], "{out}");
    assert_eq!(e["path_only"], 1, "{out}");
    assert_eq!(shas(&e["path_only_newest"]), [plain.as_str()], "{out}");
}

#[test]
fn a_commit_citing_only_through_a_record_counts() {
    // int-66hah2#ac1: no id in the message; a contract it adds links to
    // the decision, so a record of any kind counts.
    let r = Repo::at("record", "");
    let d = decision(&r);
    r.record(
        "contract",
        "The table's columns",
        &["--link", &format!("touches:{d}")],
        "Columns.\n",
    );
    let cited = r.commit("Add the columns");
    let plain = r.commit("Tidy");
    let out = r.supersede(&d);
    let e = &out["built_on"][0];
    assert_eq!(shas(&e["commits"]), [cited.as_str()], "{out}");
    assert_eq!(shas(&e["path_only_newest"]), [plain.as_str()], "{out}");
}

#[test]
fn an_older_restatement_of_its_intent_counts() {
    // int-66hah2#ac1: the decision links the newest intent; a commit names
    // the one it restated.
    let r = Repo::at("older", "");
    let old = r.record("intent", "Work B", &[], "Why.\nac1: b holds\n");
    let new = r.record(
        "intent",
        "Work B, again",
        &["--supersedes", &old],
        "Why.\nac1: b holds\n",
    );
    let d = r.record(
        "decision",
        "The shared file holds one table",
        &[
            "--path",
            "src/shared.rs",
            "--link",
            &format!("implements:{new}"),
        ],
        "Because.\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "Decide"]);
    let cited = r.commit(&format!("More of B\n\nKtesio-Intent: {old}"));
    let out = r.supersede(&d);
    assert_eq!(
        shas(&out["built_on"][0]["commits"]),
        [cited.as_str()],
        "{out}"
    );
}

#[test]
fn path_only_is_counted_when_the_commit_cap_is_spent() {
    // int-66hah2#ac2: a later decision gets no commits once 50 are listed,
    // and still its count and newest three.
    let r = Repo::at("cap", "");
    let a = r.record(
        "decision",
        "The other file is one list",
        &["--path", "src/other.rs"],
        "Because.\n",
    );
    let b = decision(&r);
    for i in 0..50 {
        r.commit_only("src/other.rs", &format!("Other {i}\n\nPer {a}."));
    }
    r.commit(&format!("Use it\n\nPer {b}."));
    let mut plain = Vec::new();
    for i in 0..4 {
        plain.push(r.commit(&format!("Plain {i}")));
    }
    let out = r.ok(
        &[
            "record",
            "decision",
            "--supersedes",
            &a,
            "--supersedes",
            &b,
            "--title",
            "Another way",
            "--json",
        ],
        "Instead.\n",
    );
    let (la, lb) = (&out["built_on"][0], &out["built_on"][1]);
    assert_eq!(la["commits"].as_array().unwrap().len(), 50, "{out}");
    assert_eq!(lb["commits"], serde_json::json!([]), "{out}");
    assert_eq!(lb["more"], 1, "{out}");
    assert_eq!(lb["path_only"], 4, "{out}");
    assert_eq!(
        shas(&lb["path_only_newest"]),
        [plain[3].as_str(), plain[2].as_str(), plain[1].as_str()],
        "{out}"
    );
}
