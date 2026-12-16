//! An intent's statuses: the `[[status]]` tables of `ktesio.toml`, or the
//! built-in four when there are none. An intent carries one as its
//! `status-<name>` tag. A tag names a status only when the repo defines
//! it; an undefined tag is not read. Flags say what a status means to
//! `next`, goal runs and the `done` count.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The events a status's `on` table may name: what ktb sees today.
pub const EVENTS: [&str; 7] = [
    "planned",
    "committed",
    "checks-cited",
    "built",
    "deps-done",
    "slice-closed",
    "task-stopped",
];

use crate::config::Config;

/// One `[[status]]` table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    /// `[a-z0-9-]`: the tag (`status-<name>`), `--state` and the import key.
    pub name: String,
    /// For people; the name when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Other words `--state` and import accept for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Finished: never next, its dependents may start, counted done.
    #[serde(default, skip_serializing_if = "is_false")]
    pub done: bool,
    /// Being worked on: `next` resumes it before starting another.
    #[serde(default, skip_serializing_if = "is_false")]
    pub active: bool,
    /// False: `next` never offers it and a goal run stops at it (held).
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub next: bool,
    /// Moves out of it: event -> the status an intent moves to when a ktb
    /// command sees that event ([`EVENTS`]). Order-preserving: the first
    /// event in table order matters later.
    #[serde(default, with = "on_table", skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<(String, String)>,
}

/// The `on` inline table, read and written in its own order (the first
/// event in table order matters later); a `Vec` of pairs, not a map.
mod on_table {
    use serde::de::{MapAccess, Visitor};
    use serde::ser::SerializeMap;
    use serde::{Deserializer, Serializer};
    use std::fmt;

    pub fn serialize<S: Serializer>(v: &[(String, String)], s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(v.len()))?;
        for (e, t) in v {
            m.serialize_entry(e, t)?;
        }
        m.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, String)>, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Vec<(String, String)>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a table of event = status")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some((k, v)) = a.next_entry::<String, String>()? {
                    out.push((k, v));
                }
                Ok(out)
            }
        }
        d.deserialize_map(V)
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_true(b: &bool) -> bool {
    *b
}
fn yes() -> bool {
    true
}

impl Status {
    fn new(name: &str, done: bool, active: bool, next: bool) -> Status {
        Status {
            name: name.into(),
            label: String::new(),
            description: String::new(),
            aliases: Vec::new(),
            done,
            active,
            next,
            on: Vec::new(),
        }
    }
}

/// A word as a status key: lower case, spaces and underscores as dashes.
pub fn status_word(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '_' || c == '-')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

/// A repo's statuses, in column order.
#[derive(Clone, Debug, PartialEq)]
pub struct Statuses {
    pub list: Vec<Status>,
    /// The repo defines `[[status]]`; false for the built-in four.
    pub custom: bool,
}

impl Default for Statuses {
    fn default() -> Self {
        Statuses {
            list: vec![
                Status::new("open", false, false, true),
                Status::new("in-progress", false, true, true),
                Status::new("on-hold", false, false, false),
                Status::new("done", true, false, true),
            ],
            custom: false,
        }
    }
}

impl Statuses {
    pub fn of(cfg: &Config) -> Statuses {
        if cfg.statuses.is_empty() {
            Statuses::default()
        } else {
            Statuses {
                list: cfg.statuses.clone(),
                custom: true,
            }
        }
    }

    /// The statuses `ktesio.toml` at `root` defines; the built-in four when
    /// it has none or cannot be read (the command that reads the config
    /// reports why).
    pub fn load(root: &Path) -> Statuses {
        Config::load(root)
            .map(|c| Statuses::of(&c))
            .unwrap_or_default()
    }

    /// As [`Statuses::load`], but a `ktesio.toml` that can't be read or is
    /// invalid is an error, not the built-in four: commands that write
    /// moves use it, so a broken table is reported instead of read as one
    /// without moves. No file at all is the built-in four.
    pub fn try_load(root: &Path) -> crate::error::Result<Statuses> {
        if !root.join(crate::config::CONFIG_FILE).exists() {
            return Ok(Statuses::default());
        }
        Config::load(root).map(|c| Statuses::of(&c))
    }

