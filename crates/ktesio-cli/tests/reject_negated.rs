//! End-to-end: the decision `ktb reject` writes says the assumption was
//! rejected, names it, and states it negated; it never restates the
//! assumption as holding (#264). Cites int-x3qw0x.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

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
        r.put("src/x.rs", "pub fn x() {}\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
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
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let o = self.run(args, stdin);
        assert!(
            o.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    /// The assumption `plan` writes for one call: its id.
    fn assume(&self) -> String {
        let p = self.ok(
            &["plan", "--json"],
            &json!({"tasks": [{"goal": "Add x", "files": ["src/x.rs"]}], "calls": [
                {"text": "Rows are listed in arrival order", "confidence": 0.9,
                 "recommend": "Rows keep arrival order"}
            ]})
            .to_string(),
        );
        let id = p["calls"][0]["id"].as_str().unwrap_or_default();
        assert!(id.starts_with("asm-"), "the call is assumed: {p}");
        id.to_string()
    }
    /// The body of the record at `path`: what follows its front matter.
    fn body(&self, path: &str) -> String {
        let text = std::fs::read_to_string(self.root().join(path)).unwrap();
        text.splitn(3, "+++")
            .nth(2)
            .unwrap_or_default()
            .trim()
            .to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Lines of `body` outside its quote of the assumption (`> ` lines).
fn own_lines(body: &str) -> Vec<&str> {
    body.lines()
        .filter(|l| !l.starts_with('>') && !l.trim().is_empty())
        .collect()
}

/// int-x3qw0x#ac1, int-x3qw0x#ac2: the decision opens by saying the
/// assumption, by id, was rejected and does not hold; the note follows as
/// what holds instead; the assumption's own text is only quoted under a
/// line that says it was ruled out.
#[test]
fn a_rejection_states_the_assumption_negated() {
    let r = Repo::new("reject-negated");
    let asm = r.assume();
    let s = r.ok(
        &["reject", &asm, "--note", "Rows are ordered by id", "--json"],
        "",
    );
    let path = s["path"].as_str().unwrap();
    let body = r.body(path);
    let first = body.lines().next().unwrap_or_default();
    assert!(
        first.contains(&asm)
            && first.contains("does not hold")
            && first.contains("Rows keep arrival order"),
        "{body}"
    );
    assert!(
        own_lines(&body).contains(&"Instead: Rows are ordered by id"),
        "{body}"
    );
    // Nothing outside the quote says what was assumed as if it held.
    for l in own_lines(&body) {
        assert!(
            !l.starts_with("Rows are listed") && !l.starts_with("Assumed:"),
            "unquoted restatement {l:?} in:\n{body}"
        );
    }
    assert!(
        body.contains("> Rows are listed in arrival order")
            && body.contains("> Assumed: Rows keep arrival order"),
        "the assumption is quoted: {body}"
    );
    let text = std::fs::read_to_string(r.root().join(path)).unwrap();
    assert!(
        text.contains("title = \"Rejected: Rows keep arrival order\"")
            && text.contains(&format!("supersedes = [\"{asm}\"]")),
        "{text}"
    );
}

/// int-x3qw0x#ac3: with no note there is no "Instead:" line, and the
/// decision still says the assumption does not hold.
#[test]
fn a_rejection_without_a_note() {
    let r = Repo::new("reject-negated-bare");
    let asm = r.assume();
    let s = r.ok(&["reject", &asm, "--json"], "");
    let body = r.body(s["path"].as_str().unwrap());
    assert!(
        body.lines()
            .next()
            .unwrap_or_default()
            .contains("does not hold"),
        "{body}"
    );
    assert!(!body.contains("Instead:"), "{body}");
    assert!(
        own_lines(&body).iter().all(|l| !l.starts_with("Assumed:")),
        "{body}"
    );
}

/// int-x3qw0x#ac4: accept is unchanged: the note, then the assumption's
/// text as it stands.
#[test]
fn accept_keeps_the_assumption_as_it_stands() {
    let r = Repo::new("accept-as-is");
    let asm = r.assume();
    let s = r.ok(&["accept", &asm, "--note", "Confirmed", "--json"], "");
    let body = r.body(s["path"].as_str().unwrap());
    assert_eq!(
        body,
        "Confirmed\n\nRows are listed in arrival order\n\nAssumed: Rows keep arrival order"
    );
}
