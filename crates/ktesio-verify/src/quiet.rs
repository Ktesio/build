//! UI files whose change is only comments or whitespace: they need no
//! `ux` or `copy` review. Anything unclear counts as code, so the flag
//! fires as before.

use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};

use ktesio_model::Repo;

use crate::copy_rule;

#[derive(Default)]
pub(crate) struct Changes {
    pub quiet: BTreeSet<String>,
    pub jsx_text: BTreeSet<String>,
}

/// Inspect the same pair of blobs for both the quiet filter and JSX evidence.
/// New, deleted, unreadable and non-UTF-8 files are never quiet.
pub(crate) fn inspect(repo: &Repo, files: &[String]) -> Changes {
    let mut out = Changes::default();
    let ui: Vec<&String> = files
        .iter()
        .filter(|f| copy_rule(f).is_some() && !f.contains('\n'))
        .collect();
    if ui.is_empty() {
        return out;
    }
    let Some(olds) = head_blobs(repo, &ui) else {
        return out;
    };
    for (f, old) in ui.into_iter().zip(olds) {
        let Some(old) = old.and_then(|b| String::from_utf8(b).ok()) else {
            continue;
        };
        let path = repo.root.join(f);
        if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Ok(new) = std::fs::read(path) else {
            continue;
        };
        let Ok(new) = String::from_utf8(new) else {
            continue;
        };
        if strip(&old, f).is_some_and(|o| Some(o) == strip(&new, f)) {
            out.quiet.insert(f.clone());
        } else if ktesio_index::extract::jsx_text_changed(f, &old, &new) {
            out.jsx_text.insert(f.clone());
        }
    }
    out
}

