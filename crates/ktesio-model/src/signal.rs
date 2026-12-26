//! Terminal signals and the process ktb is waiting on.
//!
//! A check runs in its own process group, so Ctrl-C at the terminal never
//! reaches it, and once ktb is gone nothing ends it. While a check runs,
//! [`Trap`] catches SIGINT, SIGTERM and SIGHUP into a flag that the wait
//! loop reads ([`caught`]), and [`Running`] holds what to kill. Another
//! thread can end that process with [`kill_running`] (an MCP client that
//! closed stdin) without knowing what runs, and [`cancel`] stops the
//! verify on the MCP worker thread at its running or next check. `ktb run`
//! holds a trap for the whole run, so it can stop its agents and settle
//! its state; a check's trap inside it is then [`nested`]. Nothing is
//! installed at startup. Windows has no process groups: [`kill`] with
//! [`SIGKILL`] runs `taskkill /T /F`, which ends the process and every
//! process it started, so a timeout or a cancel still ends the whole tree.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::time::Duration;

use crate::lock::{FileLock, lock_file};

pub const SIGHUP: i32 = 1;
pub const SIGINT: i32 = 2;
pub const SIGKILL: i32 = 9;
pub const SIGTERM: i32 = 15;
/// Sends nothing: [`kill`] with it only says whether the target exists.
pub const PROBE: i32 = 0;

/// What running checks are killed through, as `kill(2)` takes them: minus
/// each process group, or pid when sharing ktb's group. Supports concurrent
/// parallel checks cleanly.
static RUNNING: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// The signal caught while a [`Trap`] was set, or one [`hang_up`] set; 0
/// when none.
static CAUGHT: AtomicI32 = AtomicI32::new(0);

/// The MCP client cancelled the verify in progress: set by [`cancel`],
/// cleared by [`uncancel`].
static CANCELLED: AtomicBool = AtomicBool::new(false);

/// How many [`Trap`]s are held; only the outermost sets handlers.
static DEPTH: AtomicUsize = AtomicUsize::new(0);

/// Names a file where a goal run lists the process groups to end when its
/// session does ([`list`]).
pub const GOAL_PIDS_ENV: &str = "KTESIO_GOAL_PIDS";

/// The pids file of a plain `ktb run`, while a [`Listing`] is held.
static PIDS: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The lock around every change to a pids file: one per folder, never
/// removed, as a file per goal run would pile up.
const PIDS_LOCK: &str = "pids.lock";

/// How long a pids file's lock is waited for: more than the 4 s the
/// processes of a list get to die while it is held.
const PIDS_WAIT: Duration = Duration::from_secs(5);

/// The signal that should end ktb now, if any.
pub fn caught() -> Option<i32> {
    match CAUGHT.load(Ordering::SeqCst) {
        0 => None,
        s => Some(s),
    }
}

/// The exit code for a process ended by `sig`: 128 plus its number.
pub fn exit_code(sig: i32) -> i32 {
    128 + sig
}

/// `SIGINT`, `SIGTERM` or `SIGHUP` for those, else `signal N`.
pub fn name(sig: i32) -> String {
    match sig {
        SIGINT => "SIGINT".into(),
        SIGTERM => "SIGTERM".into(),
        SIGHUP => "SIGHUP".into(),
        n => format!("signal {n}"),
    }
}

/// A trap further out is held (`ktb run`'s): a caught signal is for its
/// holder to act on, after it settles its own state, not a reason for an
/// inner wait to end ktb.
pub fn nested() -> bool {
    DEPTH.load(Ordering::SeqCst) > 1
}

/// While held, what this process starts is listed in a file of its own
/// ([`pids_file`]), for the next run to end if this one is killed.
pub struct Listing(());

impl Listing {
    pub fn at(file: PathBuf) -> Listing {
        *PIDS.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
        Listing(())
    }
}

