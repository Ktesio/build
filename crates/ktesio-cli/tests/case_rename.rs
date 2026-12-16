//! A rename that changes only upper and lower case, in `ktb check`: a file
//! system that ignores case still opens the old name.

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// A repo with these files and one decision per `(id, path)`, committed.
    fn new(name: &str, files: &[&str], records: &[(&str, &str)]) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-case-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\n");
        r.put(".gitignore", ".ktesio/cache/\n");
        for f in files {
            r.put(f, "pub fn a() {}\n");
        }
        for (id, path) in records {
            r.put(
                &format!(".ktesio/decisions/{id}.md"),
                &format!(
                    "+++\nid = \"{id}\"\nkind = \"decision\"\ntitle = \"On {path}\"\ncreated = \"2026-12-01\"\npaths = [\"{path}\"]\n+++\n\nWhy.\n"
                ),
            );
        }
        r.git(&["init", "-q", "-b", "main"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.commit();
        r
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.dir.join("repo").join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn run(&self, c: &mut Command) -> Output {
        let o = c
            .current_dir(self.dir.join("repo"))
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        o
    }
    fn git(&self, args: &[&str]) {
        self.run(Command::new("git").args(args));
    }
    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "c"]);
    }
    /// The records `check` says name a path that matches no file.
    fn gone(&self, all: &[&str]) -> Vec<String> {
        let bin = env!("CARGO_BIN_EXE_ktb");
        let o = self.run(Command::new(bin).args(["check", "--json"]).args(all));
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        let mut ids: Vec<String> = v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "gone")
            .map(|f| f["id"].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-t3qgk5#ac14: the old name of a file, and of a folder, that changed
/// only in case matches no file, before the commit and after it, as on a
/// file system that tells the two apart.
#[test]
fn a_case_only_rename_leaves_the_old_path_gone() {
    let r = Repo::new(
        "rename",
        &["src/a.rs", "lib/pay/b.rs", "src/same.rs"],
        &[
            ("dec-aaaaaa", "src/a.rs"),
            ("dec-bbbbbb", "lib/pay/b.rs"),
            ("dec-cccccc", "lib/pay/"),
            ("dec-dddddd", "src/same.rs"),
        ],
    );
    assert!(r.gone(&["--all"]).is_empty());
    r.git(&["mv", "src/a.rs", "src/A.rs"]);
    // Git refuses a folder's case-only rename in one step on macOS.
    r.git(&["mv", "lib/pay", "lib/tmp"]);
    r.git(&["mv", "lib/tmp", "lib/Pay"]);
    let old = ["dec-aaaaaa", "dec-bbbbbb", "dec-cccccc"];
    assert_eq!(r.gone(&["--all"]), old);
    r.commit();
    assert_eq!(r.gone(&["--all"]), old);
}

/// int-t3qgk5#ac14: files the index leaves out are still found on disk, with
/// a name some systems store in another Unicode form than git lists it in.
#[test]
fn a_file_that_is_there_is_not_gone() {
    let r = Repo::new(
        "there",
        &["notes/e\u{301}tat.dat", "notes/x.dat", "assets/y.bin"],
        &[
            ("dec-aaaaaa", "notes/x.dat"),
            ("dec-bbbbbb", "assets"),
            ("dec-cccccc", "./notes/x.dat"),
            ("dec-dddddd", "notes/gone.dat"),
        ],
    );
    if cfg!(target_os = "macos") {
        r.put(
            ".ktesio/decisions/dec-eeeeee.md",
            "+++\nid = \"dec-eeeeee\"\nkind = \"decision\"\ntitle = \"NFC\"\ncreated = \"2026-12-01\"\npaths = [\"notes/\u{e9}tat.dat\"]\n+++\n\nWhy.\n",
        );
    }
    assert_eq!(r.gone(&["--all"]), ["dec-dddddd"]);
}
