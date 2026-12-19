//! An unchanged check task needs a passing check, even when nothing blocks it.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use ktesio_store::rusqlite::Connection;
use serde_json::{Value, json};

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    fn new(verify: &str) -> Self {
        let dir = std::env::temp_dir().join(ktesio_model::new_id("ktb-evidence"));
        fs::create_dir(&dir).unwrap();
        let r = Self(dir);
        fs::create_dir(r.0.join("home")).unwrap();
        fs::create_dir_all(r.0.join("repo/.ktesio")).unwrap();
        r.git(&["init", "-q"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        fs::write(r.0.join("repo/.gitignore"), ".ktesio/cache/\n").unwrap();
        fs::write(r.0.join("repo/a.txt"), "one\n").unwrap();
        let config = format!(
            "[index]\nmodel = 'off'\n\
             [run]\ncmd = 'cat >/dev/null && echo attempt >> ../calls'\n\
             [verify]\n{verify}\n"
        );
        fs::write(r.0.join("repo/ktesio.toml"), config).unwrap();
        r.commit();
        r
    }

    fn command(&self, bin: &str) -> Command {
        let mut c = Command::new(bin);
        c.current_dir(self.0.join("repo"))
            .env_clear()
            .env("HOME", self.0.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.0.join("home/.gitconfig"))
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("KTESIO_APPS_DIR", self.0.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)));
        c
    }

    fn git(&self, args: &[&str]) -> String {
        let o = self.command("git").args(args).output().unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
        String::from_utf8(o.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "setup"]);
    }

    fn ktb(&self, args: &[&str], input: &str, code: i32) -> Value {
        let mut child = self
            .command(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(code), "{args:?}: {o:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    }

    fn plan(&self, check: &str) -> (String, String) {
        let p = self.ktb(
            &["plan"],
            &json!({"tasks":[{
                "goal":"Check the file", "kind":"check", "files":["a.txt"], "check":check
            }]})
            .to_string(),
            0,
        );
        (
            p["slice"].as_str().unwrap().into(),
            p["tasks"][0]["id"].as_str().unwrap().into(),
        )
    }

    fn control(&self, check: &str, severity: &str) {
        self.ktb(
            &[
                "record",
                "control",
                "--title",
                "File exists",
                "--path",
                "a.txt",
                "--check",
                check,
                "--severity",
                severity,
            ],
            "Check the file.",
            0,
        );
        self.commit();
    }

    fn assert_state(&self, id: &str, task: &str, slice: &str) {
        let db = Connection::open(self.0.join("repo/.ktesio/cache/index.db")).unwrap();
        let (status, attempts, parent, outcomes, passes): (String, i64, String, i64, i64) = db
            .query_row(
                "SELECT t.status, t.attempts, s.status, count(o.id), sum(o.pass)
                 FROM tasks t JOIN slices s ON t.slice=s.id JOIN outcomes o ON o.task=t.id
                 WHERE t.id=?1 GROUP BY t.id",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(status, task);
        assert_eq!(parent, slice);
        assert_eq!(attempts, 1);
        if task == "stopped" {
            assert_eq!((outcomes, passes), (1, 0));
        } else {
            assert_eq!(passes, 1);
        }
    }

    fn stop(&self, id: &str) -> Value {
        let head = self.git(&["rev-parse", "HEAD"]);
        let v = self.ktb(&["verify", id, "--commit"], "", 1);
        assert_eq!(v["pass"], false, "{v}");
        assert_eq!(v["next"], "stop", "{v}");
        let failure = v["failure"].as_str().unwrap();
        for expected in [
            "stopped",
            "ktb plan",
            "amend",
            id,
            "no applicable check passed",
        ] {
            assert!(failure.contains(expected), "{v}");
        }
        assert!(v["sha"].is_null() && v["tier"].is_null(), "{v}");
        assert_eq!(self.git(&["rev-parse", "HEAD"]), head);
        self.assert_state(id, "stopped", "open");
        v
    }

    fn done(&self, id: &str) -> Value {
        let head = self.git(&["rev-parse", "HEAD"]);
        let v = self.ktb(&["verify", id, "--commit"], "", 0);
        assert_eq!(v["next"], "done", "{v}");
        assert_eq!(v["pass"], true, "{v}");
        assert!(v["sha"].is_null(), "{v}");
        assert_eq!(self.git(&["rev-parse", "HEAD"]), head);
        self.assert_state(id, "done", "done");
        v
    }
}

// int-z0kj3r#ac1, int-z0kj3r#ac2
#[test]
fn no_detected_command_stops_until_amended() {
    let r = Repo::new("");
    let (slice, id) = r.plan("  ");
    let v = r.stop(&id);
    assert_eq!(v["ran"], json!([]));
    assert!(v["failure"].as_str().unwrap().contains(&slice), "{v}");
    let amend = json!({"slice":slice,"amend":true,"tasks":[{"id":id,"check":"test -s a.txt"}]});
    r.ktb(&["plan"], &amend.to_string(), 0);
    assert_eq!(r.done(&id)["ran"][0]["ok"], true);
}

// int-z0kj3r#ac1
#[test]
fn empty_check_does_not_buy_another_host_attempt() {
    let r = Repo::new("detect = false");
    let (slice, id) = r.plan("");
    let v = r.ktb(&["run", &slice], "", 1);
    let task = &v["tasks"][0];
    assert_eq!(task["status"], "stopped", "{v}");
    assert_eq!(task["attempts"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(fs::read_to_string(r.0.join("calls")).unwrap(), "attempt\n");
    r.assert_state(&id, "stopped", "stopped");
}

// int-z0kj3r#ac1
#[test]
fn shell_no_op_is_not_evidence() {
    for check in [":", "true", "exit 0", "# pending"] {
        let r = Repo::new("detect = false");
        let (_, id) = r.plan(check);
        r.stop(&id);
    }
}

// int-z0kj3r#ac1
#[test]
fn failed_warning_alone_is_not_a_pass() {
    let r = Repo::new("detect = false");
    r.control("test -f missing", "warn");
    let (_, id) = r.plan("");
    let v = r.stop(&id);
    assert_eq!(v["ran"][0]["ok"], false, "{v}");
    assert!(v["flags"].to_string().contains("(warn)"), "{v}");
}

// int-z0kj3r#ac2
#[test]
fn passing_control_is_enough() {
    let r = Repo::new("detect = false");
    r.control("test -s a.txt", "error");
    let (_, id) = r.plan("");
    let v = r.done(&id);
    assert!(
        v["ran"][0]["why"].as_str().unwrap().starts_with("control "),
        "{v}"
    );
}

// int-z0kj3r#ac2
#[test]
fn a_blocking_failure_keeps_its_normal_retry() {
    let r = Repo::new("detect = false");
    let (_, id) = r.plan("test -f missing");
    let v = r.ktb(&["verify", &id], "", 1);
    assert_eq!(v["next"], "retry", "{v}");
    assert!(
        v["failure"].as_str().unwrap().contains("test -f missing"),
        "{v}"
    );
}

// int-z0kj3r#ac2
#[test]
fn configured_check_counts_even_when_cached_and_a_warning_fails() {
    let r = Repo::new("commands = ['test -s a.txt']");
    r.control("test -f missing", "warn");
    for cached in [false, true] {
        let (_, id) = r.plan("");
        let v = r.done(&id);
        assert_eq!(
            v["ran"][0]["cached"].as_bool().unwrap_or(false),
            cached,
            "{v}"
        );
        assert_eq!(v["ran"][1]["ok"], false, "{v}");
    }
}

// int-z0kj3r#ac2
#[test]
fn changed_check_task_can_commit_without_commands() {
    let r = Repo::new("detect = false");
    let (_, id) = r.plan("");
    fs::write(r.0.join("repo/a.txt"), "two\n").unwrap();
    let v = r.ktb(&["verify", &id, "--commit"], "", 0);
    assert_eq!(v["ran"], json!([]));
    assert_eq!(v["sha"], r.git(&["rev-parse", "HEAD"]));
    assert_eq!(r.git(&["show", "HEAD:a.txt"]), "two");
}
