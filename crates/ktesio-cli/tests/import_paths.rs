//! End-to-end: import records each document under its real path.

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

const STORY: &str = "## Acceptance Criteria\n\n- AC1: the page works\n- AC2: the page logs\n";

/// int-gcccys: documents read through a symlinked folder are recorded
/// where git holds them, and a record an earlier import left under the
/// symlink's name is superseded, not doubled.
#[cfg(unix)]
#[test]
fn import_through_a_symlink_records_the_real_path() {
    let s = Sandbox::new("import-real-path");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    // The link and its target share a name: only the link is named.
    let ia = "docs/_bmad-output/implementation-artifacts";
    for n in ["1-1-login", "1-2-logout", "1-3-reset"] {
        put(
            &r,
            &format!("{ia}/{n}.md"),
            &format!("# Story {n}\n\n{STORY}"),
        );
    }
    std::os::unix::fs::symlink("docs/_bmad-output", r.join("_bmad-output")).unwrap();
    // What an import that named the symlink left behind.
    put(
        &r,
        ".ktesio/intents/int-aaaaaa.md",
        "+++\nid = \"int-aaaaaa\"\nkind = \"intent\"\ntitle = \"Logout\"\ntags = [\"bmad\", \"story\"]\nsource = \"_bmad-output/implementation-artifacts/1-2-logout.md#00000000\"\n+++\n\nac1: the page works\n",
    );

    // And one that was then replaced by hand, with no source.
    put(
        &r,
        ".ktesio/intents/int-bbbbbb.md",
        "+++\nid = \"int-bbbbbb\"\nkind = \"intent\"\ntitle = \"Reset\"\ntags = [\"bmad\", \"story\"]\nsource = \"_bmad-output/implementation-artifacts/1-3-reset.md#00000000\"\n+++\n\nac1: the page works\n",
    );
    put(
        &r,
        ".ktesio/intents/int-cccccc.md",
        "+++\nid = \"int-cccccc\"\nkind = \"intent\"\ntitle = \"Reset, rewritten\"\nsupersedes = [\"int-bbbbbb\"]\n+++\n\nac1: the page works\n",
    );

    let out = s.json(&["import", "--from", "bmad", "--json"], "");
    let items = out["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{out}");
    // int-gcccys#ac1: the real path, in the source and in the body.
    for it in items {
        let src = it["source"].as_str().unwrap();
        assert!(src.starts_with(&format!("{ia}/")), "{src}");
    }
    let login = items
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains("1-1-login"))
        .unwrap();
    let body = std::fs::read_to_string(r.join(format!(
        ".ktesio/intents/{}.md",
        login["id"].as_str().unwrap()
    )))
    .unwrap();
    assert!(body.contains(&format!("{ia}/1-1-login.md")), "{body}");
    assert!(
        !body
            .replace("docs/_bmad-output", "")
            .contains("_bmad-output"),
        "{body}"
    );
    // int-gcccys#ac2: the reply says which symlink it read through.
    assert_eq!(
        out["links"][0], "_bmad-output -> docs/_bmad-output",
        "{out}"
    );
    // int-gcccys#ac3: the record under the symlink's name is superseded.
    let logout = items
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains("1-2-logout"))
        .unwrap();
    assert_eq!(logout["state"], "changed", "{out}");
    assert_eq!(logout["old"], "int-aaaaaa", "{out}");
    // The one replaced by hand stays settled: no second live intent.
    let reset = items
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains("1-3-reset"))
        .unwrap();
    assert_eq!(reset["state"], "same", "{out}");
    let live = s.json(&["recall", "--kind", "intent", "--json"], "");
    assert_eq!(live["records"].as_array().unwrap().len(), 3, "{live}");
    // With the symlink gone the same files are the same records.
    std::fs::remove_file(r.join("_bmad-output")).unwrap();
    put(&r, "_bmad/core/x.md", "# x\n");
    put(
        &r,
        "_bmad/bmm/config.yaml",
        "output_folder: \"{project-root}/docs/_bmad-output\"\nimplementation_artifacts: \"{project-root}/docs/_bmad-output/implementation-artifacts\"\n",
    );
    let again = s.json(&["import", "--from", "bmad", "--json"], "");
    assert_eq!(again["counts"]["intent:same"], 3, "{again}");
    assert!(again.get("links").is_none(), "{again}");
}

