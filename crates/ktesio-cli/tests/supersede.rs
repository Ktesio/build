//! End-to-end: a superseding record keeps its source, ref and paths.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("home/.codex")).unwrap();
        Sandbox { dir }
    }
    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn run(&self, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin);
        c.args(args)
            .current_dir(self.repo())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn json(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin, &[]);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// int-98a8pj: a hand-written replacement of an imported record keeps the
/// record's source, so import and a lookup by source still find it.
#[test]
fn superseding_an_imported_record_keeps_its_source() {
    let s = Sandbox::new("supersede-source");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    let spec = "# Feature Specification: CSV export\n\n## User Scenarios & Testing\n\nUsers export rows as CSV.\n\n### Acceptance Scenarios\n\n1. **Given** rows, **When** export, **Then** a CSV downloads\n";
    put(&r, "specs/001-csv/spec.md", spec);
    let first = s.json(&["import", "--json"], "");
    let old = first["items"][0]["id"].as_str().unwrap().to_string();
    let source = first["items"][0]["source"].as_str().unwrap().to_string();
    assert!(source.starts_with("specs/001-csv/spec.md#"), "{first}");
    let front = |id: &str| {
        let t = std::fs::read_to_string(r.join(format!(".ktesio/intents/{id}.md"))).unwrap();
        t.split("+++").nth(1).unwrap().to_string()
    };

    let new = s.json(
        &[
            "record",
            "intent",
            "--title",
            "CSV export, with the checks written out",
            "--supersedes",
            &old,
            "--json",
        ],
        "ac1: a CSV downloads\n",
    );
    let new = new["id"].as_str().unwrap().to_string();
    assert!(
        front(&new).contains(&format!("source = \"{source}\"")),
        "{}",
        front(&new)
    );
    // int-98a8pj#ac4: import reads the replacement as the document's record.
    let again = s.json(&["import", "--json"], "");
    assert_eq!(again["counts"]["intent:same"], 1, "{again}");
    assert_eq!(again["items"][0]["id"], new.as_str(), "{again}");
    // Until the file changes: then the import supersedes the replacement.
    put(
        &r,
        "specs/001-csv/spec.md",
        &spec.replace("a CSV downloads", "a CSV with headers downloads"),
    );
    let changed = s.json(&["import", "--json"], "");
    assert_eq!(changed["counts"]["intent:changed"], 1, "{changed}");
    assert_eq!(changed["items"][0]["old"], new.as_str(), "{changed}");
    let live = s.json(&["recall", "--kind", "intent", "--json"], "");
    assert_eq!(live["records"].as_array().unwrap().len(), 1, "{live}");

    // int-98a8pj#ac3: --source on the command line, as in the tool call.
    let given = s.json(
        &[
            "record",
            "intent",
            "--title",
            "Typed by hand",
            "--source",
            "docs/notes.md#0000beef",
            "--json",
        ],
        "body\n",
    );
    let given = given["id"].as_str().unwrap().to_string();
    assert!(front(&given).contains("source = \"docs/notes.md#0000beef\""));
    // --fresh takes nothing from the superseded record.
    let fresh = s.json(
        &[
            "record",
            "intent",
            "--title",
            "Typed by hand, again",
            "--supersedes",
            &given,
            "--fresh",
            "--json",
        ],
        "body\n",
    );
    let f = front(fresh["id"].as_str().unwrap());
    assert!(!f.contains("source ="), "{f}");
}
