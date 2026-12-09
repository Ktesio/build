//! A `.codex/config.toml` the repo owner deleted in a commit stays deleted
//! through `ktb init` with no `--host` and `ktb update`'s refresh, until
//! `ktb init --host codex` names the host on purpose (int-tyw031).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const CODEX: &str = ".codex/config.toml";

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A git repo set up for Codex by `ktb init --host codex`, committed.
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-codexdel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::create_dir_all(dir.join("index/kt/es")).unwrap();
        std::fs::write(
            dir.join("index/kt/es/ktesio-build"),
            format!(
                "{{\"name\":\"ktesio-build\",\"vers\":\"{}\",\"yanked\":false}}\n",
                env!("CARGO_PKG_VERSION")
            ),
        )
        .unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q", "-b", "main"]);
        std::fs::write(r.root().join("ktesio.toml"), "[index]\nmodel = \"off\"\n").unwrap();
        let v = r.json(&["init", "--host", "codex", "--json"]);
        assert_eq!(step(&v, CODEX)["state"], "created", "{v}");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-q", "-m", "set up ktb"]);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    /// Delete the Codex file in a commit; its short hash.
    fn delete_codex(&self) -> String {
        self.git(&["rm", "-q", CODEX]);
        self.git(&["commit", "-q", "-m", "drop the codex entry"]);
        self.git(&["log", "-1", "--format=%h"])
    }
    fn run(&self, args: &[&str]) -> Output {
        self.run_on(args, "")
    }
    /// `run` with `first` ahead of everything else on PATH.
    fn run_on(&self, args: &[&str], first: &str) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        // Only ktb's folder and the system's, so no host on this machine is detected.
        let path = format!(
            "{first}{}:/usr/bin:/bin",
            Path::new(bin).parent().unwrap().display()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_HOME", self.dir.join("kh"))
            .env(
                "KTESIO_INDEX_ENDPOINT",
                format!("file://{}", self.dir.join("index").display()),
            )
            .env(
                "KTESIO_RELEASES_ENDPOINT",
                format!("file://{}", self.dir.join("rel").display()),
            )
            .stdin(Stdio::null())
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
    /// `ktb doctor --json`, whatever its exit code.
    fn doctor(&self) -> Value {
        let o = self.run(&["doctor", "--json"]);
        serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stderr)))
    }
    fn has_codex(&self) -> bool {
        self.root().join(CODEX).exists()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn step<'a>(v: &'a Value, path: &str) -> &'a Value {
    v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["path"] == path)
        .unwrap_or_else(|| panic!("no step {path}: {v}"))
}

