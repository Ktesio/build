+++
id = "int-vcmm0f"
kind = "intent"
title = "Import leaves a record whose only difference is its hash"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

ac1: When the record import would produce equals the live one at that location (kind, title, body, tags, links) and only the hash differs, the item is `same`: no new record, and the dry run counts it as same.
ac2: A record that differs in anything but the hash (body, title, tags, a link) is still superseded.
ac3: `ktb check` reports no drift for a record that differs only in its hash.
