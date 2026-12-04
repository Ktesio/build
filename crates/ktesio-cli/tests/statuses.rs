//! End-to-end: a repo's own intent statuses in `[[status]]` (#203): flags
//! steer `next`, `--state` takes the names, `--map-status` renames old
//! tags, and `status`, `digest` and `check` show them. With no
//! `[[status]]`, nothing changes.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// heronis.run's statuses, as the design gives them (no moves).
const HERONIS: &str = r#"
[[status]]
name = "backlog"
description = "Written, not ready to build"
[[status]]
name = "ready-for-dev"
label = "Ready for Dev"
description = "Specced and approved; can be built next"
[[status]]
name = "in-progress"
label = "In Progress"
description = "Being built"
aliases = ["wip"]
active = true
[[status]]
name = "review"
description = "PR open, waiting for review or a GO"
next = false
[[status]]
name = "merged"
description = "Merged; production deploy or apply GO not run yet"
done = true
[[status]]
name = "deployed"
description = "Deploy/apply GO ran; live check not recorded yet"
done = true
[[status]]
name = "done"
description = "Verified live"
done = true
"#;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str, statuses: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-statuses-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put(
            "ktesio.toml",
            &format!("[index]\nmodel = \"off\"\n{statuses}"),
        );
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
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
        assert!(o.status.success(), "git {args:?}");
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", msg]);
    }
    /// An intent written by hand: its status tag, extra front matter, checks.
    fn intent(&self, id: &str, created: &str, status: &str, extra: &str, acs: &str) {
        let tags = if status.is_empty() {
            String::new()
        } else {
            format!("tags = [\"status-{status}\"]\n")
        };
        self.put(
            &format!(".ktesio/intents/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"intent\"\ntitle = \"Work {id}\"\ncreated = \"{created}\"\n{tags}{extra}+++\n\nWhy.\n{acs}"
            ),
        );
    }
    fn run(&self, args: &[&str]) -> Output {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let path = format!(
            "{}:{}",
            Path::new(bin).parent().unwrap().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(bin)
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let mut a = args.to_vec();
        a.push("--json");
        let o = self.run(&a);
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn tags(&self, id: &str) -> Vec<String> {
        let v = self.json(&["recall", id, "--full"]);
        v["records"][0]["tags"]
            .as_array()
            .map(|a| a.iter().map(|t| t.as_str().unwrap().to_string()).collect())
            .unwrap_or_default()
    }
    /// Every file under `.ktesio/`, for "wrote nothing".
    fn records(&self) -> Vec<String> {
        let mut v = Vec::new();
        for d in ["intents", "decisions"] {
            if let Ok(rd) = std::fs::read_dir(self.root().join(".ktesio").join(d)) {
                for e in rd.flatten() {
                    v.push(format!(
                        "{d}/{}:{}",
                        e.file_name().to_string_lossy(),
                        std::fs::read_to_string(e.path()).unwrap()
                    ));
                }
            }
        }
        v.sort();
        v
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn cmd(v: &Value) -> String {
    v["next"]["cmd"].as_str().unwrap_or("").to_string()
}

fn left_of<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["left"]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == id)
        .unwrap_or(&Value::Null)
}

/// int-qn0s8w#ac1: with no `[[status]]`, the built-in four are read as
/// before: `status` has no statuses block and no per-intent status, a
/// tag the four don't name is not read, on-hold is held and in-progress
/// is resumed first.
#[test]
fn no_status_table_answers_as_before() {
    let r = Repo::new("default", "");
    r.intent("int-a00001", "2026-12-01", "", "", "ac1: a\n");
    r.intent("int-a00002", "2026-12-02", "on-hold", "", "ac1: a\n");
    r.intent("int-a00003", "2026-12-03", "in-progress", "", "ac1: a\n");
    r.intent("int-a00004", "2026-12-04", "review", "", "ac1: a\n");
    r.intent("int-a00005", "2026-12-05", "done", "", "ac1: a\n");
    r.commit("records");
    let st = r.json(&["status", "--left"]);
    assert!(st.get("statuses").is_none(), "{st}");
    assert_eq!(cmd(&st), "/ktb-build int-a00003", "{st}");
    let l = &st["left"];
    assert_eq!(
        (l["total"].as_u64(), l["done"].as_u64()),
        (Some(4), Some(1))
    );
    assert_eq!(l["held"], 1);
    for i in l["intents"].as_array().unwrap() {
        assert!(i.get("status").is_none(), "{i}");
    }
    assert_eq!(left_of(&st, "int-a00002")["state"], "held");
    assert_eq!(left_of(&st, "int-a00004")["state"], "todo");
    assert_eq!(left_of(&st, "int-a00003")["state"], "doing");
    let why = st["next"]["why"].as_str().unwrap();
    assert!(why.contains("1 on hold"), "{why}");
    // The four are what --state takes, and the refusal says so as before.
    let o = r.run(&[
        "record",
        "intent",
        "--supersedes",
        "int-a00001",
        "--state",
        "review",
    ]);
    assert_eq!(o.status.code(), Some(2));
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(
        e.contains("--state takes open, in-progress, on-hold, done; to drop an intent"),
        "{e}"
    );
    // A digest shows no statuses table, and check (in the digest too) says
    // nothing about the tag the four don't name.
    let d = r.json(&["digest", "--peek"]);
    assert!(d.get("statuses").is_none(), "{d}");
    let t = d["text"].as_str().unwrap();
    assert!(
        !t.contains("**Statuses**") && !t.contains("status-review"),
        "{t}"
    );
    let c = r.json(&["check"]);
    assert!(
        !c["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"].as_str().unwrap().starts_with("status-")),
        "{c}"
    );
}

