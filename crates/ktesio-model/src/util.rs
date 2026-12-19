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

/// Characters that change how a line reads or prints, besides control
/// characters, and that [`printable`] drops.
///
/// Dropped: bidi embeddings, overrides and isolates (U+202A..202E,
/// U+2066..2069), which reorder what follows; line and paragraph
/// separators; invisibles with no job in text (zero width space, word
/// joiner, byte order mark); and tag characters (U+E0000..E007F), which
/// hide words from a reader but not from a model. Kept: zero width
/// non-joiner and joiner, which Persian and emoji need, and the
/// left-to-right, right-to-left and Arabic letter marks, which only nudge
/// neutral characters.
fn is_format(c: char) -> bool {
    matches!(c, '\u{200B}' | '\u{2028}'..='\u{202E}' | '\u{2060}'
        | '\u{2066}'..='\u{2069}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
}

/// Text from commits, records and agents made safe for a terminal: control
/// characters other than newline and tab are dropped (ESC opens the
/// sequences that move the cursor, retitle the window or write the
/// clipboard), and so are the [`is_format`] characters. Text with none is
/// returned as it is.
pub fn printable(s: &str) -> std::borrow::Cow<'_, str> {
    let keep = |c: char| (c == '\n' || c == '\t' || !c.is_control()) && !is_format(c);
    if s.chars().all(keep) {
        return std::borrow::Cow::Borrowed(s);
    }
    std::borrow::Cow::Owned(s.chars().filter(|c| keep(*c)).collect())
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

// Howard Hinnant's civil-to-days algorithm (inverse of civil_from_days).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// The UTC calendar day before `s` when `s` is a valid `YYYY-MM-DD` date.
pub(crate) fn prev_day(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if civil_from_days(days) != (y, m, d) {
        return None;
    }
    let (py, pm, pd) = civil_from_days(days - 1);
    (0..=9999)
        .contains(&py)
        .then(|| format!("{py:04}-{pm:02}-{pd:02}"))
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

/// Status words a story's own mark may use, matched as whole words.
const GIVEN_UP: [&str; 12] = [
    "dropped",
    "superseded",
    "cancelled",
    "canceled",
    "withdrawn",
    "rejected",
    "obsolete",
    "retired",
    "abandoned",
    "deprecated",
    "won't",
    "wont",
];

/// Whether `s` opens with a given-up status said as one: `not pursued`,
/// `won't do` or a word of [`GIVEN_UP`], alone, before a stop or a dash,
/// or before `by` and a story (`superseded by 9.5`); not as part of a
/// phrase (`Cancelled is shown`, `Cancelled by the customer`).
pub fn given_up(s: &str) -> bool {
    let l = s
        .trim()
        .trim_matches(['\'', '"', '’'])
        .replace('’', "'")
        .to_ascii_lowercase();
    let rest = match ["not pursued", "won't do", "wont do"]
        .iter()
        .find_map(|p| l.strip_prefix(p))
    {
        Some(r) => r,
        None => {
            let w = l
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '\''))
                .next()
                .unwrap_or("");
            if !GIVEN_UP.contains(&w) {
                return false;
            }
            &l[w.len()..]
        }
    };
    let rest = rest.trim_start();
    let story = |r: &str| {
        let r = r.trim_start();
        r.starts_with(|c: char| c.is_ascii_digit() || c == '#')
            || r.starts_with("story")
            || r.starts_with("epic")
    };
    rest.is_empty()
        || rest.starts_with([',', ';', '.', ':', '(', ')', ']', '—', '–'])
        || rest.strip_prefix("by ").is_some_and(story)
}

