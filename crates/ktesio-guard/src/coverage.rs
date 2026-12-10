//! A check that runs part of a test suite whose config enforces a coverage
//! threshold fails it though every test passes: the files it leaves out
//! count as uncovered (#246). Configs are read, never run.

use std::path::{Component, Path, PathBuf};

struct Runner {
    /// The command's file name.
    name: &'static str,
    /// The flag that turns coverage off for one run.
    off: &'static str,
    /// Config files, looked for in the directory the runner starts in.
    configs: &'static [&'static str],
    /// Text that sets a threshold in one of them.
    threshold: &'static str,
    /// The setting that turns coverage on in the config, when it is not
    /// on by default; `None` when a threshold always applies.
    enabled: Option<&'static str>,
    /// Arguments that turn coverage off or replace the threshold.
    quiet: &'static [&'static str],
    /// Options that pick tests by name or by change.
    filters: &'static [&'static str],
}

const VITE: &[&str] = &[
    "vitest.config.ts",
    "vitest.config.mts",
    "vitest.config.cts",
    "vitest.config.js",
    "vitest.config.mjs",
    "vitest.config.cjs",
    "vite.config.ts",
    "vite.config.mts",
    "vite.config.cts",
    "vite.config.js",
    "vite.config.mjs",
    "vite.config.cjs",
];

const RUNNERS: &[Runner] = &[
    Runner {
        name: "vitest",
        off: "--coverage.enabled=false",
        configs: VITE,
        threshold: "thresholds",
        enabled: Some("enabled"),
        quiet: &[
            "--coverage.enabled=false",
            "--coverage=false",
            "--no-coverage",
            "--coverage.thresholds",
        ],
        filters: &["-t", "--testNamePattern", "--changed", "--project"],
    },
    Runner {
        name: "jest",
        off: "--coverage=false",
        configs: &[
            "jest.config.js",
            "jest.config.ts",
            "jest.config.mjs",
            "jest.config.cjs",
            "jest.config.json",
            "package.json",
        ],
        threshold: "coverageThreshold",
        enabled: Some("collectCoverage"),
        quiet: &[
            "--coverage=false",
            "--collectCoverage=false",
            "--coverageThreshold",
        ],
        filters: &[
            "-t",
            "--testNamePattern",
            "--testPathPattern",
            "-o",
            "--onlyChanged",
            "--changedSince",
            "--findRelatedTests",
        ],
    },
    Runner {
        name: "pytest",
        off: "--no-cov",
        configs: &["pytest.ini", "pyproject.toml", "setup.cfg", "tox.ini"],
        threshold: "--cov-fail-under",
        enabled: None,
        quiet: &["--no-cov", "--cov-fail-under", "no:cov"],
        filters: &["-k", "-m", "--lf", "--last-failed", "--deselect"],
    },
];

/// Options whose value names the directory the runner starts in.
const DIRS: &[&str] = &[
    "--root",
    "--rootDir",
    "--prefix",
    "-C",
    "--dir",
    "--rootdir",
];
/// Options whose value names the config file.
const CONFIG: &[&str] = &["--config", "-c"];

/// A warning when one of `commands` (each a command's words, in order)
/// runs part of a suite whose config sets a coverage threshold.
pub(crate) fn partial_run(root: &Path, commands: &[Vec<&str>]) -> Option<String> {
    let mut cwd = PathBuf::new();
    for words in commands {
        if words.first() == Some(&"cd") {
            match words.get(1) {
                Some(d) if !d.starts_with('/') && !d.starts_with('~') => cwd.push(d),
                _ => return None,
            }
            continue;
        }
        if let Some(w) = command(root, &cwd, words) {
            return Some(w);
        }
    }
    None
}

