//! A check that runs part of a test suite whose config enforces a coverage
//! threshold fails it though every test passes: the files it leaves out
//! count as uncovered (#246). Configs are read, never run, and a doubt
//! gives no warning: a false one would nag every plan.

use std::path::{Component, Path, PathBuf};

#[derive(PartialEq)]
enum Name {
    Vitest,
    Jest,
    Pytest,
}

struct Runner {
    name: Name,
    /// The command's file names.
    commands: &'static [&'static str],
    /// The flag that turns coverage off for one run.
    off: &'static str,
    /// Config files in the order the runner picks them.
    configs: &'static [&'static str],
    /// Text that sets a threshold.
    threshold: &'static str,
    /// Options that pick tests by name or by change.
    filters: &'static [&'static str],
}

const RUNNERS: &[Runner] = &[
    Runner {
        name: Name::Vitest,
        commands: &["vitest"],
        off: "--coverage.enabled=false",
        configs: &[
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
        ],
        threshold: "thresholds",
        filters: &["-t", "--testNamePattern", "--changed"],
    },
    Runner {
        name: Name::Jest,
        commands: &["jest"],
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
        name: Name::Pytest,
        commands: &["pytest", "py.test"],
        off: "--no-cov",
        configs: &["pytest.ini", "pyproject.toml", "tox.ini", "setup.cfg"],
        threshold: "--cov-fail-under",
        filters: &["-k", "-m", "--lf", "--last-failed", "--deselect"],
    },
];

/// Words that start a runner: package runners and their subcommands.
const LAUNCHERS: &[&str] = &[
    "npx", "pnpx", "bunx", "pnpm", "yarn", "bun", "npm", "exec", "dlx", "uv", "poetry", "run",
    "python", "python3", "--",
];
/// Options whose value names the directory the runner starts in.
const DIRS: &[&str] = &[
    "--root",
    "--rootDir",
    "--rootdir",
    "--prefix",
    "-C",
    "--dir",
];
/// Options whose value names the config file.
const CONFIG: &[&str] = &["--config", "-c"];
/// Workspace filters: the directory they pick is not known here.
const WORKSPACE: &[&str] = &["--filter", "-F", "--workspace", "-w", "workspace"];
/// Largest config read.
const MAX_CONFIG: u64 = 1 << 20;

/// A warning when one of `commands` (each a command's words, in order, with
/// `(` and `)` as commands of their own for a subshell) runs part of a
/// suite whose config sets a coverage threshold.
pub(crate) fn partial_run(root: &Path, commands: &[Vec<&str>]) -> Option<String> {
    // The directory each subshell level runs in; `None` once unknown.
    let mut cwd: Vec<Option<PathBuf>> = vec![Some(PathBuf::new())];
    for words in commands {
        match words.as_slice() {
            ["("] => {
                let top = cwd.last().cloned().flatten();
                cwd.push(top);
            }
            [")"] => {
                if cwd.len() > 1 {
                    cwd.pop();
                }
            }
            ["cd", rest @ ..] => {
                let next = match rest {
                    [d] if !d.starts_with(['/', '~', '-', '$']) => {
                        cwd.last().cloned().flatten().map(|c| c.join(d))
                    }
                    _ => None,
                };
                if let Some(top) = cwd.last_mut() {
                    *top = next;
                }
            }
            _ => {
                if let Some(Some(dir)) = cwd.last()
                    && let Some(w) = command(root, dir, words)
                {
                    return Some(w);
                }
            }
        }
    }
    None
}

