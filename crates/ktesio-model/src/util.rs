use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// A new record id: `<prefix>-<6 base32 chars>`. Random rather than
/// sequential, so records made on different branches never collide on merge.
/// The store retries on the (1 in ~10^9) chance of a local clash.
pub fn new_id(prefix: &str) -> String {
    // RandomState is seeded from OS randomness; no rand crate needed.
    let mut h = RandomState::new().build_hasher();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    h.write_u128(now);
    h.write_u32(std::process::id());
    let mut n = h.finish();
    let mut s = String::with_capacity(prefix.len() + 7);
    s.push_str(prefix);
    s.push('-');
    for _ in 0..6 {
        s.push(ALPHABET[(n & 31) as usize] as char);
        n >>= 5;
    }
    s
}

pub(crate) fn is_id_char(c: u8) -> bool {
    ALPHABET.contains(&c)
}

/// Today's UTC date as YYYY-MM-DD, without a date crate.
pub fn today() -> String {
    date(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    )
}

/// The UTC date of `secs` since the epoch, as YYYY-MM-DD.
pub fn date(secs: u64) -> String {
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

// Howard Hinnant's days-to-civil algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// A framework's own workflow block in the repo's agent rules, with the file
/// it is in (AGENTS.md or CLAUDE.md): `BMAD` for a `<!-- bmad:context -->`
/// block, `SpecKit` for a `<!-- SPECKIT START -->` block. Only the markers
/// count, so prose that mentions a framework does not. Ktesio Build's own
/// block is ignored.
pub fn framework_block(root: &std::path::Path) -> Option<(&'static str, &'static str)> {
    for f in ["AGENTS.md", "CLAUDE.md"] {
        let Ok(text) = std::fs::read_to_string(root.join(f)) else {
            continue;
        };
        let text = match (
            text.find("<!-- ktesio-build:begin"),
            text.find("<!-- ktesio-build:end -->"),
        ) {
            (Some(b), Some(e)) if e > b => format!("{}{}", &text[..b], &text[e..]),
            _ => text,
        };
        let lower = text.to_ascii_lowercase();
        if lower.contains("<!-- bmad:context -->") {
            return Some(("BMAD", f));
        }
        if lower.contains("<!-- speckit start -->") {
            return Some(("SpecKit", f));
        }
    }
    None
}

/// Whether a framework's status word means the document was given up:
/// superseded, cancelled, rejected, deprecated and the like. Import turns
/// those into history; `check` flags a record still active under one.
pub fn status_dropped(word: &str) -> bool {
    let w = word.trim().to_ascii_lowercase();
    [
        "superseded",
        "cancel",
        "withdrawn",
        "rejected",
        "obsolete",
        "retired",
        "dropped",
        "abandoned",
        "deprecated",
        "won't",
        "wont",
        "not pursued",
    ]
    .iter()
    .any(|k| w.starts_with(k))
}

/// Token estimate used for budgets: bytes / 3.5, rounded up. Conservative
/// for English Markdown and JSON on current tokenizers; always labelled
/// "estimated" wherever it is shown.
pub fn est_tokens(s: &str) -> usize {
    (s.len() * 2).div_ceil(7)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framework_blocks() {
        let d = std::env::temp_dir().join(format!("kt-fw-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(framework_block(&d), None);
        std::fs::write(
            d.join("AGENTS.md"),
            "# Repo\n\n<!-- ktesio-build:begin (x) -->\nNo BMAD workflow here.\n<!-- ktesio-build:end -->\n",
        )
        .unwrap();
        assert_eq!(framework_block(&d), None, "our own block does not count");
        std::fs::write(
            d.join("AGENTS.md"),
            "<!-- SPECKIT START -->\nplan\n<!-- SPECKIT END -->\n",
        )
        .unwrap();
        assert_eq!(framework_block(&d), Some(("SpecKit", "AGENTS.md")));
        std::fs::write(
            d.join("AGENTS.md"),
            "We moved off the BMAD workflow last year.\n",
        )
        .unwrap();
        assert_eq!(framework_block(&d), None, "prose is not a block");
        std::fs::write(
            d.join("CLAUDE.md"),
            "<!-- bmad:context -->\nx\n<!-- /bmad:context -->\n",
        )
        .unwrap();
        assert_eq!(framework_block(&d), Some(("BMAD", "CLAUDE.md")));
        std::fs::write(
            d.join("AGENTS.md"),
            "<!-- bmad:context -->\nx\n<!-- /bmad:context -->\n",
        )
        .unwrap();
        assert_eq!(framework_block(&d), Some(("BMAD", "AGENTS.md")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_417), (2025, 11, 25));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn ids_have_shape() {
        let id = new_id("dec");
        assert_eq!(id.len(), 10);
        assert!(id.starts_with("dec-"));
        assert!(id[4..].bytes().all(is_id_char));
        assert_ne!(new_id("dec"), new_id("dec"));
    }
}

/// Whether repo path `path` falls under `pat`: a plain prefix
/// (`src/pay` matches `src/pay/x.rs`) or a glob with `*` (within one
/// segment) and `**` (any depth).
pub fn path_matches(pat: &str, path: &str) -> bool {
    let pat = pat.trim_end_matches('/');
    if !pat.contains('*') {
        return path == pat
            || (path.len() > pat.len()
                && path.starts_with(pat)
                && path.as_bytes()[pat.len()] == b'/')
            || pat.is_empty();
    }
    glob(pat.as_bytes(), path.as_bytes()) || glob(format!("{pat}/**").as_bytes(), path.as_bytes())
}

fn glob(p: &[u8], s: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') if p.get(1) == Some(&b'*') => {
            let rest = p[2..].strip_prefix(b"/").unwrap_or(&p[2..]);
            if rest.is_empty() {
                return true;
            }
            (0..=s.len()).any(|i| (i == 0 || s[i - 1] == b'/') && glob(rest, &s[i..]))
                || glob(rest, s)
        }
        Some(b'*') => (0..=s.len())
            .take_while(|&i| i == 0 || s[i - 1] != b'/')
            .any(|i| glob(&p[1..], &s[i..])),
        Some(&c) => s.first() == Some(&c) && glob(&p[1..], &s[1..]),
    }
}

/// Run git in `root`; stdout on success.
pub fn git(root: &std::path::Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Untracked, unignored files, repo-relative (`git ls-files --others`).
pub fn untracked(root: &std::path::Path) -> Vec<String> {
    git(root, &["ls-files", "--others", "--exclude-standard", "-z"])
        .map(|o| {
            o.split('\0')
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod path_tests {
    use super::path_matches;

    #[test]
    fn matches() {
        assert!(path_matches("src/pay", "src/pay/ledger.rs"));
        assert!(path_matches("src/pay/", "src/pay/ledger.rs"));
        assert!(!path_matches("src/pay", "src/payroll.rs"));
        assert!(path_matches("src/*.rs", "src/a.rs"));
        assert!(!path_matches("src/*.rs", "src/x/a.rs"));
        assert!(path_matches("**/migrations", "db/migrations/001.sql"));
        assert!(path_matches("crates/**/lib.rs", "crates/a/src/lib.rs"));
        assert!(path_matches("crates/*", "crates/a/src/lib.rs"));
        assert!(path_matches("", "x"));
    }
}
