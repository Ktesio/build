//! Version strings and their semver order.

/// A version as `major.minor.patch[-pre]`, ordered by semver precedence.
#[derive(Debug, PartialEq, Eq)]
pub struct Ver<'a> {
    pub num: [u64; 3],
    pub pre: Option<&'a str>,
}

pub fn ver(s: &str) -> Option<Ver<'_>> {
    // Strict: the version reaches URLs, paths, a cargo argument and the
    // terminal, so only `X.Y.Z` or `X.Y.Z-pre` with [0-9A-Za-z.-] passes.
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    if pre.is_some_and(|p| {
        p.is_empty()
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
    }) {
        return None;
    }
    let mut it = core.split('.').map(|n| n.parse::<u64>().ok());
    let num = [it.next()??, it.next()??, it.next()??];
    if it.next().is_some() {
        return None;
    }
    Some(Ver { num, pre })
}

impl Ord for Ver<'_> {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        self.num.cmp(&o.num).then_with(|| match (self.pre, o.pre) {
            (None, None) => Equal,
            (None, Some(_)) => Greater,
            (Some(_), None) => Less,
            (Some(a), Some(b)) => {
                let (mut x, mut y) = (a.split('.'), b.split('.'));
                loop {
                    match (x.next(), y.next()) {
                        (None, None) => return Equal,
                        (None, Some(_)) => return Less,
                        (Some(_), None) => return Greater,
                        (Some(p), Some(q)) => {
                            let c = match (p.parse::<u64>(), q.parse::<u64>()) {
                                (Ok(m), Ok(n)) => m.cmp(&n),
                                (Ok(_), Err(_)) => Less,
                                (Err(_), Ok(_)) => Greater,
                                _ => p.cmp(q),
                            };
                            if c != Equal {
                                return c;
                            }
                        }
                    }
                }
            }
        })
    }
}

impl PartialOrd for Ver<'_> {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// True when `latest` is newer than `current`.
pub fn newer(latest: &str, current: &str) -> bool {
    matches!((ver(latest), ver(current)), (Some(l), Some(c)) if l > c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_by_semver() {
        assert!(newer("0.1.0", "0.0.1"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0.0", "1.0.0-rc.2"));
        assert!(newer("1.0.0-rc.10", "1.0.0-rc.2"));
        assert!(newer("1.0.0-rc.1", "1.0.0-beta"));
        assert!(!newer("0.0.1", "0.0.1"));
        assert!(!newer("0.0.1", "0.1.0"));
        assert!(!newer("", "0.0.1"));
        assert!(!newer("junk", "0.0.1"));
        assert!(!newer("1.2", "0.0.1"));
        assert_eq!(ver("1.2.3-rc.1").unwrap().num, [1, 2, 3]);
        for bad in [
            "1.2.3+b",
            "1.2.3+ --git x",
            "1.2.3-",
            "1.2.3-a/b",
            "1.2.3-\x1b[31m",
            " 1.2.3",
            "v1.2.3",
        ] {
            assert_eq!(ver(bad), None, "{bad}");
        }
    }
}
