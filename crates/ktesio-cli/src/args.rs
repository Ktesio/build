//! A tiny argument parser: `--flag`, `--key value`, `--key=value`, repeats,
//! and positionals. Commands take what they know; leftovers are errors.

use ktesio_model::{Error, Result};

pub struct Args {
    opts: Vec<(String, Option<String>)>,
    pos: Vec<String>,
}

/// Options that take a value; every other `--x` is a boolean flag. A few
/// take one for a single command only: see [`VALUED_FOR`].
const VALUED: &[&str] = &[
    "host",
    "kind",
    "limit",
    "skip",
    "title",
    "supersedes",
    "link",
    "confidence",
    "leash",
    "path",
    "tag",
    "subject",
    "text",
    "file",
    "id",
    "tier",
    "check",
    "severity",
    "state",
    "ref",
    "source",
    "source-ref",
    "from",
    "only",
    "since",
    "scope",
    "confirm",
    "tokens",
    "timeout",
    "message",
    "edge",
    "depth",
    "note",
    "intent",
    "max-usd",
    "max-tokens",
    "answer",
    "close",
    "format",
];

/// Options that take a value for one command only: `reject --revert` is a
/// flag.
const VALUED_FOR: &[(&str, &str)] = &[
    ("verify", "acknowledge"),
    ("plan", "revert"),
    ("check", "expect"),
    ("check", "note"),
    ("check", "confirm"),
    ("tracker", "fixture"),
    ("tracker", "repo"),
];

impl Args {
    #[cfg(test)]
    pub fn parse(argv: Vec<String>) -> Result<Args> {
        Args::parse_for("", argv)
    }

    /// As [`Args::parse`], for the arguments of command `cmd`.
    pub fn parse_for(cmd: &str, argv: Vec<String>) -> Result<Args> {
        let mut opts = Vec::new();
        let mut pos = Vec::new();
        let mut it = argv.into_iter();
        while let Some(a) = it.next() {
            if a == "--" {
                pos.extend(it.by_ref());
                break;
            }
            let Some(name) = a.strip_prefix("--") else {
                if a == "-h" {
                    opts.push(("help".into(), None));
                } else if a == "-m" {
                    // As in `git commit -m`.
                    let v = it.next().ok_or_else(|| Error::usage("-m needs a value"))?;
                    opts.push(("message".into(), Some(v)));
                } else {
                    pos.push(a);
                }
                continue;
            };
            match name.split_once('=') {
                Some((k, v)) => opts.push((k.to_string(), Some(v.to_string()))),
                None if VALUED.contains(&name) || VALUED_FOR.contains(&(cmd, name)) => {
                    let v = it
                        .next()
                        .ok_or_else(|| Error::usage(format!("--{name} needs a value")))?;
                    // `--revert --json` is a forgotten value, not a sha.
                    if v.starts_with("--") && VALUED_FOR.contains(&(cmd, name)) {
                        return Err(Error::usage(format!(
                            "--{name} needs a value, not the option {v}"
                        )));
                    }
                    opts.push((name.to_string(), Some(v)));
                }
                None => opts.push((name.to_string(), None)),
            }
        }
        Ok(Args { opts, pos })
    }

    /// Whether `--name` was given, without taking it.
    pub fn has(&self, name: &str) -> bool {
        self.opts.iter().any(|(k, _)| k == name)
    }

    pub fn flag(&mut self, name: &str) -> bool {
        let before = self.opts.len();
        self.opts.retain(|(k, v)| !(k == name && v.is_none()));
        self.opts.len() != before
    }

    pub fn values(&mut self, name: &str) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let mut err = None;
        self.opts.retain(|(k, v)| {
            if k != name {
                return true;
            }
            match v {
                Some(v) => out.push(v.clone()),
                None => err = Some(Error::usage(format!("--{name} needs a value"))),
            }
            false
        });
        err.map_or(Ok(out), Err)
    }

    pub fn value(&mut self, name: &str) -> Result<Option<String>> {
        let mut v = self.values(name)?;
        if v.len() > 1 {
            return Err(Error::usage(format!("--{name} given twice")));
        }
        Ok(v.pop())
    }

    /// Positionals, after checking no unknown option is left.
    pub fn rest(&mut self) -> Result<Vec<String>> {
        if let Some((k, _)) = self.opts.first() {
            return Err(Error::usage(format!("unknown option --{k}")));
        }
        Ok(std::mem::take(&mut self.pos))
    }

    /// No options or positionals may be left.
    pub fn done(&mut self) -> Result<()> {
        let rest = self.rest()?;
        match rest.first() {
            Some(p) => Err(Error::usage(format!("unexpected argument {p:?}"))),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Args {
        Args::parse(s.split_whitespace().map(String::from).collect()).unwrap()
    }

    #[test]
    fn parses() {
        let mut x =
            a("decision --title T --link=depends_on:int-aaaaaa --link touches:con-bbbbbb --json");
        assert!(x.flag("json"));
        assert_eq!(x.value("title").unwrap().as_deref(), Some("T"));
        assert_eq!(x.values("link").unwrap().len(), 2);
        assert_eq!(x.rest().unwrap(), ["decision"]);
        assert!(a("--bogus").rest().is_err());
        assert!(a("x").done().is_err());
        assert!(Args::parse(vec!["--title".into()]).is_err());
        // `--revert` takes a value for `plan` only: `reject --revert` is a flag.
        let argv = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        let mut p = Args::parse_for("plan", argv("--close S --revert a1 --revert b2")).unwrap();
        assert_eq!(p.values("revert").unwrap(), ["a1", "b2"]);
        assert!(Args::parse_for("plan", argv("--close S --revert --json")).is_err());
        let mut r = Args::parse_for("reject", argv("--revert --json")).unwrap();
        assert!(r.flag("revert") && r.flag("json"));
    }
}
