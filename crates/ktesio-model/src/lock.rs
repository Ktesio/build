//! Crash-safe file locks: an OS lock (`File::try_lock`) on a file that is
//! never deleted. The OS lets go of it when the holder exits, however it
//! exits (a panic under `panic = "abort"`, `kill -9`, a power cut), so a
//! dead ktb leaves nothing to clean up and no lock is ever judged stale by
//! its age or its clock.
//!
//! The holder writes its pid for messages: into the lock file on unix,
//! into `<file>.pid` beside it on Windows, where a locked file can't be
//! read by others.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often a waiter tries again.
const POLL: Duration = Duration::from_millis(20);

/// An OS lock on a file, held until dropped.
#[derive(Debug)]
pub struct FileLock {
    _file: File,
}

/// Take the OS lock on `path`, trying again every 20 ms for up to `wait`.
/// `Ok(None)` when another process still holds it after `wait`; then
/// [`lock_holder`] may name it. Creates the file and its folder when
/// missing; refuses a lock file that is a symlink.
pub fn lock_file(path: &Path, wait: Duration) -> io::Result<Option<FileLock>> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(io::Error::other("is a symlink; remove it"));
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => {
                note_pid(&file, path);
                return Ok(Some(FileLock { _file: file }));
            }
            Err(TryLockError::WouldBlock) => {
                let gone = start.elapsed();
                if gone >= wait {
                    return Ok(None);
                }
                std::thread::sleep(POLL.min(wait - gone));
            }
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// Whether a live process holds the OS lock on `path`, checked without
/// creating or writing anything: a missing file is held by nobody, and a
/// file that can't be checked (a symlink, an error) counts as held. The
/// check takes the lock for an instant when it is free.
pub fn lock_held(path: &Path) -> bool {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return true;
    }
    match File::open(path) {
        Ok(file) => file.try_lock().is_err(),
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}

/// The pid the holder of the lock on `path` wrote, if it can be read.
pub fn lock_holder(path: &Path) -> Option<u32> {
    fs::read_to_string(pid_path(path)).ok()?.trim().parse().ok()
}

/// Where the holder's pid is written.
fn pid_path(path: &Path) -> PathBuf {
    if cfg!(windows) {
        let mut p = path.as_os_str().to_owned();
        p.push(".pid");
        PathBuf::from(p)
    } else {
        path.to_path_buf()
    }
}

/// Best effort: the pid is only for messages.
fn note_pid(file: &File, path: &Path) {
    let pid = format!("{}\n", std::process::id());
    if cfg!(windows) {
        write_sidecar(&pid_path(path), &pid);
    } else {
        let mut f = file;
        let _ = f
            .set_len(0)
            .and_then(|_| f.rewind())
            .and_then(|_| f.write_all(pid.as_bytes()));
    }
}

/// Write the pid sidecar, but never through a symlink: a committed
/// `<file>.pid` link must not get the pid written over its target.
fn write_sidecar(p: &Path, pid: &str) {
    if fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let _ = fs::write(p, pid);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!(
            "ktesio-lock-{name}-{}-{}",
            std::process::id(),
            crate::new_id("t")
        ));
        let _ = fs::remove_dir_all(&d);
        Tmp(d)
    }

    /// int-ax39nt#ac1: the lock excludes, names its holder, is let go on
    /// drop, and its file stays; a lock file dated in the future (a clock
    /// moved back) is taken like any other.
    #[test]
    fn a_lock_excludes_until_dropped_and_its_file_stays() {
        let t = tmp("excl");
        let p = t.0.join("cache/x.lock");
        let held = lock_file(&p, Duration::ZERO).unwrap().unwrap();
        assert_eq!(lock_holder(&p), Some(std::process::id()));
        let t0 = Instant::now();
        assert!(lock_file(&p, Duration::from_millis(60)).unwrap().is_none());
        assert!(t0.elapsed() >= Duration::from_millis(60));
        drop(held);
        assert!(p.exists());
        let future = std::time::SystemTime::now() + Duration::from_secs(3600);
        File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(future)
            .unwrap();
        // Not ZERO: a test forking a child at this moment holds a copy of
        // the descriptor until its exec closes it.
        assert!(lock_file(&p, Duration::from_secs(2)).unwrap().is_some());
    }

    /// int-xnc5a1#ac4: `lock_held` tells a live holder from a dead one
    /// and creates nothing for a missing file.
    #[test]
    fn lock_held_sees_only_a_live_holder() {
        let t = tmp("held");
        let p = t.0.join("cache/run.lock");
        assert!(!lock_held(&p));
        assert!(!p.exists());
        let held = lock_file(&p, Duration::ZERO).unwrap().unwrap();
        assert!(lock_held(&p));
        drop(held);
        // A test forking a child at this moment holds a copy of the
        // descriptor until its exec closes it, so the lock frees shortly.
        let t0 = Instant::now();
        while lock_held(&p) {
            assert!(t0.elapsed() < Duration::from_secs(10), "still held");
            std::thread::sleep(POLL);
        }
        // The probe let go of it again.
        assert!(lock_file(&p, Duration::from_secs(2)).unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_lock_file_is_refused() {
        let t = tmp("link");
        fs::create_dir_all(&t.0).unwrap();
        let target = t.0.join("target");
        fs::write(&target, "keep").unwrap();
        let p = t.0.join("x.lock");
        std::os::unix::fs::symlink(&target, &p).unwrap();
        let e = lock_file(&p, Duration::ZERO).unwrap_err();
        assert!(e.to_string().contains("symlink"), "{e}");
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
        // What can't be checked counts as held.
        assert!(lock_held(&p));
    }

    /// The Windows pid sidecar is never written through a symlink either.
    #[cfg(unix)]
    #[test]
    fn a_symlinked_pid_sidecar_is_left_alone() {
        let t = tmp("sidecar");
        fs::create_dir_all(&t.0).unwrap();
        let target = t.0.join("target");
        fs::write(&target, "keep").unwrap();
        let side = t.0.join("x.lock.pid");
        std::os::unix::fs::symlink(&target, &side).unwrap();
        write_sidecar(&side, "42\n");
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
        let plain = t.0.join("y.lock.pid");
        write_sidecar(&plain, "42\n");
        assert_eq!(fs::read_to_string(&plain).unwrap(), "42\n");
    }
}
