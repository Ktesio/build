+++
id = "dec-cbm0h2"
kind = "decision"
title = "Old status tags are renamed only by --map-status; --state restates the live intent of a restated id"
created = "2026-12-04"
links = ["implements:int-qn0s8w"]
paths = ["crates/ktesio-cli/src/restate.rs"]
tags = ["status"]
subject = "status-mapping"
+++

Old status tags are rewritten only by `ktb record intent --map-status [OLD=NEW ...] [--write]`. Without `--write` it writes nothing and lists each pair with the intents it would restate, maps a word that is an alias of a status on its own, and reports the undefined words no pair maps. An intent with a defined status beside an undefined word is left alone. With `--write` it restates exactly the listed intents as `--state` does, without the `state-by-hand` mark, since a rename is not a person's call on the state. Agents pass `--write` only after the person's yes. Defining `[[status]]` rewrites nothing, and in a repo with it `next` names `--map-status` while undefined tags remain.

`--state` takes a defined name or alias and refuses other words with the list. Its `--supersedes` accepts any id in the intent's restate chain and restates the live intent, naming the id given in `resolved_from`; a chain a decision ends, or one that forks into parts, is refused with the ids.

Why: a CI step or a tracker such as Fibery keeps the id it saw last, and a repo that adopts statuses has hundreds of `status-open` tags to rename at once.

Not chosen: rewriting tags on config load or on import (records would change without anyone asking).
