//! A Claude run that finished but never exits is ended and counts as
//! finished. Own test binary: it sets process environment.

use std::time::Instant;

use ktesio_hosts::{Limits, Runner, exec};
use ktesio_model::Tier;

const RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"done","total_cost_usd":0.01,"usage":{"input_tokens":10,"output_tokens":5}}"#;

#[cfg(unix)]
#[test]
fn a_finished_run_that_never_exits_is_ended() {
    use std::os::unix::fs::PermissionsExt;
    let d = std::env::temp_dir().join(format!("kt-linger-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // Removes the folder when the test ends, also when it fails.
    struct Rm(std::path::PathBuf);
    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _rm = Rm(d.clone());
    let g = |a: &[&str]| {
        std::process::Command::new("git")
            .args(a)
            .current_dir(&d)
            .output()
            .unwrap()
    };
    g(&["init", "-q"]);
    let fake = d.join("claude");
    // "linger": prints its result, then stays. "hang": prints its result
    // only on SIGTERM, as Claude Code does when it waits on a background shell.
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\np=$(cat)\n\
             if [ \"$p\" = linger ]; then echo '{RESULT}'; sleep 60; exit 0; fi\n\
             on_term() {{ echo '{RESULT}'; exit 0; }}\ntrap on_term TERM\n\
             echo '{{\"type\":\"assistant\",\"message\":{{\"content\":[]}}}}'\n\
             sleep 60 & wait\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: this test binary has a single test, so no other thread reads
    // the environment while it is changed.
    unsafe {
        std::env::set_var("KTESIO_CLAUDE_BIN", &fake);
        std::env::set_var("KTESIO_LINGER_S", "1");
    }
    for (prompt, stall_s) in [("linger", 0), ("hang", 1)] {
        let t0 = Instant::now();
        let out = exec(
            &Runner::Claude,
            &d,
            "fast",
            &Tier::new("haiku", "low"),
            prompt,
            Limits {
                timeout_s: 60,
                stall_s,
                nests: false,
            },
            &[],
        )
        .unwrap();
        assert!(
            t0.elapsed().as_secs() < 30,
            "{prompt}: took {:?}",
            t0.elapsed()
        );
        assert!(out.ok && !out.stuck, "{prompt}: {out:?}");
        assert_eq!(out.reply, "done", "{prompt}");
        assert_eq!(out.usage.usd, Some(0.01), "{prompt}");
    }
}
