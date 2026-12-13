//! Repo files are read only when they are regular files inside the repo,
//! and only so far (int-1f33gv): a cloned repo decides where its links go.
#![cfg(unix)]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-linkout-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo", "home", "outside"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        r.git(&["init", "-q"]);
        r.git(&["config", "user.email", "t@example.com"]);
        r.git(&["config", "user.name", "T"]);
        r.ok(&["init", "--host", "claude"]);
        let mut cfg = std::fs::read_to_string(r.root().join("ktesio.toml")).unwrap();
        cfg.push_str("\n[index]\nmodel = \"off\"\n");
        r.put("ktesio.toml", &cfg);
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn outside(&self) -> PathBuf {
        self.dir.join("outside")
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn link(&self, rel: &str, to: &Path) {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let _ = std::fs::remove_file(&p);
        std::os::unix::fs::symlink(to, p).unwrap();
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}");
    }
    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "c"]);
    }
    /// Run with `--json` and a time limit: a read that never ends fails the
    /// test instead of hanging it.
    fn ok(&self, args: &[&str]) -> Value {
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
            // Init's model fetch fails at once, so the test stays offline.
            .env("KTESIO_HF_ENDPOINT", "file:///nonexistent")
            .env("PATH", path)
            .env("KTESIO_APPS_DIR", self.dir.join("apps"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let t0 = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if t0.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("ktb {args:?} did not end within 60 s");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let (mut out, mut err) = (Vec::new(), String::new());
        child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        assert!(status.success(), "ktb {args:?}: {err}");
        serde_json::from_slice(&out).unwrap_or(Value::Null)
    }
    /// The indexed paths and symbol names.
    fn index(&self) -> (Vec<String>, Vec<String>) {
        let db = self.root().join(".ktesio/cache/index.db");
        let c = ktesio_store::rusqlite::Connection::open(db).unwrap();
        let col = |q: &str| -> Vec<String> {
            let mut st = c.prepare(q).unwrap();
            st.query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        (
            col("SELECT path FROM files ORDER BY path"),
            col("SELECT name FROM syms ORDER BY name"),
        )
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn mkfifo(p: &Path) {
    let s = Command::new("mkfifo").arg(p).status().unwrap();
    assert!(s.success());
}

/// int-1f33gv#ac1, int-1f33gv#ac3: sync indexes a link inside the repo,
/// leaves out one to a file elsewhere (and drops what an earlier sync read
/// there) and never opens one to a FIFO.
#[test]
fn sync_reads_no_file_through_a_link_out_of_the_repo() {
    let r = Repo::new("sync");
    r.put("lib/real.py", "def kept_inside():\n    pass\n");
    r.link("same.py", Path::new("lib/real.py"));
    // Indexed while it was a file of the repo...
    r.put("x.py", "def leaked_secret():\n    pass\n");
    r.commit();
    r.ok(&["sync"]);
    assert!(r.index().1.contains(&"leaked_secret".to_string()));
    // ...then a link to a file of the user's, and one to a FIFO.
    let secret = r.outside().join("credentials.py");
    std::fs::write(&secret, "def leaked_secret():\n    pass\n").unwrap();
    r.link("x.py", &secret);
    let fifo = r.outside().join("fifo");
    mkfifo(&fifo);
    r.link("src/a.py", &fifo);
    r.commit();

    r.ok(&["sync"]);
    let (files, syms) = r.index();
    assert!(files.contains(&"same.py".to_string()), "{files:?}");
    assert!(files.contains(&"lib/real.py".to_string()), "{files:?}");
    assert!(!files.contains(&"x.py".to_string()), "{files:?}");
    assert!(!files.contains(&"src/a.py".to_string()), "{files:?}");
    assert!(!syms.contains(&"leaked_secret".to_string()), "{syms:?}");
    assert!(syms.contains(&"kept_inside".to_string()), "{syms:?}");

    // A full sync agrees.
    r.ok(&["sync", "--full"]);
    assert!(!r.index().0.contains(&"x.py".to_string()));

    // A file indexed through a link inside the repo whose target goes.
    r.put("lib/gone.py", "def gone_target():\n    pass\n");
    r.link("via.py", Path::new("lib/gone.py"));
    r.commit();
    r.ok(&["sync"]);
    assert!(r.index().0.contains(&"via.py".to_string()));
    r.git(&["rm", "-q", "lib/gone.py"]);
    r.ok(&["sync"]);
    let (files, syms) = r.index();
    assert!(!files.contains(&"via.py".to_string()), "{files:?}");
    assert!(!syms.contains(&"gone_target".to_string()), "{syms:?}");
}

/// int-1f33gv#ac1, int-1f33gv#ac2: a link to `/dev/zero`, which reports
/// 0 bytes, is neither indexed nor read.
#[test]
fn sync_and_status_end_with_a_link_to_dev_zero() {
    let r = Repo::new("zero");
    r.put("lib/ok.py", "def fine():\n    pass\n");
    r.link("src/a.rs", Path::new("/dev/zero"));
    r.link(".ktesio/decisions/dec-zzzzzz.md", Path::new("/dev/zero"));
    r.commit();
    r.ok(&["sync"]);
    assert!(!r.index().0.contains(&"src/a.rs".to_string()));
    let s = r.ok(&["status"]);
    let invalid = s["invalid"].to_string();
    assert!(
        invalid.contains("dec-zzzzzz.md: a link out of the repo"),
        "{s}"
    );
}

/// int-1f33gv#ac1, int-1f33gv#ac3: a record file linked out of the repo,
/// or a FIFO in its place, is listed as invalid and never read; a kind's
/// folder linked out of the repo holds no records.
#[test]
fn records_are_read_only_from_regular_files_in_the_repo() {
    let r = Repo::new("records");
    let text = "+++\nid = \"dec-yyyyyy\"\nkind = \"decision\"\ntitle = \"Planted elsewhere\"\ncreated = \"2026-12-12\"\n+++\n\nBody.\n";
    std::fs::write(r.outside().join("dec-yyyyyy.md"), text).unwrap();
    r.link(
        ".ktesio/decisions/dec-yyyyyy.md",
        &r.outside().join("dec-yyyyyy.md"),
    );
    mkfifo(&r.root().join(".ktesio/decisions/dec-xxxxxx.md"));
    r.link(".ktesio/decisions/dec-vvvvvv.md", Path::new("nowhere.md"));
    // A link to itself: a loop the reader must not stop at.
    r.link(
        ".ktesio/decisions/dec-tttttt.md",
        Path::new("dec-tttttt.md"),
    );
    // Questions live in a folder that a link takes elsewhere.
    std::fs::create_dir_all(r.outside().join("q")).unwrap();
    let q = text
        .replace("dec-yyyyyy", "qst-wwwwww")
        .replace("decision", "question");
    std::fs::write(r.outside().join("q/qst-wwwwww.md"), q).unwrap();
    let _ = std::fs::remove_dir_all(r.root().join(".ktesio/questions"));
    r.link(".ktesio/questions", &r.outside().join("q"));

    let s = r.ok(&["status"]);
    let invalid = s["invalid"].to_string();
    for want in [
        ".ktesio/decisions/dec-yyyyyy.md: a link out of the repo",
        ".ktesio/decisions/dec-xxxxxx.md: not a regular file",
        ".ktesio/decisions/dec-vvvvvv.md: gone, or a link to nothing",
        ".ktesio/decisions/dec-tttttt.md: ",
        ".ktesio/questions: a link out of the repo",
    ] {
        assert!(invalid.contains(want), "{want} in {s}");
    }
    let v = r.ok(&["recall", "--text", "planted elsewhere"]);
    assert!(!v.to_string().contains("dec-yyyyyy"), "{v}");
    assert!(!v.to_string().contains("qst-wwwwww"), "{v}");
}
