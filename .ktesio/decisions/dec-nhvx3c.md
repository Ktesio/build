+++
id = "dec-nhvx3c"
kind = "decision"
title = "Skills live once in .agents/skills, Claude Code gets symlinks"
created = "2026-11-26"
+++

Codex reads .agents/skills/ (and follows symlinks); Claude Code reads only .claude/skills/ and follows a symlinked skill folder. init writes each skill once to .agents/skills/<name>/ and links .claude/skills/<name> to it, copying only where symlinks fail. Checked against both vendors' docs on 2026-11-26.
