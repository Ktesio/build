//! A host CLI that does not know a flag ktb passes is named as that, not as
//! a host that is down, and `status` does not lead back to the same failure
//! (int-7kc2k6). The stand-ins print what the real CLIs printed for an
//! unknown flag or value, on the same stream and with the same exit code.
#![cfg(unix)]

#[path = "support/exe.rs"]
mod exe;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::Value;

/// Host, exit code, stdout, stderr and the line ktb must name. Taken on
/// 2026-12-16 from Claude Code 2.1.346, Codex 0.177.4, Copilot 1.0.84-4,
/// OpenCode 2.5.1 and ZCode 0.18.4 started with a flag or a value they do
/// not have; OpenCode's and ZCode's help texts are cut.
const REFUSALS: &[(&str, i32, &str, &str, &str)] = &[
    (
        "claude",
        1,
        "",
        "error: unknown option '--no-session-persistence'\n",
        "error: unknown option '--no-session-persistence'",
    ),
    (
        "claude",
        1,
        "",
        "error: option '--permission-mode <mode>' argument 'nope' is invalid. Allowed choices are acceptEdits, auto, bypassPermissions, manual, dontAsk, plan.\n",
        "error: option '--permission-mode <mode>' argument 'nope' is invalid.",
    ),
    (
        "codex",
        2,
        "",
        "error: unexpected argument '--json' found\n\n  tip: to pass '--json' as a value, use '-- --json'\n\nUsage: codex exec [OPTIONS] [PROMPT]\n       codex exec [OPTIONS] <COMMAND> [ARGS]\n\nFor more information, try '--help'.\n",
        "error: unexpected argument '--json' found",
    ),
    (
        "codex",
        2,
        "",
        "error: invalid value 'nope' for '--sandbox <SANDBOX_MODE>'\n  [possible values: read-only, workspace-write, danger-full-access]\n\nFor more information, try '--help'.\n",
        "error: invalid value 'nope' for '--sandbox <SANDBOX_MODE>'",
    ),
    (
        "copilot",
        1,
        "",
        "error: unknown option '--no-auto-update'\n\nTry 'copilot --help' for more information.\n",
        "error: unknown option '--no-auto-update'",
    ),
    (
        "opencode",
        1,
        "DESCRIPTION\n  Run OpenCode with a message\n\nUSAGE\n  opencode run [flags] [<message...>]\n",
        "\nERROR\n  Unrecognized flag: --standalone in command opencode run\n",
        "Unrecognized flag: --standalone in command opencode run",
    ),
    (
        "zcode",
        1,
        "",
        "Unknown option '--mode'. To specify a positional argument starting with a '-', place it at the end of the command after '--', as in '-- \"--mode\"\n\nzcode 0.18.4\n\nUsage:\n  zcode [command] [options]\n",
        "Unknown option '--mode'.",
    ),
];

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A committed repo on `host`, which is a stand-in that prints the files
    /// `out` and `err` and exits with the code in `code`.
    fn new(name: &str, host: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-refused-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "tmp", "bin", "apps"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        exe::write_exe(
            r.dir.join("bin").join(host),
            "#!/bin/sh\ncat > /dev/null\ncat \"$FAKE_TMP/out\"\ncat \"$FAKE_TMP/err\" >&2\nexit $(cat \"$FAKE_TMP/code\")\n",
        );
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        let tiers: String = ["fast", "balanced", "deep"]
            .iter()
            .map(|t| format!("{t} = {{ model = \"default\", effort = \"\" }}\n"))
            .collect();
        std::fs::write(
            r.dir.join("repo/ktesio.toml"),
            format!("[index]\nmodel = \"off\"\n\n[tiers.{host}]\n{tiers}"),
        )
        .unwrap();
        // As `ktb init` writes it: run state is no change to the tree.
        std::fs::create_dir_all(r.dir.join("repo/.ktesio")).unwrap();
        std::fs::write(r.dir.join("repo/.ktesio/.gitignore"), "cache/\n").unwrap();
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }

    fn host_says(&self, code: i32, out: &str, err: &str) {
        let t = self.dir.join("tmp");
        std::fs::write(t.join("out"), out).unwrap();
        std::fs::write(t.join("err"), err).unwrap();
        std::fs::write(t.join("code"), code.to_string()).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.dir.join("repo"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", self.dir.join("home"))
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}");
    }

    fn ktb(&self, args: &[&str], stdin: &str) -> Value {
        let mut ch = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/.ktesio"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.dir.join("bin").display()),
            )
            .env("FAKE_TMP", self.dir.join("tmp"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        ch.stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = ch.wait_with_output().unwrap();
        serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)))
    }

    fn plan(&self) -> String {
        let p = r#"{"tasks":[{"goal":"write the work file","files":["work.txt"],"check":"test -f work.txt"}]}"#;
        self.ktb(&["plan"], p)["slice"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-7kc2k6#ac11: the reply names the host, its line and `ktb doctor`;
/// no outcome counts, and `status` leads to `ktb doctor`, not to the same
/// run.
#[test]
fn a_host_that_refuses_a_flag_is_named() {
    for (i, (host, code, out, err, line)) in REFUSALS.iter().enumerate() {
        let r = Repo::new(&format!("{i}-{host}"), host);
        r.host_says(*code, out, err);
        let slice = r.plan();
        let v = r.ktb(&["run", &slice, "--host", host], "");
        let stopped = v["stopped"].as_str().unwrap();
        let says = format!("host refused: the {host} CLI does not take");
        assert!(stopped.starts_with(&says), "{v}");
        assert!(stopped.contains(line), "{v}");
        assert!(stopped.contains("`ktb doctor`"), "{v}");
        assert!(!stopped.contains("unavailable"), "{v}");
        assert_eq!(v["tasks"][0]["status"], "unavailable", "{v}");
        assert_eq!(v["tasks"][0]["attempts"].as_array().unwrap().len(), 1);

        let s = r.ktb(&["status"], "");
        assert_eq!(s["next"]["cmd"], "ktb doctor", "{s}");
        let why = s["next"]["why"].as_str().unwrap();
        assert!(why.contains(line), "{s}");
        assert!(why.contains(&format!("then `ktb run {slice}`")), "{s}");
    }
}

/// int-7kc2k6#ac11: only a host that refused its own command line is read
/// so. A failure of another kind says what it said, and a run that starts
/// clears the note.
#[test]
fn other_failures_are_not_a_refused_flag() {
    let r = Repo::new("other", "claude");
    r.host_says(1, "", "error: unknown option '--no-session-persistence'\n");
    let slice = r.plan();
    r.ktb(&["run", &slice], "");
    for (out, err) in [
        ("", "Your x-api-key is invalid\n"),
        (
            "",
            "error: your access token is invalid. Run codex login --device-auth\n",
        ),
        (
            "",
            "Error loading config.toml: invalid value for key model_reasoning_effort -- see docs\n",
        ),
        (
            "",
            "Error: your saved login token is invalid -- sign in again with copilot login\n",
        ),
        ("", "error: your access token is invalid. Run claude -p\n"),
        ("", "error: unknown option '--nope-flag'\n"),
        // Claude's stream started: the line is a command's its agent ran.
        (
            "{\"type\":\"system\",\"subtype\":\"init\"}\n",
            "ls: unknown option '--no-session-persistence'\n",
        ),
    ] {
        r.host_says(1, out, err);
        let v = r.ktb(&["run", &slice], "");
        let want = format!("host unavailable: {}", err.trim());
        assert_eq!(v["stopped"], want.as_str(), "{v}");
        let s = r.ktb(&["status"], "");
        assert_eq!(s["next"]["cmd"], format!("ktb run {slice}"), "{s}");
    }
}