fn mcp_row(v: &Value) -> &Value {
    let codex = v["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["host"] == "codex")
        .unwrap_or_else(|| panic!("no codex host: {v}"));
    codex["caps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "mcp client")
        .unwrap_or_else(|| panic!("no mcp client row: {codex}"))
}

/// int-tyw031#ac1, int-tyw031#ac2, int-tyw031#ac3: the implicit runs leave
/// the deleted file deleted and say how to restore it; doctor names the
/// commit; `ktb init --host codex` writes it back.
#[test]
fn a_deleted_codex_entry_stays_deleted() {
    let r = Repo::new("stays");
    let h = r.delete_codex();

    for args in [&["init", "--json"][..], &["init", "--dry-run", "--json"]] {
        let v = r.json(args);
        let st = step(&v, CODEX);
        assert_eq!(st["state"], "skipped", "{args:?}: {v}");
        let note = st["note"].as_str().unwrap();
        assert!(note.contains(&format!("deleted in {h}")), "{note}");
        assert!(
            note.contains("`ktb init --host codex` restores it"),
            "{note}"
        );
        assert!(note.contains("`codex exec` needs it"), "{note}");
        assert!(!r.has_codex(), "{args:?} recreated it");
    }

    // `ktb update --init` refreshes a repo whose stamp is from another ktb,
    // with `init --host <ktesio.toml's hosts>` (int-vg9cj4#ac3).
    let stamp = r.root().join(".ktesio/installed");
    std::fs::write(&stamp, "0.0.1 00000000\n").unwrap();
    for args in [
        &["update", "--dry-run", "--json"][..],
        &["update", "--init", "--json"],
    ] {
        let v = r.json(args);
        assert_eq!(v["repo"]["stale"], true, "{v}");
        assert!(v["repo"].get("error").is_none(), "{v}");
        let files = v["repo"]["files"].as_array().cloned().unwrap_or_default();
        assert!(!files.iter().any(|f| f == CODEX), "{args:?}: {v}");
        assert!(v["repo"]["skipped"].as_u64().unwrap() >= 1, "{v}");
        assert!(!r.has_codex(), "{args:?} recreated it");
    }

    let v = r.doctor();
    let row = mcp_row(&v);
    assert_eq!(row["state"], "no", "{row}");
    assert_eq!(row["how"], format!("{CODEX} deleted in {h}"), "{row}");
    assert_eq!(
        row["fallback"],
        "`ktb init --host codex` restores it; `codex exec` needs it to call the ktesio tools",
        "{row}"
    );
    // The refresh marked the repo current, and nothing is left pending.
    let installed = std::fs::read_to_string(&stamp).unwrap();
    assert!(
        installed.starts_with(env!("CARGO_PKG_VERSION")),
        "{installed}"
    );
    let row = v["ktesio"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "installed files")
        .unwrap_or_else(|| panic!("no installed files row: {v}"));
    assert!(!row.to_string().contains(CODEX), "{row}");

    // `--host auto` is the same as no `--host`.
    let v = r.json(&["init", "--host", "auto", "--json"]);
    assert_eq!(step(&v, CODEX)["state"], "skipped", "{v}");
    // A `--host` list a person types that names codex writes it back.
    let v = r.json(&["init", "--host", "claude,codex", "--json"]);
    assert_eq!(step(&v, CODEX)["state"], "created", "{v}");
    let text = std::fs::read_to_string(r.root().join(CODEX)).unwrap();
    assert!(
        text.contains("default_tools_approval_mode = \"approve\""),
        "{text}"
    );
    // Back in place, the implicit run keeps it as it is.
    let v = r.json(&["init", "--json"]);
    assert_eq!(step(&v, CODEX)["state"], "unchanged", "{v}");

    // Re-added in a commit, then missing again: the old deletion no
    // longer counts.
    r.git(&["add", "-A"]);
    r.git(&["commit", "-q", "-m", "restore the codex entry"]);
    std::fs::remove_file(r.root().join(CODEX)).unwrap();
    let v = r.doctor();
    assert!(!mcp_row(&v)["how"].as_str().unwrap().contains("deleted in"));
    let v = r.json(&["init", "--json"]);
    assert_eq!(step(&v, CODEX)["state"], "created", "{v}");
}

/// int-tyw031#ac4: a missing file that no commit deleted is written by
/// `ktb init` as before: one removed but not committed, and one the
/// history never had.
#[test]
fn an_undeleted_codex_entry_is_written() {
    let r = Repo::new("never");
    std::fs::remove_file(r.root().join(CODEX)).unwrap();
    let v = r.doctor();
    let how = mcp_row(&v)["how"].as_str().unwrap().to_string();
    assert!(!how.contains("deleted in"), "{how}");
    let v = r.json(&["init", "--json"]);
    assert_eq!(step(&v, CODEX)["state"], "created", "{v}");
    assert!(r.has_codex());

    // A history without the file at all.
    r.git(&["checkout", "-q", "--orphan", "fresh"]);
    r.git(&["rm", "-q", "--cached", CODEX]);
    r.git(&["commit", "-q", "-m", "fresh start"]);
    std::fs::remove_file(r.root().join(CODEX)).unwrap();
    assert_eq!(r.git(&["log", "--format=%h", "--", CODEX]), "");
    let v = r.json(&["init", "--json"]);
    assert_eq!(step(&v, CODEX)["state"], "created", "{v}");
    assert!(r.has_codex());
}

/// int-tyw031#ac1: a branch that set up Codex and deleted its entry, merged
/// into a main that never had the file, still counts as a deletion: git's
/// default history simplification would prune that branch, and an init that
/// leaves codex out would then keep the stamp, naming codex as behind.
#[test]
fn a_codex_entry_deleted_on_a_merged_branch_stays_deleted() {
    let r = Repo::new("merged");
    r.git(&["branch", "-m", "main", "side"]);
    let h = r.delete_codex();
    // A main that never held the file, then the side branch merged in.
    r.git(&["checkout", "-q", "--orphan", "main"]);
    r.git(&["commit", "-q", "-m", "main without codex"]);
    r.git(&[
        "merge",
        "-q",
        "--no-ff",
        "--allow-unrelated-histories",
        "-m",
        "merge the ktb setup",
        "side",
    ]);
    assert!(!r.has_codex());
    assert_eq!(r.git(&["log", "--format=%h", "--", CODEX]), "");

    let stamp = r.root().join(".ktesio/installed");
    let hash = std::fs::read_to_string(&stamp).unwrap();
    let hash = hash.split_whitespace().nth(1).unwrap().to_string();
    std::fs::write(&stamp, format!("0.0.1 {hash}\n")).unwrap();

    let v = r.json(&["init", "--json"]);
    let note = step(&v, CODEX)["note"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(note.contains(&format!("deleted in {h}")), "{v}");
    assert!(!r.has_codex());

    // An init that names other hosts counts codex as current and moves the
    // stamp, instead of naming codex as behind.
    std::fs::write(&stamp, format!("0.0.1 {hash}\n")).unwrap();
    let v = r.json(&["init", "--host", "claude", "--json"]);
    assert_eq!(step(&v, ".ktesio/installed")["state"], "updated", "{v}");
    let installed = std::fs::read_to_string(&stamp).unwrap();
    assert!(
        installed.starts_with(env!("CARGO_PKG_VERSION")),
        "{installed}"
    );
    assert!(!r.has_codex());
}

/// int-tyw031#ac5: init looks in git's history for a deleted entry only
/// when the file is missing and init would write it. A `git` ahead on PATH
/// logs every call ktb makes.
#[test]
fn the_history_lookup_runs_only_for_a_missing_entry() {
    let r = Repo::new("lookup");
    let shim = r.dir.join("shim");
    std::fs::create_dir_all(&shim).unwrap();
    let log = r.dir.join("git.log");
    let real = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    let real = String::from_utf8_lossy(&real.stdout).trim().to_string();
    std::fs::write(
        shim.join("git"),
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexec '{real}' \"$@\"\n",
            log.display()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(shim.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let first = format!("{}:", shim.display());
    let lookups = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains(" log ") && l.ends_with(CODEX))
            .count()
    };

    // The file is there: nothing to look up.
    let o = r.run_on(&["init", "--json"], &first);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        lookups(),
        0,
        "{}",
        std::fs::read_to_string(&log).unwrap_or_default()
    );

    // Deleted in a commit: init looks, finds it and keeps it deleted.
    let h = r.delete_codex();
    let o = r.run_on(&["init", "--json"], &first);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        lookups() >= 1,
        "{}",
        std::fs::read_to_string(&log).unwrap_or_default()
    );
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(
        step(&v, CODEX)["note"]
            .as_str()
            .unwrap_or_default()
            .contains(&h),
        "{v}"
    );
}