/// A link that leads out of the repo has no real path to record: the
/// records keep its name and the reply says where it leads.
#[cfg(unix)]
#[test]
fn import_names_a_symlink_with_no_real_path_in_the_repo() {
    let s = Sandbox::new("import-real-path-outside");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    let outside = s.dir.join("shared");
    put(
        &outside,
        "implementation-artifacts/1-1-login.md",
        &format!("# Story 1-1\n\n{STORY}"),
    );
    std::os::unix::fs::symlink(&outside, r.join("_bmad-output")).unwrap();
    let out = s.json(&["import", "--from", "bmad", "--json"], "");
    let src = out["items"][0]["source"].as_str().unwrap();
    assert!(
        src.starts_with("_bmad-output/implementation-artifacts/1-1-login.md#"),
        "{out}"
    );
    let link = out["links"][0].as_str().unwrap();
    assert!(
        link.starts_with("_bmad-output -> ") && link.ends_with("(outside the repo)"),
        "{out}"
    );
}

/// int-gcccys#ac4: cleanup removes BMAD's config; the next import still
/// reads the real path folders its records came from.
#[test]
fn import_after_cleanup_reads_the_real_path_folders_again() {
    let s = Sandbox::new("import-real-path-cleanup");
    s.json(&["init", "--host", "claude", "--json"], "");
    let r = s.repo();
    put(
        &r,
        "_bmad/bmm/config.yaml",
        "planning_artifacts: \"{project-root}/docs/_bmad/planning-artifacts\"\nimplementation_artifacts: \"{project-root}/docs/_bmad/implementation-artifacts\"\noutput_folder: \"{project-root}/docs/_bmad\"\n",
    );
    let ia = "docs/_bmad/implementation-artifacts";
    put(
        &r,
        &format!("{ia}/1-1-login.md"),
        &format!("# Story 1-1\n\n{STORY}"),
    );
    put(
        &r,
        &format!("{ia}/sprint-status.yaml"),
        "development_status:\n  1-1-login: backlog\n",
    );
    put(
        &r,
        "docs/_bmad/planning-artifacts/prds/shop/prd.md",
        "# Shop PRD\n\n## Requirements\n\n### FR-1 Cart\n\nA cart holds items.\n",
    );
    put(
        &r,
        "docs/_bmad/pivot/course-correction-1.md",
        "# Course Correction: one\n\n## Summary\n\nWe turn left.\nFor good.\n",
    );
    let first = s.json(&["import", "--from", "bmad", "--cleanup", "--json"], "");
    assert_eq!(first["removed"], true, "{first}");
    assert!(!r.join("_bmad").exists());
    let n = first["items"].as_array().unwrap().len();

    for f in [
        format!("{ia}/1-1-login.md"),
        "docs/_bmad/planning-artifacts/prds/shop/prd.md".to_string(),
    ] {
        let p = r.join(&f);
        let t = std::fs::read_to_string(&p).unwrap();
        std::fs::write(
            &p,
            t.replace("works", "works twice")
                .replace("holds items", "holds ten items"),
        )
        .unwrap();
    }
    let again = s.json(&["import", "--from", "bmad", "--json"], "");
    assert_eq!(again["items"].as_array().unwrap().len(), n, "{again}");
    assert_eq!(again["counts"]["intent:changed"], 2, "{again}");
    assert_eq!(again["counts"]["decision:same"], 1, "{again}");
    let folders: Vec<&str> = again["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert!(folders.contains(&ia), "{again}");
    // The tracker is found there too.
    assert_eq!(again["tracker"]["matched"], 1, "{again}");
}