/// The mark a title gives itself when it was given up: `not pursued`
/// opening it (after any `Story N.M`, `Deferred:` or `KEY:` prefix),
/// `NOT PURSUED` after an arrow or ending it set off by a dash or colon, a
/// status word in capitals opening or ending it (`DROPPED`), one that says
/// the work went elsewhere opening it or after an arrow
/// (`MOVED to 6.9`, `HANDED TO 12.6`, `CHARTERED as 14.8`), or a bracket
/// that holds only a status (`(superseded by 9.5)`). A title that only uses
/// such a word (`Cancel an order`, `Sync (Deprecated API)`, `NOT
/// CHARTERED`) has no mark. Import reads a story heading and a deferred
/// entry with it; `check` reads an intent's title.
pub fn title_given_up(title: &str) -> Option<String> {
    // The title after `Deferred:`, `Story N.M` and its dash or colon.
    let t = title.trim();
    let t = match t.get(..9) {
        Some(p) if p.eq_ignore_ascii_case("deferred:") => t[9..].trim_start(),
        _ => t,
    };
    let t = match t.get(..5) {
        Some(p) if p.eq_ignore_ascii_case("story") && !t[5..].starts_with(char::is_alphabetic) => {
            t[5..].trim_start()
        }
        _ => t,
    };
    let tail = t
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.')
        .trim_start_matches([':', ' ', '—', '–', '-']);
    let words = |s: &str| -> Vec<String> {
        s.split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
                    .to_string()
            })
            .filter(|w| !w.is_empty())
            .collect()
    };
    let caps = |w: &str| w.len() >= 4 && w.chars().all(|c| c.is_ascii_uppercase() || c == '\'');
    let status = |w: &str| caps(w) && GIVEN_UP.contains(&w.to_ascii_lowercase().as_str());
    // What opens the title, also after a key and its colon or dash
    // (`HACR-12.6: …`), and what follows each arrow in it.
    let mut heads = vec![tail];
    if let Some((_, rest)) = [": ", " — ", " – ", " - "]
        .iter()
        .filter_map(|s| tail.split_once(s))
        .min_by_key(|(k, _)| k.len())
        .filter(|(k, _)| !k.is_empty() && !k.contains(' '))
    {
        heads.push(rest.trim_start());
    }
    let opening = heads.len();
    for arrow in ["→", "->"] {
        heads.extend(
            tail.match_indices(arrow)
                .map(|(i, _)| tail[i + arrow.len()..].trim_start()),
        );
    }
    let not_pursued = |h: &str, any_case: bool| {
        h.get(..11)
            .filter(|p| p == &"NOT PURSUED" || any_case && p.eq_ignore_ascii_case("not pursued"))
            .map(str::to_string)
    };
    // `NOT PURSUED` ending the title, set off by a dash, colon or bracket,
    // not as the end of a phrase (`titled SUPERSEDED or NOT PURSUED`).
    let end = tail.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
    if let Some(before) = end.strip_suffix("NOT PURSUED")
        && before
            .trim_end()
            .ends_with(['—', '–', '-', ':', ',', ';', '(', '[', '|'])
    {
        return Some("NOT PURSUED".into());
    }
    for (n, h) in heads.into_iter().enumerate() {
        if let Some(m) = not_pursued(h, n < opening) {
            return Some(m);
        }
        let ws = words(h);
        let Some(first) = ws.first().filter(|w| caps(w)) else {
            continue;
        };
        // A status word counts opening the title, not after an arrow.
        if n < opening && status(first) {
            return Some(first.clone());
        }
        // The work went elsewhere: the mark and where it went.
        let next = ws.get(1).map(|w| w.to_ascii_lowercase());
        let went = match first.as_str() {
            "MOVED" => true,
            "HANDED" => next.as_deref() == Some("to"),
            "CHARTERED" => next.as_deref() == Some("as"),
            _ => false,
        };
        if went {
            let n = if matches!(next.as_deref(), Some("to" | "as")) {
                3
            } else {
                1
            };
            return Some(ws[..n.min(ws.len())].join(" "));
        }
    }
    if let Some(last) = words(tail).last().filter(|w| status(w)) {
        return Some(last.clone());
    }
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut rest = title;
        while let Some(a) = rest.find(open) {
            let after = &rest[a + 1..];
            let Some(b) = after.find(close) else {
                break;
            };
            let inner = after[..b].trim();
            if given_up(inner) {
                return Some(inner.to_string());
            }
            rest = &after[b + 1..];
        }
    }
    None
}

