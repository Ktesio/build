//! Reading a failed command's output: the lines that say what failed go in
//! the reply, and the output `run_cmd` kept goes to disk when they are not
//! all of it.

use std::path::Path;
use std::time::{Duration, SystemTime};

/// Lines of a failure shown in the reply.
pub(crate) const FAIL_LINES: usize = 40;
/// Lines kept after a failure line: the assertion's values, a location.
const AFTER: usize = 2;
/// Closing lines always kept: the runner's summary.
const TAIL: usize = 3;
const LOG_DIR: &str = ".ktesio/cache/logs";
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);

/// Keep a bounded grouping key. Leave the verification reply and saved log intact.
pub(crate) fn learn_note(root: &Path, failure: &str) -> String {
    let clean = without_color(failure);
    let mut fallback = None;
    let mut count = None;
    let mut diagnostic = None;
    let mut location = None;
    let mut package = false;
    for line in clean.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("$ ") {
            continue;
        }
        let mut words = line.split_whitespace();
        if matches!(words.next(), Some("ℹ" | "#")) {
            let field = words.next().unwrap_or_default();
            let value = words.next().unwrap_or_default();
            const COUNTS: &[&str] = &[
                "tests",
                "suites",
                "pass",
                "fail",
                "cancelled",
                "skipped",
                "todo",
            ];
            if field == "duration_ms" && value.parse::<f64>().is_ok() {
                continue;
            }
            if COUNTS.contains(&field)
                && let Ok(n) = value.parse::<u64>()
            {
                if field == "fail" && n > 0 {
                    count.get_or_insert(line);
                }
                continue;
            }
        }
        if line.starts_with("> ") || line.starts_with("node:internal/") {
            package = true;
            continue;
        }
        if line.starts_with("at ") || line.starts_with("❯ ") {
            if diagnostic.is_some() && location.is_none() {
                location = source_frame(root, line);
            }
            continue;
        }
        if package
            && (line.starts_with("triggerUncaughtException(")
                || line.starts_with("Node.js v")
                || line.starts_with("npm ERR!")
                || line.starts_with("npm error")
                || line.starts_with('^'))
        {
            continue;
        }
        let label = line.split([':', ' ', '[']).next().unwrap_or("");
        if label.ends_with("Error") && line.contains(':') && !passing(line) {
            if diagnostic.is_some() {
                break;
            }
            diagnostic = Some(line);
        }
        if !passing(line) {
            fallback.get_or_insert(line);
        }
    }
    let text = diagnostic.or(fallback).or(count).unwrap_or_default();
    if sensitive(text) {
        return "[redacted diagnostic]".into();
    }
    let mut note: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
    if let Some(frame) = location
        && note.chars().count() + frame.len() + 4 <= 200
    {
        note.push_str(" at ");
        note.push_str(frame);
    }
    note
}

fn sensitive(text: &str) -> bool {
    let low = text.to_ascii_lowercase().replace("unexpected token ", "");
    [
        "authorization",
        "bearer ",
        "password",
        "passwd",
        "token",
        "api_key",
        "api-key",
        "apikey",
        "credential",
        "secret",
        "private key",
        "cookie:",
        "ghp_",
        "github_pat_",
        "sk-",
        "https://",
        "http://",
    ]
    .iter()
    .any(|key| low.contains(key))
}

// Only an unambiguous project-relative path with a numeric line and column.
// Do not dereference paths supplied by the failed command.
fn source_frame<'a>(root: &Path, line: &'a str) -> Option<&'a str> {
    let tail = line.trim_end_matches(')').split_whitespace().next_back()?;
    let tail = tail.trim_start_matches('(');
    let path = Path::new(tail.strip_prefix("file://").unwrap_or(tail));
    let frame = if path.is_absolute() {
        path.strip_prefix(root).ok()?
    } else {
        path
    };
    let frame = frame.to_str()?;
    let frame = frame.strip_prefix("./").unwrap_or(frame);
    let mut parts = frame.rsplitn(3, ':');
    let _column = parts.next()?.parse::<u32>().ok()?;
    let _line = parts.next()?.parse::<u32>().ok()?;
    let file = parts.next()?;
    if !file
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c))
        || file
            .split('/')
            .any(|p| matches!(p, "" | "." | ".." | "node_modules") || p.starts_with(".env"))
        || !file.contains('.')
        || sensitive(file)
    {
        return None;
    }
    Some(frame)
}

