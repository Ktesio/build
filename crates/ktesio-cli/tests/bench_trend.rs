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

/// What `bench-trend.py` says of a main with `per_day` runs on each of the
/// last `days` days. The figures are (time in ms, size in MB): `late` in the
/// newest `since` runs, `early` before. Like the job, it keeps only the runs
/// `pick` names; returns how many those are.
fn trend(
    name: &str,
    (days, per_day, since): (usize, usize, usize),
    early: (f64, f64),
    late: (f64, f64),
) -> (Output, usize) {
    let dir = Scratch::new(name);
    let total = days * per_day;
    // Ids of two lengths: the order is by time, not by name.
    let mut runs: Vec<_> = (0..total)
        .map(|i| {
            let minute = i % per_day * (24 * 60 / per_day);
            // From 1 September, over the ends of two months.
            let (mut month, mut day) = (9, i / per_day);
            while day >= [30, 31, 30][month - 9] {
                day -= [30, 31, 30][month - 9];
                month += 1;
            }
            let day = day + 1;
            let at = format!(
                "2026-{month:02}-{day:02}T{:02}:{:02}:00Z",
                minute / 60,
                minute % 60
            );
            serde_json::json!({"databaseId": 95 + i, "createdAt": at})
        })
        .collect();
    runs.reverse(); // as `gh run list` gives them
    let list = dir.0.join("runs.json");
    std::fs::write(&list, serde_json::json!(runs).to_string()).unwrap();
    let picked = script("bench-trend.py")
        .arg("pick")
        .arg(&dir.0)
        .output()
        .unwrap();
    assert!(picked.status.success(), "{}", text(&picked.stderr));
    let picked = text(&picked.stdout);
    for id in picked.lines() {
        let i = id.parse::<usize>().unwrap() - 95;
        let (ms, mb) = if i + since < total { early } else { late };
        let run = dir.0.join(id);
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
    let out = script("bench-trend.py").arg(&dir.0).output().unwrap();
    (out, picked.lines().count())
}

/// int-asf52b#ac13: a figure that rose on main fails the trend and is named;
/// a flat one, a runner twice as slow for a few runs, a better score and a
/// short history do not.
#[test]
fn a_figure_that_rose_fails_the_trend() {
    let (flat, picked) = trend("flat", (70, 12, 0), (5.0, 25.0), (5.0, 25.0));
    assert_eq!(flat.status.code(), Some(0), "{}", text(&flat.stdout));
    // The last 7 runs, and one a day from 7 to 60 days before the newest.
    assert!((58..=61).contains(&picked), "{picked}");
    let row = format!("| cold-start: status: CPU | {picked} | 5 ms | 5 | 5 | 1.00x |");
    assert!(text(&flat.stdout).contains(&row), "{}", text(&flat.stdout));

    let (rose, _) = trend("rose", (70, 12, 7), (5.0, 25.0), (11.0, 25.0));
    assert_eq!(rose.status.code(), Some(1), "{}", text(&rose.stdout));
    assert_eq!(
        text(&rose.stderr),
        "rose: cold-start: status: CPU: 5 to 11 ms, 2.20 times\n"
    );
    // Sizes are steadier, so a smaller rise counts.
    let (grew, _) = trend("grew", (70, 12, 7), (5.0, 25.0), (9.0, 32.0));
    assert_eq!(grew.status.code(), Some(1), "{}", text(&grew.stdout));
    assert_eq!(
        text(&grew.stderr),
        "rose: cold-start: binary size: 25 to 32 MB, 1.28 times\n"
    );
    let (noise, _) = trend("noise", (70, 12, 3), (5.0, 25.0), (11.0, 25.0));
    assert_eq!(noise.status.code(), Some(0), "{}", text(&noise.stderr));
    // Six days older than the last week: too few to compare with.
    let (short, _) = trend("short", (13, 12, 7), (5.0, 25.0), (50.0, 250.0));
    assert_eq!(short.status.code(), Some(0), "{}", text(&short.stderr));
}

/// int-asf52b#ac13: the job looks once a week, and still sees a rise however
/// many runs came after it since the last look, and for weeks more.
#[test]
fn a_rise_is_seen_however_many_runs_came_after_it() {
    for (name, per_day, since) in [
        ("a-day", 18, 18),
        ("a-busy-week", 18, 7 * 18),
        ("a-slow-week", 1, 7),
        ("two-weeks", 12, 14 * 12),
        ("four-weeks", 12, 28 * 12),
    ] {
        let (rose, _) = trend(name, (70, per_day, since), (5.0, 25.0), (11.0, 25.0));
        assert_eq!(
            rose.status.code(),
            Some(1),
            "{name}: {}",
            text(&rose.stdout)
        );
    }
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

    // The limit `ci` holds, and the site states: a name the script prints at
    // a size of the small tier.
    let source = std::fs::read_to_string(root().join("scripts/bench-scale.py")).unwrap();
    assert!(source.contains(
        r#"PEAK_LIMITS_MB = {"sync (first), 5000 files": 70} if sys.platform == "linux""#
    ));
    assert!(source.contains(r#""pr": ([400, 2000], [500, 5000])"#));
    assert!(
        under.contains("\n10 files: sync (first) median "),
        "{under}"
    );
    let facts = std::fs::read_to_string(root().join("docs/data/facts.toml")).unwrap();
    let row = facts
        .split("\n[[")
        .find(|r| r.starts_with("ceilings]]") && r.contains("scripts/bench-scale.py"))
        .expect("facts.toml has a ceilings row for peak memory");
    assert!(row.contains("5,000 source files"), "{row}");
    assert!(row.contains("limit = \"under 70 MB on Linux\""), "{row}");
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
        "--workflow ci.yml --branch main --event push --status success --limit 1000 \\\n",
        "--created \">=$(date -u -d '61 days ago' +%F)\" --json databaseId,createdAt > history/runs.json",
        "python3 scripts/bench-trend.py pick history",
        "--name bench --dir \"history/$id\"",
        "python3 scripts/bench-trend.py history",
    ] {
        assert!(scale.contains(part), "scale.yml lacks {part:?}");
    }
}