fn command(root: &Path, cwd: &Path, words: &[&str]) -> Option<String> {
    let base = |w: &str| w.rsplit('/').next().unwrap_or(w).to_string();
    let (at, r) = words.iter().enumerate().find_map(|(i, w)| {
        let b = base(w);
        RUNNERS
            .iter()
            .find(|r| b == r.name || (r.name == "pytest" && b == "py.test"))
            .map(|r| (i, r))
    })?;
    let args = &words[at + 1..];
    let before = &words[..at];
    if args
        .iter()
        .any(|a| r.quiet.iter().any(|q| a.starts_with(q)))
    {
        return None;
    }
    // The directory the runner starts in, and a config named outright.
    let mut dir = cwd.to_path_buf();
    let mut named: Option<PathBuf> = None;
    for pair in words.windows(2) {
        let value = |opts: &[&str]| {
            opts.iter().find_map(|o| {
                if pair[0] == *o {
                    Some(pair[1].to_string())
                } else {
                    pair[0].strip_prefix(&format!("{o}=")).map(str::to_string)
                }
            })
        };
        if let Some(d) = value(DIRS) {
            dir.push(d);
        }
        if let Some(c) = value(CONFIG) {
            named = Some(dir.join(c));
        }
    }
    if !partial(r, args) {
        return None;
    }
    let flag_on = args.iter().chain(before).any(|a| {
        *a == "--coverage" || *a == "--coverage.enabled" || *a == "--coverage.enabled=true"
    });
    let candidates: Vec<PathBuf> = match named {
        Some(c) => vec![c],
        None => r.configs.iter().map(|c| dir.join(c)).collect(),
    };
    for rel in candidates {
        let rel = clean(&rel)?;
        let Ok(text) = std::fs::read_to_string(root.join(&rel)) else {
            continue;
        };
        if !text.contains(r.threshold) {
            continue;
        }
        // vitest's `enabled` is coverage's only under `coverage`.
        let on = r.enabled.is_none_or(|k| {
            let scope = if k == "enabled" {
                &text[text.find("coverage").unwrap_or(0)..]
            } else {
                text.as_str()
            };
            flag_on || set_true(scope, k)
        });
        if on {
            return Some(format!(
                "runs part of {}'s suite, and {} sets a coverage threshold: a partial run falls under it though its tests pass. Add {} to the check",
                r.name,
                rel.display(),
                r.off
            ));
        }
    }
    None
}

/// Whether `args` pick some of the suite: a test file or folder, or a
/// filter by name or by change.
fn partial(r: &Runner, args: &[&str]) -> bool {
    let mut prev: Option<&str> = None;
    for a in args {
        let filter = r
            .filters
            .iter()
            .any(|f| a == f || a.starts_with(&format!("{f}=")));
        // A word after a bare option is likely its value, unless it looks
        // like a path.
        let value = prev.is_some_and(|p| p.starts_with('-') && !p.contains('='));
        let positional = !a.starts_with('-')
            && !matches!(*a, "run" | "watch" | "dev")
            && (!value || a.contains('/') || a.contains('.'));
        if filter || positional {
            return true;
        }
        prev = Some(a);
    }
    false
}

/// `key` set to true: `enabled: true`, `"collectCoverage": true`.
fn set_true(text: &str, key: &str) -> bool {
    text.match_indices(key).any(|(i, _)| {
        let rest = text[i + key.len()..].trim_start_matches(['"', '\'']);
        let rest = rest.trim_start();
        rest.strip_prefix([':', '='])
            .is_some_and(|r| r.trim_start().starts_with("true"))
    })
}

