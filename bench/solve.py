"""A stand-in host for the benchmark: copies the reference solution for the
task Ktesio hands it (KTESIO_TASK_IDX) into the working tree. Zero tokens;
used to test the harness and the run loop in CI.

BENCH_FAIL_FIRST=1 makes the first attempt at every task do nothing, so the
retry path runs; BENCH_FAIL_TIER=fast makes every attempt at that tier do
nothing, so escalation runs."""
import os
import shutil
import sys

fixture = sys.argv[1]
idx = os.environ["KTESIO_TASK_IDX"]
tier = os.environ.get("KTESIO_TIER", "")
sys.stdin.read()
seen = os.path.join(".git", f"bench-seen-{idx}")
first = not os.path.exists(seen)
open(seen, "w").close()
if (os.environ.get("BENCH_FAIL_FIRST") and first) or os.environ.get("BENCH_FAIL_TIER") == tier:
    print("did nothing on purpose")
    sys.exit(0)
src = os.path.join(fixture, "solution", idx)
for root, _, files in os.walk(src):
    for f in files:
        rel = os.path.relpath(os.path.join(root, f), src)
        os.makedirs(os.path.dirname(rel) or ".", exist_ok=True)
        shutil.copyfile(os.path.join(root, f), rel)
print(f"copied solution {idx}")
