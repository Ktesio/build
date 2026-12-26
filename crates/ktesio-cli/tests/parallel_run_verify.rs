//! End-to-end tests for Epic 3 (`int-29becm`):
//! - ac1: parallel worktree execution in `ktb run` (`--parallel` / `[run] parallel`)
//! - ac2: concurrent `[verify] parallel = true` with deterministic output, caching, and cancellation
//! - ac3: graph-selected `[verify]` lanes (`graph = true`) with missing/stale index fallback

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use serde_json::{Value, json};

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-ep3-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        r.put(
            "ktesio.toml",
            "[index]\nmodel = \"off\"\n[verify]\ndetect = false\nrequire_ac_tests = false\n\
             [tiers.claude.fast]\nmodel = \"m\"\neffort = \"low\"\n\
             [tiers.claude.balanced]\nmodel = \"m\"\neffort = \"medium\"\n\
             [tiers.claude.deep]\nmodel = \"m\"\neffort = \"high\"\n",
        );
        r.put(".gitignore", ".ktesio/cache/\n");
        std::fs::create_dir_all(r.root().join(".ktesio")).unwrap();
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

    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    fn ktb(&self, args: &[&str], stdin: &str) -> (bool, Value, String) {
        use std::io::Write;
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut child = Command::new(bin)
            .args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&o.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
        let v = serde_json::from_str(&stdout).unwrap_or(Value::Null);
        (o.status.success(), v, format!("{stdout}{stderr}"))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-29becm#ac1: `ktb run --parallel` executes independent tasks in the same
/// dependency group concurrently in isolated ephemeral git worktrees, merges
/// passing commits in deterministic order, and cleans up worktrees on success
/// or failure without leaving partial state on the main checkout.
#[test]
fn parallel_worktree_run_merges_deterministically_and_cleans_up() {
    let r = Repo::new("run-parallel");
    let log_dir = r.dir.join("worker-logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let runner_cmd = format!(
        "pwd > '{}/'$KTESIO_TASK_IDX'.pwd'; \
         if [ \"$KTESIO_TASK_IDX\" = \"0\" ]; then echo skel > src/skel.txt; \
         elif [ \"$KTESIO_TASK_IDX\" = \"1\" ]; then sleep 0.25; echo alpha > src/a.txt; \
         elif [ \"$KTESIO_TASK_IDX\" = \"2\" ]; then sleep 0.25; echo beta > src/b.txt; \
         else echo gamma > src/c.txt; fi; echo done",
        log_dir.display()
    );
    r.put(
        "ktesio.toml",
        &format!(
            "[index]\nmodel = \"off\"\n[verify]\ndetect = false\nrequire_ac_tests = false\n\
             [run]\ncmd = {runner_cmd:?}\n\
             [tiers.claude.fast]\nmodel = \"m\"\neffort = \"low\"\n\
             [tiers.claude.balanced]\nmodel = \"m\"\neffort = \"medium\"\n\
             [tiers.claude.deep]\nmodel = \"m\"\neffort = \"high\"\n"
        ),
    );
    r.put("src/base.txt", "base\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "start"]);

    // Task 0 is the walking skeleton (group 0); tasks 1 & 2 share parallel group 1;
    // task 3 depends on both (group 2).
    let plan = json!({
        "tasks": [
            {"goal": "Write skeleton", "files": ["src/skel.txt"], "check": "test -f src/skel.txt"},
            {"goal": "Write alpha", "files": ["src/a.txt"], "check": "test -f src/a.txt"},
            {"goal": "Write beta", "files": ["src/b.txt"], "check": "test -f src/b.txt"},
            {"goal": "Write gamma", "files": ["src/c.txt"], "depends": [1, 2], "check": "test -f src/c.txt"}
        ]
    });
    let (ok, p, raw) = r.ktb(&["plan"], &plan.to_string());
    assert!(ok, "plan: {raw}");
    assert_eq!(p["tasks"][0]["group"], 0);
    assert_eq!(p["tasks"][1]["group"], 1);
    assert_eq!(p["tasks"][2]["group"], 1);
    assert_eq!(p["tasks"][3]["group"], 2);

    let (ok, out, raw) = r.ktb(&["run", "--parallel"], "");
    assert!(ok && out["pass"] == true, "run --parallel: {raw}");
    let tasks = out["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 4);
    assert!(tasks.iter().all(|t| t["status"] == "done"), "{out}");

    // Tasks 1 and 2 ran in distinct ephemeral worktrees, neither equal to main root.
    let main_canon = std::fs::canonicalize(r.root()).unwrap();
    let raw_pwd1 = std::fs::read_to_string(log_dir.join("1.pwd")).unwrap();
    let raw_pwd2 = std::fs::read_to_string(log_dir.join("2.pwd")).unwrap();
    assert_ne!(raw_pwd1.trim(), raw_pwd2.trim());
    assert_ne!(Path::new(raw_pwd1.trim()), main_canon.as_path());
    assert_ne!(Path::new(raw_pwd2.trim()), main_canon.as_path());
    assert!(raw_pwd1.contains(".ktesio/cache/worktrees"), "{raw_pwd1}");
    assert!(raw_pwd2.contains(".ktesio/cache/worktrees"), "{raw_pwd2}");

    // Commits landed in deterministic idx order (0, then 1, then 2, then 3).
    let log = r.git(&["log", "--reverse", "--format=%H"]);
    let shas: Vec<&str> = log.lines().collect();
    let positions: Vec<usize> = tasks
        .iter()
        .map(|t| {
            shas.iter()
                .position(|s| *s == t["sha"].as_str().unwrap())
                .unwrap()
        })
        .collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "{positions:?}");

    // All files exist on main checkout and zero ephemeral worktrees remain.
    for f in ["src/skel.txt", "src/a.txt", "src/b.txt", "src/c.txt"] {
        assert!(r.root().join(f).is_file(), "missing {f}");
    }
    assert!(!r.root().join(".ktesio/cache/worktrees").exists());
    let wt_list = r.git(&["worktree", "list", "--porcelain"]);
    assert_eq!(
        wt_list
            .lines()
            .filter(|l| l.starts_with("worktree "))
            .count(),
        1,
        "ephemeral worktrees leaked: {wt_list}"
    );

    // Failure scenario with `[run] parallel = true`: task 1 passes, task 2 fails;
    // main checkout remains clean with zero leaked worktrees.
    let fail_cmd = "if [ \"$KTESIO_TASK_IDX\" = \"0\" ]; then echo s2 > src/s2.txt; \
                    elif [ \"$KTESIO_TASK_IDX\" = \"1\" ]; then echo ok > src/d.txt; \
                    else echo bad > src/e.txt; fi; echo done";
    r.put(
        "ktesio.toml",
        &format!(
            "[index]\nmodel = \"off\"\n[verify]\ndetect = false\nrequire_ac_tests = false\n\
             [run]\ncmd = {fail_cmd:?}\nparallel = true\n\
             [tiers.claude.fast]\nmodel = \"m\"\neffort = \"low\"\n\
             [tiers.claude.balanced]\nmodel = \"m\"\neffort = \"medium\"\n\
             [tiers.claude.deep]\nmodel = \"m\"\neffort = \"high\"\n"
        ),
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "config parallel"]);

    let plan2 = json!({
        "tasks": [
            {"goal": "Skel 2", "files": ["src/s2.txt"], "check": "test -f src/s2.txt"},
            {"goal": "Pass d", "files": ["src/d.txt"], "check": "test -f src/d.txt"},
            {"goal": "Fail e", "files": ["src/e.txt"], "check": "false"}
        ]
    });
    let (ok, _, raw) = r.ktb(&["plan"], &plan2.to_string());
    assert!(ok, "plan2: {raw}");
    let (ok, out2, raw) = r.ktb(&["run"], "");
    assert!(!ok && out2["pass"] == false, "expected partial stop: {raw}");
    let tasks2 = out2["tasks"].as_array().unwrap();
    assert_eq!(tasks2[0]["status"], "done");
    assert_eq!(tasks2[1]["status"], "done");
    assert_eq!(tasks2[2]["status"], "stopped");
    assert!(r.root().join("src/d.txt").is_file());
    assert!(!r.root().join("src/e.txt").exists());
    assert!(
        r.git(&["status", "--porcelain"]).trim().is_empty(),
        "main checkout must have no partial state"
    );
    assert!(!r.root().join(".ktesio/cache/worktrees").exists());
}

/// int-29becm#ac2: `[verify] parallel = true` runs independent verification
/// commands concurrently, preserves deterministic reporting order, and keeps
/// check caching intact.
#[test]
fn parallel_verify_runs_concurrently_deterministically_and_caches() {
    let r = Repo::new("verify-parallel");
    let marker_dir = r.dir.join("par-markers");
    std::fs::create_dir_all(&marker_dir).unwrap();
    let m1 = marker_dir.join("one");
    let m2 = marker_dir.join("two");
    let m3 = marker_dir.join("three");
    let c1 = format!("sleep 0.45 && touch '{}' && echo lane-one", m1.display());
    let c2 = format!("sleep 0.45 && touch '{}' && echo lane-two", m2.display());
    let c3 = format!("sleep 0.45 && touch '{}' && echo lane-three", m3.display());
    r.put(
        "ktesio.toml",
        &format!(
            "[index]\nmodel = \"off\"\n[verify]\ndetect = false\nrequire_ac_tests = false\n\
             parallel = true\ncommands = [{c1:?}, {c2:?}, {c3:?}]\n"
        ),
    );
    r.put("src/lib.rs", "pub fn a() {}\n");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "init"]);
    r.put("src/lib.rs", "pub fn a() { let _ = 1; }\n");

    let t0 = Instant::now();
    let (ok, out, raw) = r.ktb(&["verify", "parallel check"], "");
    let elapsed = t0.elapsed();
    assert!(ok && out["pass"] == true, "verify: {raw}");
    let ran = out["ran"].as_array().unwrap();
    let sum_ms: u64 = ran.iter().map(|x| x["ms"].as_u64().unwrap()).sum();
    let total_ms = out["ms"].as_u64().unwrap();
    // 3 * 450ms sequentially would sum >= 1350ms and take >= 1350ms wall;
    // parallel verify finishes well below the sum of its lane durations.
    assert!(
        sum_ms >= 1200 && total_ms < sum_ms - 300,
        "expected concurrent execution (total_ms={total_ms}, sum_ms={sum_ms}, wall={}ms)",
        elapsed.as_millis()
    );
    let cmds: Vec<&str> = ran.iter().map(|x| x["cmd"].as_str().unwrap()).collect();
    assert_eq!(cmds, vec![c1.as_str(), c2.as_str(), c3.as_str()]);
    assert!(ran.iter().all(|x| x["ok"] == true && x["cached"] != true));

    // Second verify on identical tree hits verify_cache for all 3 lanes.
    let (ok, out2, raw) = r.ktb(&["verify", "parallel check"], "");
    assert!(ok && out2["pass"] == true, "cached verify: {raw}");
    let ran2 = out2["ran"].as_array().unwrap();
    assert_eq!(ran2.len(), 3);
    assert!(
        ran2.iter().all(|x| x["cached"] == true),
        "expected all cached: {out2}"
    );

    // Deterministic order when middle command fails while others pass (and passing ones cache).
    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n[verify]\ndetect = false\nrequire_ac_tests = false\n\
         parallel = true\ncommands = [\n\
           \"sleep 0.15 && echo first-ok\",\n\
           \"echo middle-boom && exit 1\",\n\
           \"echo third-ok\",\n\
         ]\n",
    );
    let (ok, out3, _) = r.ktb(&["verify", "parallel failure"], "");
    assert!(!ok && out3["pass"] == false);
    let ran3 = out3["ran"].as_array().unwrap();
    assert_eq!(ran3.len(), 3);
    assert_eq!(ran3[0]["cmd"], "sleep 0.15 && echo first-ok");
    assert_eq!(ran3[0]["ok"], true);
    assert_eq!(ran3[1]["cmd"], "echo middle-boom && exit 1");
    assert_eq!(ran3[1]["ok"], false);
    assert_eq!(ran3[2]["cmd"], "echo third-ok");
    assert_eq!(ran3[2]["ok"], true);
    assert!(
        out3["failure"].as_str().unwrap().contains("middle-boom"),
        "{out3}"
    );
}

