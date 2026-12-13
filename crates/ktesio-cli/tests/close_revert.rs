//! `ktb plan --close SLICE` lists the slice's commits, and `--revert SHA`
//! backs out exactly the ones named (dec-tpcrq0, dec-8ng09t).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const STATUSES: &str = r#"
[[status]]
name = "ready"
[[status]]
name = "in-progress"
active = true
[[status]]
name = "done"
done = true
"#;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo with one commit, the statuses above and one ready intent
    /// `int-aaaaaa` with three checks.
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-revert-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude", "--json"], "");
        // No model is fetched; verify runs only the task's check.
        r.put(
            "ktesio.toml",
            &format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\n{STATUSES}"),
        );
        r.put("src/a.txt", "one\n");
        r.put(
            ".ktesio/intents/int-aaaaaa.md",
            "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Work A\"\ncreated = \"2026-12-01\"\ntags = [\"status-ready\"]\n+++\n\nWhy.\nac1: b works\nac2: c works\nac3: d works\n",
        );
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
    /// A command that must fail: its stderr.
    fn refused(&self, args: &[&str]) -> String {
        let o = self.run(args, "");
        assert!(
            !o.status.success(),
            "{args:?} should fail: {}",
            String::from_utf8_lossy(&o.stdout)
        );
        String::from_utf8_lossy(&o.stderr).into_owned()
    }
    /// Plan `n` tasks (b, c, d) for `int-aaaaaa`, verify and commit each:
    /// the slice id and the commits' shas, oldest first.
    fn built(&self, n: usize) -> (String, Vec<String>) {
        let names = ["b", "c", "d"];
        let tasks: Vec<Value> = names[..n]
            .iter()
            .map(|x| {
                json!({"goal": format!("Add {x}"), "files": [format!("src/{x}.txt")],
                       "check": format!("test -f src/{x}.txt")})
            })
            .collect();
        let p = self.ok(
            &["plan", "--json"],
            &json!({"intent": "int-aaaaaa", "tasks": tasks}).to_string(),
        );
        let mut shas = Vec::new();
        for (i, x) in names[..n].iter().enumerate() {
            self.put(&format!("src/{x}.txt"), &format!("{x}\n"));
            let v = self.ok(
                &["verify", s(&p["tasks"][i]["id"]), "--commit", "--json"],
                "",
            );
            assert_eq!(v["pass"], true, "{v}");
            shas.push(self.git(&["rev-parse", "HEAD"]).trim().to_string());
        }
        (s(&p["slice"]).to_string(), shas)
    }
    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"]).trim().to_string()
    }
    fn porcelain(&self) -> String {
        self.git(&["status", "--porcelain"])
    }
    /// Every record file under `.ktesio/` with its text, sorted (the cache
    /// is rebuilt by every command).
    fn records(&self) -> Vec<(String, String)> {
        let mut v = Vec::new();
        let mut stack = vec![self.root().join(".ktesio")];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.ends_with("cache") {
                    continue;
                }
                if p.is_dir() {
                    stack.push(p);
                } else if let Ok(t) = std::fs::read_to_string(&p) {
                    v.push((p.to_string_lossy().into_owned(), t));
                }
            }
        }
        v.sort();
        v
    }
    fn exists(&self, rel: &str) -> bool {
        self.root().join(rel).exists()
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

/// The shas of a reply's `commits`.
fn listed(v: &Value) -> Vec<String> {
    v["commits"]
        .as_array()
        .map(|c| c.iter().map(|c| s(&c["sha"]).to_string()).collect())
        .unwrap_or_default()
}

/// int-j6y3t4#ac1: `plan --close` lists the slice's commits, newest first,
/// with sha, subject and task, and reverts nothing.
#[test]
fn close_lists_the_slice_commits_and_reverts_nothing() {
    let r = Repo::new("ac1");
    let (slice, shas) = r.built(3);
    // A commit outside the slice, on top: never listed.
    r.put("src/a.txt", "two\n");
    r.git(&["commit", "-qam", "chore: outside"]);
    let head = r.head();
    let out = r.ok(&["plan", "--close", &slice, "--json"], "");
    let newest_first: Vec<String> = shas.iter().rev().cloned().collect();
    assert_eq!(listed(&out), newest_first, "{out}");
    let first = &out["commits"][0];
    assert!(s(&first["subject"]).contains("Add d"), "{out}");
    assert!(s(&first["task"]).starts_with("tsk-"), "{out}");
    assert!(
        out["reverted"].as_array().is_none_or(Vec::is_empty),
        "{out}"
    );
    assert_eq!(out["status"], "closed", "{out}");
    assert_eq!(r.head(), head);
    for x in ["b", "c", "d"] {
        assert!(r.exists(&format!("src/{x}.txt")));
    }
    // Closing a closed slice is not a second close; the list still works.
    let again = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(listed(&again), newest_first, "{again}");
}

/// int-j6y3t4#ac1: at a terminal the commits print one per line, short sha
/// first.
#[test]
fn close_text_lists_one_commit_per_line() {
    let r = Repo::new("ac1text");
    let (slice, shas) = r.built(2);
    let o = r.run(&["plan", "--close", &slice], "");
    assert!(o.status.success());
    let text = String::from_utf8_lossy(&o.stdout);
    for (sha, x) in shas.iter().zip(["b", "c"]) {
        let line = text
            .lines()
            .find(|l| l.contains(&sha[..8]))
            .unwrap_or_else(|| panic!("{text}"));
        assert!(line.contains(&format!("Add {x}")), "{text}");
    }
}

/// int-j6y3t4#ac2: `--revert SHA` undoes exactly that commit in one new
/// commit with both trailers; the other commit and every `.ktesio/` record
/// stay.
#[test]
fn revert_undoes_only_the_named_commit() {
    let r = Repo::new("ac2");
    let (slice, shas) = r.built(2);
    let before = r.records();
    let count: usize = r
        .git(&["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap();
    // A prefix is enough.
    let out = r.ok(
        &[
            "plan",
            "--close",
            &slice,
            "--revert",
            &shas[0][..10],
            "--json",
        ],
        "",
    );
    assert_eq!(out["status"], "closed", "{out}");
    assert_eq!(out["reverted"], json!([shas[0]]), "{out}");
    // The reverted commit is no longer one of the slice's live commits.
    assert_eq!(listed(&out), [shas[1].clone()], "{out}");
    assert!(!r.exists("src/b.txt"));
    assert!(r.exists("src/c.txt"));
    let after: usize = r
        .git(&["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap();
    assert_eq!(after, count + 1);
    let msg = r.git(&["log", "-1", "--format=%B"]);
    assert!(msg.starts_with("Revert slice "), "{msg}");
    assert!(msg.contains(&format!("Ktesio-Slice: {slice}")), "{msg}");
    assert!(
        msg.contains(&format!("Ktesio-Reverted: {}", &shas[0][..12])),
        "{msg}"
    );
    assert_eq!(r.records(), before);
    assert!(
        r.git(&["status", "--porcelain", "--untracked-files=no"])
            .trim()
            .is_empty()
    );
}

/// int-j6y3t4#ac2: several `--revert` flags go back in one commit, newest
/// first.
#[test]
fn revert_takes_several_commits_in_one() {
    let r = Repo::new("ac2many");
    let (slice, shas) = r.built(3);
    let count: usize = r
        .git(&["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap();
    let out = r.ok(
        &[
            "plan", "--close", &slice, "--revert", &shas[0], "--revert", &shas[2], "--json",
        ],
        "",
    );
    assert_eq!(out["reverted"], json!([shas[2], shas[0]]), "{out}");
    assert!(!r.exists("src/b.txt") && !r.exists("src/d.txt") && r.exists("src/c.txt"));
    let after: usize = r
        .git(&["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap();
    assert_eq!(after, count + 1);
}

/// int-j6y3t4#ac3: a sha that is no commit of the slice, a dirty tree and a
/// revert that conflicts are refused, naming the cause; tree, index and
/// HEAD stay as they were.
#[test]
fn bad_reverts_are_refused_and_leave_everything_as_it_was() {
    let r = Repo::new("ac3");
    let (slice, shas) = r.built(2);
    let (other, other_shas) = {
        // A second slice, with its own commit.
        let p = r.ok(
            &["plan", "--json"],
            &json!({"intent": "int-aaaaaa", "tasks": [
                {"goal": "Add d", "files": ["src/d.txt"], "check": "test -f src/d.txt"}
            ]})
            .to_string(),
        );
        r.put("src/d.txt", "d\n");
        r.ok(
            &["verify", s(&p["tasks"][0]["id"]), "--commit", "--json"],
            "",
        );
        (s(&p["slice"]).to_string(), vec![r.head()])
    };
    assert_ne!(slice, other);
    let head = r.head();
    let state = r.porcelain();
    let same = |r: &Repo| {
        assert_eq!(r.head(), head);
        assert_eq!(r.porcelain(), state);
    };

    // Unknown, and of another slice.
    let err = r.refused(&["plan", "--close", &slice, "--revert", "deadbeefdead"]);
    assert!(err.contains("deadbeefdead"), "{err}");
    same(&r);
    let err = r.refused(&["plan", "--close", &slice, "--revert", &other_shas[0]]);
    assert!(err.contains(&other_shas[0][..12]), "{err}");
    assert!(err.contains("not a commit of slice"), "{err}");
    same(&r);

    // A conflict: the file changed after the slice, outside it.
    r.put("src/b.txt", "b, edited\n");
    r.git(&["commit", "-qam", "chore: edit b"]);
    let head2 = r.head();
    let err = r.refused(&["plan", "--close", &slice, "--revert", &shas[0]]);
    assert!(err.contains("git revert failed (conflict?)"), "{err}");
    assert_eq!(r.head(), head2);
    assert!(
        r.git(&["status", "--porcelain", "--untracked-files=no"])
            .trim()
            .is_empty()
    );
    assert_eq!(r.git(&["ls-files", "-u"]).trim(), "");
    assert_eq!(
        std::fs::read_to_string(r.root().join("src/b.txt")).unwrap(),
        "b, edited\n"
    );

    // A dirty tracked tree.
    r.put("src/a.txt", "dirty\n");
    let dirty = r.porcelain();
    let err = r.refused(&["plan", "--close", &slice, "--revert", &shas[1]]);
    assert!(err.contains("working tree has changes"), "{err}");
    assert_eq!(r.head(), head2);
    assert_eq!(r.porcelain(), dirty);

    // Nothing was closed by a refusal: the slice can still be closed.
    r.git(&["checkout", "--", "src/a.txt"]);
    let out = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(out["status"], "closed", "{out}");
}

/// int-j6y3t4#ac3: `--revert` without `--close` is a usage error.
#[test]
fn revert_needs_close() {
    let r = Repo::new("ac3close");
    let (_, shas) = r.built(1);
    let err = r.refused(&["plan", "--revert", &shas[0]]);
    assert!(err.contains("--close"), "{err}");
}

/// int-j6y3t4#ac4: close with revert works on a slice that is done, and on
/// one already closed.
#[test]
fn revert_works_on_a_done_slice() {
    let r = Repo::new("ac4");
    let (slice, shas) = r.built(2);
    let st = r.ok(&["status", "--json"], "");
    assert!(!s(&st["next"]["cmd"]).contains(&slice), "{st}");
    let out = r.ok(
        &["plan", "--close", &slice, "--revert", &shas[1], "--json"],
        "",
    );
    assert_eq!(out["reverted"], json!([shas[1]]), "{out}");
    assert!(!r.exists("src/c.txt") && r.exists("src/b.txt"));
    // Already closed: another revert from the list still works.
    let out = r.ok(
        &["plan", "--close", &slice, "--revert", &shas[0], "--json"],
        "",
    );
    assert_eq!(out["reverted"], json!([shas[0]]), "{out}");
    assert!(!r.exists("src/b.txt"));
}

/// int-j6y3t4#ac5: the reverted commits' work counts as wasted in `digest`.
#[test]
fn reverted_work_counts_as_wasted() {
    let r = Repo::new("ac5");
    let (slice, shas) = r.built(2);
    let d = r.ok(&["digest", "--since", "2020-01-01", "--json"], "");
    assert_eq!(d["wasted_share"].as_f64().unwrap_or(0.0), 0.0, "{d}");
    r.ok(
        &["plan", "--close", &slice, "--revert", &shas[0], "--json"],
        "",
    );
    let d = r.ok(&["digest", "--since", "2020-01-01", "--json"], "");
    assert!(d["wasted_share"].as_f64().unwrap() > 0.0, "{d}");
}

/// A commit made by hand for `slice`, outside verify: the trailer is all
/// that makes it the slice's.
fn hand_commit(r: &Repo, slice: &str, subject: &str) -> String {
    r.git(&["add", "-A"]);
    r.git(&[
        "commit",
        "-qm",
        &format!("{subject}\n\nKtesio-Slice: {slice}"),
    ]);
    r.head()
}

/// int-j6y3t4#ac3: a slice whose commits are on HEAD but not in
/// this store is refused before any git change.
#[test]
fn an_unknown_slice_is_refused_before_anything_is_reverted() {
    let r = Repo::new("unknown");
    r.put("src/x.txt", "x\n");
    let sha = hand_commit(&r, "slc-zzzzzz", "feat: made elsewhere");
    let err = r.refused(&["plan", "--close", "slc-zzzzzz", "--revert", &sha]);
    assert!(err.contains("unknown slice slc-zzzzzz"), "{err}");
    assert_eq!(r.head(), sha);
    assert!(r.exists("src/x.txt"));
    assert!(r.porcelain().trim().is_empty(), "{}", r.porcelain());
}

/// int-j6y3t4#ac2: a commit of the slice that deleted a record
/// leaves the record deleted after its revert, as at HEAD, in index and
/// tree; one it added stays out.
#[test]
fn a_record_the_reverted_commit_deleted_stays_deleted() {
    let r = Repo::new("deleted");
    let (slice, _) = r.built(1);
    let dec = ".ktesio/decisions/dec-zzzzzz.md";
    r.put(
        dec,
        "+++\nid = \"dec-zzzzzz\"\nkind = \"decision\"\ntitle = \"Old\"\ncreated = \"2026-12-01\"\n+++\n\nOld call.\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "chore: record a decision"]);
    // The slice commit deletes it, adds another record and some code.
    std::fs::remove_file(r.root().join(dec)).unwrap();
    let added = ".ktesio/decisions/dec-yyyyyy.md";
    r.put(
        added,
        "+++\nid = \"dec-yyyyyy\"\nkind = \"decision\"\ntitle = \"New\"\ncreated = \"2026-12-01\"\n+++\n\nNew call.\n",
    );
    r.put("src/q.txt", "q\n");
    let sha = hand_commit(&r, &slice, "feat: swap the decision");
    // Another record is added later on its own: it must survive too.
    let before = r.records();
    r.ok(&["plan", "--close", &slice, "--revert", &sha, "--json"], "");
    assert!(!r.exists("src/q.txt"));
    assert!(!r.exists(dec), "the deleted record came back");
    assert!(r.exists(added), "the added record went");
    assert_eq!(r.records(), before);
    assert_eq!(
        r.git(&["ls-files", ".ktesio/decisions"])
            .trim()
            .lines()
            .count(),
        1
    );
    assert!(r.git(&["ls-files", added]).contains("dec-yyyyyy"));
    assert!(r.porcelain().trim().is_empty(), "{}", r.porcelain());
    let files = r.git(&["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.trim(), "src/q.txt", "only code is in the revert");
}

/// int-j6y3t4#ac2: untracked `.ktesio/` files stay untracked and
/// out of a slice revert's commit.
#[test]
fn untracked_ktesio_files_stay_out_of_the_revert() {
    let r = Repo::new("untracked");
    let (slice, shas) = r.built(2);
    r.put(
        ".ktesio/decisions/dec-xxxxxx.md",
        "+++\nid = \"dec-xxxxxx\"\nkind = \"decision\"\ntitle = \"Draft\"\ncreated = \"2026-12-01\"\n+++\n\nNot committed.\n",
    );
    r.put(".ktesio/scratch.txt", "notes\n");
    r.ok(
        &["plan", "--close", &slice, "--revert", &shas[0], "--json"],
        "",
    );
    let st = r.git(&["status", "--porcelain", "--untracked-files=all"]);
    assert!(st.contains("?? .ktesio/decisions/dec-xxxxxx.md"), "{st}");
    assert!(st.contains("?? .ktesio/scratch.txt"), "{st}");
    let files = r.git(&["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.trim(), "src/b.txt", "{files}");
}

/// int-j6y3t4#ac2: `reject --revert` still commits its own
/// "Rejected:" decision, and nothing else untracked under `.ktesio/`.
#[test]
fn reject_revert_commits_only_its_own_decision() {
    let r = Repo::new("reject");
    let asm = r.ok(
        &[
            "record",
            "assumption",
            "--title",
            "Keep b flat",
            "--confidence",
            "0.9",
            "--leash",
            "3",
            "--json",
        ],
        "Assumed.",
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "chore: assumption"]);
    let p = r.ok(
        &["plan", "--json"],
        &json!({"intent": "int-aaaaaa", "tasks": [
            {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"}
        ], "calls": [
            {"text": "Keep b flat", "confidence": 0.9, "recommend": "Keep b flat"}
        ]})
        .to_string(),
    );
    r.put("src/b.txt", "b\n");
    r.ok(
        &["verify", s(&p["tasks"][0]["id"]), "--commit", "--json"],
        "",
    );
    r.put(".ktesio/scratch.txt", "notes\n");
    let out = r.ok(&["reject", &asm, "--revert", "--json"], "");
    assert_eq!(out["reverted"], true, "{out}");
    let dec = s(&out["path"]).to_string();
    assert!(dec.starts_with(".ktesio/decisions/"), "{out}");
    let files = r.git(&["show", "--name-only", "--format=", "HEAD"]);
    let files: Vec<&str> = files.lines().collect();
    assert!(files.contains(&dec.as_str()), "{files:?}");
    assert!(files.contains(&"src/b.txt"), "{files:?}");
    assert!(!files.iter().any(|f| f.contains("scratch")), "{files:?}");
    assert!(r.porcelain().contains("?? .ktesio/scratch.txt"));
}

/// int-j6y3t4#ac3: a hook that refuses the commit leaves tree, index
/// and HEAD as they were, with the hook's words in the error.
#[cfg(unix)]
#[test]
fn a_refusing_hook_leaves_nothing_staged() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new("hook");
    let (slice, shas) = r.built(2);
    let hook = r.root().join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho 'blocked by the hook' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let head = r.head();
    let err = r.refused(&["plan", "--close", &slice, "--revert", &shas[0]]);
    assert!(
        err.contains("git commit was refused: blocked by the hook"),
        "{err}"
    );
    assert!(!err.contains("a hook?"), "{err}");
    assert!(err.contains("blocked by the hook"), "{err}");
    assert!(!err.contains("conflict"), "{err}");
    assert_eq!(r.head(), head);
    assert!(r.exists("src/b.txt"));
    assert!(r.porcelain().trim().is_empty(), "{}", r.porcelain());
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]).trim(), "");
    assert!(!r.root().join(".git/REVERT_HEAD").exists());
    assert!(!r.root().join(".git/sequencer").exists());
}

/// int-j6y3t4#ac3: a revert, cherry-pick or merge the person has
/// not finished is never touched, and nothing is reverted over it.
#[test]
fn an_operation_in_progress_is_never_cancelled() {
    for (i, marker) in ["REVERT_HEAD", "CHERRY_PICK_HEAD", "MERGE_HEAD"]
        .iter()
        .enumerate()
    {
        let r = Repo::new(&format!("progress{i}"));
        let (slice, shas) = r.built(1);
        let path = r.root().join(".git").join(marker);
        std::fs::write(&path, format!("{}\n", r.head())).unwrap();
        let err = r.refused(&["plan", "--close", &slice, "--revert", &shas[0]]);
        assert!(err.contains("in progress"), "{marker}: {err}");
        assert!(path.exists(), "{marker} was cancelled");
        assert!(r.exists("src/b.txt"));
    }
    let r = Repo::new("progress-sequencer");
    let (slice, shas) = r.built(1);
    std::fs::create_dir_all(r.root().join(".git/sequencer")).unwrap();
    let err = r.refused(&["plan", "--close", &slice, "--revert", &shas[0]]);
    assert!(err.contains("in progress"), "{err}");
    assert!(r.root().join(".git/sequencer").is_dir());
}

/// int-j6y3t4#ac3: a commit a revert already names is no longer
/// listed, and naming it again says who reverted it.
#[test]
fn a_reverted_commit_is_not_listed_and_not_reverted_twice() {
    let r = Repo::new("twice");
    let (slice, shas) = r.built(2);
    r.ok(
        &["plan", "--close", &slice, "--revert", &shas[0], "--json"],
        "",
    );
    let reverter = r.head();
    let out = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert_eq!(listed(&out), [shas[1].clone()], "{out}");
    let head = r.head();
    let err = r.refused(&["plan", "--close", &slice, "--revert", &shas[0]]);
    assert!(
        err.contains(&format!("already reverted by {}", &reverter[..12])),
        "{err}"
    );
    assert_eq!(r.head(), head);
}

/// int-j6y3t4#ac2: a revert commit leaves records and review state as they
/// were: it is not slice work, so `status` still names the newest slice that
/// has some for review.
#[test]
fn a_revert_commit_does_not_make_status_name_its_slice() {
    let r = Repo::new("review");
    r.git(&["checkout", "-q", "-b", "feat/work"]);
    let (first, shas) = r.built(1);
    let p = r.ok(
        &["plan", "--json"],
        &json!({"intent": "int-aaaaaa", "tasks": [
            {"goal": "Add d", "files": ["src/d.txt"], "check": "test -f src/d.txt"}
        ]})
        .to_string(),
    );
    let second = s(&p["slice"]).to_string();
    r.put("src/d.txt", "d\n");
    r.ok(
        &["verify", s(&p["tasks"][0]["id"]), "--commit", "--json"],
        "",
    );
    assert_ne!(first, second);
    let st = r.ok(&["status", "--json"], "");
    assert_eq!(st["review"]["slice"], second.as_str(), "{st}");
    r.ok(
        &["plan", "--close", &first, "--revert", &shas[0], "--json"],
        "",
    );
    let st = r.ok(&["status", "--json"], "");
    assert_eq!(st["review"]["slice"], second.as_str(), "{st}");
}

/// int-j6y3t4#ac3: messages say what happened.
#[test]
fn errors_name_what_happened() {
    let r = Repo::new("errors");
    let (slice, shas) = r.built(1);
    let err = r.refused(&["plan", "--close", &slice, "--revert", "nonsense"]);
    assert!(
        err.contains("unknown or ambiguous commit nonsense"),
        "{err}"
    );
    let err = r.refused(&["plan", "--revert", &shas[0]]);
    assert!(err.contains("--revert needs --close SLICE"), "{err}");
    // `--revert --json` is a forgotten sha, not a sha that swallows --json.
    let err = r.refused(&["plan", "--close", &slice, "--revert", "--json"]);
    assert!(err.contains("--revert needs a value"), "{err}");
    // A commit that changes only `.ktesio/` has nothing to commit.
    r.put(
        ".ktesio/decisions/dec-wwwwww.md",
        "+++\nid = \"dec-wwwwww\"\nkind = \"decision\"\ntitle = \"Only a record\"\ncreated = \"2026-12-01\"\n+++\n\nx\n",
    );
    let sha = hand_commit(&r, &slice, "docs(records): only a record");
    let head = r.head();
    let err = r.refused(&["plan", "--close", &slice, "--revert", &sha]);
    assert!(err.contains("nothing to commit"), "{err}");
    assert!(!err.contains("conflict"), "{err}");
    assert_eq!(r.head(), head);
    assert!(r.porcelain().trim().is_empty(), "{}", r.porcelain());
}

/// int-j6y3t4#ac1: the MCP `plan` tool with `slice` and `close` lists
/// the commits too, and reverts nothing.
#[test]
fn mcp_plan_close_lists_the_commits() {
    let r = Repo::new("mcp");
    let (slice, shas) = r.built(2);
    let head = r.head();
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "plan",
        "arguments": {"slice": slice, "close": true}
    }});
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"claude-code"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_string(),
        call.to_string(),
    ]
    .join("\n");
    let o = r.run(&["mcp"], &input);
    assert!(o.status.success());
    let reply: Value =
        serde_json::from_str(String::from_utf8_lossy(&o.stdout).lines().last().unwrap()).unwrap();
    let out: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(out["status"], "closed", "{reply}");
    let newest_first: Vec<String> = shas.iter().rev().cloned().collect();
    assert_eq!(listed(&out), newest_first, "{out}");
    assert_eq!(r.head(), head);
}

/// int-j6y3t4#ac3: a hook that refuses `reject --revert`'s commit leaves
/// its new "Rejected:" decision on disk, untracked, with HEAD and the index
/// as they were.
#[cfg(unix)]
#[test]
fn a_refused_reject_revert_keeps_its_decision_file() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new("rejecthook");
    let asm = built_on_assumption(&r);
    let hook = r.root().join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho 'blocked by the hook' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let head = r.head();
    let err = r.refused(&["reject", &asm, "--revert"]);
    assert!(err.contains("git commit was refused"), "{err}");
    assert!(err.contains("blocked by the hook"), "{err}");
    assert_eq!(r.head(), head);
    assert_eq!(r.git(&["diff", "--cached", "--name-only"]).trim(), "");
    assert!(r.exists("src/b.txt"), "the code is back");
    let untracked = r.git(&[
        "ls-files",
        "--others",
        "--exclude-standard",
        ".ktesio/decisions",
    ]);
    let dec = untracked.trim();
    assert!(dec.starts_with(".ktesio/decisions/dec-"), "{untracked}");
    assert!(r.exists(dec), "the decision file was deleted");
    assert!(
        err.contains(&dec[".ktesio/decisions/".len()..dec.len() - 3]),
        "{err}"
    );
}

/// An assumption `asm-…` with one committed task built on it.
fn built_on_assumption(r: &Repo) -> String {
    let asm = r.ok(
        &[
            "record",
            "assumption",
            "--title",
            "Keep b flat",
            "--confidence",
            "0.9",
            "--leash",
            "3",
            "--json",
        ],
        "Assumed.",
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "chore: assumption"]);
    let p = r.ok(
        &["plan", "--json"],
        &json!({"intent": "int-aaaaaa", "tasks": [
            {"goal": "Add b", "files": ["src/b.txt"], "check": "test -f src/b.txt"}
        ], "calls": [
            {"text": "Keep b flat", "confidence": 0.9, "recommend": "Keep b flat"}
        ]})
        .to_string(),
    );
    r.put("src/b.txt", "b\n");
    r.ok(
        &["verify", s(&p["tasks"][0]["id"]), "--commit", "--json"],
        "",
    );
    asm
}

/// int-j6y3t4#ac3: a committed-then-untracked file that is ignored, which a
/// named commit touches, would be overwritten by the revert: refused.
#[test]
fn an_ignored_local_file_a_commit_touches_is_refused() {
    let r = Repo::new("ignored");
    r.put("secret.env", "KEY=1\n");
    r.git(&["add", "secret.env"]);
    r.git(&["commit", "-qm", "chore: add secret.env"]);
    let (slice, _) = r.built(1);
    r.put("secret.env", "KEY=2\n");
    let sha = hand_commit(&r, &slice, "feat: change secret.env");
    // Untrack it and ignore it: the file stays on disk, ignored.
    r.git(&["rm", "--cached", "-q", "secret.env"]);
    r.put(".gitignore", "secret.env\n");
    r.git(&["add", ".gitignore"]);
    r.git(&["commit", "-qm", "chore: ignore secret.env"]);
    let head = r.head();
    let err = r.refused(&["plan", "--close", &slice, "--revert", &sha]);
    assert!(err.contains("secret.env"), "{err}");
    assert!(err.contains("ignored"), "{err}");
    assert_eq!(r.head(), head);
    assert_eq!(
        std::fs::read_to_string(r.root().join("secret.env")).unwrap(),
        "KEY=2\n"
    );
}

/// int-j6y3t4#ac3: a merge commit is refused before reverting, with the
/// way to do it by hand.
#[test]
fn a_merge_commit_is_refused_before_reverting() {
    let r = Repo::new("merge");
    let (slice, _) = r.built(1);
    let base = r.head();
    r.git(&["checkout", "-q", "-b", "side"]);
    r.put("src/side.txt", "s\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "chore: side"]);
    r.git(&["checkout", "-q", "-"]);
    r.put("src/main.txt", "m\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "chore: main"]);
    r.git(&[
        "merge",
        "--no-ff",
        "-q",
        "-m",
        &format!("Merge side\n\nKtesio-Slice: {slice}"),
        "side",
    ]);
    let merge = r.head();
    assert_ne!(merge, base);
    let err = r.refused(&["plan", "--close", &slice, "--revert", &merge]);
    assert!(
        err.contains("is a merge commit; revert it by hand with -m"),
        "{err}"
    );
    assert_eq!(r.head(), merge);
    assert!(r.porcelain().trim().is_empty(), "{}", r.porcelain());
}

/// int-j6y3t4#ac3: a `reject --revert` commit names the commits it undid in
/// `Ktesio-Reverted:`, so `plan --close` stops listing them.
#[test]
fn reject_revert_names_what_it_reverted() {
    let r = Repo::new("rejecttrailer");
    let asm = built_on_assumption(&r);
    let built = r.head();
    let body = r.git(&["log", "-1", "--format=%B"]);
    let slice = body
        .lines()
        .find_map(|l| l.strip_prefix("Ktesio-Slice: "))
        .unwrap()
        .to_string();
    let out = r.ok(&["reject", &asm, "--revert", "--json"], "");
    assert_eq!(out["reverted"], true, "{out}");
    let msg = r.git(&["log", "-1", "--format=%B"]);
    let lines: Vec<&str> = msg.lines().filter(|l| l.starts_with("Ktesio-")).collect();
    assert!(lines[0].starts_with("Ktesio-Rejected: "), "{msg}");
    assert!(lines[1].starts_with("Ktesio-Decision: "), "{msg}");
    assert_eq!(
        lines[2],
        format!("Ktesio-Reverted: {}", &built[..12]),
        "{msg}"
    );
    let listing = r.ok(&["plan", "--close", &slice, "--json"], "");
    assert!(listed(&listing).is_empty(), "{listing}");
}