fn command(root: &Path, cwd: &Path, words: &[&str]) -> Option<String> {
    let mut dir = cwd.to_path_buf();
    let mut named: Option<PathBuf> = None;
    // Up to the runner: assignments, launchers and their options.
    let mut i = 0;
    let r = loop {
        let w = *words.get(i)?;
        let base = w.rsplit('/').next().unwrap_or(w);
        if let Some(r) = RUNNERS.iter().find(|r| r.commands.contains(&base)) {
            break r;
        }
        if WORKSPACE.contains(&w) {
            return None;
        }
        if let Some(d) = value(words, &mut i, DIRS) {
            dir.push(d);
        } else if w.contains('=') && !w.starts_with('-')
            || LAUNCHERS.contains(&w)
            || w == "-m"
            || w.starts_with('-')
        {
            i += 1;
        } else {
            return None;
        }
    };
    let args = &words[i + 1..];
    let mut j = 0;
    let (mut part, mut on, mut quiet) = (false, false, false);
    let mut prev_opt = false;
    while j < args.len() {
        let a = args[j];
        if let Some(d) = value(args, &mut j, DIRS) {
            dir.push(d);
            prev_opt = false;
            continue;
        }
        if let Some(c) = value(args, &mut j, CONFIG) {
            named = Some(dir.join(c));
            prev_opt = false;
            continue;
        }
        let next = args.get(j + 1).copied();
        match switch(r, a, next) {
            Some(Switch::On) => on = true,
            Some(Switch::Off) => quiet = true,
            None => {}
        }
        let filter = r
            .filters
            .iter()
            .any(|f| a == *f || a.starts_with(&format!("{f}=")));
        let file = !a.starts_with('-') && (!prev_opt || test_file(a)) && looks_like_file(a);
        part |= filter || file;
        prev_opt = a.starts_with('-') && !a.contains('=');
        j += 1;
    }
    if quiet || !part {
        return None;
    }
    let rel = match named {
        Some(c) => clean(&c)?,
        None => r
            .configs
            .iter()
            .filter_map(|c| clean(&dir.join(c)))
            .find(|c| read(root, c).is_some_and(|t| configures(r, c, &t)))?,
    };
    let text = read(root, &rel)?;
    let (scope, enabled) = match r.name {
        Name::Vitest => {
            let block = block(&text, "coverage")?;
            (block, on || set_true(block, "enabled"))
        }
        Name::Jest => (text.as_str(), on || set_true(&text, "collectCoverage")),
        Name::Pytest => (text.as_str(), true),
    };
    if !scope.contains(r.threshold) || !enabled {
        return None;
    }
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    Some(format!(
        "runs part of {}'s suite, and {} sets a coverage threshold: a partial run falls under it though its tests pass. Add {} to the check",
        r.commands[0], rel_str, r.off
    ))
}

/// The value of one of `opts` at `args[*i]`, as `--opt v` or `--opt=v`;
/// moves `i` past it.
fn value<'a>(args: &[&'a str], i: &mut usize, opts: &[&str]) -> Option<&'a str> {
    let a = args[*i];
    for o in opts {
        if a == *o {
            let v = *args.get(*i + 1)?;
            *i += 2;
            return Some(v);
        }
        if let Some(v) = a.strip_prefix(o).and_then(|r| r.strip_prefix('=')) {
            *i += 1;
            return Some(v);
        }
    }
    None
}

enum Switch {
    On,
    Off,
}

/// What `a` (with the word after it) does to coverage: on, off or replaces
/// the threshold with zero.
fn switch(r: &Runner, a: &str, next: Option<&str>) -> Option<Switch> {
    let zero = |v: &str| v.trim().parse::<f64>().is_ok_and(|n| n == 0.0);
    match r.name {
        Name::Vitest => match a {
            "--coverage" | "--coverage.enabled" if next == Some("false") => Some(Switch::Off),
            "--coverage" | "--coverage.enabled" | "--coverage.enabled=true" => Some(Switch::On),
            "--coverage=false" | "--coverage.enabled=false" | "--no-coverage" => Some(Switch::Off),
            _ => a
                .strip_prefix("--coverage.thresholds.")
                .and_then(|r| r.split_once('='))
                .filter(|(_, v)| zero(v))
                .map(|_| Switch::Off),
        },
        Name::Jest => match a {
            "--coverage" if next == Some("false") => Some(Switch::Off),
            "--coverage" | "--coverage=true" | "--collectCoverage" => Some(Switch::On),
            "--coverage=false" | "--collectCoverage=false" => Some(Switch::Off),
            _ => None,
        },
        Name::Pytest => match a {
            "--no-cov" | "no:cov" | "-pno:cov" => Some(Switch::Off),
            "--cov-fail-under" if next.is_some_and(zero) => Some(Switch::Off),
            _ => a
                .strip_prefix("--cov-fail-under=")
                .filter(|v| zero(v))
                .map(|_| Switch::Off),
        },
    }
}

