//! End-to-end: one import settles what its dry run reports.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

const IA: &str = "_bmad-output/implementation-artifacts";

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root().join(rel)).unwrap()
    }
    /// `ktb args`, with `input` on stdin: its exit code and its JSON.
    fn run(&self, args: &[&str], input: &str) -> (i32, Value) {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let mut c = Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", Path::new(bin).parent().unwrap())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = c.stdin.take().unwrap().write_all(input.as_bytes());
        let o = c.wait_with_output().unwrap();
        let v = serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
            panic!(
                "{args:?}: {}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        });
        (o.status.code().unwrap_or(-1), v)
    }
    fn json(&self, args: &[&str]) -> Value {
        let (code, v) = self.run(args, "");
        assert_eq!(code, 0, "{args:?}: {v}");
        v
    }
    fn import(&self, dry: bool) -> Value {
        let mut a = vec!["import", "--from", "bmad", "--json"];
        if dry {
            a.push("--dry-run");
        }
        self.json(&a)
    }
    /// Ids of the live records whose `source` names `path`.
    fn live_at(&self, path: &str) -> Vec<String> {
        let dir = self.root().join(".ktesio/intents");
        let mut all = Vec::new();
        for e in std::fs::read_dir(dir).unwrap() {
            let t = std::fs::read_to_string(e.unwrap().path()).unwrap();
            let field = |k: &str| {
                t.lines()
                    .find_map(|l| l.strip_prefix(&format!("{k} = ")))
                    .unwrap_or("")
                    .to_string()
            };
            all.push((field("id"), field("source"), field("supersedes")));
        }
        all.iter()
            .filter(|(id, src, _)| {
                src.trim_matches('"').split('#').next() == Some(path)
                    && !all.iter().any(|(_, _, sup)| sup.contains(id.as_str()))
            })
            .map(|(id, _, _)| id.trim_matches('"').to_string())
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn spec(ac: &str) -> String {
    format!(
        "---\ntitle: 'Bound labels'\nstatus: 'done'\n---\n\n# Bound labels\n\n## Acceptance Criteria\n\n- AC1: Given a Run, when the Operator sets a label, then {ac}.\n"
    )
}

fn all_same(v: &Value) -> bool {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["state"] == "same")
}

/// int-k4kfz9#ac1: two branches each re-imported a spec, leaving two live
/// records at its place; one import leaves one, and the dry run after it
/// is all `same`.
#[test]
fn two_records_at_one_place_settle_in_one_import() {
    let r = Repo::new("import-one-run-forks");
    let path = format!("{IA}/spec-21-9-bound-labels.md");
    r.put(&path, &spec("the label is bound"));
    let first = r.import(false);
    let old = first["items"][0]["id"].as_str().unwrap().to_string();
    let source = first["items"][0]["source"].as_str().unwrap().to_string();
    let base = source.split('#').next().unwrap();
    let body = r.read(&format!(".ktesio/intents/{old}.md"));
    let body = body.splitn(3, "+++").nth(2).unwrap().trim().to_string();
    // What each branch's import wrote, both superseding the first record.
    let mut forks = Vec::new();
    for (h, ac) in [
        ("0a1b2c3d", "the label is bound twice"),
        ("4e5f6a7b", "it is bound once"),
    ] {
        let src = format!("{base}#{h}");
        let (code, v) = r.run(
            &[
                "record",
                "intent",
                "--title",
                "Bound labels",
                "--supersedes",
                &old,
                "--source",
                &src,
                "--tag",
                "bmad",
                "--tag",
                "status-done",
                "--json",
            ],
            &body.replace("the label is bound", ac),
        );
        assert_eq!(code, 0, "{v}");
        forks.push(v["id"].as_str().unwrap().to_string());
    }
    assert_eq!(r.live_at(&path).len(), 2);
    let dry = r.import(true);
    let it = &dry["items"][0];
    assert_eq!(it["state"], "changed", "{dry}");
    let mut named = vec![it["old"].as_str().unwrap().to_string()];
    named.extend(
        it["changes"]["retires"]
            .as_array()
            .unwrap_or_else(|| panic!("{dry}"))
            .iter()
            .map(|v| v.as_str().unwrap().to_string()),
    );
    named.sort();
    forks.sort();
    assert_eq!(named, forks, "{dry}");
    // `check` names the place before the import settles it.
    let (_, check) = r.run(&["check", "--all", "--json"], "");
    assert!(
        check.to_string().contains("spec-21-9-bound-labels.md"),
        "{check}"
    );
    r.import(false);
    let live = r.live_at(&path);
    assert_eq!(live.len(), 1, "{live:?}");
    let again = r.import(true);
    assert!(all_same(&again), "{again}");
    let (_, check) = r.run(&["check", "--all", "--json"], "");
    assert!(
        !check.to_string().contains("spec-21-9-bound-labels.md"),
        "{check}"
    );
}

/// int-k4kfz9#ac2: a deferral links the live head of the spec it came
/// from, a hand restatement that carries the spec as `ref`, not the record
/// it superseded; the dry run after the import is all `same`.
#[test]
fn a_link_names_the_live_head() {
    let r = Repo::new("import-one-run-heads");
    let path = format!("{IA}/spec-site-pages.md");
    r.put(&path, &spec("the page shows the company details"));
    r.put(
        &format!("{IA}/deferred-work.md"),
        "# Deferred work\n\n## From review\n\n- Nothing yet to defer here at all.\n",
    );
    let first = r.import(false);
    let spec_item = first["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source"].as_str().unwrap().contains("spec-site"))
        .unwrap();
    let old = spec_item["id"].as_str().unwrap().to_string();
    let src = spec_item["source"].as_str().unwrap().to_string();
    let file = format!(".ktesio/intents/{old}.md");
    let body = r.read(&file);
    let body = body.splitn(3, "+++").nth(2).unwrap().trim().to_string();
    let (_, hand) = r.run(
        &[
            "record",
            "intent",
            "--title",
            "Bound labels",
            "--supersedes",
            &old,
            "--ref",
            &src,
            "--tag",
            "bmad",
            "--tag",
            "status-done",
            "--json",
        ],
        &body,
    );
    let hand = hand["id"].as_str().unwrap().to_string();
    // As an older ktb wrote it: the spec as `ref` alone.
    let hp = format!(".ktesio/intents/{hand}.md");
    let t: String = r
        .read(&hp)
        .lines()
        .filter(|l| !l.starts_with("source = "))
        .map(|l| format!("{l}\n"))
        .collect();
    r.put(&hp, &t);
    r.put(
        &format!("{IA}/deferred-work.md"),
        &format!(
            "# Deferred work\n\n## From review\n\n- Nothing yet to defer here at all.\n\n- source_spec: `{path}`\n  summary: The contact form has no rate limit.\n"
        ),
    );
    let out = r.import(false);
    let d = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"].as_str().unwrap().contains("rate limit"))
        .unwrap();
    let rec = r.read(&format!(".ktesio/intents/{}.md", d["id"].as_str().unwrap()));
    assert!(rec.contains(&format!("touches:{hand}")), "{rec}");
    let again = r.import(true);
    assert!(all_same(&again), "{again}");
}