/// `p` without `.` and `..`, refused when it leaves the repo.
fn clean(p: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn repo(name: &str, files: &[(&str, &str)]) -> Dir {
        let d = std::env::temp_dir().join(format!("ktb-cov-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (f, text) in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        Dir(d)
    }

    fn warns(root: &Path, check: &[&[&str]]) -> Option<String> {
        let commands: Vec<Vec<&str>> = check.iter().map(|c| c.to_vec()).collect();
        partial_run(root, &commands)
    }

    const VITEST: &str =
        "export default { test: { coverage: { enabled: true, thresholds: { lines: 95 } } } }";

    /// int-m4xkxm#ac1
    #[test]
    fn a_part_of_a_vitest_suite_with_thresholds_warns() {
        let d = repo("vitest", &[("apps/web/vitest.config.ts", VITEST)]);
        let w = warns(
            &d.0,
            &[
                &["cd", "apps/web"],
                &["npx", "vitest", "run", "src/a.test.ts", "src/b.test.ts"],
            ],
        )
        .unwrap();
        assert!(w.starts_with("runs part of vitest's suite, and apps/web/vitest.config.ts sets a coverage threshold"), "{w}");
        assert!(
            w.ends_with("Add --coverage.enabled=false to the check"),
            "{w}"
        );
        // By test name too, and with the directory given as an option.
        assert!(
            warns(
                &d.0,
                &[&[
                    "pnpm", "--dir", "apps/web", "vitest", "run", "-t", "invites"
                ]]
            )
            .is_some()
        );
    }

    /// int-m4xkxm#ac2
    #[test]
    fn the_whole_suite_or_coverage_off_is_quiet() {
        let d = repo("quiet", &[("vitest.config.ts", VITEST)]);
        for check in [
            &["npx", "vitest", "run"][..],
            &["npx", "vitest", "run", "--reporter", "dot"],
            &[
                "npx",
                "vitest",
                "run",
                "src/a.test.ts",
                "--coverage.enabled=false",
            ],
            &[
                "npx",
                "vitest",
                "run",
                "src/a.test.ts",
                "--coverage.thresholds.lines=0",
            ],
        ] {
            assert_eq!(warns(&d.0, &[check]), None, "{check:?}");
        }
        // No threshold, or coverage off in the config.
        let d = repo(
            "off",
            &[(
                "vitest.config.ts",
                "export default { test: { coverage: { thresholds: { lines: 95 } } } }",
            )],
        );
        assert_eq!(warns(&d.0, &[&["vitest", "run", "src/a.test.ts"]]), None);
        assert!(warns(&d.0, &[&["vitest", "run", "--coverage", "src/a.test.ts"]]).is_some());
        let d = repo("none", &[("vitest.config.ts", "export default {}")]);
        assert_eq!(warns(&d.0, &[&["vitest", "run", "src/a.test.ts"]]), None);
    }

    /// int-m4xkxm#ac1
    #[test]
    fn jest_and_pytest_thresholds_warn() {
        let d = repo(
            "jest",
            &[(
                "package.json",
                r#"{"jest": {"collectCoverage": true, "coverageThreshold": {"global": {"lines": 90}}}}"#,
            )],
        );
        let w = warns(&d.0, &[&["npx", "jest", "src/a.test.js"]]).unwrap();
        assert!(
            w.contains("jest's suite, and package.json")
                && w.ends_with("Add --coverage=false to the check"),
            "{w}"
        );
        assert_eq!(
            warns(
                &d.0,
                &[&["npx", "jest", "src/a.test.js", "--coverage=false"]]
            ),
            None
        );

        let d = repo(
            "pytest",
            &[(
                "pyproject.toml",
                "[tool.pytest.ini_options]\naddopts = \"--cov=app --cov-fail-under=90\"\n",
            )],
        );
        let w = warns(&d.0, &[&["python", "-m", "pytest", "tests/test_a.py"]]).unwrap();
        assert!(
            w.contains("pytest's suite, and pyproject.toml")
                && w.ends_with("Add --no-cov to the check"),
            "{w}"
        );
        assert_eq!(warns(&d.0, &[&["pytest", "-k", "fees", "--no-cov"]]), None);
        assert_eq!(warns(&d.0, &[&["pytest"]]), None);
    }

    #[test]
    fn a_directory_outside_the_repo_is_not_read() {
        let d = repo("outside", &[("vitest.config.ts", VITEST)]);
        assert_eq!(
            warns(&d.0, &[&["cd", "/tmp"], &["vitest", "run", "a.test.ts"]]),
            None
        );
        assert_eq!(
            warns(&d.0, &[&["vitest", "run", "--root", "../..", "a.test.ts"]]),
            None
        );
    }
}