fn without_color(log: &str) -> std::borrow::Cow<'_, str> {
    if !log.contains("\x1b[") {
        return log.into();
    }
    let mut rest = log;
    let mut clean = String::new();
    while let Some((before, after)) = rest.split_once("\x1b[") {
        clean.push_str(before);
        let suffix = after.trim_start_matches(|c: char| c.is_ascii_digit() || c == ';');
        rest = suffix.strip_prefix('m').unwrap_or(after);
    }
    clean.push_str(rest);
    clean.into()
}

/// A line that reports a pass, whatever words the test's name holds.
fn passing(t: &str) -> bool {
    t.ends_with(" ok")
        || t.ends_with(" passed")
        || t.starts_with("ok ")
        || t.starts_with("PASS")
        || t.starts_with(['✓', '✔', '√'])
}

/// A line a test runner, compiler or linter prints for a failure.
fn strong(t: &str) -> bool {
    let word = |w: &str| {
        t.strip_prefix(w)
            .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
    };
    word("error")
        || word("FAIL")
        || word("not ok")
        || word("failures:")
        || t.contains("FAILED")
        || t.contains("--- FAIL")
        || t.contains("panicked at")
        || t.contains("Traceback (most recent call last)")
        || t.contains("Error: ")
        || t.contains("ERR!")
        || t.contains(": error")
        || t.to_ascii_lowercase().contains("assertion")
        || t.split_whitespace()
            .any(|w| matches!(w, "ERROR" | "FAIL" | "✗" | "✕" | "✘" | "×" | "✖"))
        || lint_error(t)
}

/// ESLint's `3:10  error  message  rule` shape.
fn lint_error(t: &str) -> bool {
    let mut w = t.split_whitespace();
    let at = w.next().unwrap_or("");
    w.next() == Some("error")
        && at.contains(':')
        && at.bytes().all(|b| b.is_ascii_digit() || b == b':')
}

/// A line that only mentions trouble: kept when there is room.
fn weak(t: &str) -> bool {
    let x = t.to_ascii_lowercase();
    ["error", "fail", "panic", "expected", "exception"]
        .iter()
        .any(|w| x.contains(w))
        && !["0 error", "0 fail", "no error"].iter().any(|w| {
            x.find(w)
                .is_some_and(|i| i == 0 || !x.as_bytes()[i - 1].is_ascii_digit())
        })
}

/// The lines of `out` that say what failed, at most [`FAIL_LINES`] of them,
/// and how many lines `out` has. Output that fits is returned whole.
/// Failure lines win over lines that only mention an error, wherever they
/// sit: with tests in parallel the failing one is rarely at the end.
pub(crate) fn cut(out: &str) -> (String, usize) {
    if out.trim().is_empty() {
        // Still a reason to show and to learn from.
        return ("it failed and printed nothing".into(), 0);
    }
    let lines: Vec<&str> = out.lines().collect();
    let n = lines.len();
    if n <= FAIL_LINES {
        return (out.trim_end().to_string(), n);
    }
    let mut keep = vec![false; n];
    let mut left = FAIL_LINES;
    let mut take = |keep: &mut Vec<bool>, i: usize| {
        if left > 0 && !keep[i] && !lines[i].trim().is_empty() {
            keep[i] = true;
            left -= 1;
        }
    };
    for i in n.saturating_sub(TAIL)..n {
        take(&mut keep, i);
    }
    let trimmed: Vec<&str> = lines.iter().map(|l| l.trim()).collect();
    let pass: Vec<bool> = trimmed.iter().map(|t| passing(t)).collect();
    let hits: Vec<usize> = (0..n)
        .filter(|i| !pass[*i] && strong(trimmed[*i]))
        .collect();
    for &i in &hits {
        take(&mut keep, i);
        for j in (i + 1..n).take(AFTER).filter(|j| !pass[*j]) {
            take(&mut keep, j);
        }
    }
    let found = !hits.is_empty();
    for i in (0..n).filter(|i| !pass[*i] && weak(trimmed[*i])) {
        take(&mut keep, i);
    }
    if !found {
        // Nothing reads as a failure: the end of the output is the best guess.
        for i in (0..n).rev() {
            take(&mut keep, i);
        }
    }
    let picked: Vec<&str> = (0..n).filter(|i| keep[*i]).map(|i| lines[i]).collect();
    (picked.join("\n"), n)
}

