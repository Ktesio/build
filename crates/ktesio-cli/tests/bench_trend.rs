//! Benchmark figures kept per run of main, the trend over them, and the
//! limits on binary size and peak memory.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("ktesio-trend-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn script(name: &str) -> Command {
    let mut c = Command::new("python3");
    c.arg(root().join("scripts").join(name));
    c
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The trend over `runs` runs, whose last seven have the figures `late`
/// and the ones before `early`: (time in ms, size in MB).
fn trend(name: &str, runs: u64, early: (f64, f64), late: (f64, f64)) -> Output {
    let dir = Scratch::new(name);
    for i in 0..runs {
        let (ms, mb) = if i + 7 < runs { early } else { late };
        // Ids of two lengths: the order is by number, not by name.
        let run = dir.0.join(format!("{}", 95 + i));
        std::fs::create_dir_all(&run).unwrap();
        let line = |n: &str, v: f64, u: &str| {
            format!(
                "{}\n",
                serde_json::json!({"name": n, "value": v, "unit": u})
            )
        };
        let lines = line("cold-start: status: CPU", ms, "ms")
            + &line("cold-start: binary size", mb, "MB")
            + &line("bench-recall: recall hit@1 of 58", ms, "hits");
        std::fs::write(run.join("bench.jsonl"), lines).unwrap();
    }
    script("bench-trend.py").arg(&dir.0).output().unwrap()
}

/// int-asf52b#ac13: a figure that rose over the last runs of main fails the
/// trend and is named; a flat one, a runner twice as slow for a few runs, a
/// better score and a short history do not.
#[test]
fn a_figure_that_rose_fails_the_trend() {
    let flat = trend("flat", 30, (5.0, 25.0), (5.0, 25.0));
    assert_eq!(flat.status.code(), Some(0), "{}", text(&flat.stdout));
    assert!(text(&flat.stdout).contains("| cold-start: status: CPU | 30 | 5 ms | 5 | 5 | 1.00x |"));

    let rose = trend("rose", 30, (5.0, 25.0), (11.0, 25.0));
    assert_eq!(rose.status.code(), Some(1), "{}", text(&rose.stdout));
    assert_eq!(
        text(&rose.stderr),
        "rose: cold-start: status: CPU: 5 to 11 ms, 2.20 times\n"
    );
    // Sizes are steadier, so a smaller rise counts.
    let grew = trend("grew", 30, (5.0, 25.0), (9.0, 32.0));
    assert_eq!(grew.status.code(), Some(1), "{}", text(&grew.stdout));
    assert_eq!(
        text(&grew.stderr),
        "rose: cold-start: binary size: 25 to 32 MB, 1.28 times\n"
    );
    let short = trend("short", 13, (5.0, 25.0), (50.0, 250.0));
    assert_eq!(short.status.code(), Some(0), "{}", text(&short.stderr));
}

/// int-asf52b#ac13: `cold-start.py` fails at or over the size limit, set
/// for Linux from the figure CI printed, and its figures go to `BENCH_OUT`.
#[test]
fn a_binary_over_its_size_limit_fails() {
    let dir = Scratch::new("size");
    let out = dir.0.join("bench.jsonl");
    let run = |limit: &str| {
        let o = script("cold-start.py")
            .arg(env!("CARGO_BIN_EXE_ktb"))
            .env("COLD_START_RUNS", "1")
            .env("COLD_START_CPU_LIMIT_MS", "100000")
            .env("COLD_START_SIZE_LIMIT_MB", limit)
            .env("BENCH_OUT", &out)
            .output()
            .unwrap();
        (o.status.code(), text(&o.stdout))
    };
    let (code, over) = run("1");
    assert_eq!(code, Some(1), "{over}");
    assert!(over.contains(" MB (limit 1 MB, OVER)\n"), "{over}");
    let (_, under) = run("100000");
    assert!(under.contains(" MB (limit 100000 MB)\n"), "{under}");

    // One run's file as CI shows it: each figure once, though two runs wrote it.
    let shown = script("bench-trend.py")
        .arg("show")
        .arg(&out)
        .output()
        .unwrap();
    let shown = text(&shown.stdout);
    assert_eq!(
        shown.matches("| cold-start: binary size | ").count(),
        1,
        "{shown}"
    );
    assert!(
        shown.contains("| cold-start: recall &lt;id>, 400 records: CPU | "),
        "{shown}"
    );

    let source = std::fs::read_to_string(root().join("scripts/cold-start.py")).unwrap();
    assert!(source.contains(r#"or (28 if sys.platform == "linux" else "inf"))"#));
    let facts = std::fs::read_to_string(root().join("docs/data/facts.toml")).unwrap();
    let row = facts
        .split("\n[[")
        .find(|r| r.starts_with("ceilings]]") && r.contains("binary"))
        .expect("facts.toml has a ceilings row for the binary");
    assert!(row.contains("limit = \"under 28 MB on Linux\""), "{row}");
}

/// int-asf52b#ac13: `bench-scale.py` fails when a command's peak memory is
/// at or over its limit.
#[test]
fn a_peak_over_its_limit_fails() {
    let dir = Scratch::new("peak");
    let run = |limit: &str| {
        let o = script("bench-scale.py")
            .arg(env!("CARGO_BIN_EXE_ktb"))
            .args(["--records", "20", "--files", "10", "--runs", "1"])
            .env("TMPDIR", &dir.0)
            .env("BENCH_SCALE_PEAK_LIMIT_MB", limit)
            .env_remove("BENCH_OUT")
            .output()
            .unwrap();
        (o.status.code(), text(&o.stdout))
    };
    let (code, over) = run("0.1");
    assert_eq!(code, Some(1), "{over}");
    assert!(over.contains(" MB (limit 0.1 MB, OVER)\n"), "{over}");
    let (code, under) = run("100000");
    assert_eq!(code, Some(0), "{under}");
}

/// int-asf52b#ac13: each run of `ci` shows and keeps its figures, and the
/// weekly job reads them back for main.
#[test]
fn ci_keeps_the_figures_and_the_weekly_job_reads_them() {
    let read = |f: &str| std::fs::read_to_string(root().join(".github/workflows").join(f)).unwrap();
    let ci = read("ci.yml");
    for part in [
        r#"run: echo "BENCH_OUT=$RUNNER_TEMP/bench.jsonl" >> "$GITHUB_ENV""#,
        r#"run: python3 scripts/bench-trend.py show "$BENCH_OUT" >> "$GITHUB_STEP_SUMMARY""#,
        "          name: bench\n",
        "          retention-days: 90\n",
    ] {
        assert!(ci.contains(part), "ci.yml lacks {part:?}");
    }
    let scale = read("scale.yml");
    for part in [
        "actions: read",
        "--workflow ci.yml --branch main --event push --status success --limit 30",
        "--name bench --dir",
        "python3 scripts/bench-trend.py history",
    ] {
        assert!(scale.contains(part), "scale.yml lacks {part:?}");
    }
}
