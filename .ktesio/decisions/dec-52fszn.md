+++
id = "dec-52fszn"
kind = "decision"
title = "Explain copy review with path rules and literal JSX text changes"
created = "2026-12-22"
links = ["implements:int-xjap1d", "depends_on:dec-2ghssd"]
paths = ["crates/ktesio-verify/src/quiet.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-copy-triggers"
+++

Keep the existing UX and copy gate for all non-quiet UI paths, including tests. Give each path a reason in review.copy_triggers. Compare literal JSX text nodes using the existing bounded parser and the same HEAD blobs used to exclude comments. Parsing can strengthen the explanation only. A path rule covers callbacks, dynamic text and uncertain inputs. Do not copy source snippets into the reply or infer what rendered at runtime.
