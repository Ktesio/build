+++
id = "dec-182tcq"
kind = "decision"
title = "Refuse Git whitespace errors before saving a new record body"
created = "2026-12-19"
links = ["implements:int-y5jzbb"]
paths = ["crates/ktesio-model/src/ops.rs"]
tags = ["records"]
subject = "record-whitespace"
+++

Check new author input at the shared record entry point after duplicate detection. Report the first offending body line without quoting it. Trailing spaces can be a hard break and indentation can be literal code, so let the author resubmit instead of rewriting their Markdown. A backslash can express a hard break. No record ID exists for a refused write. Keep status copies, imported sources and already stored records intact. This is a check for the default trailing whitespace and space-before-tab rules, independent of user Git configuration.
