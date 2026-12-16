//! Whether this checkout is behind its upstream, so `init` and `import`
//! can say so before they work from old documents. Reads only what the
//! last fetch left: no network.

use std::path::Path;

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Behind {
    /// Commits on the upstream that HEAD does not have.
    pub commits: usize,
    /// Commits HEAD has that the upstream does not: a branch with work of
    /// its own, whose documents may be newer.
    #[serde(skip_serializing_if = "is_zero")]
    pub ahead: usize,
    /// The upstream branch, such as `origin/main`.
    pub upstream: String,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Behind {
    /// `HEAD is 3 commits behind origin/main (as of the last fetch)`.
    pub fn say(&self) -> String {
        let n = |k: usize| format!("{k} commit{}", if k == 1 { "" } else { "s" });
        let ahead = if self.ahead > 0 {
            format!(" and {} ahead of it", n(self.ahead))
        } else {
            String::new()
        };
        format!(
            "HEAD is {} behind {}{ahead} (as of the last fetch)",
            n(self.commits),
            self.upstream
        )
    }
}

/// How far HEAD is behind its upstream branch; `None` with no upstream,
/// outside git, or when it is not behind. Best effort: it only warns.
pub fn behind(root: &Path) -> Option<Behind> {
    let up = ktesio_model::git(
        root,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
    )
    .ok()?;
    // `<behind>\t<ahead>`
    let counts = ktesio_model::git(
        root,
        &["rev-list", "--left-right", "--count", "@{upstream}...HEAD"],
    )
    .ok()?;
    let mut it = counts.split_whitespace().map(|x| x.parse::<usize>().ok());
    let (n, ahead) = (it.next()??, it.next()??);
    (n > 0).then(|| Behind {
        commits: n,
        ahead,
        upstream: up.trim().to_string(),
    })
}