/// `HEAD:./<path>` blobs through one `git cat-file --batch`; `None` for a
/// path git has no blob for. `None` overall when git fails or its output
/// does not parse.
fn head_blobs(repo: &Repo, paths: &[&String]) -> Option<Vec<Option<Vec<u8>>>> {
    let mut req = String::new();
    for p in paths {
        req.push_str("HEAD:./");
        req.push_str(p);
        req.push('\n');
    }
    let mut ch = Command::new("git")
        .arg("-C")
        .arg(&repo.root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Written from its own thread: git answers while it reads, and a long
    // list would otherwise fill both pipes.
    let mut stdin = ch.stdin.take()?;
    let (wrote, out) = std::thread::scope(|s| {
        let w = s.spawn(move || stdin.write_all(req.as_bytes()).is_ok());
        let out = ch.wait_with_output();
        (w.join().unwrap_or(false), out)
    });
    let out = out.ok()?;
    if !wrote || !out.status.success() {
        return None;
    }
    let mut rest = out.stdout.as_slice();
    let mut blobs = Vec::with_capacity(paths.len());
    for _ in paths {
        let nl = rest.iter().position(|&b| b == b'\n')?;
        let head = std::str::from_utf8(&rest[..nl]).ok()?;
        rest = &rest[nl + 1..];
        if head.ends_with(" missing") {
            blobs.push(None);
            continue;
        }
        let mut it = head.split(' ');
        let (_sha, kind, size) = (it.next()?, it.next()?, it.next()?);
        let size: usize = size.parse().ok()?;
        if rest.len() < size + 1 || rest[size] != b'\n' {
            return None;
        }
        blobs.push((kind == "blob").then(|| rest[..size].to_vec()));
        rest = &rest[size + 1..];
    }
    Some(blobs)
}

/// The text without its comments, trailing whitespace and blank lines, or
/// `None` for a syntax this does not know. It errs towards code: a comment
/// it misses only raises the lenses as before, while text taken for a
/// comment would hide a change. So a marker counts at the start of a line,
/// or after code punctuation on a line with no markup text and no open
/// quote; template literals are kept as they are, and a `"` left open at
/// the end of a line gives up on the file. Known limit: markup text that
/// itself holds a marker at the start of a line or after punctuation.
fn strip(text: &str, path: &str) -> Option<String> {
    let ext = |list: &[&str]| list.iter().any(|e| path.ends_with(e));
    let html = ext(&[".html", ".vue", ".svelte"]);
    let block = ext(&[
        ".tsx", ".jsx", ".vue", ".svelte", ".css", ".scss", ".swift", ".kt", ".dart", ".strings",
    ]);
    let line = block && !path.ends_with(".css");
    let kept = |s: &str| -> String {
        let l: Vec<&str> = s
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
            .collect();
        l.join("\n")
    };
    if path.ends_with(".po") {
        // Translator notes and references; `#,` flags and `#~` entries stay.
        let note = |l: &str| l == "#" || ["# ", "#.", "#:"].iter().any(|p| l.starts_with(p));
        let l: Vec<&str> = text.lines().filter(|l| !note(l.trim())).collect();
        return Some(kept(&l.join("\n")));
    }
    // Triple-quoted strings span lines: not worth following.
    if !(html || block) || text.contains("\"\"\"") || text.contains("'''") {
        return None;
    }
    let t: Vec<char> = text.chars().collect();
    let at = |i: usize, pat: &str| {
        pat.chars()
            .enumerate()
            .all(|(k, c)| t.get(i + k) == Some(&c))
    };
    let find = |from: usize, pat: &str| (from..t.len()).find(|&j| at(j, pat));
    let mut s = String::with_capacity(text.len());
    // Where the current line starts in `s`, the quote open on it, and
    // whether a template literal is open (it may span lines).
    let (mut line_at, mut quote, mut tick) = (0, None::<char>, false);
    let mut prev = '\n';
    let mut i = 0;
    while i < t.len() {
        let c = t[i];
        if tick || quote.is_some() {
            // Inside a string nothing is a comment; a template keeps even
            // its blank lines and line ends.
            if c == '\\' && i + 1 < t.len() {
                s.push(c);
                s.push(t[i + 1]);
                i += 2;
                continue;
            }
            if tick && c == '`' {
                tick = false;
            } else if quote == Some('"') && c == '\n' {
                // A value or an attribute that spans lines.
                return None;
            } else if quote == Some(c) || c == '\n' {
                quote = None;
            }
            if tick && c == '\n' {
                s.push('\u{1}');
            }
            s.push(c);
            if c == '\n' {
                line_at = s.len();
            }
            (prev, i) = (c, i + 1);
            continue;
        }
        let pre = s[line_at..].trim_end();
        // A tag earlier on the line (`<p>`, `</p>`, `<>`): what follows may
        // be text. `a < b` is not one; `Array<T>` is taken for one.
        let markup = pre.char_indices().any(|(k, ch)| {
            ch == '<'
                && pre[k + 1..]
                    .starts_with(|n: char| n.is_ascii_alphabetic() || n == '/' || n == '>')
        });
        let start = pre.is_empty();
        let after_code =
            prev.is_whitespace() && pre.ends_with([';', ',', '{', '}', ')', ']']) && !markup;
        if html && (start || prev.is_whitespace() || prev == '>') && at(i, "<!--") {
            if let Some(j) = find(i + 4, "-->") {
                (prev, i) = (' ', j + 3);
                continue;
            }
        }
        if line && (start || after_code) && at(i, "//") {
            while i < t.len() && t[i] != '\n' {
                i += 1;
            }
            prev = ' ';
            continue;
        }
        if block && (start || after_code || prev == '{') && at(i, "/*") {
            // `{/* note */}` leaves its `{}`: in a call they are an argument.
            if let Some(j) = find(i + 2, "*/") {
                (prev, i) = (' ', j + 2);
                continue;
            }
        }
        match c {
            '`' => tick = true,
            '"' | '\'' => quote = Some(c),
            _ => {}
        }
        s.push(c);
        if c == '\n' {
            line_at = s.len();
        }
        (prev, i) = (c, i + 1);
    }
    Some(kept(&s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lenses;
    use ktesio_model::git;

    /// Removes a test folder when the test ends, failing or not.
    struct Rm(std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn same(a: &str, b: &str, path: &str) -> bool {
        strip(a, path).is_some_and(|x| Some(x) == strip(b, path))
    }

    #[test]
    fn quiet_strip_drops_comments() {
        let p = "a.tsx";
        assert!(same("a\n// note\nb", "a\nb", p));
        assert!(same("a; // why\nb", "a;\nb", p));
        assert!(same("f(x) // why\nb", "f(x)\nb", p));
        assert!(same("a\n/* one\n two */\nb", "a\nb", p));
        assert!(same("  /** doc\n   * more\n   */\n  f();", "  f();", p));
        assert!(same("<p>{/* old */}</p>", "<p>{/* new\n */}</p>", p));
        assert!(same("a = {/* c */ b: 1}", "a = { b: 1}", p));
        assert!(same("<!-- x\ny -->\n<b>", "<b>", "a.html"));
        assert!(same(
            "<p>a</p> <!-- old -->",
            "<p>a</p> <!-- new -->",
            "a.vue"
        ));
        assert!(same(
            "a { b: c; } /* old */",
            "a { b: c; }\n/* new */",
            "a.css"
        ));
        assert!(same(
            "# c\nmsgid \"a\"\n#: src/a.c:3\n",
            "msgid \"a\"",
            "a.po"
        ));
        assert!(same("a;  \n\nb;\n", "a;\nb;", p));
        assert!(same("a\n// note", "a\n// other note", p));
        assert!(same(
            "x = a > 1 ? b : c; // old",
            "x = a > 1 ? b : c; // new",
            p
        ));
        assert!(same(
            "\"k\" = \"v\"; // old",
            "\"k\" = \"v\"; // new",
            "a.strings"
        ));
    }

    /// The error it must not make: a real change behind something that
    /// only looks like a comment.
    #[test]
    fn quiet_strip_keeps_code() {
        let p = "a.tsx";
        assert!(!same("x = 'https://a'", "x = 'https:'", p));
        assert!(!same("x = \"//cdn\"", "x = \"\"", p));
        assert!(!same("g(\"src/**/*.ts\")", "g(\"src\")", p));
        assert!(!same("<p>Hello</p>", "<p>Bye</p>", p));
        assert!(!same("a /* open\nb", "a", p));
        assert!(!same("t('a // b')", "t('a // c')", p));
        assert!(!same("t(\"say \\\" // old\")", "t(\"say \\\" // new\")", p));
        assert!(!same(
            "<p>say \"x /* y */ z\"</p>",
            "<p>say \"x  z\"</p>",
            p
        ));
        // Text in markup, also after a tag on the same line.
        assert!(!same("<p>Save // Cancel</p>", "<p>Save // Delete</p>", p));
        assert!(!same("<p>a /* b */ c</p>", "<p>a /* d */ c</p>", p));
        assert!(!same("<div> // x </div>", "<div> // x <b>New</b></div>", p));
        assert!(!same("<p>a // b</p>", "<p>a // c</p>", "a.vue"));
        // Strings that span lines.
        assert!(!same(
            "x = `\n Hello // old\n`",
            "x = `\n Hello // new\n`",
            p
        ));
        assert!(!same("x = `a\n\nb`", "x = `a\nb`", p));
        assert!(!same("x = `\n// a\n`;", "x = `\n// b\n`;", p));
        assert!(strip("let s = \"\"\"\n Hi // old\n\"\"\"", "a.swift").is_none());
        // Indentation, `//` in CSS and files with no comment syntax.
        assert!(!same("a:\n  b();", "a:\nb();", p));
        assert!(!same(
            "a { b: url( //x.com/a ) }",
            "a { b: url( //y.com/b ) }",
            "a.css"
        ));
        assert!(!same("#, fuzzy\nmsgid \"a\"", "msgid \"a\"", "a.po"));
        assert!(!same("#~ msgid \"a\"", "", "a.po"));
        assert!(!same("f({/* c */})", "f()", p));
        assert!(!same(
            "a { b: url( //x.com/a ) }",
            "a { b: url( //y.com/b ) }",
            "a.scss"
        ));
        assert!(strip("\"k\" = \"a\n// old\nb\";", "a.strings").is_none());
        assert!(strip("<input placeholder=\"Enter\n// old\" />", p).is_none());
        assert!(strip("{\"a\": 1}", "locales/en.json").is_none());
        assert!(strip("a:\n  b: 1", "locales/en.yml").is_none());
    }

    /// int-czntxr#ac1
    #[test]
    fn quiet_comment_only_edit_skips_ux_and_copy() {
        let d = std::env::temp_dir().join(format!("kt-quiet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _rm = Rm(d.clone());
        std::fs::create_dir_all(d.join("src")).unwrap();
        let repo = Repo::new(d.clone());
        let g = |args: &[&str]| {
            let mut a = vec!["-c", "user.name=t", "-c", "user.email=t@t.t"];
            a.extend(args);
            assert!(git(&d, &a).is_ok(), "{args:?}");
        };
        let app = "src/App.tsx".to_string();
        let tags = BTreeSet::new();
        let ux = |files: &[String]| {
            let q = inspect(&repo, files).quiet;
            let l = lenses(files, &tags, &q).lenses;
            (q, l.contains(&"ux") && l.contains(&"copy"))
        };
        g(&["init", "-q"]);
        let code = "const hi = t(\"hi\");\nexport const A = () => <p>{hi}</p>;\n";
        std::fs::write(d.join(&app), code).unwrap();
        std::fs::write(d.join("src/b.rs"), "fn b() {}\n").unwrap();
        std::fs::write(d.join("src/Gone.tsx"), "<p>x</p>\n").unwrap();
        std::fs::write(d.join("src/My App.tsx"), "<p>y</p>\n").unwrap();
        g(&["add", "-A"]);
        g(&["commit", "-qm", "init"]);
        // Untouched compares equal; verify only passes changed files.
        assert!(
            inspect(&repo, std::slice::from_ref(&app))
                .quiet
                .contains(&app)
        );
        // Comments and whitespace only: quiet.
        std::fs::write(
            d.join(&app),
            code.replace(";\ne", "; // why\n\n/** The greeting. */\ne"),
        )
        .unwrap();
        let (q, flag) = ux(std::slice::from_ref(&app));
        assert!(q.contains(&app) && !flag);
        // A text change: not quiet, both lenses back.
        std::fs::write(d.join(&app), "// c\nexport const A = () => <p>Bye</p>;\n").unwrap();
        let (q, flag) = ux(std::slice::from_ref(&app));
        assert!(q.is_empty() && flag);
        // New, deleted and non-UI files.
        std::fs::write(d.join("src/New.tsx"), "// only a comment\n").unwrap();
        std::fs::remove_file(d.join("src/Gone.tsx")).unwrap();
        std::fs::write(d.join("src/b.rs"), "// c\nfn b() {}\n").unwrap();
        let files: Vec<String> = ["src/New.tsx", "src/Gone.tsx", "src/b.rs"]
            .map(String::from)
            .into();
        let (q, flag) = ux(&files);
        assert!(q.is_empty() && flag);
        // One batch: a missing blob, then a name with a space.
        std::fs::write(d.join("src/My App.tsx"), "// c\n<p>y</p>\n").unwrap();
        let (q, flag) = ux(&["src/New.tsx".into(), "src/My App.tsx".into()]);
        assert!(q.len() == 1 && q.contains("src/My App.tsx") && flag);
        let (q, flag) = ux(&["src/b.rs".to_string()]);
        assert!(q.is_empty() && !flag);
    }
}
