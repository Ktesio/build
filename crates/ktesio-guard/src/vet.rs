//! Vet a task's `check` when the plan is written, so a broken one is caught
//! before the build and not at `verify`. Checks are read, never run: one is
//! meant to fail before its work, may be slow and may write.

use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

/// What vetting found: `refuse` blocks the plan, `warn` never does.
#[derive(Debug, Default)]
pub(crate) struct Vet {
    pub refuse: Option<String>,
    pub warn: Vec<String>,
}

/// Plain words cannot fail to parse, so a check without one skips the spawn.
const META: &str = "'\"`|&;()<>$\\{}*?[]!#~";
const INTERPRETERS: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "fish", "python", "python3", "node", "deno", "bun", "ruby",
    "perl", "php", "tsx", "ts-node", "source", ".",
];
const KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "do", "while", "until", "!", "{", "time",
];
const WRAPPERS: &[&str] = &["env", "exec", "command", "nohup", "sudo", "nice", "builtin"];
const BUILTINS: &[&str] = &[
    "cd", "echo", "printf", "test", "[", "[[", "true", "false", ":", ".", "source", "export",
    "unset", "set", "shift", "read", "eval", "exit", "return", "wait", "trap", "type", "hash",
    "alias", "unalias", "umask", "ulimit", "kill", "pwd", "local", "declare", "typeset",
    "readonly", "let", "getopts", "break", "continue", "times", "fg", "bg", "jobs", "shopt",
    "pushd", "popd",
];
const SPECIAL: &[&str] = &[
    "_",
    "IFS",
    "PWD",
    "OLDPWD",
    "RANDOM",
    "LINENO",
    "SECONDS",
    "PPID",
    "UID",
    "EUID",
    "HOSTNAME",
    "OPTARG",
    "OPTIND",
    "REPLY",
    "PIPESTATUS",
];
/// Scratch space: a script here is nobody else's.
const TEMP: &[&str] = &[
    "/tmp",
    "/private/tmp",
    "/var/tmp",
    "/var/folders",
    "/private/var/folders",
];
const SCRIPTS: &[&str] = &[
    "sh", "bash", "zsh", "py", "js", "mjs", "cjs", "ts", "rb", "pl", "php",
];
const SYSTEM: &[&str] = &[
    "/dev",
    "/proc",
    "/sys",
    "/usr",
    "/bin",
    "/sbin",
    "/lib",
    "/lib64",
    "/opt",
    "/etc",
    "/nix",
    "/run",
    "/snap",
    "/System",
    "/Library",
    "/Applications",
];

/// Vet one check against the repo at `root` and `[verify] env`.
pub(crate) fn vet(root: &Path, env: &BTreeMap<String, String>, check: &str) -> Vet {
    let mut v = Vet::default();
    if let Some(r) = parse_error(check) {
        v.refuse = Some(r);
    } else if let Some(toks) = lex(check) {
        scan(root, env, check, &toks, &mut v);
        if let Some(w) = crate::coverage::partial_run(root, &commands(&toks)) {
            warn(&mut v, w);
        }
    }
    v
}

/// Each command's words, in order, with a subshell's `(` and `)` as
/// commands of their own; a redirect's file is none of them.
fn commands(toks: &[Tok]) -> Vec<Vec<&str>> {
    let (mut out, mut file) = (vec![Vec::new()], false);
    for t in toks {
        match t {
            Tok::Word { text, .. } if !std::mem::take(&mut file) => {
                if let Some(c) = out.last_mut() {
                    c.push(text.as_str());
                }
            }
            Tok::Word { .. } => {}
            Tok::Op(o @ ("(" | ")")) => {
                out.push(vec![*o]);
                out.push(Vec::new());
            }
            Tok::Op(_) => out.push(Vec::new()),
            Tok::Redirect(_) => file = true,
        }
    }
    out.retain(|c| !c.is_empty());
    out
}

fn needs_sh(check: &str) -> bool {
    check.contains(|c| META.contains(c))
}

fn parse_error(check: &str) -> Option<String> {
    if !needs_sh(check) {
        return None;
    }
    let o = Command::new("sh")
        .args(["-n", "-c", check])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    if o.status.success() {
        return None;
    }
    let err = String::from_utf8_lossy(&o.stderr);
    let line: String = err
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("syntax error")
        .chars()
        .take(120)
        .collect();
    Some(format!(
        "does not parse ({line}): fix its quoting, and pass plan its JSON from a file or a quoted heredoc (<<'EOF') so the shell leaves it as written"
    ))
}