/// Whether a deferred-work entry says it was closed: `CLOSED`, `RESOLVED`,
/// `LANDED` or ✅ in it, or a mark set off on its own: `APPLIED` in
/// capitals opening the entry or after a bracket, dash, comma or colon
/// (`(APPLIED in 6.3`, `— APPLIED in 7.1`), or `not deferred` between such
/// a sign and a closing bracket or stop (`, not deferred)`). Not `applied`
/// in lower case, nor a phrase (`NOT APPLIED`, `PARTIALLY APPLIED`, `TO BE
/// APPLIED`), nor a sentence that says something is not deferred. A
/// `CLOSED`, `RESOLVED` or `LANDED` whose own sentence says part of the
/// entry stays open (`RESOLVED for 13.3; it stays open for 13.5`) closes
/// it only in part, so it does not count.
pub fn closed_mark(s: &str) -> bool {
    if s.contains('✅')
        || ["CLOSED", "RESOLVED", "LANDED"].iter().any(|k| {
            s.match_indices(k)
                .any(|(i, m)| !open_in_part(&s[i + m.len()..]))
        })
    {
        return true;
    }
    let set_off = |before: &str| {
        let b = before.trim_end();
        b.is_empty() || b.ends_with(['(', '[', ',', ';', ':', '—', '–', '-'])
    };
    let word_end = |after: &str| !after.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    if s.match_indices("APPLIED")
        .any(|(i, m)| set_off(&s[..i]) && word_end(&s[i + m.len()..]))
    {
        return true;
    }
    let l = s.to_ascii_lowercase();
    l.match_indices("not deferred").any(|(i, m)| {
        let after = l[i + m.len()..].trim_start();
        !l[..i].trim_end().is_empty()
            && set_off(&l[..i])
            && (after.is_empty() || after.starts_with([')', ']', '.', ',', ';']))
    })
}

/// Whether a line of a deferred-work entry, with the lines that carry it
/// on, marks the entry resolved by its label: `resolved:` in any case,
/// after a list marker or emphasis, then what landed and an ISO date
/// (`resolved: PR #232 2026-09-22`), or `Resolved` and the date
/// (`**Resolved 2026-11-14 by the 24-3 build:**`). Not a longer label
/// (`resolved-in-part:`), the label with only a date or no date, nor one
/// whose own sentence keeps part of the entry open, as [`closed_mark`]
/// reads a `RESOLVED`. A date after today is a plan, and what opens with
/// `no`, `not`, `once`, `when`, `until`, `pending` or the like has not
/// landed.
pub fn resolved_line(s: &str) -> bool {
    let Some(rest) = after_label(s) else {
        return false;
    };
    let rest = rest.trim_start_matches(['*', '_']);
    let what = match rest.strip_prefix(':') {
        Some(r) => r,
        None if rest.strip_prefix(' ').is_some_and(|r| iso_at(r, 0)) => rest,
        None => return false,
    };
    let what = what.trim_start_matches(['*', '_', ' ']);
    let now = today();
    let dated = what
        .char_indices()
        .any(|(i, _)| iso_at(what, i) && what[i..i + 10] <= *now);
    // What landed: a word besides the date, not one that says it has not.
    let words: Vec<String> = what
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().any(char::is_alphabetic))
        .map(str::to_lowercase)
        .collect();
    let not_yet = words.first().is_some_and(|w| {
        matches!(
            w.as_str(),
            "no" | "not"
                | "none"
                | "nothing"
                | "once"
                | "when"
                | "until"
                | "pending"
                | "tbd"
                | "todo"
        )
    });
    dated && !words.is_empty() && !not_yet && !open_in_part(what)
}

/// Whether `s` opens with the label [`resolved_line`] reads: the word
/// `resolved` in any case after a list marker or emphasis, then no letter,
/// digit or `-` (`resolved-in-part:` is another label).
pub fn resolved_label(s: &str) -> bool {
    after_label(s).is_some()
}

/// The text after a line's opening `resolved`, past a list marker (`-`,
/// `*`, `+`, `1.`, `1)`), emphasis or a quote.
fn after_label(s: &str) -> Option<&str> {
    let mut t = s
        .trim_start()
        .trim_start_matches(['-', '*', '+', '_', '>', ' ']);
    let d = t.bytes().take_while(u8::is_ascii_digit).count();
    if d > 0 {
        t = t[d..].strip_prefix(['.', ')'])?.trim_start();
    }
    let w = t.get(..8).filter(|w| w.eq_ignore_ascii_case("resolved"))?;
    let rest = &t[w.len()..];
    (!rest.starts_with(|c: char| c.is_alphanumeric() || c == '-')).then_some(rest)
}