/// Whether any segment of `rel` under `root` is a symlink (even one inside
/// the repo): log cleanup must never follow a link into repo files.
fn has_symlink(root: &Path, rel: &str) -> bool {
    let mut at = std::path::PathBuf::new();
    for part in Path::new(rel).components() {
        at.push(part);
        if std::fs::symlink_metadata(root.join(&at)).is_ok_and(|m| m.file_type().is_symlink()) {
            return true;
        }
    }
    false
}

/// Write a failed command's output to `.ktesio/cache/logs/<name>.log`
/// (one per task, replaced by its next failure) and drop logs older than a
/// week. Returns the repo-relative path; `None` if it could not be written,
/// as when any segment is a symlink: another folder's old files are not
/// ktb's to drop.
pub(crate) fn save(root: &Path, name: &str, cmd: &str, text: &str) -> Option<String> {
    if has_symlink(root, LOG_DIR) {
        return None;
    }
    let dir = root.join(LOG_DIR);
    std::fs::create_dir_all(&dir).ok()?;
    let now = SystemTime::now();
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let path = e.path();
        if path.extension().and_then(|s| s.to_str()) != Some("log") {
            continue;
        }
        let Ok(m) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let old = m.file_type().is_file()
            && m.modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .is_some_and(|age| age > KEEP);
        if old {
            let _ = std::fs::remove_file(&path);
        }
    }
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let rel = format!("{LOG_DIR}/{safe}.log");
    if has_symlink(root, &rel) {
        return None;
    }
    ktesio_model::write_in_repo(root, &rel, format!("$ {cmd}\n{text}").as_bytes()).ok()?;
    Some(rel)
}

