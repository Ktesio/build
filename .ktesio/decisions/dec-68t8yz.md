+++
id = "dec-68t8yz"
kind = "decision"
title = "Installers leave shims and mise pins to their manager and restore failed Windows replacements"
created = "2026-12-19"
links = ["implements:int-ahe0w9", "depends_on:dec-b06zsd", "depends_on:dec-rn4tt0"]
paths = ["docs/static/install.sh", "docs/static/install.ps1", "scripts/test-install.sh", "scripts/test-install.ps1"]
tags = ["update"]
subject = "install-managed-paths"
+++

Check the ktb on PATH and the binary destination before fetching a release. A shim may point outside shims and a link may point into a pin. Check the path itself as well as link targets without starting ktb or mise. Recognize mise/installs and mise/shims and their equivalents under MISE_DATA_DIR. Tell users to change the pin and run mise install. For other shims, leave the update to the version manager that owns them. Writability alone cannot identify a standalone install.

On Windows, copy to a temporary file beside ktb.exe before renaming a running executable aside. If the final rename fails, restore the original. Use unique names so a previous backup survives.