/// int-qn0s8w#ac2: `--state` takes a defined name or alias, refuses an
/// undefined word with the list, and resolves a restated id to the live
/// intent.
#[test]
fn state_takes_defined_names_and_resolves_restated_ids() {
    let r = Repo::new("state", HERONIS);
    r.intent("int-b00001", "2026-12-01", "in-progress", "", "ac1: a\n");
    let v = r.json(&[
        "record",
        "intent",
        "--supersedes",
        "int-b00001",
        "--state",
        "review",
    ]);
    let one = v["id"].as_str().unwrap().to_string();
    assert!(r.tags(&one).contains(&"status-review".to_string()));
    // An alias is the status it names.
    let v = r.json(&["record", "intent", "--supersedes", &one, "--state", "WIP"]);
    let two = v["id"].as_str().unwrap().to_string();
    assert!(r.tags(&two).contains(&"status-in-progress".to_string()));
    // Undefined: refused, with the names and aliases.
    let o = r.run(&["record", "intent", "--supersedes", &two, "--state", "open"]);
    assert_eq!(o.status.code(), Some(2));
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(
        e.contains("backlog, ready-for-dev, in-progress, review, merged, deployed, done")
            && e.contains("wip (in-progress)"),
        "{e}"
    );
    // The first id, restated twice since: the live intent is restated.
    let v = r.json(&[
        "record",
        "intent",
        "--supersedes",
        "int-b00001",
        "--state",
        "merged",
    ]);
    assert_eq!(v["resolved_from"], "int-b00001", "{v}");
    let three = v["id"].as_str().unwrap();
    let rec = r.json(&["recall", three, "--full"]);
    assert_eq!(rec["records"][0]["supersedes"][0], two.as_str(), "{rec}");
    assert!(r.tags(three).contains(&"status-merged".to_string()));
    // A chain that forks (a split into two parts) is refused, naming both.
    r.intent("int-b00002", "2026-12-01", "in-progress", "", "ac1: a\n");
    for p in ["int-b00003", "int-b00004"] {
        r.intent(
            p,
            "2026-12-02",
            "in-progress",
            "supersedes = [\"int-b00002\"]\n",
            "ac1: a\n",
        );
    }
    let o = r.run(&[
        "record",
        "intent",
        "--supersedes",
        "int-b00002",
        "--state",
        "review",
    ]);
    assert_eq!(o.status.code(), Some(2));
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains("int-b00003") && e.contains("int-b00004"), "{e}");
    // An intent a decision dropped is still refused.
    let gone = r.json(&[
        "record",
        "decision",
        "--title",
        "Dropped: the work",
        "--supersedes",
        three,
    ]);
    assert!(gone["id"].as_str().is_some());
    let o = r.run(&[
        "record",
        "intent",
        "--supersedes",
        "int-b00001",
        "--state",
        "done",
    ]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("superseded by decision"));
}