/// A file, not a folder or a word: it has an extension or a pytest node id.
fn looks_like_file(a: &str) -> bool {
    let base = a.split("::").next().unwrap_or(a);
    let base = base.rsplit('/').next().unwrap_or(base);
    base.contains('.') && !base.starts_with('.') && !base.ends_with('.')
}

/// A test file by its name, so it is no option's value.
fn test_file(a: &str) -> bool {
    let base = a.split("::").next().unwrap_or(a);
    let base = base.rsplit('/').next().unwrap_or(base);
    base.contains(".test.")
        || base.contains(".spec.")
        || base.starts_with("test_")
        || base.ends_with("_test.py")
}

/// Whether `text` configures `r`: pytest reads only its own section of a
/// shared file, and jest only its key in package.json.
fn configures(r: &Runner, path: &Path, text: &str) -> bool {
    let file = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
    match (&r.name, file) {
        (Name::Pytest, "pyproject.toml") => text.contains("[tool.pytest"),
        (Name::Pytest, "tox.ini") => text.contains("[pytest]"),
        (Name::Pytest, "setup.cfg") => text.contains("[tool:pytest]"),
        (Name::Jest, "package.json") => text.contains("\"jest\""),
        _ => true,
    }
}

/// A regular file in the repo, not too big to read.
fn read(root: &Path, rel: &Path) -> Option<String> {
    let p = root.join(rel);
    let m = std::fs::metadata(&p).ok()?;
    if !m.is_file() || m.len() > MAX_CONFIG {
        return None;
    }
    std::fs::read_to_string(p).ok()
}

