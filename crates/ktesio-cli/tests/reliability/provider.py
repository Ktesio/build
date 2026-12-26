#!/usr/bin/env python3
"""Offline controlled runner fixture, no network or credentials."""
import json
import os
from pathlib import Path
import subprocess
import sys

request = json.load(sys.stdin)
verb = sys.argv[1]
if verb == "execute":
    if Path("failed-deployment").exists():
        sys.exit(1)
    if request["action"] == "verify":
        snap = request["snapshot"]
        subprocess.run([os.environ["TEST_KTB"], "verify", snap["task"]["id"], "--commit"],
                       cwd=snap["root"], env=dict(os.environ, KTESIO_ACTIVE_ACTION=request["id"]),
                       stdout=subprocess.DEVNULL, check=True)
    print(json.dumps(dict(id=request["id"], action=request["action"], target=request["target"],
                          ok=True, evidence="test log")))
    sys.exit()

if Path("offline").exists() or Path("revoked").exists():
    sys.exit(1)
c = request["change"]
database = Path("database")
record = json.loads(database.read_text()) if database.exists() else {}
if verb == "tracker-read":
    if Path("absence").exists():
        record["confirmed_absent"] = c["operation"]
    print(json.dumps(dict(destination=request["destination"], key=c["key"],
                          matches=int(bool(record)), **record)))
elif verb == "tracker-write":
    if Path("reject-write").exists():
        sys.exit(1)
    record.update(id="42", version=str(int(record.get("version", "0")) + 1),
                  operation=c["operation"], event=c["event"], evidence=c["evidence"])
    database.write_text(json.dumps(record))
    if Path("lose-reply").exists():
        sys.exit(1)
    print("{}")