impl Drop for Listing {
    fn drop(&mut self) {
        *PIDS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Where to list a process this one starts: the goal run's file
/// ([`GOAL_PIDS_ENV`]), else the [`Listing`]'s, else nowhere.
pub fn pids_file() -> Option<PathBuf> {
    std::env::var_os(GOAL_PIDS_ENV)
        .filter(|f| !f.is_empty())
        .map(PathBuf::from)
        .or_else(|| PIDS.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

/// The process ktb waits on, listed in [`RUNNING`] until dropped. A
/// process group, or on Windows any process (its tree is what [`kill`]
/// ends), is also listed in the [`pids_file`], if any, so it can still be
/// ended when this ktb gets SIGKILL.
pub struct Running {
    target: i32,
    _listed: Option<Listed>,
}

/// A process this one started and waits on, in the [`pids_file`], if any,
/// until dropped.
pub struct Listed {
    file: PathBuf,
    pid: u32,
}

impl Listed {
    /// List `pid` when it can be ended by what a list holds: it leads its
    /// own process group (`group`), or this is Windows.
    pub fn new(pid: u32, group: bool) -> Option<Listed> {
        let file = (group || cfg!(windows)).then(pids_file).flatten()?;
        list(&file, pid);
        Some(Listed { file, pid })
    }
}

impl Drop for Listed {
    fn drop(&mut self) {
        unlist(&self.file, self.pid);
    }
}

impl Running {
    /// `pid` leads its own process group when `group` is set.
    pub fn new(pid: u32, group: bool) -> Running {
        let pid = pid.min(i32::MAX as u32) as i32;
        let target = if group { -pid } else { pid };
        RUNNING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(target);
        Running {
            target,
            _listed: Listed::new(pid as u32, group),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut r = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = r.iter().rposition(|&t| t == self.target) {
            r.swap_remove(pos);
        }
    }
}

/// Add `pid` to a pids file, as `pid start`: with when it started
/// ([`started`]), so a pid that names another process by the time the list
/// is read is never killed. One whose start can't be read is not listed.
pub fn list(file: &Path, pid: u32) {
    if let Some(at) = started(pid) {
        add(file, pid, at);
    }
}

fn add(file: &Path, pid: u32, at: u64) {
    use std::io::Write as _;
    let _lock = lock_pids(file);
    if file.is_symlink() {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        let _ = f.write_all(format!("{pid} {at}\n").as_bytes());
    }
}

/// Take `pid` off a pids file; the file goes with its last line.
pub fn unlist(file: &Path, pid: u32) {
    // Without the lock a line added meanwhile would be lost; the one left
    // names a process by its start, so it ends nothing else.
    let Some(_lock) = lock_pids(file) else { return };
    if file.is_symlink() {
        return;
    }
    let pid = pid.to_string();
    let Ok(t) = std::fs::read_to_string(file) else {
        return;
    };
    let keep: String = t
        .lines()
        .filter(|l| l.split_whitespace().next() != Some(pid.as_str()))
        .map(|l| format!("{l}\n"))
        .collect();
    let _ = if keep.is_empty() {
        std::fs::remove_file(file)
    } else {
        crate::write_atomic(file, keep.as_bytes())
    };
}

/// The lock to hold while a pids file is read and changed; none when it
/// can't be had.
pub fn lock_pids(file: &Path) -> Option<FileLock> {
    lock_file(&file.with_file_name(PIDS_LOCK), PIDS_WAIT)
        .ok()
        .flatten()
}

/// When process `pid` started, in clock ticks since the machine did, plus
/// a number only this boot has: after a restart the same pid may start at
/// the same tick. None when it is gone or `/proc` doesn't say.
#[cfg(target_os = "linux")]
pub fn started(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // `pid (name) state ...`, the start 19 fields after the state; the name
    // may hold anything.
    let rest = stat.rsplit_once(')')?.1;
    let ticks: u64 = rest.split_whitespace().nth(19)?.parse().ok()?;
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let boot = u64::from_str_radix(boot.replace('-', "").get(..16)?, 16).ok()?;
    Some(boot.wrapping_add(ticks))
}

/// When process `pid` started, in microseconds since 1970, or None when it
/// is gone or another user's.
#[cfg(target_vendor = "apple")]
pub fn started(pid: u32) -> Option<u64> {
    /// `struct proc_bsdinfo` of `<sys/proc_info.h>`.
    #[repr(C)]
    #[derive(Default)]
    struct BsdInfo {
        ids: [u32; 12],
        names: [[u8; 16]; 3],
        rest: [u32; 6],
        start_s: u64,
        start_us: u64,
    }
    unsafe extern "C" {
        // libproc, in libSystem: how many bytes it wrote to `info`.
        fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, info: *mut BsdInfo, size: i32) -> i32;
    }
    const PROC_PIDTBSDINFO: i32 = 3;
    let mut info = BsdInfo::default();
    let size = size_of::<BsdInfo>() as i32;
    let pid = i32::try_from(pid).ok()?;
    // SAFETY: `info` is a live value with the C struct's layout, and `size`
    // is its size, which the call never writes past.
    let wrote = unsafe { proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &mut info, size) };
    (wrote == size).then(|| info.start_s * 1_000_000 + info.start_us)
}

/// Not known here, so nothing is listed.
#[cfg(not(any(target_os = "linux", target_vendor = "apple", windows)))]
pub fn started(_pid: u32) -> Option<u64> {
    None
}

/// When process `pid` started, in 100 ns ticks since 1601, or None when
/// it is gone or can't be opened.
#[cfg(windows)]
pub fn started(pid: u32) -> Option<u64> {
    type Handle = *mut std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn GetProcessTimes(
            process: Handle,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let mut created = FileTime::default();
    let (mut exited, mut kernel, mut user) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    // SAFETY: Win32 calls as documented: a null handle is checked before
    // use, the four out-pointers are to live `FILETIME`-layout values, and
    // the handle is closed once, after its last use.
    let ok = unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let ok = GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user) != 0;
        CloseHandle(h);
        ok
    };
    let FileTime { low, high } = created;
    ok.then_some(((high as u64) << 32) | low as u64)
}

/// SIGKILL every target [`Running`] currently tracks, its whole group when
/// it has one. False when nothing runs.
pub fn kill_running() -> bool {
    let targets: Vec<i32> = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut killed = false;
    for target in targets {
        if target != 0 && kill(target, SIGKILL) {
            killed = true;
        }
    }
    killed
}

/// The MCP client cancelled the verify in progress: SIGKILL its running
/// check, if any, and fail every check from now on at once, until
/// [`uncancel`]. The wait loop reads [`cancelled`] too, so a check that
/// starts just as this runs is ended all the same.
pub fn cancel() {
    CANCELLED.store(true, Ordering::SeqCst);
    kill_running();
}

/// [`cancel`] was called since the last [`uncancel`].
pub fn cancelled() -> bool {
    CANCELLED.load(Ordering::SeqCst)
}

/// Let checks run again: the MCP worker calls this as each verify starts
/// and ends, so a cancel never reaches another verify.
pub fn uncancel() {
    CANCELLED.store(false, Ordering::SeqCst);
}

/// The client that started ktb is gone (an MCP client closed stdin): end
/// the running check, if any, and have its wait end ktb as on SIGHUP.
/// Nothing happens when no check runs.
pub fn hang_up() {
    let any = !RUNNING.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    if any {
        let _ = CAUGHT.compare_exchange(0, SIGHUP, Ordering::SeqCst, Ordering::SeqCst);
        kill_running();
    }
}

/// Send `sig` as `kill(2)` takes its target: a pid, or minus a process
/// group. Refused, false, for a target that is 0, 1 or -1, or names ktb,
/// its parent or either one's group (dec-wt81fg). On Windows only
/// [`SIGKILL`] does anything: it ends the process and its whole tree.
pub fn kill(target: i32, sig: i32) -> bool {
    let n = target.unsigned_abs();
    if n <= 1 || protected().contains(&n) {
        return false;
    }
    raw_kill(target, sig)
}

/// `pid` and every process under it, parents first, so a process that
/// shares ktb's group can be ended with all it started. A process whose
/// parent has ended is not found. On Windows `pid` alone: [`kill`] ends
/// its tree there.
pub fn family(pid: i32) -> Vec<i32> {
    under(pid, &parents())
}

/// `pid` and what descends from it in `pairs` of (process, its parent).
fn under(pid: i32, pairs: &[(i32, i32)]) -> Vec<i32> {
    let mut out = vec![pid];
    let mut at = 0;
    while let Some(&p) = out.get(at) {
        for (c, parent) in pairs {
            if *parent == p && !out.contains(c) {
                out.push(*c);
            }
        }
        at += 1;
    }
    out
}

/// Every process with its parent, from `/proc`, as a small container has
/// no `ps`.
#[cfg(target_os = "linux")]
fn parents() -> Vec<(i32, i32)> {
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let pid: i32 = e.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
            // `pid (name) state ppid ...`; the name may hold anything.
            let rest = stat.rsplit_once(')')?.1;
            Some((pid, rest.split_whitespace().nth(1)?.parse().ok()?))
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn parents() -> Vec<(i32, i32)> {
    let Ok(o) = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .stdin(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let (pid, parent) = l.trim().split_once(char::is_whitespace)?;
            Some((pid.parse().ok()?, parent.trim().parse().ok()?))
        })
        .collect()
}

#[cfg(not(unix))]
fn parents() -> Vec<(i32, i32)> {
    Vec::new()
}

/// This process, its parent and their process groups: never signalled.
#[cfg(unix)]
pub fn protected() -> [u32; 4] {
    unsafe extern "C" {
        // POSIX: takes nothing, always succeeds.
        safe fn getpgrp() -> i32;
        // POSIX: any pid; -1 when there is no such process.
        safe fn getpgid(pid: i32) -> i32;
    }
    let parent = std::os::unix::process::parent_id();
    [
        std::process::id(),
        getpgrp() as u32,
        parent,
        getpgid(parent as i32) as u32,
    ]
}

#[cfg(not(unix))]
pub fn protected() -> [u32; 4] {
    [std::process::id(); 4]
}

#[cfg(unix)]
fn raw_kill(target: i32, sig: i32) -> bool {
    unsafe extern "C" {
        // POSIX: any pid and signal number; -1 on error, nothing else.
        safe fn kill(pid: i32, sig: i32) -> i32;
    }
    kill(target, sig) == 0
}

/// `taskkill /T /F`: ends the process and every process it started, which
/// `Child::kill` alone leaves running (dec-yc1myj). One spawn, only when
/// something is ended. False for any other signal, so [`PROBE`] finds
/// nothing and nothing is asked to finish first.
#[cfg(windows)]
fn raw_kill(target: i32, sig: i32) -> bool {
    use std::process::{Command, Stdio};
    sig == SIGKILL
        && Command::new("taskkill")
            .args(["/T", "/F", "/PID", &target.unsigned_abs().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

#[cfg(not(any(unix, windows)))]
fn raw_kill(_target: i32, _sig: i32) -> bool {
    false
}

/// SIGINT, SIGTERM and SIGHUP set [`caught`] instead of ending ktb while
/// this is held; the handlers before it come back when it is dropped. A
/// signal ktb was started ignoring (`nohup`, a background job of a script)
/// stays ignored, by ktb and the check alike. Setting the outermost trap
/// forgets a signal caught before, so a late one never ends the next
/// check; a trap set inside another keeps it and changes no handler. Off
/// Linux and macOS it only counts.
pub struct Trap {
    _private: (),
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
const TRAPPED: [i32; 3] = [SIGINT, SIGTERM, SIGHUP];

/// `SIG_IGN` as a handler value, the same on Linux and macOS.
#[cfg(any(target_os = "linux", target_vendor = "apple"))]
const SIG_IGN: usize = 1;

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
static TRAP_OLD: Mutex<[Option<sys::SigAction>; 3]> = Mutex::new([None; 3]);

impl Trap {
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    pub fn set() -> Trap {
        let mut old_guard = TRAP_OLD.lock().unwrap_or_else(|e| e.into_inner());
        if DEPTH.fetch_add(1, Ordering::SeqCst) > 0 {
            return Trap { _private: () };
        }
        CAUGHT.store(0, Ordering::SeqCst);
        let new = sys::SigAction::handler(on_signal as extern "C" fn(i32) as usize);
        let mut old = [None; 3];
        for (sig, o) in TRAPPED.iter().zip(old.iter_mut()) {
            let mut was = sys::SigAction::default();
            // SAFETY: both pointers are to live values of the platform's
            // `struct sigaction` layout (or null), and the handler only
            // stores an atomic, which is async-signal-safe.
            unsafe {
                if sys::sigaction(*sig, std::ptr::null(), &mut was) != 0 || was.handler == SIG_IGN {
                    continue;
                }
                if sys::sigaction(*sig, &new, &mut was) == 0 {
                    *o = Some(was);
                }
            }
        }
        *old_guard = old;
        Trap { _private: () }
    }

    #[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
    pub fn set() -> Trap {
        DEPTH.fetch_add(1, Ordering::SeqCst);
        Trap { _private: () }
    }
}

impl Drop for Trap {
    fn drop(&mut self) {
        #[cfg(any(target_os = "linux", target_vendor = "apple"))]
        {
            let mut old_guard = TRAP_OLD.lock().unwrap_or_else(|e| e.into_inner());
            if DEPTH.fetch_sub(1, Ordering::SeqCst) == 1 {
                let old = std::mem::take(&mut *old_guard);
                for (sig, o) in TRAPPED.iter().zip(old.iter()) {
                    if let Some(o) = o {
                        // SAFETY: as in `set`; the old action is put back as it was.
                        unsafe { sys::sigaction(*sig, o, std::ptr::null_mut()) };
                    }
                }
            }
        }
        #[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
        {
            DEPTH.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
extern "C" fn on_signal(sig: i32) {
    let _ = CAUGHT.compare_exchange(0, sig, Ordering::SeqCst, Ordering::SeqCst);
}

/// `struct sigaction` as the C library declares it.
#[cfg(target_vendor = "apple")]
mod sys {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct SigAction {
        pub(super) handler: usize,
        mask: u32,
        flags: i32,
    }

    /// Restart a read or wait the signal broke into.
    const SA_RESTART: i32 = 0x0002;

    impl SigAction {
        pub fn handler(f: usize) -> SigAction {
            SigAction {
                handler: f,
                mask: 0,
                flags: SA_RESTART,
            }
        }
    }

    unsafe extern "C" {
        pub fn sigaction(sig: i32, new: *const SigAction, old: *mut SigAction) -> i32;
    }
}

/// `struct sigaction` as glibc and musl declare it on Linux.
#[cfg(target_os = "linux")]
mod sys {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct SigAction {
        pub(super) handler: usize,
        mask: [u64; 16],
        flags: i32,
        restorer: usize,
    }

    /// Restart a read or wait the signal broke into.
    const SA_RESTART: i32 = 0x1000_0000;

    impl SigAction {
        pub fn handler(f: usize) -> SigAction {
            SigAction {
                handler: f,
                flags: SA_RESTART,
                ..SigAction::default()
            }
        }
    }

    unsafe extern "C" {
        pub fn sigaction(sig: i32, new: *const SigAction, old: *mut SigAction) -> i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-xnc5a1#ac1: the kill never reaches pid 0, 1 or -1, ktb itself,
    /// its parent or either one's group.
    #[test]
    fn never_kills_its_own_or_everyone() {
        for t in [0, 1, -1] {
            assert!(!kill(t, 0), "{t}");
        }
        for p in protected() {
            let p = p as i32;
            assert!(!kill(p, 0), "{p}");
            assert!(!kill(-p, 0), "-{p}");
        }
    }

    /// int-7kc2k6#ac4: a running process has one start time, the same
    /// each time it is read and not this one's, and a reaped one has none.
    #[cfg(unix)]
    #[test]
    fn a_process_is_known_by_its_start() {
        let me = started(std::process::id()).unwrap();
        // Past one clock tick, so that Linux tells the two apart.
        std::thread::sleep(Duration::from_millis(50));
        let mut c = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let (a, b) = (started(c.id()), started(c.id()));
        let _ = c.kill();
        let _ = c.wait();
        assert!(a.is_some_and(|a| a > me), "{a:?} {me}");
        assert_eq!(a, b);
        assert_eq!(started(c.id()), None);
    }

    /// int-7kc2k6#ac4: a pids file that is a link, as a repo may hold one,
    /// is neither written nor replaced.
    #[cfg(unix)]
    #[test]
    fn a_linked_pids_file_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("ktesio-pids-{}", crate::new_id("t")));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let (file, other) = (dir.join("run.pids"), dir.join("other"));
        std::fs::write(&other, "5 7\n").unwrap();
        std::os::unix::fs::symlink(&other, &file).unwrap();
        add(&file, 6, 7);
        unlist(&file, 5);
        assert!(file.is_symlink());
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "5 7\n");
    }

    /// int-7kc2k6#ac6: a pid listed while another is taken off is not lost.
    #[test]
    fn listing_and_unlisting_at_once_loses_no_line() {
        let dir = std::env::temp_dir().join(format!("ktesio-pids-{}", crate::new_id("t")));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("run.pids");
        for pid in 1_000..1_500 {
            add(&file, pid, 7);
        }
        std::thread::scope(|s| {
            s.spawn(|| (1_000..1_500).for_each(|pid| unlist(&file, pid)));
            s.spawn(|| (2_000..2_500).for_each(|pid| add(&file, pid, 7)));
        });
        let text = std::fs::read_to_string(&file).unwrap();
        let want: String = (2_000..2_500).map(|pid| format!("{pid} 7\n")).collect();
        assert!(text == want, "{} of 500 lines left", text.lines().count());
    }

    /// int-t08761#ac12: a git is ended with what it started, at any depth,
    /// and nothing else.
    #[test]
    fn a_family_is_a_process_and_all_under_it() {
        let pairs = [(5, 1), (7, 5), (6, 5), (9, 7), (8, 1), (1, 0), (0, 0)];
        assert_eq!(under(5, &pairs), [5, 7, 6, 9]);
        assert_eq!(under(9, &pairs), [9]);
    }

    /// int-t08761#ac12: this machine's processes are read.
    #[cfg(unix)]
    #[test]
    fn a_child_is_in_its_parents_family() {
        let mut c = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let found = family(std::process::id() as i32).contains(&(c.id() as i32));
        let _ = c.kill();
        let _ = c.wait();
        assert!(found);
    }

    /// How many `ping.exe` run now.
    #[cfg(windows)]
    fn pings() -> usize {
        let o = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq ping.exe", "/FO", "CSV", "/NH"])
            .output()
            .expect("tasklist");
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| l.to_ascii_lowercase().starts_with("\"ping.exe\""))
            .count()
    }

    /// int-xnc5a1#ac9: on Windows SIGKILL ends the whole tree: the `ping`
    /// a `cmd` started dies with it, which `Child::kill` alone leaves
    /// running.
    #[cfg(windows)]
    #[test]
    fn windows_sigkill_ends_the_whole_tree() {
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        let before = pings();
        let mut c = Command::new("cmd")
            .args(["/C", "ping -n 60 127.0.0.1 >NUL & echo done"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let t = Instant::now();
        while pings() <= before {
            assert!(t.elapsed() < Duration::from_secs(20), "ping never started");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(started(c.id()).is_some_and(|t| t > 0), "its start is read");
        assert!(kill(c.id() as i32, SIGKILL));
        let _ = c.kill();
        let _ = c.wait();
        let t = Instant::now();
        while pings() > before {
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "ping outlived its tree"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        // Nothing to end: no spawn reaches anyone, and PROBE finds nothing.
        assert!(!kill(c.id() as i32, PROBE));
    }

    /// Tests that set handlers or read [`CAUGHT`] take this, one at a time.
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    unsafe extern "C" {
        safe fn raise(sig: i32) -> i32;
    }

    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    fn handler(sig: i32) -> usize {
        let mut a = sys::SigAction::default();
        unsafe { sys::sigaction(sig, std::ptr::null(), &mut a) };
        a.handler
    }

    /// int-xnc5a1#ac1: a caught signal sets the flag while the trap is
    /// held, and the old handler is back once it is dropped.
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    #[test]
    fn a_trapped_signal_sets_the_flag() {
        let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let before = handler(SIGHUP);
        {
            let _t = Trap::set();
            raise(SIGHUP);
            assert_eq!(caught(), Some(SIGHUP));
        }
        assert_eq!(handler(SIGHUP), before);
        // A new trap forgets what the last one caught.
        drop(Trap::set());
        assert_eq!(caught(), None);
    }

    /// int-xnc5a1#ac2: a trap set inside `ktb run`'s keeps a signal the
    /// outer one caught, and is [`nested`] while both are held.
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    #[test]
    fn an_inner_trap_keeps_what_the_outer_caught() {
        let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let before = handler(SIGTERM);
        {
            let _outer = Trap::set();
            assert!(!nested());
            raise(SIGTERM);
            {
                let _inner = Trap::set();
                assert!(nested());
                assert_eq!(caught(), Some(SIGTERM));
            }
            assert!(!nested());
            assert_eq!(caught(), Some(SIGTERM));
            assert_ne!(handler(SIGTERM), before);
        }
        assert_eq!(handler(SIGTERM), before);
        drop(Trap::set());
        assert_eq!(caught(), None);
    }

    /// int-xnc5a1#ac1: a signal ktb was started ignoring (`nohup`) is left
    /// ignored: the trap neither catches it nor changes its handler.
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    #[test]
    fn an_ignored_signal_stays_ignored() {
        let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let ign = sys::SigAction::handler(SIG_IGN);
        let mut before = sys::SigAction::default();
        unsafe { sys::sigaction(SIGHUP, &ign, &mut before) };
        {
            let _t = Trap::set();
            assert_eq!(handler(SIGHUP), SIG_IGN);
            raise(SIGHUP);
            assert_eq!(caught(), None);
        }
        assert_eq!(handler(SIGHUP), SIG_IGN);
        unsafe { sys::sigaction(SIGHUP, &before, std::ptr::null_mut()) };
    }
}