/// The `{ … }` block that follows `key:` in `text`, braces matched.
fn block<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    for (i, _) in text.match_indices(key) {
        let rest = text[i + key.len()..]
            .trim_start_matches(['"', '\''])
            .trim_start();
        let Some(rest) = rest.strip_prefix(':').map(str::trim_start) else {
            continue;
        };
        if !rest.starts_with('{') {
            continue;
        }
        let start = text.len() - rest.len();
        let mut depth = 0;
        for (k, c) in rest.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&text[start..start + k + 1]);
                    }
                }
                _ => {}
            }
        }
        return Some(&text[start..]);
    }
    None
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
        std::fs::create_dir_all(&d).unwrap();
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

    fn quiet(root: &Path, checks: &[&[&str]]) {
        for c in checks {
            assert_eq!(warns(root, &[c]), None, "{c:?}");
        }
    }

    const VITEST: &str = "import { defineConfig } from 'vitest/config'\nimport '@vitest/coverage-v8'\nexport default defineConfig({ test: { coverage: { enabled: true, thresholds: { lines: 95 } } } })";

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
        assert!(
            w.starts_with("runs part of vitest's suite, and apps/web/vitest.config.ts sets a coverage threshold"),
            "{w}"
        );
        assert!(
            w.ends_with("Add --coverage.enabled=false to the check"),
            "{w}"
        );
        for c in [
            &[
                "pnpm", "--dir", "apps/web", "vitest", "run", "-t", "invites",
            ][..],
            &[
                "CI=1",
                "npx",
                "vitest",
                "run",
                "--root=apps/web",
                "src/a.test.ts",
            ],
            &[
                "vitest",
                "run",
                "--silent",
                "src/a.test.ts",
                "--root=apps/web",
            ],
            &[
                "pnpm",
                "exec",
                "vitest",
                "run",
                "--coverage.enabled",
                "true",
                "-t",
                "x",
                "--root",
                "apps/web",
            ],
        ] {
            assert!(warns(&d.0, &[c]).is_some(), "{c:?}");
        }
    }

    /// int-m4xkxm#ac2
    #[test]
    fn the_whole_suite_or_coverage_off_is_quiet() {
        let d = repo("quiet", &[("vitest.config.ts", VITEST)]);
        quiet(
            &d.0,
            &[
                &["npx", "vitest", "run"],
                &["npx", "vitest", "run", "src/features"],
                &["npx", "vitest", "run", "--reporter", "dot"],
                &["npx", "vitest", "run", "--config", "vitest.unit.config.ts"],
                &["npx", "vitest", "run", "--outputFile", "r.xml"],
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
                    "--coverage.enabled",
                    "false",
                ],
                &[
                    "npx",
                    "vitest",
                    "run",
                    "src/a.test.ts",
                    "--coverage.thresholds.lines=0",
                ],
                &["npm", "i", "-D", "vitest"],
                &["grep", "vitest", "package.json"],
                &["pnpm", "--filter", "web", "vitest", "run", "src/a.test.ts"],
            ],
        );
        // A raised threshold is no way out.
        assert!(
            warns(
                &d.0,
                &[&[
                    "vitest",
                    "run",
                    "a.test.ts",
                    "--coverage.thresholds.lines=99"
                ]]
            )
            .is_some()
        );
    }

    /// int-m4xkxm#ac2
    #[test]
    fn vitest_coverage_must_be_on_in_its_own_block() {
        // `enabled: true` belongs to the browser block, not to coverage.
        let d = repo(
            "scope",
            &[(
                "vitest.config.ts",
                "import '@vitest/coverage-v8'\nexport default { test: { coverage: { thresholds: { lines: 95 } }, browser: { enabled: true } } }",
            )],
        );
        assert_eq!(warns(&d.0, &[&["vitest", "run", "a.test.ts"]]), None);
        assert!(warns(&d.0, &[&["vitest", "run", "--coverage", "a.test.ts"]]).is_some());
        // vitest.config wins over vite.config, which is not read.
        let d = repo(
            "first",
            &[
                ("vitest.config.ts", "export default {}"),
                ("vite.config.ts", VITEST),
            ],
        );
        assert_eq!(warns(&d.0, &[&["vitest", "run", "a.test.ts"]]), None);
    }

    /// int-m4xkxm#ac1, int-m4xkxm#ac2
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
        quiet(
            &d.0,
            &[
                &["npx", "jest", "src/a.test.js", "--coverage=false"],
                &["npx", "jest", "--ci"],
                &["npx", "jest", "-c", "jest.config.js"],
            ],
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
        assert!(warns(&d.0, &[&["pytest", "-q", "tests/test_a.py::test_fee"]]).is_some());
        assert!(
            warns(
                &d.0,
                &[&["uv", "run", "pytest", "-k", "fees", "--no-cov-on-fail"]]
            )
            .is_some()
        );
        quiet(
            &d.0,
            &[
                &["pytest", "-k", "fees", "--no-cov"],
                &["pytest", "tests/test_a.py", "--cov-fail-under=0"],
                &["pytest"],
                &["pytest", "tests/"],
                &["pytest", "-q"],
                &["pytest", "--cov", "src/pkg"],
            ],
        );
        // A pyproject without a pytest section is not pytest's config.
        let d = repo(
            "nopytest",
            &[("pyproject.toml", "addopts = \"--cov-fail-under=90\"\n")],
        );
        assert_eq!(warns(&d.0, &[&["pytest", "tests/test_a.py"]]), None);
    }

    /// int-m4xkxm#ac2
    #[test]
    fn an_unknown_directory_is_not_guessed() {
        let d = repo("outside", &[("vitest.config.ts", VITEST), ("a/b.txt", "")]);
        for check in [
            &[&["cd", "/tmp"][..], &["vitest", "run", "a.test.ts"]][..],
            &[&["cd", "-P", "a"], &["vitest", "run", "a.test.ts"]],
            &[
                &["cd", "$(git rev-parse --show-toplevel)"],
                &["vitest", "run", "a.test.ts"],
            ],
            &[&["vitest", "run", "--root", "../..", "a.test.ts"]],
        ] {
            assert_eq!(warns(&d.0, check), None, "{check:?}");
        }
        // A subshell's cd ends with it.
        assert!(
            warns(
                &d.0,
                &[
                    &["("],
                    &["cd", "a"],
                    &["true"],
                    &[")"],
                    &["vitest", "run", "a.test.ts"]
                ]
            )
            .is_some()
        );
    }
}