#[derive(Debug)]
enum Tok {
    Word {
        text: String,
        raw: String,
        vars: Vec<String>,
    },
    Op(&'static str),
    Redirect(bool),
}

fn name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_name(s: &str) -> bool {
    s.chars().next().is_some_and(name_start)
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// One `$...` at `c[*i]`, copied into the word; `$NAME` and `${NAME}` count.
fn dollar(c: &[char], i: &mut usize, text: &mut String, raw: &mut String, vars: &mut Vec<String>) {
    let start = *i;
    *i += 1;
    match c.get(*i) {
        Some('(') => {
            let (mut depth, mut sq) = (0, false);
            while *i < c.len() {
                match c[*i] {
                    '\'' => sq = !sq,
                    '(' if !sq => depth += 1,
                    ')' if !sq => {
                        depth -= 1;
                        if depth == 0 {
                            *i += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                *i += 1;
            }
        }
        Some('{') => match c[*i..].iter().position(|x| *x == '}') {
            Some(p) => {
                let inner: String = c[*i + 1..*i + p].iter().collect();
                if is_name(&inner) {
                    vars.push(inner);
                }
                *i += p + 1;
            }
            None => *i = c.len(),
        },
        Some(n) if name_start(*n) => {
            let n: String = c[*i..]
                .iter()
                .take_while(|x| x.is_ascii_alphanumeric() || **x == '_')
                .collect();
            *i += n.len();
            vars.push(n);
        }
        _ => {}
    }
    let s: String = c[start..*i].iter().collect();
    text.push_str(&s);
    raw.push_str(&s);
}

fn word(c: &[char], i: &mut usize) -> Tok {
    let (mut text, mut raw, mut vars) = (String::new(), String::new(), Vec::new());
    while *i < c.len() {
        let ch = c[*i];
        match ch {
            ' ' | '\t' | '\r' | '\n' | '|' | '&' | ';' | '(' | ')' | '<' | '>' => break,
            '\'' => {
                raw.push(ch);
                *i += 1;
                while *i < c.len() && c[*i] != '\'' {
                    text.push(c[*i]);
                    raw.push(c[*i]);
                    *i += 1;
                }
                if *i < c.len() {
                    raw.push('\'');
                    *i += 1;
                }
            }
            '"' => {
                raw.push(ch);
                *i += 1;
                while *i < c.len() && c[*i] != '"' {
                    match c[*i] {
                        '\\' if *i + 1 < c.len() => {
                            raw.push(c[*i]);
                            raw.push(c[*i + 1]);
                            text.push(c[*i + 1]);
                            *i += 2;
                        }
                        '$' => dollar(c, i, &mut text, &mut raw, &mut vars),
                        x => {
                            text.push(x);
                            raw.push(x);
                            *i += 1;
                        }
                    }
                }
                if *i < c.len() {
                    raw.push('"');
                    *i += 1;
                }
            }
            '\\' => {
                if let Some(n) = c.get(*i + 1) {
                    if *n != '\n' {
                        raw.push(ch);
                        raw.push(*n);
                        text.push(*n);
                    }
                }
                *i += 2;
            }
            '`' => {
                let start = *i;
                *i += 1;
                while *i < c.len() && c[*i] != '`' {
                    *i += if c[*i] == '\\' { 2 } else { 1 };
                }
                *i = (*i + 1).min(c.len());
                let s: String = c[start..*i].iter().collect();
                text.push_str(&s);
                raw.push_str(&s);
            }
            '$' => dollar(c, i, &mut text, &mut raw, &mut vars),
            _ => {
                text.push(ch);
                raw.push(ch);
                *i += 1;
            }
        }
    }
    Tok::Word { text, raw, vars }
}

/// Tokens of a check; `None` for a here-document, which vet leaves alone.
fn lex(s: &str) -> Option<Vec<Tok>> {
    let c: Vec<char> = s.chars().collect();
    let (mut i, mut out) = (0, Vec::new());
    while i < c.len() {
        let next = c.get(i + 1).copied();
        match c[i] {
            ' ' | '\t' | '\r' => i += 1,
            '\n' => {
                out.push(Tok::Op("\n"));
                i += 1;
            }
            '#' => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '|' => {
                let two = next == Some('|');
                out.push(Tok::Op(if two { "||" } else { "|" }));
                i += if two { 2 } else { 1 };
            }
            '&' => match next {
                Some('&') => {
                    out.push(Tok::Op("&&"));
                    i += 2;
                }
                Some('>') => {
                    out.push(Tok::Redirect(true));
                    i += if c.get(i + 2) == Some(&'>') { 3 } else { 2 };
                }
                _ => {
                    out.push(Tok::Op("&"));
                    i += 1;
                }
            },
            ';' => {
                out.push(Tok::Op(";"));
                i += 1;
            }
            '(' => {
                out.push(Tok::Op("("));
                i += 1;
            }
            ')' => {
                out.push(Tok::Op(")"));
                i += 1;
            }
            ch @ ('<' | '>') => {
                if ch == '<' && next == Some('<') {
                    return None;
                }
                let mut j = i + 1;
                let more = if ch == '>' { ['>', '|', '&'] } else { ['&'; 3] };
                if c.get(j).is_some_and(|x| more.contains(x)) {
                    j += 1;
                }
                // `2>`: the file descriptor is not a word.
                if let Some(Tok::Word { raw, .. }) = out.last() {
                    if i > 0 && !c[i - 1].is_whitespace() && raw.chars().all(|d| d.is_ascii_digit())
                    {
                        out.pop();
                    }
                }
                out.push(Tok::Redirect(ch == '>'));
                i = j;
            }
            _ => out.push(word(&c, &mut i)),
        }
    }
    Some(out)
}

/// `NAME=value` or `--opt=value`: the part after `=`.
fn value_of(text: &str) -> Option<&str> {
    let (k, v) = text.split_once('=')?;
    (is_name(k) || (k.starts_with('-') && k.len() > 1)).then_some(v)
}

fn is_assign(text: &str) -> bool {
    text.split_once('=').is_some_and(|(k, _)| is_name(k))
}

/// Names the check assigns itself: `NAME=`, `for NAME`, `read NAME`.
fn assigned(toks: &[Tok]) -> HashSet<String> {
    let mut set = HashSet::new();
    let (mut after_for, mut reading) = (false, false);
    for t in toks {
        match t {
            Tok::Op(_) => (after_for, reading) = (false, false),
            Tok::Word { text, .. } => {
                if is_assign(text) {
                    set.insert(text.split('=').next().unwrap_or("").to_string());
                }
                if after_for || (reading && !text.starts_with('-')) {
                    set.insert(text.clone());
                }
                after_for = text == "for" || text == "select";
                reading = reading || text == "read";
            }
            Tok::Redirect(_) => {}
        }
    }
    set
}

fn unset(name: &str, env: &BTreeMap<String, String>, own: &HashSet<String>) -> bool {
    !(SPECIAL.contains(&name)
        || name.starts_with("BASH")
        || env.contains_key(name)
        || own.contains(name)
        || std::env::var_os(name).is_some())
}

fn normalise(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// `w` as a path, when it is a file that exists now outside the repo, its
/// git work tree and the system folders. After a `cd` (`moved`) a relative
/// path no longer starts at the root.
fn outside_file(root: &Path, w: &str, moved: bool) -> Option<PathBuf> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let home = |p: &str| {
        w.strip_prefix(p)
            .and_then(|r| Some(Path::new(&var("HOME")?).join(r)))
    };
    let tmp = |p: &str| {
        w.strip_prefix(p)
            .and_then(|r| Some(Path::new(&var("TMPDIR")?).join(r)))
    };
    let full = if w.starts_with('/') {
        PathBuf::from(w)
    } else if let Some(p) = home("~/")
        .or_else(|| home("$HOME/"))
        .or_else(|| home("${HOME}/"))
    {
        p
    } else if let Some(p) = tmp("$TMPDIR/").or_else(|| tmp("${TMPDIR}/")) {
        p
    } else if !moved && Path::new(w).components().any(|c| c == Component::ParentDir) {
        root.join(w)
    } else {
        return None;
    };
    if full.to_string_lossy().contains(['$', '`', '*', '?', '[']) {
        return None;
    }
    let p = normalise(&full);
    if p.starts_with(root) || SYSTEM.iter().any(|s| p.starts_with(s)) || !p.is_file() {
        return None;
    }
    let real = p.canonicalize().ok()?;
    if root.canonicalize().is_ok_and(|r| real.starts_with(r)) {
        return None;
    }
    // A repo nested in a larger checkout: its neighbours are tracked too.
    let top = ktesio_model::git(root, &["rev-parse", "--show-toplevel"]).ok();
    let inside = top.is_some_and(|t| {
        Path::new(t.trim())
            .canonicalize()
            .is_ok_and(|t| real.starts_with(t))
    });
    (!inside).then_some(p)
}

/// Under a dot folder of the home folder, such as `~/.nvm`.
fn dotted(p: &Path) -> bool {
    std::env::var_os("HOME").is_some_and(|h| {
        p.strip_prefix(h).is_ok_and(|r| {
            r.components()
                .next()
                .is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        })
    })
}

/// A script kept in scratch space, or one by its extension.
fn scratch_script(p: &Path) -> bool {
    let tmp = std::env::var_os("TMPDIR").filter(|t| !t.is_empty());
    TEMP.iter().any(|t| p.starts_with(t))
        || tmp.is_some_and(|t| p.starts_with(t))
        || p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| SCRIPTS.contains(&e))
}

fn on_path(cmd: &str) -> bool {
    // Windows resolves `cargo` to `cargo.exe` or a shim: not worth guessing.
    cfg!(windows)
        || std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

fn warn(v: &mut Vet, s: String) {
    if !v.warn.contains(&s) {
        v.warn.push(s);
    }
}

fn scan(root: &Path, env: &BTreeMap<String, String>, check: &str, toks: &[Tok], v: &mut Vet) {
    let own = assigned(toks);
    // A sourced file or an `eval` can set any name.
    let sourced = toks.iter().any(
        |t| matches!(t, Tok::Word { text, .. } if matches!(text.as_str(), "." | "source" | "eval")),
    );
    let mut moved = false;
    let rs = root.to_string_lossy().trim_end_matches('/').to_string();
    let (mut cmd, mut stop, mut skip, mut wrapped) = (true, false, false, false);
    let (mut interp, mut redir): (bool, Option<bool>) = (false, None);
    // The command of the words being read, and the word before this one.
    let (mut cur, mut prev): (&str, Option<&str>) = ("", None);
    for (i, t) in toks.iter().enumerate() {
        let (text, raw, vars) = match t {
            Tok::Op(o) => {
                // `(( i < 3 ))` is arithmetic: its words are not commands.
                stop |= *o == "(" && matches!(toks.get(i + 1), Some(Tok::Op("(")));
                (cmd, skip, wrapped, interp, redir) = (true, false, false, false, None);
                (cur, prev) = ("", None);
                continue;
            }
            Tok::Redirect(w) => {
                (redir, prev) = (Some(*w), None);
                continue;
            }
            Tok::Word { text, raw, vars } => (text.as_str(), raw.as_str(), vars),
        };
        // `-n "$CI"` asks whether it is set: the author knows it may not be.
        let asked = sourced || matches!(prev, Some("-n" | "-z"));
        for n in vars.iter().filter(|n| !asked && unset(n, env, &own)) {
            warn(
                v,
                format!(
                    "uses ${{{n}}}, which is not set where checks run: write the value out or set it in [verify] env"
                ),
            );
        }
        // An empty string is at home in a test, an `echo` or `sed -i ''`.
        let at_home = matches!(cur, "[" | "[[" | "test" | "echo" | "printf" | "read")
            || matches!(prev, Some("-i" | "-d"));
        if text.starts_with('-') && text.ends_with('=') && text.len() > 1 {
            warn(
                v,
                format!("has an empty {text}: was a value lost when the plan was written?"),
            );
        } else if let Some(p) = prev.filter(|_| (raw == "\"\"" || raw == "''") && !at_home) {
            warn(
                v,
                format!(
                    "has an empty {raw} (after {p}): was a value lost when the plan was written?"
                ),
            );
        }
        let to_redirect = redir.take();
        let (mut head, mut script) = (false, false);
        if to_redirect.is_none() && cmd {
            if (wrapped && (text.starts_with('-') || text.chars().all(|c| c.is_ascii_digit())))
                || is_assign(text)
                || KEYWORDS.contains(&text)
            {
                skip |= wrapped && !is_assign(text);
            } else if WRAPPERS.contains(&text) {
                wrapped = true;
            } else if text == "for" || text == "select" {
                (skip, cmd) = (true, false);
            } else if text == "case" || text == "function" {
                (stop, cmd) = (true, false);
            } else {
                cmd = false;
                head = !matches!(text, "fi" | "done" | "esac" | "}");
            }
        } else if to_redirect.is_none() && interp {
            if text == "-c" || text == "-e" || text == "-m" {
                interp = false;
            } else if !text.starts_with('-') && text != "run" && text != "test" {
                (interp, script) = (false, true);
            }
        }
        if matches!(toks.get(i + 1), Some(Tok::Op("(")))
            && (matches!(toks.get(i + 2), Some(Tok::Op(")"))) || text.ends_with('='))
        {
            stop = true;
        }
        let runs = (head || script) && !stop && !skip;
        let mut cands = vec![text];
        cands.extend(value_of(text));
        for c in cands {
            let rel = c.strip_prefix(&rs).and_then(|r| r.strip_prefix('/'));
            if let Some(rel) = rel.filter(|_| !rs.is_empty()) {
                warn(
                    v,
                    format!(
                        "names {c} by its absolute path: write it relative to the repo root ({rel})"
                    ),
                );
            } else if ["~/.", "$HOME/.", "${HOME}/."]
                .iter()
                .any(|h| c.starts_with(h))
            {
                // Where tools keep their own files (`~/.cargo/env`), the
                // same for everyone.
            } else if let Some(p) = outside_file(root, c, moved) {
                // Refused only when sure: it is run, it is a script, and
                // the check does not fill its folder itself (named once).
                let run = runs && c == text;
                let dir = c.rsplit_once('/').map_or(c, |(d, _)| d);
                let once = check.matches(dir).count() == 1;
                if run && once && !dotted(&p) && (script || scratch_script(&p)) {
                    v.refuse.get_or_insert(format!("runs {c}, a file outside the repo that others who run verify won't have: move it into the repo"));
                } else if to_redirect != Some(true) {
                    let verb = if run { "runs" } else { "reads" };
                    warn(
                        v,
                        format!(
                            "{verb} {c} from outside the repo: others who run verify won't have it"
                        ),
                    );
                }
            }
        }
        if head && !stop && !skip {
            cur = text;
            moved |= matches!(text, "cd" | "pushd");
            interp = INTERPRETERS.contains(&text);
            let plain =
                !text.contains(['/', '$', '=', '*', '?', '[', '`', '(']) && !text.starts_with('-');
            if plain
                && !BUILTINS.contains(&text)
                && !KEYWORDS.contains(&text)
                && !WRAPPERS.contains(&text)
                && !on_path(text)
            {
                warn(v, format!("runs {text}, which is not on PATH here"));
            }
        }
        prev = Some(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dirs {
        base: PathBuf,
        root: PathBuf,
        outside: PathBuf,
    }

    impl Drop for Dirs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// A repo root and a sibling folder that holds `tool.sh` and `file`.
    fn dirs(name: &str) -> Dirs {
        let base = std::env::temp_dir().join(format!("ktb-vet-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, outside) = (base.join("repo"), base.join("sibling"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("tool.sh"), "true\n").unwrap();
        std::fs::write(outside.join("file"), "x\n").unwrap();
        Dirs {
            base,
            root,
            outside,
        }
    }

    fn run(root: &Path, check: &str) -> Vet {
        vet(root, &BTreeMap::new(), check)
    }

    fn has(v: &Vet, what: &str) -> bool {
        v.warn.len() == 1 && v.warn[0].contains(what)
    }

    fn clean(root: &Path, check: &str) {
        let v = run(root, check);
        assert!(v.refuse.is_none() && v.warn.is_empty(), "{check}: {v:?}");
    }

    #[test]
    fn vet_plain_words_spawn_nothing() {
        let d = dirs("plain");
        assert!(!needs_sh("cargo test fees"));
        assert!(needs_sh("grep 'a' b"));
        clean(&d.root, "cargo test fees");
        clean(&d.root, "cd src && cargo test");
        clean(&d.root, "./scripts/x.sh");
        clean(&d.root, "scripts/new.sh");
    }

    /// int-czntxr#ac2
    #[cfg(unix)]
    #[test]
    fn vet_outside_the_repo_rules() {
        let d = dirs("outside");
        let o = d.outside.join("tool.sh");
        let o = o.display();
        for check in [
            format!("{o} --x"),
            format!("sh {o}"),
            format!("python3 -u {o}"),
        ] {
            let v = run(&d.root, &check);
            assert!(
                v.refuse
                    .as_deref()
                    .is_some_and(|r| r.starts_with(&format!("runs {o}"))),
                "{check}: {v:?}"
            );
        }
        clean(&d.root, "bash -c 'echo hi'");
        let v = run(&d.root, &format!("diff out.json {o}"));
        assert!(v.refuse.is_none() && has(&v, "reads"), "{v:?}");
        clean(&d.root, &format!("echo x > {o}"));
        clean(&d.root, &format!("sh {}/new.sh", d.outside.display()));
        clean(&d.root, "/usr/bin/env true");
        // Not sure enough to refuse: a tool by its path, a file the check
        // writes itself and, at the end, a neighbour in the same work tree.
        let tool = std::env::current_exe().unwrap();
        let v = run(&d.root, &format!("{} --x", tool.display()));
        assert!(v.refuse.is_none() && has(&v, "runs"), "{v:?}");
        let v = run(&d.root, &format!("printf true > {o} && sh {o}"));
        assert!(v.refuse.is_none() && has(&v, "runs"), "{v:?}");
        let out = d.outside.display();
        let v = run(
            &d.root,
            &format!("tar xf a.tgz -C {out} && sh {out}/tool.sh"),
        );
        assert!(v.refuse.is_none() && has(&v, "runs"), "{v:?}");
        clean(&d.root, ". \"$HOME/.cargo/env\" && cargo --version");
        let v = run(&d.root, &format!("sh {}/scripts/a.sh", d.root.display()));
        assert!(has(&v, "(scripts/a.sh)"), "{v:?}");
        let v = run(&d.root, "cat ../sibling/file");
        assert!(has(&v, "reads ../sibling/file"), "{v:?}");
        clean(&d.root, "cat ../missing");
        clean(&d.root, "cd sub && cat ../sibling/file");
        assert!(ktesio_model::git(&d.base, &["init", "-q"]).is_ok());
        clean(&d.root, "sh ../sibling/tool.sh && cat ../sibling/file");
    }

    /// int-czntxr#ac3
    #[test]
    fn vet_parse_and_lost_value_rules() {
        let d = dirs("parse");
        let v = run(&d.root, "echo \"abc");
        assert!(v.refuse.is_some_and(|r| r.starts_with("does not parse (")));
        let v = run(&d.root, "grep -rn foo src --exclude-dir=");
        assert!(has(&v, "empty --exclude-dir="), "{v:?}");
        let v = run(&d.root, "grep -v \"\" x");
        assert!(has(&v, "(after -v)"), "{v:?}");
        clean(&d.root, "sed -i '' s/a/b/ f");
        let home_env = BTreeMap::from([("HOME".to_string(), "/home/user".to_string())]);
        assert!(
            vet(&d.root, &home_env, "[ \"$HOME\" = \"\" ]")
                .warn
                .is_empty()
        );
        assert!(
            vet(&d.root, &home_env, "[ \"\" = \"$HOME\" ] || test \"\" = x")
                .warn
                .is_empty()
        );
        clean(&d.root, "echo \"\" >> f && read -r -d '' x < f");
    }

    #[test]
    fn vet_unset_variables() {
        let d = dirs("vars");
        let v = run(&d.root, "echo $KTB_VET_UNSET_X");
        assert!(has(&v, "${KTB_VET_UNSET_X}"), "{v:?}");
        clean(&d.root, "echo ${KTB_VET_UNSET_X:-a}");
        clean(&d.root, "awk '{print $1}' f");
        clean(&d.root, "for f in a b; do echo $f; done");
        clean(&d.root, "X=1; echo $X");
        clean(&d.root, "[ -n \"$KTB_VET_UNSET_X\" ] || true");
        clean(&d.root, ". ./env.sh && echo $KTB_VET_UNSET_X");
        let env = BTreeMap::from([("KTB_VET_ENV_Y".to_string(), "1".to_string())]);
        assert!(vet(&d.root, &env, "echo $KTB_VET_ENV_Y").warn.is_empty());
    }

    #[test]
    fn vet_unknown_commands() {
        let d = dirs("cmds");
        if !cfg!(windows) {
            let v = run(&d.root, "nosuchtool-ktb-vet x");
            assert!(
                has(&v, "runs nosuchtool-ktb-vet, which is not on PATH"),
                "{v:?}"
            );
        }
        clean(&d.root, "cargo --version");
        clean(&d.root, "f() { echo a; }; f");
        clean(&d.root, "i=0; while (( i < 3 )); do i=$((i+1)); done");
        clean(&d.root, "x=$(for f in a b; do echo $f; done)");
        clean(&d.root, "cat <<'EOF'\nnosuchtool-ktb-vet\nEOF");
    }
}
