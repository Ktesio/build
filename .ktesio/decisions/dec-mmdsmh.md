+++
id = "dec-mmdsmh"
kind = "decision"
title = "Merging a version bump to main releases it; the workflow creates the tag"
created = "2026-11-28"
paths = [".github/workflows/release.yml", "docs/content/docs/development.md"]
subject = "release-trigger"
+++

`release.yml` also runs on pushes to main that touch `Cargo.toml` or the workflow, and on Run workflow from main. When the workspace version has no `vX.Y.Z` tag yet, it releases: same builds and checks as a tag push, and `gh release create --target <sha>` makes the tag on the commit that was built. When the tag exists, it stops after the meta job. So the reviewed and merged `chore: release` PR is the release gate and nothing has to run on a laptop; cloud agent sessions can't push tags. Pushing a tag by hand still works. The created tag is lightweight and unsigned; once the public ruleset protects `v*` tags, GitHub Actions needs a bypass for it.
