//! Records a newer `ktb` wrote. `Meta` refuses a field it does not know, so
//! a typo is an error. But in a repo a newer `ktb` set up, an unknown field
//! or kind is more likely its own, and skipping the record would bring back
//! what it supersedes. There it is read without the part this build does
//! not know, and never written back, which would lose that part.

use toml::{Table, Value};

use crate::record::{Kind, Meta, RELS, rules, split, well_formed};
use crate::{Error, printable};

/// The front matter keys of [`Meta`]. A test holds it to the struct.
const FIELDS: [&str; 15] = [
    "id",
    "kind",
    "title",
    "created",
    "links",
    "supersedes",
    "paths",
    "tags",
    "subject",
    "source",
    "ref",
    "check",
    "severity",
    "confidence",
    "leash",
];

/// A record's text read without what this build does not know: its meta
/// ([`Kind::Unknown`] for a kind of no name here), its body, and what was
/// not known, each as a few words. `None` when it holds nothing unknown, or
/// is not valid besides that.
pub(crate) fn read(text: &str) -> Option<(Meta, String, Vec<String>)> {
    let text = text.replace("\r\n", "\n");
    let (front, body) = split(&text).ok()?;
    let mut front: Table = front.parse().ok()?;
    let mut unknown = Vec::new();
    let mut note = |what: &str, name: &str| {
        let name = printable(name).replace(['\n', '\t'], " ");
        let name: String = name.chars().take(60).collect();
        unknown.push(format!("{what} `{name}`"));
    };
    let kind = front.get("kind")?.as_str()?.to_string();
    let known = Kind::parse(&kind).is_some();
    if !known {
        note("kind", &kind);
        // Any kind, so that the rest reads; set below.
        front.insert("kind".into(), Value::String(Kind::Intent.as_str().into()));
    }
    front.retain(|k, _| {
        let keep = FIELDS.contains(&k);
        if !keep {
            note("field", k);
        }
        keep
    });
    let mut meta: Meta = front.try_into().ok()?;
    if !known {
        meta.kind = Kind::Unknown;
    }
    for l in &meta.links {
        if let Some((rel, id)) = l.split_once(':')
            && (!RELS.contains(&rel) || Kind::from_id(id).is_none())
        {
            note("link", l);
        }
    }
    for s in meta
        .supersedes
        .iter()
        .filter(|s| Kind::from_id(s).is_none())
    {
        note("superseded record", s);
    }
    let body = body.trim().to_string();
    (!unknown.is_empty() && rules(&meta, &body, true).is_ok()).then_some((meta, body, unknown))
}

/// Whether `id` names a record of a kind this build does not have. A record
/// with such a link loads only where a newer `ktb` set the repo up.
pub fn foreign_id(id: &str) -> bool {
    well_formed(id) && Kind::from_id(id).is_none()
}

/// The error of a record this build cannot read, where no stamp names a
/// newer `ktb`: an unknown field or kind may still be one's.
pub(crate) fn hint(e: Error) -> Error {
    let m = e.msg();
    if m.starts_with("unknown field `") || m.starts_with("unknown variant `") {
        return Error::usage(format!(
            "{m}; a newer ktb than this one ({}) may have written it: if so, run `ktb update`",
            crate::VERSION
        ));
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEC: &str = "id = \"dec-aaaaaa\"\nkind = \"decision\"\ntitle = \"T\"\n";

    fn file(front: &str) -> String {
        format!("+++\n{front}+++\n\nWhy.\n")
    }

    /// serde names every field it expects: the list here is that one.
    #[test]
    fn fields_are_metas() {
        let e = crate::parse(&file("zzz = 1\n")).unwrap_err();
        let want: Vec<String> = FIELDS.iter().map(|f| format!("`{f}`")).collect();
        assert!(
            e.msg()
                .ends_with(&format!("expected one of {}", want.join(", "))),
            "{e}"
        );
    }

    /// int-755psf#ac11: the unknown parts go, and are named; the rest reads.
    #[test]
    fn unknown_parts_are_left_out_and_named() {
        let (m, b, unknown) = read(&file(&format!(
            "{DEC}supersedes = [\"dec-bbbbbb\", \"pln-cccccc\"]\nlinks = [\"implements:int-aaaaaa\", \"blocks:pln-aaaaaa\"]\nreview_by = \"2027-01-01\"\n[owner]\nname = \"x\"\n"
        )))
        .unwrap();
        assert_eq!((m.kind, b.as_str()), (Kind::Decision, "Why."));
        assert_eq!(m.supersedes, ["dec-bbbbbb", "pln-cccccc"]);
        assert_eq!(m.links, ["implements:int-aaaaaa", "blocks:pln-aaaaaa"]);
        assert_eq!(
            unknown,
            [
                "field `owner`",
                "field `review_by`",
                "link `blocks:pln-aaaaaa`",
                "superseded record `pln-cccccc`"
            ]
        );
        let (m, _, unknown) = read(&file(
            "id = \"pln-aaaaaa\"\nkind = \"plan\"\ntitle = \"T\"\nconfidence = 0.5\n",
        ))
        .unwrap();
        assert_eq!(m.kind, Kind::Unknown);
        assert_eq!(unknown, ["kind `plan`"]);
    }

    /// Only the unknown is forgiven: what this build knows still has to be
    /// right, and a record with nothing unknown is not read here.
    #[test]
    fn known_parts_must_still_be_valid() {
        for front in [
            DEC.to_string(),
            "id = \"dec-aaaaaa\"\nkind = \"decision\"\nnew = 1\n".into(),
            format!("{DEC}new = 1\nlinks = [\"nothing\"]\n"),
            format!("{DEC}new = 1\nlinks = [\"implements:nothing\"]\n"),
            format!("{DEC}new = 1\npaths = [\"../x\"]\n"),
            format!("{DEC}new = 1\nleash = 2\n"),
            format!("{DEC}new = 1\ntags = \"x\"\n"),
            "id = \"../../x\"\nkind = \"plan\"\ntitle = \"T\"\n".into(),
            "kind = 3\n".into(),
        ] {
            assert!(read(&file(&front)).is_none(), "{front}");
        }
        assert!(read("no front matter").is_none());
    }
}
