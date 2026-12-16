//! End-to-end: a `stale` finding names `ktb check --confirm <id>`, the
//! answer when the record still holds.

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

/// int-gn0txh#ac1
#[test]
fn a_stale_finding_names_the_confirm_command() {
    let r = Repo::new("stale-confirm-hint");
    r.put("src/app.rs", "fn main() {}\n");
    r.record("decision", "dec-h1ntaa", "2026-01-05", "src/");
    r.commit("start");
    let stale = r.stale(&["--all"]);
    assert_eq!(stale.len(), 1, "{stale:?}");
    let (id, msg) = &stale[0];
    assert_eq!(id, "dec-h1ntaa");
    assert!(
        msg.ends_with("is it still true? If so: `ktb check --confirm dec-h1ntaa`"),
        "{msg}"
    );
}

/// int-t08761#ac11: a file whose name git would quote is seen in history as
/// any other: `check --all` calls its decision stale, and `check --confirm`
/// finds the change to confirm.
#[test]
fn a_decision_over_a_non_ascii_path_goes_stale_and_is_confirmed() {
    let r = Repo::new("stale-non-ascii");
    r.put("src/café.rs", "fn brew() {}\n");
    r.record("decision", "dec-caf3aa", "2026-01-05", "src/café.rs");
    r.commit("start");
    let ids = |v: Vec<(String, String)>| v.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    assert_eq!(ids(r.stale(&["--all"])), ["dec-caf3aa"]);
    r.json(&["check", "--confirm", "dec-caf3aa", "--json"]);
    assert!(r.stale(&["--all"]).is_empty());
}