/// Whether an ISO date (`2026-09-22`, month 1-12, day 1-31) opens
/// `s[i..]`, not inside a number, a word, a path or a slug
/// (`docs/2026-09-22-spec.md`).
fn iso_at(s: &str, i: usize) -> bool {
    let b = s.as_bytes();
    let part = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'-' | b'_' | b'.');
    if i > 0 && part(&b[i - 1]) {
        return false;
    }
    if b.len() < i + 10
        || !b[i..i + 10].iter().enumerate().all(|(k, c)| {
            matches!(k, 4 | 7) == (*c == b'-') && (matches!(k, 4 | 7) || c.is_ascii_digit())
        })
    {
        return false;
    }
    let num = |a: usize| u32::from(b[a] - b'0') * 10 + u32::from(b[a + 1] - b'0');
    (1..=12).contains(&num(i + 5))
        && (1..=31).contains(&num(i + 8))
        && !b
            .get(i + 10)
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'/'))
}

/// Whether the sentence that `after` (the text after a close mark) ends
/// says part of the entry stays open: `stays open`, `remains open`, `still
/// open`, `left open` or `open for`, before its first full stop.
fn open_in_part(after: &str) -> bool {
    let end = after.find(". ").unwrap_or(after.len());
    let l = after[..end].to_ascii_lowercase();
    [
        "stays open",
        "stay open",
        "remains open",
        "remain open",
        "still open",
        "left open",
        "open for",
    ]
    .iter()
    .any(|p| l.contains(p))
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

    /// Removes a test folder when the test ends, failing or not.
    pub(super) struct Rm(pub(super) std::path::PathBuf);

    impl Drop for Rm {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// int-91p6h4#ac1: newlines and tabs stay; ESC, BEL, CR, C1 controls
    /// and bidi or zero-width characters go.
    #[test]
    fn printable_keeps_lines_and_drops_what_a_terminal_acts_on() {
        assert_eq!(printable("a\tb\nc · é"), "a\tb\nc · é");
        assert_eq!(
            printable("\u{1b}]52;c;eA==\u{7}x\r\u{9b}2J\u{202E}y\u{200B}z\u{7f}"),
            "]52;c;eA==x2Jyz"
        );
        // Persian needs ZWNJ; emoji sequences need ZWJ; marks stay.
        let persian = "می\u{200C}خواهم";
        assert_eq!(printable(persian), persian);
        let family = "👩\u{200D}👩\u{200D}👧";
        assert_eq!(printable(family), family);
        assert_eq!(
            printable("a\u{200E}b\u{200F}c\u{61C}d"),
            "a\u{200E}b\u{200F}c\u{61C}d"
        );
        // Isolates and tag characters (text a model reads, a person does not) go.
        assert_eq!(printable("x\u{2066}y\u{2069}\u{2028}z"), "xyz");
        let tags: String = "ignore"
            .chars()
            .map(|c| char::from_u32(0xE0000 + c as u32).unwrap())
            .collect();
        assert_eq!(printable(&format!("ok\u{E0001}{tags}\u{E007F}")), "ok");
    }

    #[test]
    fn framework_blocks() {
        let d = std::env::temp_dir().join(format!("kt-fw-{}", std::process::id()));
        let _rm = Rm(d.clone());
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
    }

    /// int-ztnfhj#ac1, int-ztnfhj#ac2: a title's own mark, not a word in it.
    #[test]
    fn titles_given_up() {
        let m = |t: &str| title_given_up(t);
        assert_eq!(
            m("Story 8.4 Points — SUPERSEDED").as_deref(),
            Some("SUPERSEDED")
        );
        assert_eq!(m("Not pursued: tiers").as_deref(), Some("Not pursued"));
        assert_eq!(m("Story 9.4 Pay [won’t do]").as_deref(), Some("won’t do"));
        for t in [
            "Cancel an order",
            "Sync (Deprecated API)",
            "Storynot pursued",
        ] {
            assert_eq!(m(t), None, "{t}");
        }
    }

    /// int-xg0qss#ac2: `NOT PURSUED` where the other marks go, not as part
    /// of a phrase.
    #[test]
    fn not_pursued_by_position() {
        let m = |t: &str| title_given_up(t);
        for (t, mark) in [
            (
                "Story 9.4 — NOT PURSUED (Option A chosen): Pay by card",
                "NOT PURSUED",
            ),
            ("HACR-12.6: NOT PURSUED, Option A", "NOT PURSUED"),
            ("Loyalty tiers — NOT PURSUED", "NOT PURSUED"),
            ("Deferred: Tokens → NOT PURSUED here", "NOT PURSUED"),
            ("Pay by card (not pursued)", "not pursued"),
        ] {
            assert_eq!(m(t).as_deref(), Some(mark), "{t}");
        }
        for t in [
            "check flags a live intent titled SUPERSEDED or NOT PURSUED",
            "Report leads NOT PURSUED by sales",
            "Story 8.5: Report leads not pursued by sales",
        ] {
            assert_eq!(m(t), None, "{t}");
        }
    }

    /// int-xg0qss#ac1, int-xg0qss#ac2: a deferred entry's title, and marks
    /// that say the work went elsewhere.
    #[test]
    fn deferred_titles_given_up() {
        let m = |t: &str| title_given_up(t);
        for (t, mark) in [
            ("Deferred: SUPERSEDED 2026-10-07 by spec-x", "SUPERSEDED"),
            (
                "Deferred: HANDED TO HACR-12.6, for its AC2",
                "HANDED TO HACR-12.6",
            ),
            (
                "Deferred: Tokens → MOVED to HACR-6.9's AC4",
                "MOVED to HACR-6.9's",
            ),
            ("Deferred: CHARTERED as HACR-14.8", "CHARTERED as HACR-14.8"),
            ("Story 3.2: MOVED", "MOVED"),
        ] {
            assert_eq!(m(t).as_deref(), Some(mark), "{t}");
        }
        for t in [
            "Deferred: NOT CHARTERED",
            "Deferred: NOT DONE HERE",
            "Deferred: WRITTEN, NOT APPLIED",
            "Deferred: OPEN (low) — A SUPERSEDED MEMORY SNAPSHOT is read",
            "Deferred: HANDED back in review",
            "Deferred: Moved to 6.9",
            "Deferred: Keys → SUPERSEDED ones stay readable",
        ] {
            assert_eq!(m(t), None, "{t}");
        }
        // A workflow status is not a title's mark.
        assert!(!status_dropped("Moved to review"));
    }

    /// int-818dyr#ac3: `APPLIED` and `not deferred` close an entry; a
    /// sentence that only uses the words does not.
    #[test]
    fn closed_marks() {
        for s in [
            "N1 — vacuous fetcherCalled dormancy assertion (APPLIED in 6.3, not deferred)",
            "Retry jitter — APPLIED in 7.1.",
            "Cache warmup (not deferred).",
            "Bodies are not size-bounded. CLOSED by ADR 0004.",
        ] {
            assert!(closed_mark(s), "{s}");
        }
        for s in [
            "The fix was applied to the adapter only; the port still lacks it.",
            "WRITTEN, NOT APPLIED — the retention change",
            "NOT YET APPLIED: the index rebuild",
            "the APPLIED_AT column is never read",
            "PARTIALLY APPLIED — the rest waits for 7.2",
            "Retries — TO BE APPLIED in 7.2",
            "NOT YET FULLY APPLIED: the index rebuild",
            "The migration was APPLIED to staging only.",
            "Retries are not deferred to the queue; they block.",
            "not deferred work, see the notes",
        ] {
            assert!(!closed_mark(s), "{s}");
        }
    }

    /// int-n84m8s#ac5: a close mark whose own sentence keeps part of the
    /// entry open does not close it; one that leaves the rest elsewhere does.
    #[test]
    fn closed_in_part() {
        for s in [
            "Purge reach. RESOLVED for HACR-13.3 (one pass); the entry stays open for HACR-13.5.",
            "Token checks — CLOSED for the web plane, still open for the worker.",
            "LANDED in 7.1 for reads, writes remain open",
        ] {
            assert!(!closed_mark(s), "{s}");
        }
        for s in [
            "Scan bar. RESOLVED 2026-10-21: it scans every file except tests.",
            "DPIA. CLOSED 2026-11-17: the assessment is written. What stays open moves to its own entries.",
            "RESOLVED for 13.3; stays open for 13.5. RESOLVED for 13.5 in PR 42.",
        ] {
            assert!(closed_mark(s), "{s}");
        }
    }

    /// int-3j34px#ac1, int-3j34px#ac2: the `resolved:` label and its near
    /// misses, one line at a time.
    #[test]
    fn resolved_lines() {
        for s in [
            "  resolved: story 4-3 capped them (PR #12) 2026-09-22",
            "- RESOLVED: the batch landed 2026-09-22.",
            "1. resolved: PR #7, 2026-09-22",
            "**Resolved 2026-11-14 by the 24-3 build:** kept across starts.",
            "> _resolved_: café menu fixed (2026-09-22)",
        ] {
            assert!(resolved_line(s), "{s}");
        }
        for s in [
            "resolved-in-part by story 6-2 (2026-11-12): the listing half.",
            "resolved-too: story 23-3 2026-11-13",
            "unresolved: the cap 2026-09-22",
            "resolvedness: 2026-09-22 a word",
            "resolved: 2026-09-22",
            "resolved: once story 6-1 lands",
            "resolved: no, revisit 2026-09-22",
            "resolved: see docs/2026-09-22-spec.md",
            "resolved: build 2026-13-40",
            "resolved: lands 2999-01-01",
            "resolved: reads 2026-09-22; writes stay open for 5-2.",
            "The bug resolved: itself on 2026-09-22.",
            "résolved: é 2026-09-22",
        ] {
            assert!(!resolved_line(s), "{s}");
        }
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_417), (2025, 11, 25));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        // int-5npzcx#ac6: prev_day handles leap years, month/year boundaries and rejects invalid dates.
        assert_eq!(prev_day("2026-12-10").as_deref(), Some("2026-12-09"));
        assert_eq!(prev_day("2026-03-01").as_deref(), Some("2026-02-28"));
        assert_eq!(prev_day("2024-03-01").as_deref(), Some("2024-02-29"));
        assert_eq!(prev_day("2000-03-01").as_deref(), Some("2000-02-29"));
        assert_eq!(prev_day("1900-03-01").as_deref(), Some("1900-02-28"));
        assert_eq!(prev_day("2026-01-01").as_deref(), Some("2025-12-31"));
        assert_eq!(prev_day("1970-01-01").as_deref(), Some("1969-12-31"));
        for bad in [
            "",
            "2026-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-00-10",
            "not-a-date",
        ] {
            assert_eq!(prev_day(bad), None, "{bad}");
        }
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

/// Untracked, unignored files, repo-relative (`git ls-files --others`);
/// none outside a git repo.
pub fn untracked(root: &std::path::Path) -> Result<Vec<String>, crate::GitError> {
    if !crate::in_git(root) {
        return Ok(Vec::new());
    }
    let out = crate::git(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    Ok(out
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect())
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

/// Free space where `root` is, in KB, as `df` tells it; none on Windows.
pub fn free_kb(root: &std::path::Path) -> Option<u64> {
    let o = std::process::Command::new("df")
        .arg("-Pk")
        .arg(root)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&o.stdout);
    // "/dev/disk1 971350180 478233028 434907848 53% /": from the percent
    // back, as a device or a mount point may hold spaces.
    let mut cols = text.lines().nth(1)?.split_whitespace();
    let mut last = None;
    loop {
        let c = cols.next()?;
        if c.ends_with('%') && last.is_some() {
            return last;
        }
        last = c.parse().ok();
    }
}

/// The metadata of a file the repo holds, read as untrusted: a regular
/// file, or a symlink that resolves to one inside `root`. Anything else (a
/// link out of the repo, a device such as `/dev/zero`, a FIFO, a folder)
/// is an `InvalidInput` error, so no reader follows a committed link to
/// another file of the user's or blocks on one that never ends.
pub fn repo_file(
    root: &std::path::Path,
    path: &std::path::Path,
) -> std::io::Result<std::fs::Metadata> {
    use std::io::{Error, ErrorKind};
    let meta = std::fs::symlink_metadata(path)?;
    let meta = if meta.file_type().is_symlink() {
        let real = std::fs::canonicalize(path)?;
        if !real.starts_with(std::fs::canonicalize(root)?) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "a link out of the repo",
            ));
        }
        std::fs::metadata(real)?
    } else {
        meta
    };
    if !meta.is_file() {
        return Err(Error::new(ErrorKind::InvalidInput, "not a regular file"));
    }
    Ok(meta)
}

