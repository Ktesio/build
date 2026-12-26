+++
id = "dec-4y2t43"
kind = "decision"
title = "Reconcile work items before repeating an external write"
created = "2026-12-26"
links = ["implements:int-gad63z"]
paths = ["crates/ktesio-cli/src/work_items.rs"]
subject = "work-item-reconciliation"
+++

Use authenticated provider tools behind a common contract. Queue stable work item keys and operations locally before sending. Confirm by reading back. If a reply is lost, reconcile the creation marker before issuing any new write. Preserve human edits. Permit only independent reversible work during an outage.
