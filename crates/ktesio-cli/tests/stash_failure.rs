//! Exercise the real run loop and Git, failing just the requested stash operation.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

const GIT: &str = r#"#!/bin/sh
# ktb calls git -C <root> ...
REAL_GIT=/usr/bin/git
case "$FAULT:$3:$4" in
  push:stash:push) echo "fatal: cannot push stash" >&2; exit 1 ;;
  lookup:stash:list) echo "fatal: cannot read stash" >&2; exit 1 ;;
  stale:stash:list|buried:stash:list) cat "$HOME/old"; exit ;;
  wrong:stash:list) "$REAL_GIT" "$@" | sed 's/ktb: stopped/ktb: unrelated/'; exit ;;
  malformed:stash:list) "$REAL_GIT" "$@" | sed 's/^[^ ]*/bad/'; exit ;;
  silent:stash:push) exit 0 ;;
  partial:stash:push) "$REAL_GIT" "$@" && touch "$2/leftover"; exit ;;
esac
exec "$REAL_GIT" "$@"
"#;

const HOST: &str = r#"#!/bin/sh
cat >/dev/null
case "$KTESIO_TASK_IDX" in
  0)
    if [ ! -f "$HOME/clean" ]; then echo A >> shared; fi
    if [ -f "$HOME/replan" ]; then ktb plan --json < "$HOME/replan" > "$HOME/replanned"; fi ;;
  1) echo B >> shared; touch "$HOME/ran-b" ;;
  *)
    echo session >> "$HOME/sessions"
    if [ -f "$HOME/nested" ]; then
      ktb run "$(cat "$HOME/nested")" --json > "$HOME/reply"
    elif [ "$(wc -l < "$HOME/sessions")" -eq 1 ]; then
      echo session >> shared
      echo 'ktesio-usage: 100 0.25'
      sleep 30
    fi ;;
esac
echo 'ktesio-usage: 100 0.25'
"#;

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn reply(o: Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{o:?}"))
}

impl Repo {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(ktesio_model::new_id("stash-test"));
        std::fs::create_dir(&dir).unwrap();
        let r = Self(dir);
        std::fs::create_dir(r.root()).unwrap();
        exe::write_exe(r.0.join("git"), GIT);
        exe::write_exe(r.0.join("host"), HOST);
        r.git(&["init", "-q"]);
        r.git(&["config", "commit.gpgSign", "false"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        std::fs::write(r.root().join("shared"), "base\n").unwrap();
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        r.commit();
        r.ktb(&["init", "--host", "claude"], "");
        std::fs::write(
            r.root().join("ktesio.toml"),
            "[index]\nmodel = \"off\"\n[run]\ncmd = \"host\"\n",
        )
        .unwrap();
        r.commit();
        r
    }

    fn root(&self) -> PathBuf {
        self.0.join("repo")
    }

    fn isolated(&self, program: &str) -> Command {
        let mut c = Command::new(program);
        c.env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .current_dir(self.root())
            .env("HOME", &self.0)
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        c
    }

    fn git(&self, args: &[&str]) -> String {
        let o = self.isolated("/usr/bin/git").args(args).output().unwrap();
        assert!(o.status.success(), "{args:?} {o:?}");
        String::from_utf8(o.stdout).unwrap()
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "setup"]);
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let bin = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        let mut c = self.isolated(env!("CARGO_BIN_EXE_ktb"));
        c.args(args)
            .arg("--json")
            .env(
                "PATH",
                format!("{}:{}:/usr/bin:/bin", self.0.display(), bin.display()),
            )
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }

    fn ktb(&self, args: &[&str], input: &str) -> Value {
        let mut child = self.cmd(args).stdin(Stdio::piped()).spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(o.status.success(), "{args:?} {o:?}");
        reply(o)
    }

    fn plan(&self, remove: bool) -> (String, String) {
        let mut b = json!({"goal":"independent B", "files":["shared"], "check":"grep B shared"});
        let p = self.ktb(
            &["plan"],
            &json!({"tasks":[
                {"goal":"stop A", "files":["shared"], "check":"false"}, b
            ]})
            .to_string(),
        );
        if remove {
            b["id"] = p["tasks"][1]["id"].clone();
            std::fs::write(
                self.0.join("replan"),
                json!({"slice":p["slice"], "tasks":[b]}).to_string(),
            )
            .unwrap();
        }
        (
            p["slice"].as_str().unwrap().into(),
            p["tasks"][0]["id"].as_str().unwrap().into(),
        )
    }

    fn old_stash(&self, msg: &str) -> String {
        std::fs::write(self.root().join("shared"), "older work\n").unwrap();
        self.git(&["stash", "push", "-m", msg]);
        std::fs::write(
            self.0.join("old"),
            self.git(&["stash", "list", "-1", "--format=%H %s"]),
        )
        .unwrap();
        self.git(&["rev-parse", "refs/stash"]).trim().into()
    }

    fn intent(&self) -> String {
        let i = self.ktb(
            &["record", "intent", "--title", "work"],
            "ac1: finish work\n",
        );
        self.commit();
        i["id"].as_str().unwrap().into()
    }
}