    pub fn get(&self, name: &str) -> Option<&Status> {
        self.list.iter().find(|s| s.name == name)
    }

    /// The status a word names: a name, else an alias, compared as
    /// [`status_word`]s.
    pub fn resolve(&self, word: &str) -> Option<&Status> {
        let w = status_word(word);
        self.get(&w).or_else(|| {
            self.list
                .iter()
                .find(|s| s.aliases.iter().any(|a| status_word(a) == w))
        })
    }

    pub fn names(&self) -> Vec<&str> {
        self.list.iter().map(|s| s.name.as_str()).collect()
    }

    /// The defined statuses an intent's tags name, in tag order.
    pub fn of_tags<'a>(&'a self, tags: &'a [String]) -> impl Iterator<Item = &'a Status> + 'a {
        tags.iter()
            .filter_map(|t| t.strip_prefix("status-"))
            .filter_map(|w| self.get(w))
    }

    /// An intent's flags from its defined status tags: done or active when
    /// any is, held (`next = false`) when any is.
    pub fn flags(&self, tags: &[String]) -> (bool, bool, bool) {
        let (mut done, mut active, mut next) = (false, false, true);
        for s in self.of_tags(tags) {
            done |= s.done;
            active |= s.active;
            next &= s.next;
        }
        (done, active, next)
    }

    /// The status words of an intent's tags that name no defined status. A
    /// mark that its source dropped it (`status-superseded`) is left out:
    /// `check` names it as `dropped`, and a decision settles it.
    pub fn undefined<'a>(&self, tags: &'a [String]) -> Vec<&'a str> {
        tags.iter()
            .filter_map(|t| t.strip_prefix("status-"))
            .filter(|w| self.get(w).is_none() && !crate::util::status_dropped(w))
            .collect()
    }

    /// The words `--state` takes, for messages: names, then aliases.
    pub fn takes(&self) -> String {
        let aliases: Vec<String> = self
            .list
            .iter()
            .flat_map(|s| s.aliases.iter().map(move |a| format!("{a} ({})", s.name)))
            .collect();
        let mut s = self.names().join(", ");
        if !aliases.is_empty() {
            s.push_str(&format!("; aliases {}", aliases.join(", ")));
        }
        s
    }
}

