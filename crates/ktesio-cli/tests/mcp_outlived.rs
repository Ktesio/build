//! A `ktb mcp` that a newer ktb outlived says so on every reply and
//! refuses to write. Driven over stdio as a host does, with scripts that
//! stand in for other ktb versions on PATH.
#![cfg(unix)]

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use ktesio_store::Store;
use serde_json::{Value, json};

/// How long a reply that should come may take on a loaded CI runner.
const PATIENCE: Duration = Duration::from_secs(60);
const OURS: &str = env!("CARGO_PKG_VERSION");
const REFUSED: [(&str, &str); 5] = [
    ("record", r#"{"kind":"decision","title":"T","body":"B."}"#),
    (
        "plan",
        r#"{"tasks":[{"goal":"Change a","files":["a.txt"]}]}"#,
    ),
    ("verify", r#"{"task":"Change a"}"#),
    ("sync", "{}"),
    ("digest", "{}"),
];
const READS: [(&str, &str); 5] = [
    ("status", "{}"),
    ("recall", r#"{"kind":"decision"}"#),
    ("pack", r#"{"task":"Change a"}"#),
    ("check", "{}"),
    ("digest", r#"{"peek":true}"#),
];

/// A git repo with one check that waits for the file `go` (or for this
/// folder to go), and a `bin`
/// folder first on PATH whose `ktb` is a link to the one under test.
struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir =
            std::env::temp_dir().join(format!("ktesio-outlived-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["repo/.ktesio", "home", "bin"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let r = Repo { dir };
        let check =
            "echo > ../started; while [ -f ../started ] && [ ! -f ../go ]; do sleep 0.1; done";
        std::fs::write(
            r.root().join("ktesio.toml"),
            format!("[index]\nmodel = \"off\"\n\n[verify]\ndetect = false\ncommands = [{check:?}]\ntimeout_s = 60\n"),
        )
        .unwrap();
        std::fs::write(r.root().join("a.txt"), "one\n").unwrap();
        let o = Command::new("git")
            .args(["init", "-q"])
            .current_dir(r.root())
            .output()
            .unwrap();
        assert!(o.status.success());
        symlink(env!("CARGO_BIN_EXE_ktb"), r.on_path()).unwrap();
        r
    }
    fn root(&self) -> PathBuf {
        self.dir.join("repo")
    }
    fn on_path(&self) -> PathBuf {
        self.dir.join("bin/ktb")
    }
    /// A `ktb` that runs `sh` and notes each run in `asked`.
    fn script(&self, name: &str, sh: &str) -> PathBuf {
        let p = self.dir.join(name);
        let log = self.dir.join("asked");
        std::fs::write(
            &p,
            format!("#!/bin/sh\necho \"$*\" >> '{}'\n{sh}\n", log.display()),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }
    /// Point PATH's `ktb` at `to`, as a package manager does on an update.
    fn link(&self, to: &Path) {
        let new = self.dir.join("bin/new");
        symlink(to, &new).unwrap();
        std::fs::rename(new, self.on_path()).unwrap();
    }
    /// How often a script was run.
    fn asked(&self) -> usize {
        std::fs::read_to_string(self.dir.join("asked")).map_or(0, |t| t.lines().count())
    }
    fn stamp(&self, text: &str) {
        std::fs::write(self.root().join(".ktesio/installed"), text).unwrap();
    }
    fn folder(&self, name: &str) -> PathBuf {
        let d = self.dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// `exe` with `args`, the environment of a host whose PATH is `dirs`
    /// before the system's: no ktb of this machine.
    fn cmd(&self, exe: &Path, dirs: &[&str], args: &[&str]) -> Command {
        let mut path: Vec<PathBuf> = dirs.iter().map(|d| self.dir.join(d)).collect();
        path.extend(["/usr/bin".into(), "/bin".into()]);
        let mut c = Command::new(exe);
        c.args(args)
            .current_dir(self.root())
            .env_clear()
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|v| ("LLVM_PROFILE_FILE", v)))
            .env("HOME", self.dir.join("home"))
            .env("KTESIO_HOME", self.dir.join("home"))
            .env("KTESIO_APPS_DIR", &self.dir)
            .env("KTESIO_NO_UPDATE_CHECK", "1")
            .env("PATH", std::env::join_paths(path).unwrap());
        c
    }
    /// The way back to this version, as the refusal names it.
    fn full_sync(&self, exe: &Path) {
        let o = self.cmd(exe, &[], &["sync", "--full"]).output().unwrap();
        assert!(o.status.success(), "{o:?}");
    }
    fn decisions(&self) -> usize {
        std::fs::read_dir(self.root().join(".ktesio/decisions")).map_or(0, Iterator::count)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A running `ktb mcp`, killed when the test ends, failing or not.
struct Mcp {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    id: i64,
}

impl Mcp {
    /// The server `exe`, started by a host whose PATH begins with `bin`.
    fn start(r: &Repo, exe: &Path) -> Mcp {
        Mcp::start_in(r, exe, &["bin"])
    }
    fn start_in(r: &Repo, exe: &Path, dirs: &[&str]) -> Mcp {
        let mut child = r
            .cmd(exe, dirs, &["mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut m = Mcp {
            child,
            stdin,
            lines,
            id: 0,
        };
        // Its binaries are known once it answers.
        m.send(json!({"jsonrpc":"2.0","id":0,"method":"ping"}));
        m.next();
        m
    }
    fn send(&mut self, v: Value) {
        writeln!(self.stdin, "{v}").unwrap();
        self.stdin.flush().unwrap();
    }
    fn next(&mut self) -> Value {
        let line = self
            .lines
            .recv_timeout(PATIENCE)
            .expect("ktb mcp replies and stays up");
        serde_json::from_str(&line).unwrap()
    }
    fn ask(&mut self, tool: &str, args: &str) -> i64 {
        self.id += 1;
        let args: Value = serde_json::from_str(args).unwrap();
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":"tools/call","params":{"name":tool,"arguments":args}}));
        self.id
    }
    fn call(&mut self, tool: &str, args: &str) -> Reply {
        let id = self.ask(tool, args);
        let v = self.next();
        assert_eq!(v["id"], id, "{v}");
        Reply::of(&v)
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Reply {
    error: bool,
    /// The reply's text items: the tool's own first, then notes.
    texts: Vec<String>,
}

impl Reply {
    fn of(v: &Value) -> Reply {
        Reply {
            error: v["result"]["isError"] == true,
            texts: v["result"]["content"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["text"].as_str().unwrap().to_string())
                .collect(),
        }
    }
    /// The tool's JSON stands alone as the first item, and `note` follows.
    fn noted(&self, tool: &str) -> &str {
        assert!(!self.error, "{tool}: {:?}", self.texts);
        assert_eq!(self.texts.len(), 2, "{tool}: {:?}", self.texts);
        serde_json::from_str::<Value>(&self.texts[0]).expect("the tool's own JSON");
        &self.texts[1]
    }
    fn plain(&self, tool: &str) {
        assert!(!self.error, "{tool}: {:?}", self.texts);
        assert_eq!(self.texts.len(), 1, "{tool}: {:?}", self.texts);
    }
    fn refused(&self, tool: &str) -> &str {
        assert!(self.error, "{tool}: {:?}", self.texts);
        assert_eq!(self.texts.len(), 1, "said once: {:?}", self.texts);
        let t = &self.texts[0];
        assert!(
            t.starts_with(&format!("{tool} refused, nothing was written: ")),
            "{t}"
        );
        assert!(t.contains(&format!("server is ktb {OURS}")), "{t}");
        assert!(
            t.contains("99.0.0") && t.contains("estart the session"),
            "{t}"
        );
        t
    }
}

/// int-755psf#ac3: PATH's `ktb` now links to a newer one, and every read
/// carries the note. int-755psf#ac4: calls that write are refused, alone,
/// in a batch and behind a running verify, which ends as usual. Set back,
/// the server writes again.
#[test]
fn a_newer_ktb_on_path_is_noted_and_stops_writes() {
    let r = Repo::new("path");
    let mut m = Mcp::start(&r, &r.on_path());
    m.call("recall", r#"{"kind":"decision"}"#).plain("recall");
    let verify = m.ask("verify", r#"{"task":"Change a"}"#);
    let t0 = Instant::now();
    while !r.dir.join("started").exists() {
        assert!(t0.elapsed() < PATIENCE, "the check never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    let new = r.script("ktb-99", "echo 'ktb 99.0.0'");
    r.link(&new);
    m.call(REFUSED[0].0, REFUSED[0].1).refused("record");
    std::fs::write(r.dir.join("go"), "").unwrap();
    let v = m.next();
    assert_eq!(v["id"], verify);
    Reply::of(&v).plain("verify");
    for (tool, args) in READS {
        let c = m.call(tool, args);
        let note = c.noted(tool);
        assert!(
            note.starts_with(&format!(
                "ktb 99.0.0 is installed now ({})",
                r.on_path().display()
            )),
            "{note}"
        );
        assert!(note.contains(&format!("server is ktb {OURS}")), "{note}");
        assert!(note.contains("Restart the session"), "{note}");
    }
    for (tool, args) in REFUSED {
        let c = m.call(tool, args);
        let t = c.refused(tool);
        assert!(t.contains(&format!("`ktb {tool} --json`")), "{t}");
    }
    m.call("digest", r#"{"peek":true,"accept":"asm-000000"}"#)
        .refused("digest");
    m.send(json!([
        {"jsonrpc":"2.0","id":901,"method":"tools/call","params":{"name":"verify","arguments":{"task":"Change a"}}},
        {"jsonrpc":"2.0","id":902,"method":"ping"}
    ]));
    let batch = m.next();
    assert_eq!(batch.as_array().unwrap().len(), 2, "{batch}");
    Reply::of(&batch[0]).refused("verify");
    assert_eq!(r.decisions(), 0, "nothing was recorded");
    assert_eq!(r.asked(), 1, "asked its version once, not per call");
    r.link(Path::new(env!("CARGO_BIN_EXE_ktb")));
    m.call(REFUSED[0].0, REFUSED[0].1).plain("record");
    assert_eq!(r.decisions(), 1);
}

/// int-755psf#ac3: the server's own file, not on PATH, replaced in place.
#[test]
fn a_replaced_server_binary_is_noted() {
    let r = Repo::new("own");
    std::fs::remove_file(r.on_path()).unwrap();
    let exe = r.dir.join("ktb-own");
    std::fs::copy(env!("CARGO_BIN_EXE_ktb"), &exe).unwrap();
    let mut m = Mcp::start(&r, &exe);
    m.call("status", "{}").plain("status");
    let new = r.script("new", "echo 'ktb 99.0.0'");
    std::fs::rename(new, &exe).unwrap();
    m.call("status", "{}").noted("status");
    let c = m.call("sync", "{}");
    let t = c.refused("sync");
    assert!(
        t.contains("its host starts ") && t.contains("/ktb-own: "),
        "{t}"
    );
}

/// int-755psf#ac3, int-755psf#ac4: a newer ktb wrote the index; seen
/// before the server opened the cache, and after.
#[test]
fn a_newer_writer_of_the_index_is_noted_and_stops_writes() {
    let r = Repo::new("index");
    let mut m = Mcp::start(&r, &r.on_path());
    let cache = Store::open(&r.root()).unwrap();
    m.call("recall", r#"{"kind":"decision"}"#).plain("recall");
    cache.set_meta(ktesio_store::META_KTB, "99.0.0").unwrap();
    for (tool, args) in READS {
        let c = m.call(tool, args);
        let note = c.noted(tool);
        assert!(
            note.starts_with("ktb 99.0.0 wrote this repo's index"),
            "{note}"
        );
        assert!(note.contains("run `ktb update`"), "{note}");
    }
    for (tool, args) in REFUSED {
        let c = m.call(tool, args);
        assert!(c.refused(tool).contains("`ktb sync --full`"));
    }
    // `pack` opened the cache: what it says is still read each call.
    cache.set_meta(ktesio_store::META_KTB, OURS).unwrap();
    m.call("sync", "{}").plain("sync");
    cache.set_meta(ktesio_store::META_KTB, "99.0.0").unwrap();
    m.call("sync", "{}").refused("sync");
}

/// int-755psf#ac5: a stamp a teammate committed, with no newer ktb here,
/// is noted with `ktb update` first and stops nothing. Once that ktb is
/// installed, the server says to restart.
#[test]
fn a_newer_stamp_alone_is_noted_and_stops_nothing() {
    let r = Repo::new("stamp");
    let mut m = Mcp::start(&r, &r.on_path());
    r.stamp("99.0.0 00000000\n");
    for (tool, args) in [READS[1], REFUSED[0], REFUSED[3]] {
        let c = m.call(tool, args);
        let note = c.noted(tool);
        assert!(
            note.starts_with("ktb 99.0.0 last set this repo up"),
            "{note}"
        );
        assert!(
            note.contains("Run `ktb update`") && note.contains("then restart the session"),
            "{note}"
        );
        assert!(!note.contains("refused"), "{note}");
    }
    assert_eq!(r.decisions(), 1);
    let new = r.script("ktb-99", "echo 'ktb 99.0.0'");
    r.link(&new);
    m.call(REFUSED[0].0, REFUSED[0].1).refused("record");
    assert_eq!(r.decisions(), 1);
}

/// int-755psf#ac5: a newer ktb that a restart does not start, as a pinned
/// one comes first on PATH, stops nothing: not when it is updated, nor with
/// a newer stamp, in this session or the next.
#[test]
fn a_newer_ktb_a_restart_does_not_start_stops_nothing() {
    let r = Repo::new("later");
    r.folder("later");
    r.script("later/ktb", "echo 'ktb 0.0.1'");
    let dirs = ["bin", "later"];
    let mut m = Mcp::start_in(&r, &r.on_path(), &dirs);
    m.call("status", "{}").plain("status");
    let new = r.script("new", "echo 'ktb 99.0.0'");
    std::fs::rename(new, r.dir.join("later/ktb")).unwrap();
    m.call(REFUSED[0].0, REFUSED[0].1).plain("record");
    r.stamp("99.0.0 00000000\n");
    for _session in 0..2 {
        for (tool, args) in [READS[0], REFUSED[0], REFUSED[3]] {
            let c = m.call(tool, args);
            let note = c.noted(tool);
            assert!(note.starts_with("ktb 99.0.0 last set"), "{note}");
        }
        m = Mcp::start_in(&r, &r.on_path(), &dirs);
    }
    // First on PATH, yet the host started this server: it does so again.
    m = Mcp::start_in(&r, &r.on_path(), &["later", "bin"]);
    m.call("sync", "{}").noted("sync");
    assert_eq!(r.asked(), 0);
    // int-755psf#ac9: the index it wrote stops writes, and the way back
    // frees the session that runs.
    std::fs::remove_file(r.root().join(".ktesio/installed")).unwrap();
    let cache = Store::open(&r.root()).unwrap();
    cache.set_meta(ktesio_store::META_KTB, "99.0.0").unwrap();
    let c = m.call("sync", "{}");
    assert!(c.refused("sync").contains("`ktb sync --full`"));
    r.full_sync(&r.on_path());
    m.call("sync", "{}").plain("sync");
}

/// int-755psf#ac4, int-755psf#ac5: a server a mise shim started. Only the
/// shim says what a restart starts, and its file never changes: it is asked
/// when the repo names a newer ktb, past the folders mise puts before it,
/// and counts only while the repo does.
#[test]
fn a_shim_is_asked_when_the_repo_names_a_newer_ktb() {
    let r = Repo::new("shim");
    let installs = r.folder("mise/installs/ktb/ours");
    let own = installs.join("ktb");
    std::fs::copy(env!("CARGO_BIN_EXE_ktb"), &own).unwrap();
    r.folder("mise/shims");
    r.folder("tools");
    let pin = r.dir.join("pin");
    std::fs::write(&pin, "echo 'ktb 99.0.0'\n").unwrap();
    let shim = r.script("mise/shims/ktb", &format!(". '{}'", pin.display()));
    let tool = r.script("tools/ktb", "echo 'ktb 98.0.0'");
    let dirs = ["tools", "mise/installs/ktb/ours", "mise/shims"];
    let mut m = Mcp::start_in(&r, &own, &dirs);
    m.call("status", "{}").plain("status");
    assert_eq!(r.asked(), 0, "nothing changed, so nothing was asked");
    r.stamp("99.0.0 00000000\n");
    for _ in 0..2 {
        let c = m.call("sync", "{}");
        let t = c.refused("sync");
        assert!(t.contains(&format!("({})", shim.display())), "{t}");
        assert!(!t.contains("sync --full"), "{t}");
    }
    assert_eq!(r.asked(), 1);
    // A branch switch takes the newer stamp away, and the cause with it.
    r.stamp(&format!("{OURS} 00000000\n"));
    m.call("sync", "{}").plain("sync");
    // int-755psf#ac9: so does a full sync when the index was the cause.
    let cache = Store::open(&r.root()).unwrap();
    cache.set_meta(ktesio_store::META_KTB, "99.0.0").unwrap();
    let c = m.call("sync", "{}");
    let t = c.refused("sync");
    assert!(
        t.contains("is installed now") && t.contains("/ktb/ours/ktb sync --full`"),
        "{t}"
    );
    r.full_sync(&own);
    m.call("sync", "{}").plain("sync");
    assert_eq!(r.asked(), 1);
    // Pinned to this version: a restart brings it back, newer stamp or not.
    std::fs::write(&pin, format!("echo 'ktb {OURS}'\n")).unwrap();
    r.stamp("99.0.0 00000000\n");
    let mut m = Mcp::start_in(&r, &own, &dirs);
    m.call("sync", "{}").noted("sync");
    m.call("sync", "{}").noted("sync");
    assert_eq!(r.asked(), 2);
    assert!(tool.exists());
}

/// int-755psf#ac3: an update whose first runs say nothing, one too slow and
/// one that fails, is asked again on the next calls; one that never says
/// anything is left alone after three.
#[test]
fn a_ktb_that_says_nothing_is_asked_again() {
    let r = Repo::new("slow");
    let mut m = Mcp::start(&r, &r.on_path());
    let log = r.dir.join("asked");
    let late = r.script(
        "late",
        &format!(
            "case $(wc -l < '{}') in *1) exec sleep 60;; *2) exit 1;; esac\necho 'ktb 99.0.0'",
            log.display()
        ),
    );
    r.link(&late);
    m.call("recall", r#"{"kind":"decision"}"#).plain("recall");
    m.call("recall", r#"{"kind":"decision"}"#).plain("recall");
    m.call("sync", "{}").refused("sync");
    m.call("sync", "{}").refused("sync");
    assert_eq!(r.asked(), 3);
    let broken = r.script("broken", "exit 1");
    r.link(&broken);
    for _ in 0..5 {
        m.call("sync", "{}").plain("sync");
    }
    assert_eq!(r.asked(), 6);
}

/// int-755psf#ac6: only a newer version counts.
#[test]
fn other_changes_say_nothing() {
    let r = Repo::new("quiet");
    let mut m = Mcp::start(&r, &r.on_path());
    let cache = Store::open(&r.root()).unwrap();
    let mut quiet = |what: &str| {
        for (tool, args) in [READS[1], REFUSED[3]] {
            m.call(tool, args).plain(&format!("{tool}, {what}"));
        }
    };
    quiet("no stamp, no meta.ktb");
    for v in [OURS, "0.0.1", "junk", "", "99", "99.0.0; rm -rf ."] {
        r.stamp(&format!("{v}\n"));
        quiet(&format!("stamp {v:?}"));
    }
    std::fs::remove_file(r.root().join(".ktesio/installed")).unwrap();
    for v in [OURS, "0.0.1", "junk", "", "99"] {
        cache.set_meta(ktesio_store::META_KTB, v).unwrap();
        quiet(&format!("meta.ktb {v:?}"));
    }
    let says = [
        format!("echo 'ktb {OURS}'"),
        "echo 'ktb 0.0.1'".into(),
        "echo 'other 99.0.0'".into(),
        "echo 'ktb 99'".into(),
    ];
    for (i, sh) in says.iter().enumerate() {
        let other = r.script(&format!("ktb-{i}"), sh);
        r.link(&other);
        quiet(sh);
        assert_eq!(r.asked(), i + 1, "asked once: {sh}");
    }
    std::fs::remove_file(r.on_path()).unwrap();
    quiet("PATH's ktb gone");
}
