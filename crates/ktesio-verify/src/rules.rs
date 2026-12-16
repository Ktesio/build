//! The managed rules block in AGENTS.md must outlive a task: without it a
//! host stops using the ktb skills, and until now only `ktb doctor` said so.

use ktesio_model::{Repo, Result};

const MARK: &str = "<!-- ktesio-build:begin";
const FILE: &str = "AGENTS.md";

/// Why verify fails when this change removed the block: AGENTS.md is among
/// the changed files, no longer has the block, and had it at HEAD. A repo
/// that never had the block, or dropped it in an earlier commit, passes.
/// One `git grep`, and only when AGENTS.md changed and lost the marker: it
/// tells "not at HEAD" from a git that failed. HEAD must name a commit.
pub(crate) fn lost_block(repo: &Repo, changed: &[String]) -> Result<Option<String>> {
    if !changed.iter().any(|f| f == FILE) {
        return Ok(None);
    }
    if std::fs::read_to_string(repo.root.join(FILE)).is_ok_and(|t| t.contains(MARK)) {
        return Ok(None);
    }
    let args = ["grep", "-h", "-a", "-F", "-e", MARK, "HEAD", "--", FILE];
    Ok(crate::gitread::find(&repo.root, &args)?.map(|_| {
        format!(
            "{FILE} lost its Ktesio Build block (the lines from `{MARK}` to `<!-- ktesio-build:end -->`); run `ktb init` to write it back, then verify again"
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ktesio_model::git;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-0sv1ab#ac7
    #[test]
    fn rules_block_removed_by_a_task_fails() {
        let d = std::env::temp_dir().join(format!("kt-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let repo = Repo::new(d.clone());
        let g = |args: &[&str]| {
            let mut a = vec!["-c", "user.name=t", "-c", "user.email=t@t.t"];
            a.extend(args);
            assert!(git(&d, &a).is_some(), "{args:?}");
        };
        let changed = [FILE.to_string()];
        let block = "# Repo\n\n<!-- ktesio-build:begin (managed by `ktb init`) -->\nrules\n<!-- ktesio-build:end -->\n";
        g(&["init", "-q"]);
        std::fs::write(d.join(FILE), "# Repo\n").unwrap();
        g(&["add", "-A"]);
        g(&["commit", "-qm", "no block yet"]);
        // Never had it: nothing to lose.
        std::fs::write(d.join(FILE), "# Repo\n\nMore.\n").unwrap();
        assert_eq!(lost_block(&repo, &changed).unwrap(), None);
        std::fs::write(d.join(FILE), block).unwrap();
        g(&["commit", "-qam", "init"]);
        // Edited around the block: fine. Untouched: not even read.
        std::fs::write(d.join(FILE), format!("{block}\n## Mine\n")).unwrap();
        assert_eq!(lost_block(&repo, &changed).unwrap(), None);
        assert_eq!(lost_block(&repo, &["src/a.rs".to_string()]).unwrap(), None);
        // Block cut out, or the file deleted: caught.
        std::fs::write(d.join(FILE), "# Repo\n\n## Mine\n").unwrap();
        let why = lost_block(&repo, &changed).unwrap().unwrap();
        assert!(
            why.contains("lost its Ktesio Build block") && why.contains("ktb init"),
            "{why}"
        );
        std::fs::remove_file(d.join(FILE)).unwrap();
        assert!(lost_block(&repo, &changed).unwrap().is_some());
        // Removed on purpose and committed: not this task's doing.
        g(&["commit", "-qam", "drop the block"]);
        assert_eq!(lost_block(&repo, &changed).unwrap(), None);
    }
}
