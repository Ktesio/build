//! End-to-end: `check` names a supersedes chain that forks into more than
//! one live record, and a link to a superseded record keeps reading as its
//! live record, citations included (#250, #253).

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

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
    /// An intent written on `created`, with `extra` front matter lines and
    /// two checks.
    fn intent(&self, id: &str, created: &str, extra: &str) {
        self.record(id, "Deferred: the trust page note", created, extra);
    }
    /// A record of the kind its id names, titled `title`.
    fn record(&self, id: &str, title: &str, created: &str, extra: &str) {
        let (kind, dir) = match &id[..3] {
            "int" => ("intent", "intents"),
            "dec" => ("decision", "decisions"),
            _ => ("assumption", "assumptions"),
        };
        self.put(
            &format!(".ktesio/{dir}/{id}.md"),
            &format!(
                "+++\nid = \"{id}\"\nkind = \"{kind}\"\ntitle = \"{title}\"\ncreated = \"{created}\"\n{extra}+++\n\nac1: the page says where data lives\nac2: the page says what stays\n"
            ),
        );
    }
    fn ktb(&self, args: &[&str], stdin: &str) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let _ = pipe.write_all(stdin.as_bytes());
        drop(pipe);
        let o = child.wait_with_output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The `forked-chain` findings of `check` with `args`, as (id, msg).
    fn forks(&self, args: &[&str]) -> Vec<(String, String)> {
        let mut a = vec!["check", "--json"];
        a.extend(args);
        let out = self.ktb(&a, "");
        out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "forked-chain")
            .map(|f| {
                assert_eq!(f["severity"], "warn", "{f}");
                (
                    f["id"].as_str().unwrap().to_string(),
                    f["msg"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }
    /// The checks `status` still misses for intent `id`.
    fn missing(&self, id: &str) -> Value {
        let s = self.ktb(&["status", "--left", "--json"], "");
        s["left"]["intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .map(|i| i["missing"].clone())
            .unwrap_or_else(|| panic!("{id} not left: {s}"))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Two branches each restated int-f0rk00; the second was restated again.
/// int-dfrd01 links the fork, int-dfrd02 a record past it.
fn forked(r: &Repo) {
    r.intent("int-f0rk00", "2026-11-28", "");
    r.intent(
        "int-brnch1",
        "2026-12-01",
        "supersedes = [\"int-f0rk00\"]\ntags = [\"status-open\"]\n",
    );
    r.intent(
        "int-brnch2",
        "2026-12-02",
        "supersedes = [\"int-f0rk00\"]\n",
    );
    r.intent(
        "int-brnch3",
        "2026-12-03",
        "supersedes = [\"int-brnch2\"]\n",
    );
    r.intent(
        "int-dfrd01",
        "2026-12-04",
        "links = [\"touches:int-f0rk00\"]\n",
    );
    r.intent(
        "int-dfrd02",
        "2026-12-04",
        "links = [\"touches:int-brnch2\"]\n",
    );
}

/// int-5a87j0#ac1
#[test]
fn a_forked_chain_names_every_live_end_and_its_links() {
    let r = Repo::new("forked-chain");
    forked(&r);
    r.commit("records");
    let want = "int-f0rk00 is superseded by 2 live records: int-brnch1, int-brnch3 (by int-brnch2); a link to it reads as int-brnch3, as the links of int-dfrd01 do. Keep one: write the record that stands for them, its body on stdin, with `ktb record intent --title \"…\" --supersedes int-brnch1 --supersedes int-brnch3`; an intent whose body is one of theirs word for word keeps that one's citations";
    for args in [&["--all"][..], &[][..]] {
        let forks = r.forks(args);
        assert_eq!(forks.len(), 1, "{args:?}: {forks:?}");
        assert_eq!(forks[0].0, "int-f0rk00");
        assert_eq!(forks[0].1, want);
        // A link past the fork reads one way: it is not named.
        assert!(!forks[0].1.contains("int-dfrd02"), "{}", forks[0].1);
    }
}

/// int-5a87j0#ac2
#[test]
fn one_record_over_every_end_settles_the_fork_and_keeps_citations() {
    let r = Repo::new("forked-chain-settled");
    forked(&r);
    r.put("tests/trust.rs", "// int-brnch1#ac1\n");
    r.commit("records");
    assert_eq!(r.forks(&["--all"]).len(), 1);
    let v = r.ktb(
        &[
            "record",
            "intent",
            "--title",
            "Deferred: the trust page note",
            "--supersedes",
            "int-brnch1",
            "--supersedes",
            "int-brnch3",
            "--json",
        ],
        "ac1: the page says where data lives\nac2: the page says what stays\n",
    );
    let id = v["id"].as_str().unwrap().to_string();
    r.commit("settle the fork");
    assert!(r.forks(&["--all"]).is_empty());
    // Its body is int-brnch1's word for word: int-brnch1#ac1 still counts.
    assert_eq!(r.missing(&id), serde_json::json!(["ac2"]));
}

/// int-5a87j0#ac3
#[test]
fn one_live_end_gets_no_finding() {
    let r = Repo::new("forked-chain-one-end");
    // A fork that met again.
    r.intent("int-cnvrg0", "2026-11-28", "");
    r.intent(
        "int-cnvrg1",
        "2026-12-01",
        "supersedes = [\"int-cnvrg0\"]\n",
    );
    r.intent(
        "int-cnvrg2",
        "2026-12-01",
        "supersedes = [\"int-cnvrg0\"]\n",
    );
    r.intent(
        "int-cnvrg3",
        "2026-12-02",
        "supersedes = [\"int-cnvrg1\", \"int-cnvrg2\"]\n",
    );
    // A plain restatement and a link to the old id.
    r.intent("int-s1ngre", "2026-11-28", "");
    r.intent(
        "int-s1ngr2",
        "2026-12-01",
        "supersedes = [\"int-s1ngre\"]\n",
    );
    r.intent(
        "int-dfrd03",
        "2026-12-04",
        "links = [\"touches:int-s1ngre\"]\n",
    );
    // A split: two parts under their own titles, one with the source.
    r.record(
        "int-sp1t00",
        "Invitations",
        "2026-11-28",
        "source = \"docs/epic.md@Invitations#aa\"\n",
    );
    r.record(
        "int-sp1t01",
        "Invitations: send",
        "2026-12-01",
        "supersedes = [\"int-sp1t00\"]\nsource = \"docs/epic.md@Invitations#aa\"\n",
    );
    r.record(
        "int-sp1t02",
        "Invitations: accept",
        "2026-12-01",
        "supersedes = [\"int-sp1t00\"]\n",
    );
    // An assumption two decisions settle.
    r.record(
        "asm-gness0",
        "Fees are flat",
        "2026-11-28",
        "confidence = 0.8\nleash = 2\n",
    );
    r.record(
        "dec-ans001",
        "Fees are flat in the EU",
        "2026-12-01",
        "supersedes = [\"asm-gness0\"]\n",
    );
    r.record(
        "dec-ans002",
        "Fees vary in the US",
        "2026-12-01",
        "supersedes = [\"asm-gness0\"]\n",
    );
    r.commit("records");
    assert!(r.forks(&["--all"]).is_empty());
    let all = r.ktb(&["check", "--all", "--json"], "");
    assert!(
        !all.to_string().contains("int-dfrd03"),
        "a link that reads one way is no finding: {all}"
    );
}

/// int-5a87j0#ac4
#[test]
fn re_pointing_a_link_keeps_the_citations() {
    let r = Repo::new("forked-chain-relink");
    r.intent("int-s1ngre", "2026-11-28", "");
    r.intent(
        "int-s1ngr2",
        "2026-12-01",
        "supersedes = [\"int-s1ngre\"]\n",
    );
    r.intent(
        "int-dfrd03",
        "2026-12-04",
        "links = [\"touches:int-s1ngre\"]\n",
    );
    r.put("tests/trust.rs", "// int-dfrd03#ac1\n");
    r.commit("records");
    assert_eq!(r.missing("int-dfrd03"), serde_json::json!(["ac2"]));
    let v = r.ktb(
        &[
            "record",
            "intent",
            "--title",
            "Deferred: the trust page note",
            "--supersedes",
            "int-dfrd03",
            "--link",
            "touches:int-s1ngr2",
            "--json",
        ],
        "ac1: the page says where data lives\nac2: the page says what stays\n",
    );
    let id = v["id"].as_str().unwrap().to_string();
    r.commit("re-point the link");
    assert_eq!(r.missing(&id), serde_json::json!(["ac2"]));
}