/// Why a `[[status]]` list is refused: the first problem, naming the status.
pub fn validate(list: &[Status]) -> std::result::Result<(), String> {
    let mut seen: Vec<(String, &str)> = Vec::new();
    for s in list {
        if !is_name(&s.name) {
            return Err(format!(
                "[[status]] name {:?}: use a-z, 0-9 and inner dashes",
                s.name
            ));
        }
        if crate::util::status_dropped(&s.name) {
            return Err(format!(
                "[[status]] {}: that word marks a dropped record; supersede such an intent with a decision instead",
                s.name
            ));
        }
        if s.done && (s.active || !s.next) {
            return Err(format!(
                "[[status]] {}: a done status can't also be active or next = false",
                s.name
            ));
        }
        let words = std::iter::once(s.name.clone()).chain(s.aliases.iter().map(|a| status_word(a)));
        for w in words {
            if w.is_empty() {
                return Err(format!("[[status]] {}: an alias is empty", s.name));
            }
            if w != s.name && crate::util::status_dropped(&w) {
                return Err(format!(
                    "[[status]] {}: alias {w:?} marks a dropped record; supersede such an intent with a decision instead",
                    s.name
                ));
            }
            if let Some((_, other)) = seen.iter().find(|(x, _)| *x == w) {
                return Err(format!(
                    "[[status]] {}: {w:?} already names status {other}",
                    s.name
                ));
            }
            seen.push((w, s.name.as_str()));
        }
    }
    // Moves: known events, defined targets, never from done to not done,
    // and no cycle.
    let get = |n: &str| list.iter().find(|s| s.name == n);
    for s in list {
        for (e, to) in &s.on {
            if !EVENTS.contains(&e.as_str()) {
                return Err(format!(
                    "[[status]] {}: on {e:?} is no event; events are {}",
                    s.name,
                    EVENTS.join(", ")
                ));
            }
            let Some(t) = get(to) else {
                return Err(format!(
                    "[[status]] {}: on {e} moves to {to:?}, which is no status",
                    s.name
                ));
            };
            if t.name == s.name {
                return Err(format!("[[status]] {}: on {e} moves to itself", s.name));
            }
            if s.done && !t.done {
                return Err(format!(
                    "[[status]] {}: on {e} moves finished work back to {to}; only a person does that",
                    s.name
                ));
            }
        }
    }
    for s in list {
        let mut seen: Vec<&str> = Vec::new();
        let mut todo: Vec<&str> = s.on.iter().map(|(_, t)| t.as_str()).collect();
        while let Some(n) = todo.pop() {
            if n == s.name {
                return Err(format!(
                    "[[status]] {}: its moves lead back to it, a cycle",
                    s.name
                ));
            }
            if !seen.contains(&n) {
                seen.push(n);
                if let Some(t) = get(n) {
                    todo.extend(t.on.iter().map(|(_, x)| x.as_str()));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first event listed wins, so the table's order must last.
    #[test]
    fn moves_keep_the_order_they_are_listed_in() {
        let t = "[[status]]\nname = \"a\"\non = { slice-closed = \"b\", committed = \"c\", built = \"b\" }\n";
        let c: Config = toml::from_str(t).unwrap();
        let on: Vec<&str> = c.statuses[0].on.iter().map(|(e, _)| e.as_str()).collect();
        assert_eq!(on, ["slice-closed", "committed", "built"]);
    }

    #[test]
    fn words_and_resolution() {
        assert_eq!(status_word(" Ready for_Dev "), "ready-for-dev");
        let mut s = Statuses::default();
        s.list[1].aliases.push("WIP".into());
        assert_eq!(s.resolve("wip").unwrap().name, "in-progress");
        assert_eq!(s.resolve("In Progress").unwrap().name, "in-progress");
        assert!(s.resolve("review").is_none());
        let tags = vec![
            "status-on-hold".to_string(),
            "status-review".to_string(),
            "status-superseded".to_string(),
        ];
        assert_eq!(s.flags(&tags), (false, false, false));
        assert_eq!(s.undefined(&tags), ["review"]);
    }

    #[test]
    fn validation_names_the_status() {
        let mut a = Status::new("review", false, false, true);
        assert!(validate(std::slice::from_ref(&a)).is_ok());
        a.aliases.push("open".into());
        let b = Status::new("open", false, false, true);
        let e = validate(&[a, b]).unwrap_err();
        assert!(e.contains("open") && e.contains("review"), "{e}");
        let e = validate(&[Status::new("Review", false, false, true)]).unwrap_err();
        assert!(e.contains("Review"), "{e}");
        assert!(validate(&[Status::new("merged", true, true, true)]).is_err());
        let mut a = Status::new("a", false, false, true);
        let mut b = Status::new("b", false, false, true);
        a.on.push(("built".into(), "b".into()));
        assert!(validate(&[a.clone(), b.clone()]).is_ok());
        b.on.push(("task-stopped".into(), "a".into()));
        let e = validate(&[a.clone(), b.clone()]).unwrap_err();
        assert!(e.contains("cycle") && e.contains("[[status]] a"), "{e}");
        b.on.clear();
        a.on.push(("lunch".into(), "b".into()));
        assert!(
            validate(&[a.clone(), b.clone()])
                .unwrap_err()
                .contains("lunch")
        );
        assert!(validate(&[Status::new("cancelled", false, false, true)]).is_err());
        let mut d = Status::new("done", true, false, true);
        d.aliases.push("Cancelled".into());
        assert!(validate(&[d]).unwrap_err().contains("cancelled"));
    }
}
