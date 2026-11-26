+++
id = "dec-4c7gnw"
kind = "decision"
title = "One file per record, random ids, derived supersede"
created = "2026-11-26"
+++

Records live at .ktesio/<kind>s/<id>.md with TOML front matter between +++ lines. Ids are <prefix>-<6 base32 chars>, random so branches never collide on merge, and the id alone locates the file (O(1) recall by id). A record is superseded when another lists it in supersedes; the old file is never edited. Record folders are created on first write, since git does not track empty folders.