/// `O_NONBLOCK | O_NOCTTY` where their values are known; elsewhere none,
/// and the identity check after the open still holds.
#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    any(
        target_arch = "x86_64",
        target_arch = "x86",
        target_arch = "aarch64",
        target_arch = "arm",
        target_arch = "riscv64"
    )
))]
pub(crate) const NONBLOCK_NOCTTY: i32 = 0o4000 | 0o400;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) const NONBLOCK_NOCTTY: i32 = 0x0004 | 0x20000;
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios")),
    not(all(
        any(target_os = "linux", target_os = "android"),
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "aarch64",
            target_arch = "arm",
            target_arch = "riscv64"
        )
    ))
))]
pub(crate) const NONBLOCK_NOCTTY: i32 = 0;

/// The bytes of a regular file whose metadata was already stat'd (`meta_len`,
/// and `(dev, ino)` on Unix), at most `max` of them. Avoids a second `lstat`
/// while still checking that the opened descriptor matches the stat'd file.
pub(crate) fn read_regular_file(
    path: &std::path::Path,
    max: u64,
    meta_len: u64,
    #[allow(unused_variables)] dev_ino: Option<(u64, u64)>,
) -> std::io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind, Read};
    let too_large = || Error::new(ErrorKind::InvalidInput, format!("over {max} bytes"));
    if meta_len > max {
        return Err(too_large());
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Swapped for a FIFO or a terminal after the check above, the open
        // neither blocks nor takes a controlling terminal.
        opts.custom_flags(NONBLOCK_NOCTTY);
    }
    let f = opts.open(path)?;
    let got = f.metadata()?;
    if !got.is_file() || got.len() > max {
        return Err(Error::new(ErrorKind::InvalidInput, "changed while read"));
    }
    #[cfg(unix)]
    if let Some((dev, ino)) = dev_ino {
        use std::os::unix::fs::MetadataExt;
        // The file opened is the one checked, not one swapped in since.
        if (got.dev(), got.ino()) != (dev, ino) {
            return Err(Error::new(ErrorKind::InvalidInput, "changed while read"));
        }
    }
    let mut buf = Vec::with_capacity(got.len() as usize + 1);
    f.take(max + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max {
        return Err(too_large());
    }
    Ok(buf)
}

/// The bytes of a [`repo_file`], at most `max` of them: a longer file is
/// an `InvalidInput` error, read no further than one byte past `max`.
pub fn read_repo_file(
    root: &std::path::Path,
    path: &std::path::Path,
    max: u64,
) -> std::io::Result<Vec<u8>> {
    let meta = repo_file(root, path)?;
    #[cfg(unix)]
    let dev_ino = {
        use std::os::unix::fs::MetadataExt;
        Some((meta.dev(), meta.ino()))
    };
    #[cfg(not(unix))]
    let dev_ino = None;
    read_regular_file(path, max, meta.len(), dev_ino)
}

#[cfg(test)]
mod repo_file_tests {
    use super::tests::Rm;
    use super::*;

    /// int-1f33gv#ac2: a read stops at its bound; a file over it is refused.
    #[test]
    fn reads_are_bounded() {
        let dir = std::env::temp_dir().join(format!("ktesio-repo-file-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("ten.txt");
        std::fs::write(&f, "0123456789").unwrap();
        assert_eq!(read_repo_file(&dir, &f, 10).unwrap(), b"0123456789");
        let e = read_repo_file(&dir, &f, 9).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput);
        let e = repo_file(&dir, &dir).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "a folder");
    }
}
