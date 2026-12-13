//! `ktb report`: cost per merged change, release over release. A change
//! is a planned task whose commit is on HEAD; its cost is every attempt it
//! took, failed ones included. Releases are git tags in creation order;
//! commits after the last tag are "unreleased".

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use ktesio_model::{Result, git};
use ktesio_store::Store;
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct Release {
    pub release: String,
    pub changes: usize,
    pub attempts: usize,
    pub usd: f64,
    pub tokens: u64,
    pub usd_per_change: f64,
    pub tokens_per_change: u64,
    /// Some attempts ran on a host that reports no price.
    pub usd_partial: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct ReportOut {
    pub releases: Vec<Release>,
    /// Planned tasks whose work never reached HEAD (stopped, rejected, or on
    /// another branch): their cost, which merged changes did not pay for.
    pub unmerged_tasks: usize,
    pub unmerged_usd: f64,
    /// Cost per change against the release before: "falling", "rising",
    /// "flat", or empty with fewer than two releases.
    pub trend: String,
}

struct TaskCost {
    sha: String,
    attempts: usize,
    usd: f64,
    tokens: u64,
    partial: bool,
}

/// sha -> release name, for every commit on HEAD.
fn releases(root: &Path) -> (Vec<String>, HashMap<String, String>) {
    let tags: Vec<String> = git(root, &["tag", "--merged", "HEAD", "--sort=creatordate"])
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .filter(|t| !t.is_empty())
        .collect();
    let mut names = Vec::new();
    let mut map = HashMap::new();
    let mut prev: Option<String> = None;
    for end in tags.iter().map(String::as_str).chain(["HEAD"]) {
        let range = match &prev {
            Some(p) => format!("{p}..{end}"),
            None => end.to_string(),
        };
        let name = if end == "HEAD" { "unreleased" } else { end };
        let mut any = false;
        for sha in git(root, &["rev-list", &range]).unwrap_or_default().lines() {
            map.entry(sha.to_string())
                .or_insert_with(|| name.to_string());
            any = true;
        }
        if any || end != "HEAD" {
            names.push(name.to_string());
        }
        prev = Some(end.to_string());
    }
    (names, map)
}

pub fn report(root: &Path, store: &Store) -> Result<ReportOut> {
    let st = |e: ktesio_store::rusqlite::Error| {
        ktesio_model::Error::env(ktesio_store::sql_error("state", &e))
    };
    let mut tasks: BTreeMap<String, TaskCost> = BTreeMap::new();
    {
        let mut q = store
            .conn
            .prepare(
                "SELECT task, pass, sha, usd, tokens, host FROM outcomes
                 WHERE task LIKE 'tsk-%' ORDER BY id",
            )
            .map_err(st)?;
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(st)?;
        for row in rows {
            let (task, pass, sha, usd, tokens, host) = row.map_err(st)?;
            let t = tasks.entry(task).or_insert(TaskCost {
                sha: String::new(),
                attempts: 0,
                usd: 0.0,
                tokens: 0,
                partial: false,
            });
            t.attempts += 1;
            t.usd += usd;
            t.tokens += tokens.max(0) as u64;
            t.partial |= usd == 0.0 && tokens > 0 && host != "claude";
            if pass && !sha.is_empty() {
                t.sha = sha;
            }
        }
    }
    let (names, map) = releases(root);
    let mut by: BTreeMap<&str, Release> = BTreeMap::new();
    let mut out = ReportOut::default();
    for t in tasks.values() {
        match map.get(&t.sha) {
            Some(rel) if !t.sha.is_empty() => {
                let r = by.entry(rel.as_str()).or_default();
                r.changes += 1;
                r.attempts += t.attempts;
                r.usd += t.usd;
                r.tokens += t.tokens;
                r.usd_partial |= t.partial;
            }
            _ => {
                out.unmerged_tasks += 1;
                out.unmerged_usd += t.usd;
            }
        }
    }
    for n in &names {
        if let Some(mut r) = by.remove(n.as_str()) {
            r.release = n.clone();
            r.usd_per_change = r.usd / r.changes as f64;
            r.tokens_per_change = r.tokens / r.changes as u64;
            out.releases.push(r);
        }
    }
    if let [.., a, b] = out.releases.as_slice() {
        let (x, y) = if a.usd > 0.0 && b.usd > 0.0 {
            (a.usd_per_change, b.usd_per_change)
        } else {
            (a.tokens_per_change as f64, b.tokens_per_change as f64)
        };
        out.trend = if y < x * 0.97 {
            "falling"
        } else if y > x * 1.03 {
            "rising"
        } else {
            "flat"
        }
        .into();
    }
    Ok(out)
}

pub fn human(o: &ReportOut) -> String {
    if o.releases.is_empty() {
        return "no merged changes with outcomes yet; run `ktb run` or verify --commit\n".into();
    }
    let mut s = String::from("release      changes  attempts  usd/change  tokens/change\n");
    for r in &o.releases {
        s.push_str(&format!(
            "{:<12} {:>7}  {:>8}  {:>9}{} {:>13}\n",
            r.release,
            r.changes,
            r.attempts,
            format!("${:.3}", r.usd_per_change),
            if r.usd_partial { "*" } else { " " },
            r.tokens_per_change
        ));
    }
    if o.unmerged_tasks > 0 {
        s.push_str(&format!(
            "unmerged: {} tasks, ${:.3}\n",
            o.unmerged_tasks, o.unmerged_usd
        ));
    }
    if !o.trend.is_empty() {
        s.push_str(&format!("cost per change is {}\n", o.trend));
    }
    if o.releases.iter().any(|r| r.usd_partial) {
        s.push_str("* some attempts ran on a host that reports no price\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use ktesio_store::rusqlite::params;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cost_per_change_by_release() {
        let root = std::env::temp_dir().join(format!("kt-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _rm = Rm(root.clone());
        std::fs::create_dir_all(&root).unwrap();
        let g = |a: &[&str]| {
            let o = std::process::Command::new("git")
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(a)
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(
                o.status.success(),
                "{a:?} {}",
                String::from_utf8_lossy(&o.stderr)
            );
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        g(&["init", "-q"]);
        g(&["commit", "-q", "--allow-empty", "-m", "a"]);
        let a = g(&["rev-parse", "HEAD"]);
        g(&["tag", "v1"]);
        g(&["commit", "-q", "--allow-empty", "-m", "b"]);
        let b = g(&["rev-parse", "HEAD"]);
        let s = Store::memory().unwrap();
        for (task, pass, sha, usd) in [
            ("tsk-aaaaaa", false, "", 0.3),
            ("tsk-aaaaaa", true, a.as_str(), 0.2),
            ("tsk-bbbbbb", true, b.as_str(), 0.2),
            ("tsk-cccccc", false, "", 0.1),
        ] {
            s.conn
                .execute(
                    "INSERT INTO outcomes(at, task, kind, tier, pass, first_try, tokens, estimated, ms,
                     retries, slice, sha, planning, usd, host) VALUES(0, ?1, 'feature', 'fast', ?2, 0, 100, 0, 1, 0, '', ?3, 0, ?4, 'claude')",
                    params![task, pass, sha, usd],
                )
                .unwrap();
        }
        let o = report(&root, &s).unwrap();
        let got: Vec<(&str, usize, usize)> = o
            .releases
            .iter()
            .map(|r| (r.release.as_str(), r.changes, r.attempts))
            .collect();
        assert_eq!(got, [("v1", 1, 2), ("unreleased", 1, 1)]);
        assert!((o.releases[0].usd_per_change - 0.5).abs() < 1e-9);
        assert_eq!(o.trend, "falling");
        assert_eq!((o.unmerged_tasks, o.unmerged_usd), (1, 0.1));
    }
}