/// The failure text for a command: its failure lines and, when lines were
/// left out, where the saved output is.
pub(crate) fn report(root: &Path, name: &str, cmd: &str, text: &str) -> String {
    let (shown, total) = cut(text);
    let kept = shown.lines().count();
    let mut s = format!("$ {cmd}\n{shown}");
    if total > kept {
        match save(root, name, cmd, text) {
            Some(p) => s.push_str(&format!("\n({kept} of {total} lines shown; full log: {p})")),
            None => s.push_str(&format!("\n({kept} of {total} lines shown)")),
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn short_output_is_whole_and_silence_has_a_reason() {
        let e = "ok\nerror[E1]: bad\nmore\n";
        assert_eq!(cut(e), ("ok\nerror[E1]: bad\nmore".to_string(), 3));
        // int-3naq4k#ac2: a silent failure still has a reason.
        assert_eq!(cut(" \n").0, "it failed and printed nothing");
    }

    #[test]
    fn long_output_without_failure_lines_keeps_its_end() {
        let s: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let (c, n) = cut(&s);
        assert_eq!((c.lines().count(), n), (FAIL_LINES, 100));
        assert!(c.starts_with("line 60") && c.ends_with("line 99"), "{c}");
    }

    /// int-e4tm0h#ac2: a failing test in the middle of a parallel run is
    /// shown, however many passing tests and noisy lines surround it.
    #[test]
    fn log_keeps_the_failure_from_the_middle() {
        let mut s = String::new();
        for i in 0..400 {
            s.push_str(&format!("test errors::handles_error_{i} ... ok\n"));
            s.push_str(&format!("[worker {i}] retrying after expected error\n"));
            if i == 200 {
                s.push_str("test net::netstat_lists_ports ... FAILED\n");
                s.push_str("thread 'net::netstat_lists_ports' panicked at src/net.rs:10:5:\n");
                s.push_str("assertion `left == right` failed\n  left: 1\n right: 2\n");
            }
        }
        s.push_str("\ntest result: FAILED. 400 passed; 1 failed; 0 ignored\n");
        let (c, n) = cut(&s);
        assert_eq!(n, 807);
        assert!(c.lines().count() <= FAIL_LINES, "{c}");
        for want in [
            "netstat_lists_ports ... FAILED",
            "panicked at src/net.rs:10:5",
            "left: 1",
            "right: 2",
            "test result: FAILED",
        ] {
            assert!(c.contains(want), "missing {want:?} in:\n{c}");
        }
        assert!(!c.contains("... ok"), "{c}");
    }

    #[test]
    fn linter_and_runner_shapes_count_as_failures() {
        for l in [
            "  3:10  error  'x' is defined but never used  no-unused-vars",
            "src/a.ts(3,1): error TS2304: Cannot find name 'y'.",
            " FAIL  src/a.test.ts > adds",
            " × adds 3ms",
            "--- FAIL: TestAdd (0.00s)",
            "not ok 3 - adds",
            "AssertionError: expected 1 to be 2",
            "npm ERR! code ELIFECYCLE",
        ] {
            assert!(strong(l.trim()) && !passing(l.trim()), "{l}");
        }
        for l in [
            "test error_path ... ok",
            "✓ fails gracefully",
            "ok 3 - errors",
        ] {
            assert!(passing(l), "{l}");
        }
        assert!(!weak("found 0 errors") && weak("found 10 errors"));
    }

    /// int-e4tm0h#ac2: what is cut from the reply is on disk.
    #[test]
    fn log_is_saved_when_lines_are_left_out() {
        let d = std::env::temp_dir().join(format!("ktesio-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        let long: String = (0..90).map(|i| format!("line {i}\n")).collect();
        let r = report(&d, "tsk-abc123", "make test", &long);
        assert!(
            r.ends_with("(40 of 90 lines shown; full log: .ktesio/cache/logs/tsk-abc123.log)"),
            "{r}"
        );
        let saved = std::fs::read_to_string(d.join(".ktesio/cache/logs/tsk-abc123.log")).unwrap();
        assert!(saved.starts_with("$ make test\nline 0\n") && saved.contains("line 89"));
        // Output that fits needs no file.
        assert_eq!(report(&d, "x", "false", "boom\n"), "$ false\nboom");
        assert!(!d.join(".ktesio/cache/logs/x.log").exists());
    }

    #[cfg(unix)]
    #[test]
    fn log_refuses_in_repo_symlink_and_only_prunes_regular_logs() {
        let d = std::env::temp_dir().join(format!("ktesio-log-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        let old = SystemTime::now() - KEEP - Duration::from_secs(3600);
        let touch_old = |p: &Path, body: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            let f = std::fs::File::create(p).unwrap();
            std::fs::write(p, body).unwrap();
            f.set_modified(old).unwrap();
        };

        // An in-repo symlink `.ktesio/cache/logs -> ../../src` must be refused
        // and must not delete week-old files in `src`.
        let src_file = d.join("src/keep.rs");
        let src_log = d.join("src/keep.log");
        touch_old(&src_file, "fn keep() {}\n");
        touch_old(&src_log, "keep\n");
        std::fs::create_dir_all(d.join(".ktesio/cache")).unwrap();
        std::os::unix::fs::symlink("../../src", d.join(LOG_DIR)).unwrap();
        assert!(save(&d, "tsk-1", "make test", "boom\n").is_none());
        assert!(src_file.exists(), "in-repo source file was deleted");
        assert!(src_log.exists(), "in-repo file via symlink was deleted");
        assert!(!d.join("src/tsk-1.log").exists());

        // Real logs dir: prune old regular `.log`, keep non-`.log` and symlinks.
        std::fs::remove_file(d.join(LOG_DIR)).unwrap();
        std::fs::create_dir_all(d.join(LOG_DIR)).unwrap();
        let old_log = d.join(LOG_DIR).join("stale.log");
        let old_other = d.join(LOG_DIR).join("notes.txt");
        let link_log = d.join(LOG_DIR).join("linked.log");
        touch_old(&old_log, "old\n");
        touch_old(&old_other, "keep\n");
        std::os::unix::fs::symlink("../../src/keep.rs", &link_log).unwrap();
        assert!(save(&d, "tsk-2", "make test", "boom\n").is_some());
        assert!(!old_log.exists(), "old regular .log should be pruned");
        assert!(old_other.exists(), "non-.log file must not be pruned");
        assert!(
            std::fs::symlink_metadata(&link_log).is_ok(),
            "symlink must not be pruned"
        );
        assert!(src_file.exists());
    }
}