fn recovery(v: &Value, id: &str) {
    assert_eq!(v["pass"], false, "{v}");
    let reason = v["stopped"].as_str().unwrap_or_default();
    for s in [id, "git status", "git stash list"] {
        assert!(reason.contains(s), "{v}");
    }
    assert!(!reason.contains("stashed below"), "{v}");
}

fn failed_save(fault: &str, remove: bool) {
    let r = Repo::new();
    let (slice, a) = r.plan(remove);
    let old = r.old_stash(&format!("ktb: stopped {a}"));
    if fault == "buried" {
        // Keep the stale list output, but make the pre-push tip a different save.
        std::fs::write(r.root().join("shared"), "unrelated work\n").unwrap();
        r.git(&["stash", "push", "-m", "unrelated"]);
        assert_eq!(r.git(&["rev-parse", "stash@{1}"]).trim(), old);
    }
    let o = r
        .cmd(&["run", &slice])
        .env("FAULT", fault)
        .output()
        .unwrap();
    let code = o.status.code();
    let v = reply(o);
    assert_eq!(r.git(&["show", "HEAD:shared"]), "base\n", "{v}");
    assert!(!r.0.join("ran-b").exists(), "{v}");
    assert_eq!(code, Some(1), "{v}");
    assert_eq!(
        v["tasks"][0]["status"],
        if remove { "removed" } else { "stopped" },
        "{v}"
    );
    assert!(v["tasks"][0].get("stash").is_none(), "{v}");
    recovery(&v, &a);
    if fault == "push" || fault == "lookup" {
        assert!(
            v["stopped"].as_str().unwrap().contains("fatal: cannot"),
            "{v}"
        );
        // The same recovery instructions apply on either side of the save.
        let top = r.git(&["rev-parse", "refs/stash"]);
        let work = std::fs::read_to_string(r.root().join("shared")).unwrap();
        if fault == "push" {
            assert_eq!(top.trim(), old);
            assert!(work.contains("A\n"));
        } else {
            assert_ne!(top.trim(), old);
            assert_eq!(work, "base\n");
            assert!(r.git(&["show", "refs/stash:shared"]).contains("A\n"));
        }
    }
}

/// int-we32nk#ac1: B appends to the same tracked path and would commit A's edits.
#[test]
fn push_failure_stops_before_b() {
    failed_save("push", false);
}

/// int-we32nk#ac1: Git may have saved and cleared the tree before lookup failed.
#[test]
fn lookup_failure_stops_before_b() {
    failed_save("lookup", false);
}

/// int-we32nk#ac1, int-we32nk#ac2: a matching stash below the previous tip is still stale.
#[test]
fn older_match_below_unrelated_tip_stops_before_b() {
    failed_save("buried", false);
}

/// int-we32nk#ac1: a re-plan drops A while its agent runs and keeps B.
#[test]
fn removed_task_still_needs_a_confirmed_save() {
    failed_save("push", true);
    failed_save("lookup", true);
}

/// int-we32nk#ac1, int-we32nk#ac2: a matching old subject cannot prove a new save.
#[test]
fn uncertain_save_stops_before_b() {
    for fault in ["stale", "wrong", "malformed", "silent", "partial"] {
        failed_save(fault, false);
    }
}

