//! UI files whose change is only comments or whitespace: they need no
//! `ux` or `copy` review. Anything unclear counts as code, so the flag
//! fires as before.

use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};

use ktesio_model::Repo;

use crate::is_ui;

/// The UI files among `files` whose change against `HEAD` is comment-only.
/// New, deleted, unreadable and non-UTF-8 files are never quiet.
pub(crate) fn comment_only(repo: &Repo, files: &[String]) -> BTreeSet<String> {
    let ui: Vec<&String> = files
        .iter()
        .filter(|f| is_ui(f) && !f.contains('\n'))
        .collect();
    if ui.is_empty() {
        return BTreeSet::new();
    }
    let Some(olds) = head_blobs(repo, &ui) else {
        return BTreeSet::new();
    };
    let mut out = BTreeSet::new();
    for (f, old) in ui.into_iter().zip(olds) {
        let Some(old) = old.and_then(|b| String::from_utf8(b).ok()) else {
            continue;
        };
        let Ok(new) = std::fs::read(repo.root.join(f)) else {
            continue;
        };
        let Ok(new) = String::from_utf8(new) else {
            continue;
        };
        if strip(&old, f) == strip(&new, f) {
            out.insert(f.clone());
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

/// The text without comments, each line trimmed, empty lines dropped.
fn strip(text: &str, path: &str) -> String {
    let c_like = [
        ".tsx", ".jsx", ".vue", ".svelte", ".css", ".scss", ".swift", ".kt", ".dart", ".strings",
    ]
    .iter()
    .any(|e| path.ends_with(e));
    let html = [".html", ".vue", ".svelte"]
        .iter()
        .any(|e| path.ends_with(e));
    let po = path.ends_with(".po");
    let t: Vec<char> = text.chars().collect();
    let mut s = String::with_capacity(text.len());
    let mut i = 0;
    // Comments open only after whitespace (or `{` for `/*`) and outside a
    // quote opened on the same line: URLs, globs and strings like "//cdn"
    // or "a // b" stay code.
    let mut prev = '\n';
    let mut quotes = [0u32; 3];
    let at = |i: usize, pat: &str| {
        pat.chars()
            .enumerate()
            .all(|(k, c)| t.get(i + k) == Some(&c))
    };
    let find = |from: usize, pat: &str| (from..t.len()).find(|&j| at(j, pat));
    while i < t.len() {
        let c = t[i];
        let open = quotes.iter().any(|n| n % 2 == 1);
        if html && prev.is_whitespace() && at(i, "<!--") {
            if let Some(j) = find(i + 4, "-->") {
                i = j + 3;
                prev = ' ';
                continue;
            }
        }
        if c_like && !open && prev.is_whitespace() && at(i, "//") {
            while i < t.len() && t[i] != '\n' {
                i += 1;
            }
            prev = ' ';
            continue;
        }
        if c_like && !open && (prev.is_whitespace() || prev == '{') && at(i, "/*") {
            if let Some(j) = find(i + 2, "*/") {
                i = j + 2;
                // `{/* note */}` goes whole; any other `{` is code.
                if prev == '{' && t.get(i) == Some(&'}') {
                    s.pop();
                    i += 1;
                }
                prev = ' ';
                continue;
            }
        }
        match c {
            '\n' => quotes = [0; 3],
            '"' => quotes[0] += 1,
            '\'' => quotes[1] += 1,
            '`' => quotes[2] += 1,
            _ => {}
        }
        s.push(c);
        prev = c;
        i += 1;
    }
    // In a .po file `#,` lines are flags (fuzzy), not notes.
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !(po && l.starts_with('#') && !l.starts_with("#,")))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lenses;
    use ktesio_model::git;

    fn same(a: &str, b: &str, path: &str) -> bool {
        strip(a, path) == strip(b, path)
    }

    #[test]
    fn quiet_strip_drops_comments() {
        let p = "a.tsx";
        assert!(same("a\n// note\nb", "a\nb", p));
        assert!(same("a // why\nb", "a\nb", p));
        assert!(same("a\n/* one\n two */\nb", "a\nb", p));
        assert!(same("<p>{/* note */}</p>", "<p></p>", p));
        assert!(same("<!-- x\ny -->\n<b>", "<b>", "a.html"));
        assert!(same("# c\nmsgid \"a\"\n  # d\n", "msgid \"a\"", "a.po"));
        assert!(same("a  \n\n  b\n", "a\nb", p));
        assert!(same("a\n// note", "a\n// other note", p));
    }

    #[test]
    fn quiet_strip_keeps_code() {
        let p = "a.tsx";
        assert!(!same("x = 'https://a'", "x = 'https:'", p));
        assert!(!same("x = \"//cdn\"", "x = \"\"", p));
        assert!(!same("g(\"src/**/*.ts\")", "g(\"src\")", p));
        assert!(!same("<p>Hello</p>", "<p>Bye</p>", p));
        assert!(!same("a /* open\nb", "a", p));
        assert!(!same("{\"a\": \"#x\"}", "{\"a\": \"\"}", "locales/en.json"));
        assert!(!same("# c\nb", "b", "locales/en.json"));
        // A quote open on the line, a flag line and a lone brace are code.
        assert!(!same("t('a // b')", "t('a // c')", p));
        assert!(!same(
            "<p>say \"x /* y */ z\"</p>",
            "<p>say \"x  z\"</p>",
            p
        ));
        assert!(!same("#, fuzzy\nmsgid \"a\"", "msgid \"a\"", "a.po"));
        assert!(!same(
            "help: |\n  # Title",
            "help: |\n  # Other",
            "locales/en.yml"
        ));
        assert!(same("a = {/* c */ b: 1}", "a = { b: 1}", p));
    }

    /// int-czntxr#ac1
    #[test]
    fn quiet_comment_only_edit_skips_ux_and_copy() {
        let d = std::env::temp_dir().join(format!("kt-quiet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        let repo = Repo::new(d.clone());
        let g = |args: &[&str]| {
            let mut a = vec!["-c", "user.name=t", "-c", "user.email=t@t.t"];
            a.extend(args);
            assert!(git(&d, &a).is_some(), "{args:?}");
        };
        let app = "src/App.tsx".to_string();
        let tags = BTreeSet::new();
        let ux = |files: &[String]| {
            let q = comment_only(&repo, files);
            let l = lenses(files, &tags, &q).lenses;
            (q, l.contains(&"ux") && l.contains(&"copy"))
        };
        g(&["init", "-q"]);
        std::fs::write(d.join(&app), "export const A = () => <p>Hi</p>;\n").unwrap();
        std::fs::write(d.join("src/b.rs"), "fn b() {}\n").unwrap();
        std::fs::write(d.join("src/Gone.tsx"), "<p>x</p>\n").unwrap();
        g(&["add", "-A"]);
        g(&["commit", "-qm", "init"]);
        // Untouched compares equal; verify only passes changed files.
        assert!(comment_only(&repo, std::slice::from_ref(&app)).contains(&app));
        // Comments and whitespace only: quiet.
        std::fs::write(
            d.join(&app),
            "// the greeting\nexport const A = () => <p>Hi</p>; {/* why */}\n\n",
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
        let (q, flag) = ux(&["src/b.rs".to_string()]);
        assert!(q.is_empty() && !flag);
        let _ = std::fs::remove_dir_all(&d);
    }
}
