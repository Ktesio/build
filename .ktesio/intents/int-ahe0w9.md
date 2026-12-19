+++
id = "int-ahe0w9"
kind = "intent"
title = "Prevent the install scripts from overwriting shims and pinned mise versions"
created = "2026-12-19"
paths = ["docs/static/install.sh", "docs/static/install.ps1"]
+++

A writable ktb on PATH can be a version manager shim or direct pin. Leave managed binaries alone and offer the appropriate update command.

ac1: Test direct versions, shims and custom mise data paths with local fixtures. Refuse before download or replacement and keep ordinary fresh installs and reruns working.
ac2: Exercise Windows replacement failure and preserve the original before changing PowerShell behavior. Use existing shell and Windows CI without new dependencies.
