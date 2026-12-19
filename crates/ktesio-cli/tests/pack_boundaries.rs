//! Exercise the rendered Markdown and the on-disk pack cache through the CLI.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use ktesio_context::PackOut;
use ktesio_model::est_tokens;

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ktesio-boundary-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let f = Self(dir);
        fs::create_dir(f.0.join("home")).unwrap();
        f.put("ktesio.toml", "[index]\nmodel = 'off'\n");
        f
    }

    fn put(&self, file: &str, body: &str) {
        let path = self.0.join("repo").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn record(&self, kind: &str, id: &str, title: &str, body: &str) {
        let check = if kind == "control" {
            "check = 'true'\nseverity = 'error'\n"
        } else {
            ""
        };
        self.put(
            &format!(".ktesio/{kind}s/{id}.md"),
            &format!(
                "+++\nid = '{id}'\nkind = '{kind}'\ntitle = '{title}'\n{check}+++\n\n{body}\n"
            ),
        );
    }

    fn limit(&self, tier: &str, tokens: usize) {
        self.put(
            "ktesio.toml",
            &format!("[index]\nmodel = 'off'\n[budgets]\n{tier} = {tokens}\n"),
        );
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .current_dir(self.0.join("repo"))
            .env_clear()
            .env("HOME", self.0.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn pack(&self, args: &[&str]) -> PackOut {
        let out = self.run(args, "");
        assert!(out.status.success(), "{out:?}");
        let p: PackOut = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(p.tokens, est_tokens(&p.pack));
        assert!(p.tokens <= p.budget, "{p:?}");
        p
    }

    fn twice(&self, args: &[&str]) -> PackOut {
        let first = self.pack(args);
        let hit = self.pack(args);
        assert!(!first.cached && hit.cached);
        assert_eq!(first.pack, hit.pack);
        assert_eq!(first.ids, hit.ids);
        assert_eq!(first.files, hit.files);
        assert_eq!(first.budget, hit.budget);
        first
    }
}

// int-mgrbch#ac1: seven headings, including the separators, charged exactly once.
#[test]
fn seven_sections_at_the_limit_and_one_token_below() {
    let f = Fixture::new("seven");
    f.record("control", "ctl-aaaaaa", "Compile", "Build cleanly.");
    f.record("lesson", "les-aaaaaa", "Measure", "Use real data.");
    f.record(
        "decision",
        "dec-aaaaaa",
        "Currency",
        "Use euros.\n\nStore whole cents.",
    );
    f.put("src/pay.rs", "pub fn pay_invoice() {}\n");
    f.put(
        "src/cart.rs",
        "pub fn checkout() { crate::pay::pay_invoice(); }\n",
    );

    for (tier, default) in [("fast", 4000), ("balanced", 12000), ("deep", 30000)] {
        let args = [
            "pack",
            "Réviser",
            "--file",
            "src/pay.rs",
            "--id",
            "dec-aaaaaa",
            "--tier",
            tier,
        ];
        let all = f.twice(&args);
        assert_eq!(all.budget, default);
        assert_eq!(all.pack.matches("\n## ").count(), 7, "{}", all.pack);
        assert!(
            all.pack
                .contains("## Repo decisions\n- dec-aaaaaa Currency: Use euros.")
        );
        assert!(
            all.pack
                .contains("## Related records\n### dec-aaaaaa Currency (decision)")
        );
        assert_eq!(all.pack.matches("Store whole cents.").count(), 1);
        f.limit(tier, all.tokens);
        let exact = f.twice(&args);
        assert_eq!(exact.budget, all.tokens);
        assert_eq!(exact.pack, all.pack);
        f.limit(tier, all.tokens - 1);
        let below = f.twice(&args);
        assert_eq!(below.budget, all.tokens - 1);
        assert_eq!(below.files, ["src/pay.rs"]);
        assert_eq!(
            below.pack,
            all.pack.split_once("\n## Neighbouring modules").unwrap().0
        );
    }
}

// int-mgrbch#ac1: a named record may also be a global rule or the task itself.
#[test]
fn multiple_routes_to_a_record_do_not_repeat_its_body() {
    let f = Fixture::new("routes");
    f.record("control", "ctl-aaaaaa", "Compile", "Build cleanly.");
    f.record("lesson", "les-aaaaaa", "Measure", "Use real data.");
    f.record("intent", "int-aaaaaa", "Publish", "Ship once.");
    for task in ["int-aaaaaa", "ctl-aaaaaa", "les-aaaaaa"] {
        let p = f.twice(&[
            "pack",
            task,
            "--id",
            "int-aaaaaa",
            "--id",
            "ctl-aaaaaa",
            "--id",
            "les-aaaaaa",
        ]);
        for body in ["Build cleanly.", "Use real data.", "Ship once."] {
            assert_eq!(p.pack.matches(body).count(), 1, "{}", p.pack);
        }
        assert!(
            p.pack.contains(&format!("## Task\n### {task} ")),
            "{}",
            p.pack
        );
        assert_eq!(p.ids.len(), 3);
    }
}

// int-mgrbch#ac2: reserve every control before spending the budget on task details.
#[test]
fn minimum_includes_the_named_task_and_each_control() {
    let f = Fixture::new("minimum");
    f.record("control", "ctl-aaaaaa", "Compile", "Build cleanly.");
    f.record("control", "ctl-bbbbbb", "Test", "Check every case.");
    let goal = format!("{}界", "é".repeat(149));
    let input = serde_json::json!({"tasks": [{"goal": goal, "check": "true"}]});
    let plan = f.run(&["plan"], &input.to_string());
    assert!(plan.status.success(), "{plan:?}");
    let plan: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    let task = plan["tasks"][0]["id"].as_str().unwrap();
    let args = ["pack", task, "--tier", "fast"];
    let minimum = format!(
        "# Ktesio Build context pack\n\n## Controls\n- ctl-aaaaaa Compile\n- ctl-bbbbbb Test\n\n## Task\n- {task} {}...\n",
        "é".repeat(149)
    );
    let needed = est_tokens(&minimum);
    f.limit("fast", needed);
    let p = f.twice(&args);
    assert_eq!(p.pack, minimum);
    assert_eq!(p.ids, ["ctl-aaaaaa", "ctl-bbbbbb"]);
    f.limit("fast", needed - 1);
    let err = f.run(&args, "");
    assert_eq!(err.status.code(), Some(2), "{err:?}");
    let why = String::from_utf8_lossy(&err.stderr);
    assert!(
        why.contains(&format!("at least {needed}"))
            && why.contains("controls")
            && why.contains("task"),
        "{why}"
    );
}

// int-mgrbch#ac2: the heading costs tokens even with no task or records.
#[test]
fn the_header_alone_must_fit() {
    let f = Fixture::new("header");
    let header = "# Ktesio Build context pack\n";
    let needed = est_tokens(header);
    f.limit("balanced", needed);
    assert_eq!(f.twice(&["pack"]).pack, header);
    f.limit("balanced", needed - 1);
    let err = f.run(&["pack"], "");
    assert_eq!(err.status.code(), Some(2), "{err:?}");
    assert!(String::from_utf8_lossy(&err.stderr).contains(&format!("at least {needed}")));
}

// int-mgrbch#ac2: a path control shares its heading with optional records.
// The task is one byte over the first-line cutoff, so adding "..." costs more.
#[test]
fn a_control_in_scope_survives_before_optional_details() {
    let f = Fixture::new("scope");
    f.put("src/pay.rs", "pub fn pay_invoice() {}\n");
    f.put(
        ".ktesio/controls/ctl-aaaaaa.md",
        "+++\nid = 'ctl-aaaaaa'\nkind = 'control'\ntitle = 'Check amounts'\n\
         paths = ['src/pay.rs']\ncheck = 'true'\nseverity = 'error'\n+++\n\nUse cents.\n",
    );
    f.record("intent", "int-aaaaaa", "Fees", "Round down.");
    let task = "a".repeat(301);
    let args = ["pack", &task, "--file", "src/pay.rs", "--id", "int-aaaaaa"];
    let minimum = format!(
        "# Ktesio Build context pack\n\n## Task\n{task}\n\n## Related records\n- ctl-aaaaaa Check amounts\n"
    );
    f.limit("balanced", est_tokens(&minimum));
    let p = f.twice(&args);
    assert_eq!(p.pack, minimum);
    assert_eq!(p.ids, ["ctl-aaaaaa"]);
    assert!(p.files.is_empty());
}

fn check_new_file_minimum(f: &Fixture, args: &[&str], task: &str) {
    for (id, path) in [
        ("ctl-aaaaaa", "src/*.rs"),
        ("ctl-bbbbbb", "src/new.rs"),
        ("ctl-cccccc", "src/other.rs"),
    ] {
        f.put(
            &format!(".ktesio/controls/{id}.md"),
            &format!(
                "+++\nid = '{id}'\nkind = 'control'\ntitle = 'Check {path}'\n\
                 paths = ['{path}']\ncheck = 'true'\nseverity = 'error'\n+++\n\nCheck it.\n"
            ),
        );
    }
    let minimum = format!(
        "# Ktesio Build context pack\n{task}\n## Related records\n\
         - ctl-aaaaaa Check src/*.rs\n- ctl-bbbbbb Check src/new.rs\n"
    );
    let needed = est_tokens(&minimum);
    f.limit("balanced", needed);
    let p = f.twice(args);
    assert_eq!(p.pack, minimum);
    assert_eq!(p.ids, ["ctl-aaaaaa", "ctl-bbbbbb"]);
    assert!(p.files.is_empty());

    f.limit("balanced", needed - 1);
    let err = f.run(args, "");
    assert_eq!(err.status.code(), Some(2), "{err:?}");
    assert!(String::from_utf8_lossy(&err.stderr).contains(&format!("at least {needed}")));
}

// int-mgrbch#ac2: a planned file needs its controls before it exists.
#[test]
fn planned_new_file_reserves_matching_controls() {
    let f = Fixture::new("planned-new");
    let input = serde_json::json!({"tasks": [{
        "goal": "Add parser", "files": ["src/new.rs"], "check": "true"
    }]});
    let plan = f.run(&["plan"], &input.to_string());
    assert!(plan.status.success(), "{plan:?}");
    let plan: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    let task = plan["tasks"][0]["id"].as_str().unwrap();
    check_new_file_minimum(
        &f,
        &["pack", task],
        &format!("\n## Task\n- {task} Add parser\n"),
    );
}

// int-mgrbch#ac2: --file alone also sets scope without an index entry.
#[test]
fn explicit_new_file_reserves_matching_controls() {
    let f = Fixture::new("explicit-new");
    check_new_file_minimum(&f, &["pack", "--file", "src/new.rs"], "");
}
