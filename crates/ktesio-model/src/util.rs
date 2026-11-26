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
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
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
