//! A prompt too long for one argument reaches a host that takes its prompt
//! as an argument. Stand-ins take it as the real CLIs do (checked on
//! Copilot 1.0.84, OpenCode 2.5.1 and ZCode 0.18.4): the argument when there
//! is one, else stdin, which ZCode never reads. Own test binary: it sets
//! process environment.
#![cfg(unix)]

#[path = "../../ktesio-cli/tests/support/exe.rs"]
mod exe;

use std::path::{Path, PathBuf};
use std::process::Command;

use ktesio_hosts::{ExecOut, Limits, Runner, exec};
use ktesio_model::Tier;

/// `copilot`, `opencode` and `zcode`, by name. Keeps the prompt it got, and
/// how: `arg`, `stdin` or the file it was told to read.
const HOST: &str = r#"#!/bin/sh
host=$(basename "$0")
p= how=arg
while [ $# -gt 0 ]; do
  case "$1" in
  -p|--) p=$2; shift ;;
  --usage-output-file) usage=$2; shift ;;
  esac
  shift
done
case "$host$p" in
"zcodeYour task is in the file "*)
  how=${p#Your task is in the file }; how=${how%%. Read all of it*}
  cp "$how" "$FAKE_TMP/got" ;;
copilot|opencode) how=stdin; cat > "$FAKE_TMP/got" ;;
*) printf '%s' "$p" > "$FAKE_TMP/got" ;;
esac
printf '%s' "$how" > "$FAKE_TMP/how"
case "$host" in
opencode) echo '{"type":"step_finish","part":{"type":"step-finish","reason":"stop","tokens":{"input":9,"output":2}}}' ;;
copilot) echo '{"modelMetrics":{"m":{"usage":{"inputTokens":9,"outputTokens":2}}}}' > "$usage"
  echo '{"type":"result","exitCode":0}' ;;
zcode) echo '{"result":"ok","usage":{"inputTokens":9,"outputTokens":2}}' ;;
esac
"#;

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(
    runner: &Runner,
    root: &Path,
    prompt: &str,
    env: &[(&str, String)],
) -> ktesio_model::Result<ExecOut> {
    let lim = Limits {
        timeout_s: 60,
        stall_s: 0,
        nests: false,
    };
    exec(
        runner,
        root,
        "fast",
        &Tier::new("default", ""),
        prompt,
        lim,
        env,
    )
}

/// int-7kc2k6#ac10: 1.2 MB is over what Linux takes in one argument
/// (128 KiB) and macOS in all of them (1 MiB), and still arrives whole. A
/// short prompt stays an argument. A command line the system refuses is not
/// read as a host that is not installed.
#[test]
fn a_long_prompt_reaches_the_host_whole() {
    let t = Tmp(std::env::temp_dir().join(format!("kt-long-prompt-{}", std::process::id())));
    let repo = t.0.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let o = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .output()
        .unwrap();
    assert!(o.status.success());
    let zcode = t.0.join("zcode");
    exe::write_exe(&zcode, HOST);
    for (host, var) in [
        ("copilot", "KTESIO_COPILOT_BIN"),
        ("opencode", "KTESIO_OPENCODE_BIN"),
    ] {
        exe::write_exe(t.0.join(host), HOST);
        // SAFETY: this test binary has a single test, so no other thread
        // reads the environment while it is changed.
        unsafe { std::env::set_var(var, t.0.join(host)) };
    }
    let env = [("FAKE_TMP", t.0.display().to_string())];
    let long = format!("START {}END", "word ".repeat(240_000));
    let read = |f: &str| std::fs::read_to_string(t.0.join(f)).unwrap();
    for (runner, how) in [
        (Runner::Copilot, "stdin"),
        (Runner::Opencode, "stdin"),
        (
            Runner::Zcode(vec![zcode.display().to_string()]),
            "/.ktesio/cache/prompt-",
        ),
    ] {
        let key = runner.key();
        let out = run(&runner, &repo, &long, &env).unwrap();
        assert!(out.ok, "{key}: {out:?}");
        assert!(read("got") == long, "{key}: {} bytes", read("got").len());
        assert!(read("how").contains(how), "{key}: {}", read("how"));
        assert!(
            !Path::new(&read("how")).exists(),
            "{key}: the file is gone with the call"
        );
        let out = run(&runner, &repo, "short", &env).unwrap();
        assert!(out.ok, "{key}: {out:?}");
        assert_eq!((read("got"), read("how")), ("short".into(), "arg".into()));
    }

    // Over the limit of both systems, whatever the prompt.
    let big = [("KTESIO_TEST_BIG", "x".repeat(8 << 20))];
    for (runner, says) in [
        (
            Runner::Zcode(vec!["/bin/echo".into()]),
            "/bin/echo: prompt too long: its 5 bytes",
        ),
        // This one gets its prompt on stdin.
        (
            Runner::Cmd("true".into()),
            "sh: its arguments and environment are too long",
        ),
    ] {
        let e = run(&runner, &repo, "hello", &big).unwrap_err().to_string();
        assert!(e.contains(says), "{e}");
        assert!(!e.contains("is it installed"), "{e}");
    }
}
