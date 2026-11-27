# Security policy

## Supported versions

Ktesio Build is before 1.0. Security fixes land in the newest release, and in the newest pre-release when one is ahead of it. Please upgrade to get a fix; older versions are not patched.

## Reporting a vulnerability

Report it privately through GitHub: open the [Security tab](https://github.com/Ktesio/build/security) and choose **Report a vulnerability**, or go straight to [the form](https://github.com/Ktesio/build/security/advisories/new). Only the maintainers see the report. Please don't open a public issue, discussion or pull request for it.

Include what you can of:

- the version (`ktesio --version`), operating system and host (Claude Code, Codex, ...);
- what an attacker controls, such as a cloned repo, a record, a tool call or a model reply;
- steps or a small repo that reproduces it;
- the impact you see.

## What happens next

- We acknowledge the report within 3 working days.
- We confirm or rule it out, and agree a disclosure date with you, within 10 working days.
- We fix it in a private fork, publish a release, and then publish the advisory with a CVE when one applies.
- You are credited in the advisory unless you ask us not to.

## What is in scope

Ktesio Build runs on your machine with your permissions. Some of what it does is by design:

- `verify` and `run` execute your repo's test commands, the `commands` in `ktesio.toml` and the `check` of each control record. A cloned repo's `ktesio.toml` and `.ktesio/` deserve the same trust as its build scripts.
- `run` starts the host CLIs you configured (Claude Code, Codex, ...), which then act with their own permissions.

A report is in scope when Ktesio Build does more than that. For example: running a command it was not configured to run, writing outside the repo or the Ktesio Build cache, leaking file contents or secrets into a context pack, tool reply or shared `.ktesio/learned/` file that should not hold them, or a crash or hang from a crafted file or MCP message.

## Verifying release binaries

Each release lists a `SHA256SUMS` file. Check a download with:

```sh
sha256sum -c SHA256SUMS --ignore-missing     # or: shasum -a 256 -c SHA256SUMS
```

Releases also carry build provenance. With the GitHub CLI:

```sh
gh attestation verify ktesio-v0.1.0-x86_64-unknown-linux-gnu.tar.gz --repo Ktesio/build
```