/// int-29becm#ac3: `[verify]` commands with `graph = true` run whenever
/// changed files transitively reach their covered paths via the code index
/// graph, skip unrelated lanes, and fall back to running all when the index
/// is missing or stale.
#[test]
fn graph_selected_verify_follows_transitive_edges_and_falls_back() {
    let r = Repo::new("verify-graph");
    r.put(
        "ktesio.toml",
        "[index]\nmodel = \"off\"\n[verify]\ndetect = false\nrequire_ac_tests = false\n\
         commands = [\n\
           { run = \"echo app-lane\", paths = [\"src/app.rs\"], graph = true },\n\
           { run = \"echo other-lane\", paths = [\"src/other.rs\"], graph = true },\n\
         ]\n",
    );
    // 2-hop dependency chain: src/app.rs -> src/mid.rs -> src/core.rs; src/other.rs is unrelated.
    r.put("src/core.rs", "pub fn compute_core_token() -> i32 { 1 }\n");
    r.put(
        "src/mid.rs",
        "pub fn bridge_mid_token() -> i32 { compute_core_token() + 1 }\n",
    );
    r.put(
        "src/app.rs",
        "pub fn run_app_entry() -> i32 { bridge_mid_token() + 1 }\n",
    );
    r.put(
        "src/other.rs",
        "pub fn unrelated_other_job() -> i32 { 9 }\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "graph base"]);

    // 1. Sync index at HEAD, then edit src/core.rs (2 hops from src/app.rs).
    let (ok, _, raw) = r.ktb(&["sync"], "");
    assert!(ok, "sync: {raw}");
    r.put("src/core.rs", "pub fn compute_core_token() -> i32 { 42 }\n");

    let (ok, out, raw) = r.ktb(&["verify", "edit core"], "");
    assert!(ok && out["pass"] == true, "graph verify: {raw}");
    let cmds: Vec<&str> = out["ran"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["cmd"].as_str().unwrap())
        .collect();
    assert_eq!(
        cmds,
        vec!["echo app-lane"],
        "expected transitive hit only: {out}"
    );

    // 2. Make index stale (commit without syncing): must fall back to running ALL graph lanes.
    r.git(&["add", "src/core.rs"]);
    r.git(&["commit", "-qm", "advance head without sync"]);
    r.put("src/core.rs", "pub fn compute_core_token() -> i32 { 99 }\n");

    let (ok, out_stale, raw) = r.ktb(&["verify", "stale index"], "");
    assert!(ok && out_stale["pass"] == true, "stale verify: {raw}");
    let cmds_stale: Vec<&str> = out_stale["ran"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["cmd"].as_str().unwrap())
        .collect();
    assert_eq!(
        cmds_stale,
        vec!["echo app-lane", "echo other-lane"],
        "stale index must fall back to all graph lanes: {out_stale}"
    );

    // 3. Delete index entirely: must also fall back to running ALL graph lanes.
    let _ = std::fs::remove_file(r.root().join(".ktesio/cache/index.db"));
    let (ok, out_missing, raw) = r.ktb(&["verify", "missing index"], "");
    assert!(ok && out_missing["pass"] == true, "missing verify: {raw}");
    let cmds_missing: Vec<&str> = out_missing["ran"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["cmd"].as_str().unwrap())
        .collect();
    assert_eq!(
        cmds_missing,
        vec!["echo app-lane", "echo other-lane"],
        "missing index must fall back to all graph lanes: {out_missing}"
    );
}
