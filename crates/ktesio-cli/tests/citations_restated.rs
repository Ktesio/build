//! End-to-end: an intent restated only in status (`ktb record intent
//! --supersedes ID --state S`) is the same intent, so files citing its old
//! id get no `stale-citation` (#222). Cites int-j99be7.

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
        r.put(".gitignore", ".ktesio/cache/\n");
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
    fn run(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        c.wait_with_output().unwrap()
    }
    /// The id of the record `ktb record` wrote with `args` and `body`.
    fn record(&self, args: &[&str], body: &str) -> String {
        let mut a = vec!["record", "intent", "--json"];
        a.extend(args);
        let o = self.run(&a, body);
        assert!(
            o.status.success(),
            "{a:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        let out: Value = serde_json::from_slice(&o.stdout).unwrap();
        out["id"].as_str().unwrap().to_string()
    }
    /// Restate intent `id` with status `state`; the new id.
    fn restate(&self, id: &str, state: &str) -> String {
        self.record(&["--supersedes", id, "--state", state], "")
    }
    /// The `stale-citation` messages of `check` with `args`.
    fn stale(&self, args: &[&str]) -> Vec<String> {
        let mut a = vec!["check", "--json"];
        a.extend(args);
        let o = self.run(&a, "");
        assert!(
            o.status.success(),
            "{a:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        let out: Value = serde_json::from_slice(&o.stdout).unwrap();
        out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "stale-citation")
            .map(|f| f["msg"].as_str().unwrap().to_string())
            .collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const BODY: &str = "Users can export.\n\nStatus: open\n\nac1: export writes a file.\n";

/// int-j99be7#ac1: closing an intent leaves its citations alone, before and
/// after the restatement is committed.
#[test]
fn a_status_restatement_keeps_citations_live() {
    let r = Repo::new("cite-restated-status");
    let old = r.record(&["--title", "Export"], BODY);
    r.put(
        "tests/export.rs",
        &format!("// Cites {old}#ac1\n#[test]\nfn export() {{}}\n"),
    );
    r.commit("start");
    let done = r.restate(&old, "done");
    assert_ne!(done, old);
    assert_eq!(r.stale(&[]), Vec::<String>::new(), "uncommitted");
    assert_eq!(
        r.stale(&["--all"]),
        Vec::<String>::new(),
        "uncommitted, --all"
    );
    r.commit("close");
    assert_eq!(r.stale(&["--all"]), Vec::<String>::new(), "committed");
    // Restated again (reopened, then done): still the same intent.
    let open = r.restate(&done, "in-progress");
    r.restate(&open, "done");
    r.commit("again");
    assert_eq!(r.stale(&["--all"]), Vec::<String>::new(), "chain");
}

/// int-j99be7#ac2, int-j99be7#ac3: a rewrite makes the old id stale, whatever status
/// moves follow it; the id after the rewrite stays live.
#[test]
fn a_rewrite_still_makes_citations_stale() {
    let r = Repo::new("cite-restated-body");
    let old = r.record(&["--title", "Export"], BODY);
    let new = r.record(
        &["--title", "Export", "--supersedes", &old],
        "Users can export as CSV.\n\nStatus: open\n\nac1: export writes a CSV file.\n",
    );
    r.put("src/a.rs", &format!("// Cites {old}#ac1\n"));
    r.put("src/b.rs", &format!("// Cites {new}#ac1\n"));
    r.commit("start");
    let head = r.restate(&new, "done");
    r.commit("close");
    let stale = r.stale(&["--all"]);
    assert_eq!(stale.len(), 1, "{stale:?}");
    assert!(
        stale[0].starts_with(&format!("src/a.rs:1 cites {old}, now {head}")),
        "{stale:?}"
    );
}
