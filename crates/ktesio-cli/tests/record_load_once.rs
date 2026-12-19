//! One command parses each record file once (int-07akh7): `Repo::load`
//! keeps what it parsed while a kind's folder lists the same files the
//! same way, and reads again what changed or what the listing cannot vouch
//! for.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use ktesio_model::{Kind, RecordArgs, Repo};
use serde_json::{Value, json};

struct Dir(PathBuf);

impl Dir {
    /// A folder with `ktesio.toml` and one intent, `int-aaaaaa`, titled
    /// "Work A".
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("ktesio-load-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join(".ktesio/intents")).unwrap();
        fs::create_dir_all(d.join("home")).unwrap();
        fs::write(d.join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        let dir = Dir(d);
        dir.intent("Work A");
        dir
    }
    fn file(&self) -> PathBuf {
        self.0.join(".ktesio/intents/int-aaaaaa.md")
    }
    /// Write `int-aaaaaa` with `title`.
    fn intent(&self, title: &str) {
        fs::write(
            self.file(),
            format!("+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"{title}\"\ncreated = \"2026-12-01\"\n+++\n\nWhy.\nac1: it works\n"),
        )
        .unwrap();
    }
    fn set_modified(&self, at: SystemTime) {
        File::options()
            .write(true)
            .open(self.file())
            .unwrap()
            .set_modified(at)
            .unwrap();
    }
    /// Rewrite `int-aaaaaa` in place with `title` (as long as the old one)
    /// and give it back its modified time.
    fn swap_same_size(&self, title: &str) {
        let at = fs::metadata(self.file()).unwrap().modified().unwrap();
        let len = fs::metadata(self.file()).unwrap().len();
        self.intent(title);
        assert_eq!(fs::metadata(self.file()).unwrap().len(), len);
        self.set_modified(at);
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn titles(repo: &Repo, kinds: &[Kind]) -> Vec<String> {
    repo.load(kinds)
        .unwrap()
        .0
        .into_iter()
        .map(|r| r.meta.title)
        .collect()
}

/// A whole second this many seconds before now.
fn whole_seconds_ago(s: u64) -> SystemTime {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(now - s)
}

#[test]
fn a_second_load_of_an_unchanged_folder_parses_no_file() {
    // int-07akh7#ac1: what a folder lists the same way is not parsed again;
    // a clone shares it, and a load of all kinds reuses one of a kind.
    let d = Dir::new("once");
    let repo = Repo::new(&d.0);
    assert_eq!(titles(&repo, &[Kind::Intent]), ["Work A"]);
    assert_eq!(repo.parsed(), 1);
    assert_eq!(titles(&repo, &[Kind::Intent]), ["Work A"]);
    assert_eq!(titles(&repo.clone(), &Kind::ALL), ["Work A"]);
    // Asking for a kind twice lists it once.
    assert_eq!(titles(&repo, &[Kind::Intent, Kind::Intent]), ["Work A"]);
    assert_eq!(repo.parsed(), 1, "parsed once");
    // A fresh Repo reuses the on-disk record cache.
    let other = Repo::new(&d.0);
    assert_eq!(titles(&other, &Kind::ALL), ["Work A"]);
    assert_eq!((repo.parsed(), other.parsed()), (1, 0));
}

#[test]
fn a_record_written_here_parses_only_itself() {
    // int-07akh7#ac2: `record` adds a file, which changes its kind's
    // listing; the other kinds are not parsed again.
    let d = Dir::new("create");
    let repo = Repo::new(&d.0);
    assert_eq!(titles(&repo, &Kind::ALL), ["Work A"]);
    ktesio_model::record(
        &repo,
        RecordArgs {
            kind: Kind::Decision,
            title: "Use one table".into(),
            body: "Because.".into(),
            ..RecordArgs::default()
        },
    )
    .unwrap();
    let before = repo.parsed();
    let mut all = titles(&repo, &Kind::ALL);
    all.sort();
    assert_eq!(all, ["Use one table", "Work A"]);
    assert_eq!(repo.parsed(), before + 1, "only the new decision");
}

#[test]
fn what_changed_is_read_again() {
    // int-07akh7#ac2: an added, removed or rewritten file is seen.
    let d = Dir::new("changes");
    let repo = Repo::new(&d.0);
    assert_eq!(titles(&repo, &Kind::ALL), ["Work A"]);
    // Another size.
    d.intent("Work A, longer");
    assert_eq!(titles(&repo, &Kind::ALL), ["Work A, longer"]);
    // The same size, another modified time.
    d.intent("Work C, longer");
    d.set_modified(SystemTime::now() + Duration::from_secs(5));
    assert_eq!(titles(&repo, &Kind::ALL), ["Work C, longer"]);
    // Written by someone else.
    fs::create_dir_all(d.0.join(".ktesio/decisions")).unwrap();
    fs::write(
        d.0.join(".ktesio/decisions/dec-bbbbbb.md"),
        "+++\nid = \"dec-bbbbbb\"\nkind = \"decision\"\ntitle = \"From elsewhere\"\ncreated = \"2026-12-01\"\n+++\n\nBody.\n",
    )
    .unwrap();
    assert_eq!(titles(&repo, &[Kind::Decision]), ["From elsewhere"]);
    // Removed.
    fs::remove_file(d.0.join(".ktesio/decisions/dec-bbbbbb.md")).unwrap();
    assert!(titles(&repo, &[Kind::Decision]).is_empty());
    fs::remove_file(d.file()).unwrap();
    assert!(titles(&repo, &[Kind::Intent]).is_empty());
    // A broken file is reported, and again once fixed.
    fs::write(d.file(), "not a record\n").unwrap();
    let (ok, bad) = repo.load(&[Kind::Intent]).unwrap();
    assert!(ok.is_empty() && bad.len() == 1, "{bad:?}");
    d.intent("Work D");
    let (ok, bad) = repo.load(&[Kind::Intent]).unwrap();
    assert!(ok.len() == 1 && bad.is_empty(), "{bad:?}");
}

#[cfg(unix)]
#[test]
fn a_same_size_edit_that_keeps_the_modified_time_is_seen() {
    // int-07akh7#ac2: on unix the change time and inode are in the
    // listing, and every write moves the change time.
    let d = Dir::new("ctime");
    d.set_modified(whole_seconds_ago(60));
    let repo = Repo::new(&d.0);
    assert_eq!(titles(&repo, &Kind::ALL), ["Work A"]);
    d.swap_same_size("Work B");
    assert_eq!(titles(&repo, &Kind::ALL), ["Work B"]);
}

#[test]
fn a_whole_second_time_this_recent_is_parsed_every_load() {
    // int-07akh7#ac5: a file system with whole-second times can hide an
    // edit within that second, so such a file is trusted only once it is
    // two seconds old.
    let d = Dir::new("racy");
    d.set_modified(whole_seconds_ago(0));
    let repo = Repo::new(&d.0);
    titles(&repo, &Kind::ALL);
    titles(&repo, &Kind::ALL);
    assert_eq!(repo.parsed(), 2, "not trusted while racy");
    d.set_modified(whole_seconds_ago(60));
    titles(&repo, &Kind::ALL);
    titles(&repo, &Kind::ALL);
    assert_eq!(repo.parsed(), 3, "trusted once old");
}

#[cfg(unix)]
#[test]
fn a_symlinked_record_is_parsed_every_load_and_a_dangling_one_is_said() {
    // int-07akh7#ac5: a link's target can change without its listing.
    let d = Dir::new("link");
    d.set_modified(whole_seconds_ago(60));
    fs::create_dir_all(d.0.join("keep")).unwrap();
    fs::rename(d.file(), d.0.join("keep/a.md")).unwrap();
    std::os::unix::fs::symlink(d.0.join("keep/a.md"), d.file()).unwrap();
    let repo = Repo::new(&d.0);
    assert_eq!(titles(&repo, &Kind::ALL), ["Work A"]);
    assert_eq!(titles(&repo, &Kind::ALL), ["Work A"]);
    assert_eq!(repo.parsed(), 2, "a link is not trusted");
    fs::remove_file(d.0.join("keep/a.md")).unwrap();
    let (ok, bad) = repo.load(&[Kind::Intent]).unwrap();
    assert!(ok.is_empty(), "{ok:?}");
    assert!(
        bad.len() == 1
            && bad[0].0 == ".ktesio/intents/int-aaaaaa.md"
            && bad[0].1.contains("a link to nothing"),
        "{bad:?}"
    );
}

#[test]
fn forget_parses_every_file_again() {
    // int-07akh7#ac3: `forget` drops what was kept.
    let d = Dir::new("forget");
    d.set_modified(whole_seconds_ago(60));
    let repo = Repo::new(&d.0);
    titles(&repo, &Kind::ALL);
    repo.forget();
    titles(&repo, &Kind::ALL);
    assert_eq!(repo.parsed(), 2);
}

#[test]
fn each_mcp_call_reads_the_records_as_they_are() {
    // int-07akh7#ac3: a record edited between two calls of one session is
    // seen.
    let d = Dir::new("mcp");
    let bin = env!("CARGO_BIN_EXE_ktb");
    let mut child = Command::new(bin)
        .arg("mcp")
        .current_dir(&d.0)
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
        .env("HOME", d.0.join("home"))
        .env("KTESIO_APPS_DIR", &d.0)
        .env(
            "PATH",
            format!(
                "{}:{}",
                Path::new(bin).parent().unwrap().display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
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
    let recall = |v: Value| -> String {
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    call(1, "initialize", json!({}));
    let args = json!({"name": "recall", "arguments": {"kind": "intent"}});
    let first = recall(call(2, "tools/call", args.clone()));
    assert!(first.contains("Work A"), "{first}");
    d.swap_same_size("Work B");
    let second = recall(call(3, "tools/call", args));
    let _ = child.kill();
    let _ = child.wait();
    assert!(second.contains("Work B"), "{second}");
}

#[test]
fn a_repo_prints_its_root_only() {
    // A Repo's Debug form leaves the kept records out.
    let d = Dir::new("debug");
    let repo = Repo::new(&d.0);
    titles(&repo, &Kind::ALL);
    let shown = format!("{repo:?}");
    assert!(
        shown.contains("root") && !shown.contains("Work A"),
        "{shown}"
    );
}