/// int-qn0s8w#ac3: `next` never offers a `next = false` intent, resumes an
/// `active` one before a no-flag one, never offers a built intent whatever
/// its status, and lets the dependents of a `done` intent start.
#[test]
fn flags_steer_next() {
    let r = Repo::new("next", HERONIS);
    r.intent("int-c00001", "2026-12-01", "review", "", "ac1: a\n");
    r.intent("int-c00002", "2026-12-02", "ready-for-dev", "", "ac1: a\n");
    // Built: its one check is cited by a tracked test.
    r.intent("int-c00003", "2026-12-03", "ready-for-dev", "", "ac1: a\n");
    r.put("tests/c3.rs", "// int-c00003#ac1\n");
    r.intent("int-c00004", "2026-12-04", "in-progress", "", "ac1: a\n");
    r.commit("records");
    let st = r.json(&["status", "--left"]);
    assert_eq!(cmd(&st), "/ktb-build int-c00004", "{st}");
    assert_eq!(left_of(&st, "int-c00001")["state"], "held");
    assert_eq!(left_of(&st, "int-c00001")["status"], "review");
    assert!(left_of(&st, "int-c00003").is_null(), "built: {st}");
    // The active one moves to review: the no-flag one is next, never the
    // held or the built one.
    r.json(&[
        "record",
        "intent",
        "--supersedes",
        "int-c00004",
        "--state",
        "review",
    ]);
    let st = r.json(&["status"]);
    assert_eq!(cmd(&st), "/ktb-build int-c00002", "{st}");
    let why = st["next"]["why"].as_str().unwrap();
    assert!(why.contains("2 held"), "{why}");

    // A dependent of a merged (done) intent may start; of a review one not.
    let r = Repo::new("next-deps", HERONIS);
    r.intent("int-d00001", "2026-12-01", "merged", "", "ac1: a\n");
    r.intent(
        "int-d00002",
        "2026-12-02",
        "ready-for-dev",
        "links = [\"depends_on:int-d00001\"]\n",
        "ac1: a\n",
    );
    r.intent("int-d00003", "2026-12-03", "review", "", "ac1: a\n");
    r.intent(
        "int-d00004",
        "2026-12-04",
        "ready-for-dev",
        "links = [\"depends_on:int-d00003\"]\n",
        "ac1: a\n",
    );
    r.commit("records");
    let st = r.json(&["status", "--left"]);
    assert_eq!(cmd(&st), "/ktb-build int-d00002", "{st}");
    assert_eq!(st["left"]["done"], 1);
    assert_eq!(left_of(&st, "int-d00004")["waits"][0], "int-d00003");
}

/// int-qn0s8w#ac14: a `[[status]]` table with a bad name, a dropped word as
/// a name, a done status that is also active or held, or a word two
/// statuses claim is refused, naming the status.
#[test]
fn bad_tables_are_refused() {
    for (bad, names) in [
        ("[[status]]\nname = \"Review\"\n", "Review"),
        (
            "[[status]]\nname = \"review\"\n[[status]]\nname = \"review\"\n",
            "review",
        ),
        (
            "[[status]]\nname = \"review\"\naliases = [\"qa\"]\n[[status]]\nname = \"qa\"\n",
            "qa",
        ),
        ("[[status]]\nname = \"review\"\nheld = true\n", "held"),
        ("[[status]]\nname = \"cancelled\"\n", "cancelled"),
        (
            "[[status]]\nname = \"done\"\ndone = true\naliases = [\"cancelled\"]\n",
            "cancelled",
        ),
        (
            "[[status]]\nname = \"merged\"\ndone = true\nnext = false\n",
            "merged",
        ),
    ] {
        let r = Repo::new("bad", bad);
        let o = r.run(&["status", "--json"]);
        assert_eq!(o.status.code(), Some(3), "{bad}");
        let e = String::from_utf8_lossy(&o.stderr);
        assert!(e.contains("ktesio.toml") && e.contains(names), "{bad}: {e}");
    }
}

