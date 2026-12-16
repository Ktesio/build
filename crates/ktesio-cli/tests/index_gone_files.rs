//! Files git lists that sync can't read leave the index; a disk that stops
//! answering doesn't empty it.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// Two indexed sources and a decision on the first; `git` or a plain
    /// folder.
    fn new(name: &str, git: bool) -> Repo {
        let dir = std::env::temp_dir().join(format!("ktesio-gone-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo/.ktesio/decisions")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let r = Repo { dir };
        r.put("ktesio.toml", "[index]\nmodel = \"off\"\nmax_file_kb = 1\n");
        r.put(".gitignore", ".ktesio/cache/\n");
        r.put("src/gamma.rs", "pub fn gamma_gizmo() {}\n");
        r.put("src/delta.rs", "pub fn delta_dynamo() {}\n");
        r.put(
            ".ktesio/decisions/dec-aaaaaa.md",
            "+++\nid = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"Keep the gizmo\"\ncreated = \"2026-01-01\"\npaths = [\"src/gamma.rs\"]\n+++\n\nKeep it.\n",
        );
        if git {
            r.git(&["init", "-q"]);
            r.git(&["config", "user.email", "t@example.com"]);
            r.git(&["config", "user.name", "T"]);
            r.git(&["add", "-A"]);
            r.git(&["commit", "-qm", "start"]);
        }
        let v = r.ktb(&["sync"]);
        assert_eq!((&v["files"], &v["symbols"]), (&2.into(), &2.into()), "{v}");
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
            .args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {o:?}");
    }
    /// The JSON reply of a command that must exit 0.
    fn ktb(&self, args: &[&str]) -> Value {
        let o = Command::new(env!("CARGO_BIN_EXE_ktb"))
            .args(args)
            .arg("--json")
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home/ktesio"))
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CEILING_DIRECTORIES", &self.dir)
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn pack(&self, task: &str) -> String {
        self.ktb(&["pack", task])["pack"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// int-t3qgk5#ac1: a tracked file deleted without `git rm` leaves the index,
/// and a record on it is `gone`. Once: the next sync has nothing to do.
#[test]
fn a_deleted_file_leaves_the_index_before_git_rm() {
    let r = Repo::new("deleted", true);
    assert!(r.pack("gamma gizmo").contains("gamma_gizmo"));
    std::fs::remove_file(r.root().join("src/gamma.rs")).unwrap();
    let v = r.ktb(&["sync"]);
    assert_eq!(
        (&v["removed"], &v["symbols"]),
        (&1.into(), &1.into()),
        "{v}"
    );
    assert_eq!(v["warning"], Value::Null, "{v}");
    assert!(!r.pack("gamma gizmo").contains("gamma_gizmo"));
    let c = r.ktb(&["check", "--all"]);
    let gone = c["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["kind"] == "gone" && f["id"] == "dec-aaaaaa");
    assert!(gone, "{c}");
    assert_eq!(r.ktb(&["sync"])["removed"], 0);
}

/// int-t3qgk5#ac1: a file that grew past `max_file_kb` takes its old symbols
/// with it, and is back once it fits.
#[test]
fn a_file_grown_past_the_limit_leaves_the_index() {
    let r = Repo::new("grown", true);
    r.put(
        "src/gamma.rs",
        &format!("pub fn other() {{}}\n// {}\n", "x".repeat(2000)),
    );
    let v = r.ktb(&["sync"]);
    assert_eq!(
        (&v["removed"], &v["symbols"]),
        (&1.into(), &1.into()),
        "{v}"
    );
    assert!(!r.pack("gamma gizmo").contains("gamma_gizmo"));
    r.put("src/gamma.rs", "pub fn gamma_gizmo() {}\n");
    assert_eq!(r.ktb(&["sync"])["symbols"], 2);
    // A limit lowered under a file that did not change.
    r.put("ktesio.toml", "[index]\nmodel = \"off\"\nmax_file_kb = 0\n");
    assert_eq!(r.ktb(&["sync"])["symbols"], 0);
}

/// int-t3qgk5#ac1: a changed file this user may not read leaves the index.
#[cfg(unix)]
#[test]
fn an_unreadable_file_leaves_the_index() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new("unreadable", true);
    r.put("src/gamma.rs", "pub fn gamma_gadget() {}\n");
    let p = r.root().join("src/gamma.rs");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&p).is_ok() {
        return; // root reads anything
    }
    let v = r.ktb(&["sync"]);
    assert_eq!(
        (&v["removed"], &v["symbols"]),
        (&1.into(), &1.into()),
        "{v}"
    );
}

/// int-t3qgk5#ac2: with none of the listed files there, the disk may be
/// what went: their rows stay, the reply says so, records still sync, and
/// `--full` drops them.
#[test]
fn a_tree_with_no_file_left_keeps_its_rows() {
    let r = Repo::new("mount", true);
    std::fs::rename(r.root().join("src"), r.dir.join("away")).unwrap();
    r.put(
        ".ktesio/decisions/dec-bbbbbb.md",
        "+++\nid = \"dec-bbbbbb\"\nkind = \"decision\"\ntitle = \"Second\"\ncreated = \"2026-01-01\"\n+++\n\nTwo.\n",
    );
    let v = r.ktb(&["sync"]);
    assert_eq!(
        (&v["removed"], &v["symbols"]),
        (&0.into(), &2.into()),
        "{v}"
    );
    assert_eq!(v["records"], 1, "{v}");
    let w = v["warning"].as_str().unwrap();
    assert!(w.contains("none of the 2 files listed"), "{w}");
    assert!(w.contains("ktb sync --full"), "{w}");
    // Said as long as it holds, by the commands that answer from them too.
    assert!(r.ktb(&["pack", "gamma gizmo"])["warning"].is_string());
    std::fs::rename(r.dir.join("away"), r.root().join("src")).unwrap();
    let v = r.ktb(&["sync"]);
    assert_eq!((&v["files"], &v["warning"]), (&0.into(), &Value::Null));
    std::fs::remove_dir_all(r.root().join("src")).unwrap();
    assert_eq!(r.ktb(&["sync", "--full"])["removed"], 2);
}

/// int-t3qgk5#ac2: outside git the folders are walked. One that can't be
/// listed keeps the rows under it, the root included.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_listed_keeps_its_rows() {
    use std::os::unix::fs::PermissionsExt;
    let r = Repo::new("walk", false);
    let mode = |rel: &str, m: u32| {
        let p = r.root().join(rel);
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap()
    };
    // Entered, but not listed.
    for dir in ["src", "."] {
        mode(dir, 0o311);
        let blind = std::fs::read_dir(r.root().join(dir)).is_err();
        let v = r.ktb(&["sync"]);
        mode(dir, 0o755);
        if !blind {
            return; // root lists anything
        }
        assert_eq!(
            (&v["removed"], &v["symbols"]),
            (&0.into(), &2.into()),
            "{v}"
        );
        let w = v["warning"].as_str().unwrap();
        assert!(w.contains("could not be listed"), "{w}");
    }
    std::fs::remove_file(r.root().join("src/gamma.rs")).unwrap();
    assert_eq!(r.ktb(&["sync"])["removed"], 1);
}
