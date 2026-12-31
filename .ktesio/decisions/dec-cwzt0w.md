+++
id = "dec-cwzt0w"
kind = "decision"
title = "Show changed links for review and keep execution blocked"
created = "2026-12-30"
links = ["implements:int-3qgh60"]
paths = ["crates/ktesio-cli/src/workflow.rs"]
subject = "workflow-links"
+++

Report changed symbolic links with their literal targets for review. Avoid reading referents and reject execution until the change has been reconciled. Treat changed submodules as blockers. An expected installer path does not authorize an arbitrary link.
