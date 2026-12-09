+++
id = "dec-702tqp"
kind = "decision"
title = "OpenCode subagents row stays partial while plan runs its tasks inline"
created = "2026-12-09"
supersedes = ["asm-6cskx2"]
paths = ["crates/ktesio-hosts/src/caps.rs"]
+++

caps.rs keeps OpenCode subagents Partial; run_for runs non-claude/codex hosts inline

caps_routing requires a host that plan runs inline (ktesio_guard::run_for) not to claim subagents Yes. OpenCode runs inline, so its subagents row is Partial with the Copilot/ZCode wording, though the task asked for Yes. Flips to Yes when plan dispatches the .opencode/agents/ktb-* agents.