/// int-we32nk#ac2: a clean stop claims nothing. A dirty one reports its own SHA.
#[test]
fn clean_and_saved_stops_let_b_commit_only_its_work() {
    for clean in [true, false] {
        let r = Repo::new();
        let (slice, a) = r.plan(false);
        let old = r.old_stash(&format!("ktb: stopped {a}"));
        if clean {
            std::fs::write(r.0.join("clean"), "").unwrap();
        }
        let v = reply(r.cmd(&["run", &slice]).output().unwrap());
        assert_eq!(v["tasks"][1]["status"], "done", "{v}");
        assert_eq!(r.git(&["show", "HEAD:shared"]), "base\nB\n", "{v}");
        let top = r.git(&["rev-parse", "refs/stash"]);
        if clean {
            assert!(v["tasks"][0].get("stash").is_none(), "{v}");
            assert_eq!(top.trim(), old);
        } else {
            assert_ne!(top.trim(), old);
            assert_eq!(v["tasks"][0]["stash"], top.trim(), "{v}");
            assert!(r.git(&["show", "refs/stash:shared"]).contains("A\n"));
        }
    }
}

fn cap_failure(answer: &str, fault: &str) {
    let r = Repo::new();
    let part = r.intent();
    r.old_stash(&format!("ktb: stopped {part} at the cap"));
    let child = r
        .cmd(&["run", "--intent", &part, "--max-tokens", "50"])
        .env("FAULT", fault)
        .spawn()
        .unwrap();
    let db = Connection::open(r.root().join(".ktesio/cache/index.db")).unwrap();
    let ask = || {
        db.query_row("SELECT ask FROM goal_runs", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap_or_default()
    };
    let wait = |state: &str| {
        for _ in 0..200 {
            if ask() == state {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("no {state} question");
    };
    wait("asking");
    if answer == "redo" {
        r.ktb(&["run", "--answer", "pause"], "");
        wait("paused");
    }
    r.ktb(&["run", "--answer", answer], "");
    let v = reply(child.wait_with_output().unwrap());
    assert_eq!(
        std::fs::read_to_string(r.0.join("sessions")).unwrap(),
        "session\n",
        "{v}"
    );
    assert_ne!(ask(), "kept", "{v}");
    assert!(v.get("stashes").is_none(), "{v}");
    recovery(&v, &part);
}

/// int-we32nk#ac3: an unconfirmed redo must never grant the cap override.
#[test]
fn redo_lookup_failure_stops_the_goal() {
    cap_failure("redo", "lookup");
}

/// int-we32nk#ac3: kill must report uncertainty even with an older matching stash.
#[test]
fn kill_push_failure_reports_recovery() {
    cap_failure("kill", "push");
}

/// int-we32nk#ac1: a goal must see a failed save even when its host ignores the reply.
#[test]
fn nested_failure_reaches_goal() {
    let r = Repo::new();
    let part = r.intent();
    let (slice, a) = r.plan(false);
    std::fs::write(r.0.join("nested"), slice).unwrap();
    let v = reply(
        r.cmd(&["run", "--intent", &part, "--max-tokens", "5000"])
            .env("FAULT", "push")
            .output()
            .unwrap(),
    );
    recovery(&v, &a);
}

/// int-we32nk#ac2: a nested save reaches the goal without older matching stashes.
#[test]
fn nested_save_reports_only_its_own_sha() {
    let r = Repo::new();
    let part = r.intent();
    let (slice, a) = r.plan(false);
    let msg = format!("ktb: stopped {a}");
    let old = r.old_stash(&msg);
    std::fs::write(r.0.join("nested"), slice).unwrap();
    let v = reply(
        r.cmd(&["run", "--intent", &part, "--max-tokens", "5000"])
            .output()
            .unwrap(),
    );
    let new = r.git(&["rev-parse", "refs/stash"]);
    assert_ne!(new.trim(), old, "{v}");
    assert_eq!(
        v["stashes"],
        json!([format!("{} {msg}", new.trim())]),
        "{v}"
    );
}
