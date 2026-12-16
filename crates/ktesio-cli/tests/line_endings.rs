//! `ktb init` keeps the line endings of the files it edits.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

/// The files init edits in place and does not own, as a person had them.
const FILES: [(&str, &str); 5] = [
    ("AGENTS.md", "# Mine\n\nOne.\n"),
    ("CLAUDE.md", "# Claude\n\nTwo."),
    (
        ".mcp.json",
        "{\n  \"mcpServers\": {\n    \"o\": {\n      \"command\": \"o\"\n    }\n  }\n}\n",
    ),
    (
        ".codex/config.toml",
        "# mine\nmodel = \"m\"\n\n[mcp_servers.o]\ncommand = \"o\" # o\n",
    ),
    (
        "ktesio.toml",
        "# mine\n[index]\nmodel = \"off\"\n\n[tiers.zcode]\nfast = { model = \"a\", effort = \"low\" }\nbalanced = { model = \"b\", effort = \"low\" }\ndeep = { model = \"c\", effort = \"low\" }\n",
    ),
];

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-eol-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::create_dir_all(dir.join("repo/.codex")).unwrap();
        let r = Repo { dir };
        let o = r.env(Command::new("git").args(["init", "-q"])).output();
        assert!(o.unwrap().status.success());
        r
    }
    fn put(&self, rel: &str, text: &str) {
        std::fs::write(self.dir.join("repo").join(rel), text).unwrap();
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.dir.join("repo").join(rel)).unwrap()
    }
    fn env<'a>(&self, c: &'a mut Command) -> &'a mut Command {
        let ktb = Path::new(env!("CARGO_BIN_EXE_ktb")).parent().unwrap();
        let mut path = vec![ktb.to_path_buf()];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        c.current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::join_paths(path).unwrap())
            .stdin(Stdio::null())
    }
    fn json(&self, args: &[&str]) -> Value {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ktb"));
        let o = self.env(c.args(args).arg("--json")).output().unwrap();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {o:?}"))
    }
    fn init(&self) {
        let v = self.json(&["init", "--host", "claude,codex"]);
        assert!(v["steps"].is_array(), "{v}");
    }
    fn rules(&self) -> Value {
        let v = self.json(&["doctor"]);
        let rows = v["ktesio"].as_array().unwrap();
        rows.iter().find(|r| r["name"] == "rules").unwrap()["state"].clone()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn crlf(text: &str) -> String {
    text.replace('\n', "\r\n")
}

/// int-t3qgk5#ac15: init writes into CRLF files what it writes into LF ones,
/// in CRLF, and a second run changes nothing.
#[test]
fn init_keeps_the_line_endings_of_the_files_it_edits() {
    let (lf, win) = (Repo::new("lf"), Repo::new("crlf"));
    for (rel, text) in FILES {
        lf.put(rel, text);
        // A file with no line break at all has none to keep.
        win.put(rel, &crlf(text));
    }
    for _ in 0..2 {
        lf.init();
        win.init();
        for (rel, text) in FILES {
            let want = lf.read(rel);
            assert!(want.len() > text.len(), "{rel}: init added its part");
            assert!(!want.contains('\r'), "{rel}");
            assert_eq!(win.read(rel), crlf(&want), "{rel}");
        }
    }
    assert_eq!(win.rules(), "yes");
}

/// int-t3qgk5#ac15: an old block in a CRLF file is replaced in place, and
/// what is around it stays as it is.
#[test]
fn an_old_block_is_replaced_in_the_files_own_endings() {
    let r = Repo::new("old");
    r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
    r.put("AGENTS.md", "# Mine\r\n");
    r.init();
    let whole = r.read("AGENTS.md");
    let (begin, end) = ("<!-- ktesio-build:begin (", "<!-- ktesio-build:end -->");
    let old = format!("# Mine\r\n\r\n{begin}x) -->\r\nold\r\n{end}\r\ntail\r\n");
    r.put("AGENTS.md", &old);
    assert_eq!(r.rules(), "partial");
    r.init();
    assert_eq!(r.read("AGENTS.md"), format!("{whole}tail\r\n"));
}

/// int-t3qgk5#ac15: line endings alone are no reason to write: git may check
/// the file out in others than init wrote, and an LF block an older ktb left
/// in a CRLF file is current.
#[test]
fn a_block_that_differs_only_in_line_endings_is_current() {
    let r = Repo::new("same");
    r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
    r.init();
    let lf = r.read("AGENTS.md");
    for text in [crlf(&lf), format!("# Mine\r\n\r\n{lf}tail\r\n")] {
        r.put("AGENTS.md", &text);
        assert_eq!(r.rules(), "yes", "{text:?}");
        r.init();
        assert_eq!(r.read("AGENTS.md"), text);
    }
    // One stray CRLF does not turn an LF file.
    r.put("AGENTS.md", "# Mine\r\n\none\ntwo\n");
    r.init();
    assert_eq!(r.read("AGENTS.md"), format!("# Mine\r\n\none\ntwo\n\n{lf}"));
}
