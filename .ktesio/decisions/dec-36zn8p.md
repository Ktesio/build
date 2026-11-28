+++
id = "dec-36zn8p"
kind = "decision"
title = "Release notes come from the version's CHANGELOG.md section"
created = "2026-11-28"
paths = ["CHANGELOG.md", ".github/workflows/release.yml", "scripts/release-notes.sh"]
subject = "release-notes"
+++

Each release's GitHub notes are its `## [X.Y.Z] - date` section in CHANGELOG.md (Keep a Changelog), printed by `scripts/release-notes.sh`, instead of `gh release create --generate-notes`. Generated notes list every PR title since the previous tag, and with no tag before v0.0.2 that is the whole history; a hand-written section says what changed for users, and the same text lives in the repo. The release workflow's meta job checks the section exists before any build, and `tests/release.rs` checks it for the workspace version, so a release can't ship without notes.