/// int-k4kfz9#ac3: a link to a document left out of the import, with no
/// record, is listed in `unlinked`, by the dry run and the import alike.
#[test]
fn a_link_left_out_is_listed() {
    let r = Repo::new("import-one-run-unlinked");
    let path = format!("{IA}/spec-site-pages.md");
    r.put(&path, &spec("the page shows the company details"));
    let ledger = format!("{IA}/deferred-work.md");
    r.put(
        &ledger,
        &format!(
            "# Deferred work\n\n## From review\n\n- source_spec: `{path}`\n  summary: The contact form has no rate limit.\n"
        ),
    );
    let args = ["import", "--from", "bmad", "--only", &ledger, "--json"];
    let dry = r.json(&[&args[..], &["--dry-run"]].concat());
    let real = r.json(&args);
    let want = format!("touches:{path}");
    assert!(dry["unlinked"].to_string().contains(&want), "{dry}");
    assert_eq!(dry["unlinked"], real["unlinked"]);
    // Imported whole, the link is written and nothing is left out.
    let full = r.import(false);
    assert!(full.get("unlinked").is_none(), "{full}");
    assert!(all_same(&r.import(true)));
}

/// int-k4kfz9#ac1: of two records at one place, the one whose state was
/// set by hand stands for it, and the rewrite keeps that state.
#[test]
fn a_state_set_by_hand_survives_the_merge() {
    let r = Repo::new("import-one-run-hand");
    let path = format!("{IA}/spec-21-9-bound-labels.md");
    r.put(&path, &spec("the label is bound"));
    let first = r.import(false);
    let old = first["items"][0]["id"].as_str().unwrap().to_string();
    let source = first["items"][0]["source"].as_str().unwrap().to_string();
    let base = source.split('#').next().unwrap();
    for (h, tags) in [
        ("0a1b2c3d", &["status-in-progress", "state-by-hand"][..]),
        ("4e5f6a7b", &["status-done"][..]),
    ] {
        let src = format!("{base}#{h}");
        let mut a = vec![
            "record",
            "intent",
            "--title",
            "Bound labels",
            "--supersedes",
            &old,
            "--source",
            &src,
            "--tag",
            "bmad",
            "--json",
        ];
        for t in tags {
            a.extend(["--tag", t]);
        }
        let (code, v) = r.run(&a, "Bound labels.\n");
        assert_eq!(code, 0, "{v}");
    }
    r.put(&path, &spec("the label is bound, and stays bound"));
    r.import(false);
    let live = r.live_at(&path);
    assert_eq!(live.len(), 1, "{live:?}");
    let rec = r.read(&format!(".ktesio/intents/{}.md", live[0]));
    assert!(rec.contains("\"status-in-progress\""), "{rec}");
    assert!(all_same(&r.import(true)));
}
