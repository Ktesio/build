//! int-3qgh60#ac1
#![cfg(unix)]
mod reliability;
use reliability::Repo;
use std::os::unix::fs::symlink;

#[test]
fn installer_link_is_identified_but_even_a_matching_grant_cannot_dispatch() {
    let r = Repo::new("inspect-installer-link");
    r.ok(&["tracker", "choose", "none"], "");
    let task = r.task();
    r.runner();
    let path = ".claude/skills/ktb-workflow";
    r.ok(&["init", "--host", "claude,codex", "--yes"], "");
    let link = r.root().join(path);
    let target = "../../.agents/skills/ktb-workflow";
    assert_eq!(std::fs::read_link(&link).unwrap().to_str(), Some(target));
    r.git(&["add", "-A"]);
    r.git(&["reset", "--", path]);
    r.git(&["commit", "-qm", "previous hosts"]);
    for (i, dest) in [target, "/tmp/no-target", "../../../../outside", "missing"]
        .iter()
        .enumerate()
    {
        if i > 0 {
            std::fs::remove_file(&link).unwrap();
            symlink(dest, &link).unwrap();
        }
        let grant = r.grant(&task, "edit", &format!("grant-{i}"));
        let review = &grant["snapshot"]["path_reviews"][0];
        assert_eq!(review["path"], path);
        assert_eq!(review["target"], *dest);
        assert_eq!(review["kind"], "symlink");
        let denied = r.run(&["workflow", "execute", &task, "edit", "staging"], "");
        assert!(!denied.status.success());
        assert!(
            String::from_utf8_lossy(&denied.stderr).contains("review"),
            "{denied:?}"
        );
        assert!(!r.control().join("pending-action").exists());
    }
    r.git(&["add", path]);
    std::fs::remove_file(link).unwrap();
    let grant = r.grant(&task, "edit", "index-only");
    assert!(
        !grant["snapshot"]["path_reviews"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        !r.run(&["workflow", "execute", &task, "edit", "staging"], "")
            .status
            .success()
    );
}

#[test]
fn filtered_links_and_unstaged_link_removals_still_need_review() {
    let r = Repo::new("inspect-link-removal");
    r.ok(&["tracker", "choose", "none"], "");
    let task = r.task();
    r.runner();
    let denied = |id: &str, path: &str| {
        let grant = r.grant(&task, "edit", id);
        assert!(
            grant["snapshot"]["path_reviews"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["path"] == path),
            "{grant}"
        );
        assert!(
            !r.run(&["workflow", "execute", &task, "edit", "staging"], "")
                .status
                .success()
        );
        assert!(!r.control().join("pending-action").exists());
    };
    symlink("src", r.root().join("node_modules")).unwrap();
    denied("filtered", "node_modules");
    std::fs::remove_file(r.root().join("node_modules")).unwrap();
    symlink("src", r.root().join("link")).unwrap();
    r.git(&["add", "link"]);
    r.git(&["commit", "-qm", "link"]);
    std::fs::remove_file(r.root().join("link")).unwrap();
    denied("removed", "link");
    r.put("link", "regular file");
    denied("replaced", "link");
}