/// int-qn0s8w#ac15: `status --json` lists each status with its flags,
/// `count` and `built`, the undefined words and the untagged count; the
/// digest shows the Statuses table.
#[test]
fn status_and_digest_show_statuses() {
    let r = Repo::new("show", HERONIS);
    r.intent("int-e00001", "2026-12-01", "ready-for-dev", "", "ac1: a\n");
    r.put("tests/e1.rs", "// int-e00001#ac1\n");
    r.intent("int-e00002", "2026-12-02", "ready-for-dev", "", "ac1: a\n");
    r.intent("int-e00003", "2026-12-03", "merged", "", "ac1: a\n");
    r.intent("int-e00004", "2026-12-04", "open", "", "ac1: a\n");
    r.intent("int-e00005", "2026-12-05", "", "", "ac1: a\n");
    r.commit("records");
    let st = r.json(&["status"]);
    let s = &st["statuses"];
    let row = |n: &str| {
        s["list"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == n)
            .unwrap()
            .clone()
    };
    let names: Vec<&str> = s["list"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "backlog",
            "ready-for-dev",
            "in-progress",
            "review",
            "merged",
            "deployed",
            "done"
        ]
    );
    let ready = row("ready-for-dev");
    assert_eq!(
        (ready["count"].as_u64(), ready["built"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(ready["label"], "Ready for Dev");
    assert!(ready.get("done").is_none() && ready.get("next").is_none());
    assert_eq!(row("in-progress")["active"], true);
    assert_eq!(row("in-progress")["aliases"][0], "wip");
    assert_eq!(row("review")["next"], false);
    assert_eq!(
        (
            row("merged")["done"].as_bool(),
            row("merged")["count"].as_u64()
        ),
        (Some(true), Some(1))
    );
    assert_eq!(s["undefined"][0]["word"], "open");
    assert_eq!(s["undefined"][0]["count"], 1);
    assert_eq!(s["untagged"], 1);

    let d = r.json(&["digest", "--peek"]);
    let t = d["text"].as_str().unwrap();
    assert!(t.contains("**Statuses** · 3 intents in 7 statuses"), "{t}");
    assert!(t.contains("| Status "), "{t}");
    assert!(t.contains("`ready-for-dev` (Ready for Dev)"), "{t}");
    assert!(t.contains("`status-open` (undefined)"), "{t}");
    assert!(t.contains("ktb record intent --map-status"), "{t}");
    assert_eq!(d["statuses"]["untagged"], 1);
}

/// int-qn0s8w#ac12: `--map-status` is a dry run without `--write`, maps
/// aliases on its own, reports words it cannot map, and with `--write`
/// restates exactly the listed intents. `next` names it while undefined
/// tags remain.
#[test]
fn map_status_renames_old_tags() {
    let r = Repo::new("map", HERONIS);
    r.intent("int-f00001", "2026-12-01", "open", "", "ac1: a\n");
    r.intent("int-f00002", "2026-12-02", "open", "", "ac1: a\n");
    r.intent("int-f00003", "2026-12-03", "wip", "", "ac1: a\n");
    r.intent("int-f00004", "2026-12-04", "on-hold", "", "ac1: a\n");
    r.intent("int-f00005", "2026-12-05", "ready-for-dev", "", "ac1: a\n");
    // A defined status beside an old word: left alone, so it keeps it.
    r.intent(
        "int-f00006",
        "2026-12-06",
        "",
        "tags = [\"status-ready-for-dev\", \"status-open\"]\n",
        "ac1: a\n",
    );
    r.commit("records");
    let st = r.json(&["status"]);
    assert_eq!(cmd(&st), "ktb record intent --map-status", "{st}");
    assert!(
        st["next"]["why"]
            .as_str()
            .unwrap()
            .contains("status-open (2)")
    );

    let before = r.records();
    let dry = r.json(&["record", "intent", "--map-status", "open=ready-for-dev"]);
    assert_eq!(r.records(), before, "a dry run writes nothing");
    assert_eq!(dry["write"], false);
    let map = dry["map"].as_array().unwrap();
    assert_eq!(map.len(), 2, "{dry}");
    let open = map.iter().find(|p| p["from"] == "open").unwrap();
    assert_eq!(open["to"], "ready-for-dev");
    assert_eq!(open["by"], "given");
    assert_eq!(open["count"], 2);
    assert_eq!(
        open["intents"],
        serde_json::json!(["int-f00001", "int-f00002"])
    );
    let wip = map.iter().find(|p| p["from"] == "wip").unwrap();
    assert_eq!(
        (wip["to"].as_str(), wip["by"].as_str()),
        (Some("in-progress"), Some("alias"))
    );
    assert_eq!(dry["both"][0]["id"], "int-f00006", "{dry}");
    assert_eq!(dry["unmapped"][0]["word"], "on-hold");
    assert_eq!(dry["unmapped"][0]["intents"][0], "int-f00004");
    // A NEW the repo does not define is refused.
    let o = r.run(&["record", "intent", "--map-status", "open=closed"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(r.records(), before);

    let w = r.json(&[
        "record",
        "intent",
        "--map-status",
        "open=ready-for-dev",
        "on-hold=backlog",
        "--write",
    ]);
    let restated = w["restated"].as_array().unwrap();
    let mut from: Vec<&str> = restated
        .iter()
        .map(|m| m["from"].as_str().unwrap())
        .collect();
    from.sort();
    assert_eq!(
        from,
        ["int-f00001", "int-f00002", "int-f00003", "int-f00004"]
    );
    for m in restated {
        let new = m["to"].as_str().unwrap();
        let tags = r.tags(new);
        let want = match m["from"].as_str().unwrap() {
            "int-f00003" => "status-in-progress",
            "int-f00004" => "status-backlog",
            _ => "status-ready-for-dev",
        };
        assert!(tags.contains(&want.to_string()), "{new}: {tags:?}");
    }
    // Exactly those: one new record each, the defined one left alone.
    assert_eq!(w["written"], 4);
    assert_eq!(r.records().len(), before.len() + 4);
    // Only the intent left alone still carries an old word: counted under
    // `both`, not `undefined`, so `next` does not ask for a mapping that
    // can't clear it.
    let st = r.json(&["status"]);
    assert!(st["statuses"].get("undefined").is_none(), "{st}");
    assert_eq!(st["statuses"]["both"], 1, "{st}");
    assert_ne!(cmd(&st), "ktb record intent --map-status", "{st}");
    let again = r.json(&["record", "intent", "--map-status"]);
    assert_eq!(again["both_count"], 1, "{again}");
    assert!(
        again["next"].as_str().unwrap().contains("--state"),
        "{again}"
    );
    // Restated by hand, nothing is left.
    r.json(&[
        "record",
        "intent",
        "--supersedes",
        "int-f00006",
        "--state",
        "ready-for-dev",
    ]);
    let st = r.json(&["status"]);
    assert!(st["statuses"].get("undefined").is_none(), "{st}");
    assert!(st["statuses"].get("both").is_none(), "{st}");
    assert_ne!(cmd(&st), "ktb record intent --map-status");
}

/// int-qn0s8w#ac13: `check` warns once per undefined status word and, in
/// a repo with `[[status]]`, on a built intent left in a no-flag status.
#[test]
fn check_warns_on_undefined_and_behind() {
    let r = Repo::new("check", HERONIS);
    r.intent("int-g00001", "2026-12-01", "ready-for-dev", "", "ac1: a\n");
    r.put("tests/g1.rs", "// int-g00001#ac1\n");
    r.intent("int-g00002", "2026-12-02", "ready-for-dev", "", "ac1: a\n");
    r.intent("int-g00003", "2026-12-03", "in-progress", "", "ac1: a\n");
    r.put("tests/g3.rs", "// int-g00003#ac1\n");
    r.intent("int-g00004", "2026-12-04", "open", "", "ac1: a\n");
    r.intent("int-g00005", "2026-12-05", "open", "", "ac1: a\n");
    r.commit("records");
    let c = r.json(&["check"]);
    let of = |k: &str| -> Vec<Value> {
        c["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == k)
            .cloned()
            .collect()
    };
    let undefined = of("status-undefined");
    assert_eq!(undefined.len(), 1, "{c}");
    let msg = undefined[0]["msg"].as_str().unwrap();
    assert!(
        msg.contains("status-open on 2 intent(s)") && msg.contains("--map-status open=NEW"),
        "{msg}"
    );
    let behind = of("status-behind");
    assert_eq!(behind.len(), 1, "{c}");
    assert_eq!(behind[0]["id"], "int-g00001");
    assert_eq!(behind[0]["severity"], "warn");

    // Without [[status]]: nothing new, neither the word the four don't
    // name nor built work in `open` (int-qn0s8w#ac1).
    let r = Repo::new("check-default", "");
    r.intent("int-h00001", "2026-12-01", "open", "", "ac1: a\n");
    r.put("tests/h1.rs", "// int-h00001#ac1\n");
    r.intent("int-h00002", "2026-12-02", "review", "", "ac1: a\n");
    r.commit("records");
    let c = r.json(&["check"]);
    let kinds: Vec<&str> = c["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.is_empty(), "{c}");
}
