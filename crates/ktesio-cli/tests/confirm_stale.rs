//! End-to-end: `ktb check --confirm <id>` keeps a `stale` record that is
//! still true from being named again until the code under it changes again.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q"]);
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
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// A record of `kind` with `paths`, written on `created`.
    fn record(&self, kind: &str, id: &str, created: &str, paths: &str) {
        let dir = if kind == "intent" {
            "intents"
        } else {
            "decisions"
        };
        self.put(
            &format!(".ktesio/{dir}/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"About {paths}\"\ncreated = \"{created}\"\npaths = [\"{paths}\"]\n+++\n\nIt holds.\n"
            ),
        );
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The ids `check` with `args` calls stale, each with its message.
    fn stale(&self, args: &[&str]) -> Vec<(String, String)> {
        let mut a = vec!["check", "--json"];
        a.extend(args);
        let out = self.json(&a);
        let mut v: Vec<(String, String)> = out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "stale")
            .map(|f| {
                (
                    f["id"].as_str().unwrap().to_string(),
                    f["msg"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        v.sort();
        v
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const PIN: &str = "dec-p1nned";
const SRC: &str = "dec-src0aa";

fn ids(v: &[(String, String)]) -> Vec<&str> {
    v.iter().map(|(id, _)| id.as_str()).collect()
}

/// int-9q5cxy#ac1, int-9q5cxy#ac2, int-9q5cxy#ac3, int-9q5cxy#ac4
#[test]
fn a_confirmed_stale_record_waits_for_the_next_change() {
    let r = Repo::new("confirm-stale");
    r.put("mise.toml", "[tools]\nnode = \"22.1\"\n");
    r.put("src/app.rs", "fn main() {}\n");
    // Written before the commits below, so both are stale with `--all`.
    r.record("decision", PIN, "2026-01-05", "mise.toml");
    r.record("decision", SRC, "2026-01-05", "src/");
    r.record("intent", "int-n0tdec", "2026-01-05", "src/");
    r.commit("start");
    assert_eq!(ids(&r.stale(&["--all"])), [PIN, SRC]);
    let record = r.read(&format!(".ktesio/decisions/{PIN}.md"));

    // int-9q5cxy#ac1: confirmed, it is not named again; the other one is.
    let out = r.json(&[
        "check",
        "--confirm",
        PIN,
        "--note",
        "version-neutral",
        "--json",
    ]);
    assert_eq!(out["files"], serde_json::json!(["mise.toml"]), "{out}");
    let stamp = r.read(out["path"].as_str().unwrap());
    assert!(
        stamp.contains("version-neutral") && stamp.contains("\"mise.toml\""),
        "{stamp}"
    );
    assert_eq!(ids(&r.stale(&["--all"])), [SRC]);
    // int-9q5cxy#ac3: the record is not edited.
    assert_eq!(r.read(&format!(".ktesio/decisions/{PIN}.md")), record);

    // int-9q5cxy#ac2: the pin moves again: named again, in both scopes.
    r.put("mise.toml", "[tools]\nnode = \"22.2\"\n");
    let touched = r.stale(&[]);
    assert_eq!(ids(&touched), [PIN]);
    assert!(touched[0].1.contains("mise.toml"), "{touched:?}");
    assert_eq!(ids(&r.stale(&["--all"])), [PIN, SRC]);

    // int-9q5cxy#ac3: confirmed again and committed with the change: the
    // confirmation is of the content, so the commit keeps it.
    r.json(&["check", "--confirm", PIN, "--json"]);
    assert!(r.stale(&[]).is_empty());
    r.commit("node 22.2");
    assert_eq!(ids(&r.stale(&["--all"])), [SRC]);

    // int-9q5cxy#ac4: what cannot be confirmed says why, and writes nothing.
    r.record("decision", "dec-t0day0", "2999-01-01", "src/");
    for (args, why) in [
        (vec!["check", "--confirm", "dec-n0ne00"], "no active record"),
        (
            vec!["check", "--confirm", "int-n0tdec"],
            "only those get `stale`",
        ),
        (vec!["check", "--confirm", "dec-t0day0"], "nothing under"),
        (vec!["check", "--note", "why"], "--note goes with --confirm"),
        (
            vec!["check", "--confirm", PIN, "--all"],
            "--confirm takes no --all",
        ),
    ] {
        let o = r.run(&args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains(why), "{args:?}: {err}");
    }
    assert!(
        !r.root().join(".ktesio/confirmed/dec-t0day0.toml").exists()
            && !r.root().join(".ktesio/confirmed/int-n0tdec.toml").exists()
    );
}

/// int-9q5cxy#ac1: a record whose `paths` cover the records folder is not
/// made stale by its own confirmation.
#[test]
fn a_confirmation_is_not_code() {
    let r = Repo::new("confirm-stale-broad");
    // As `ktb init` leaves it: the cache is not committed.
    r.put(".gitignore", ".ktesio/cache/\n");
    // Not a record: its own file is no change to it (int-dzytge#ac1).
    r.put(".ktesio/notes.txt", "Kept by hand.\n");
    r.record("decision", "dec-b0rdaa", "2026-01-05", ".ktesio/");
    r.commit("start");
    assert_eq!(ids(&r.stale(&["--all"])), ["dec-b0rdaa"]);
    let out = r.json(&["check", "--confirm", "dec-b0rdaa", "--json"]);
    let files = out["files"].as_array().unwrap();
    assert!(
        !files
            .iter()
            .any(|f| f.as_str().unwrap().starts_with(".ktesio/confirmed/")),
        "{out}"
    );
    assert!(r.stale(&[]).is_empty());
    r.commit("confirm");
    let all = r.stale(&["--all"]);
    assert!(all.is_empty(), "{all:?}");
}
