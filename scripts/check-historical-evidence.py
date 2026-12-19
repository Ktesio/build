#!/usr/bin/env python3
"""Check the December audit offline in a checkout with full Git history."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DOCS = "docs/content/docs"
FIX = "d225308d"


def contains(source, *terms):
    for term in terms:
        if term not in source:
            raise AssertionError(f"missing evidence: {term}")


def section(page, heading):
    return page.split(f"## {heading}\n", 1)[1].split("\n## ", 1)[0]


def audit(git):
    def page(name, rev=FIX):
        return git("show", f"{rev}:{DOCS}/{name}.md")

    # int-p8efsw#ac1
    files = git("ls-tree", "-r", "--name-only", FIX, "--", "README.md",
                "docs/content", "docs/data", "docs/templates")
    for path in files.splitlines():
        if "eight skills" in git("show", f"{FIX}:{path}").lower():
            raise AssertionError(path)
    skills = tomllib.loads(git("show", f"{FIX}:docs/data/facts.toml"))["surface"]["skills"]
    if len(set(skills)) != 9 or "ktb-pivot" not in skills:
        raise AssertionError(skills)

    # int-p8efsw#ac2
    planning = page("planning")
    contains(section(planning, "Change direction mid-build"), "`ktb-pivot`")
    for name in ("getting-started", "how-it-works"):
        contains(page(name), "(@/docs/planning.md#change-direction-mid-build)")

    # int-p8efsw#ac3 — check each claim on the page that owns it.
    def current(name):
        return (ROOT / DOCS / f"{name}.md").read_text()

    for read in (page, current):
        agents = read("agents")
        for heading in ("Plan output", "Verify output"):
            contains(section(agents, heading), "`moved`", "`slice_intent`")
        plan = read("planning")
        contains(section(plan, "Checks are vetted, not run"), "coverage threshold")
        contains(section(plan, "Re-planning"), "slice is stranded",
                 "A re-plan that names another intent is refused")
        contains(section(plan, "Close a slice"), "already reverted", "A refused revert")
        contains(section(read("status"), "What status --left lists"),
                 "`left.slice`", "`planned`, `stopped`")
        contains(section(read("verification"), "Reject and revert"),
                 "reverts every commit", "uncommitted changes to tracked files",
                 "revert, cherry-pick, merge or rebase", "Commit or stash",
                 "ignored local file", "`git revert` command to run by hand")

    contains(page("budgets"), "`wasted_share`", "ktb plan --close SLICE --revert SHA")
    print(f"Historical #292 ({FIX}): OPEN — Budgets omitted close refusal rules")
    contains(section(current("budgets"), "What digest reports"),
             "`wasted_share`", "`ktb plan --close SLICE --revert SHA`",
             "`ktb reject ASM --revert`", "only the named commits", "every commit",
             "already reverted", "does not close the slice", "preserve the records", "no revert commit",
             "Neither command reverts merge commits", "ignored files", "uncommitted changes to tracked files",
             "revert, cherry-pick, merge or rebase", "Commit or stash",
             "(@/docs/planning.md#back-out-what-a-slice-committed)",
             "(@/docs/verification.md#reject-and-revert)")
    print("Current docs: PASS — reply fields, warnings and rollback refusals")

    # int-p8efsw#ac4
    search = page("search")
    bench = git("show", f"{FIX}:scripts/bench-recall.py")
    # Follow the two dated decisions replaced when the benchmark was pinned.
    def decision(rid):
        text = git("show", f"ee6e4422:.ktesio/decisions/{rid}.md")
        return tomllib.loads(text.split("+++", 2)[1])

    [second] = decision("dec-6stnxt")["supersedes"]
    [first] = decision(second)["supersedes"]
    for rid, date, floor in [(first, "2026-12-08", "86%"), (second, "2026-12-11", "84%")]:
        record = decision(rid)
        if record["created"] != date or record["id"] != rid:
            raise AssertionError(f"mismatched decision at {date}")
        contains(record["title"], f"Recall hit@5 floor is {floor}")
    for source in (search, bench):
        contains(source, "2026-12-08", "OpenCode", "51 of 58", first,
                 "2026-12-11", "49 of 58", second)
    contains(search, "88% to 86%", "fifth place to sixth", "86% to 84%", "fifth place to ninth")
    contains(bench, "floor moves to 86%", "floor moves to 84%", "rank 5 moved to rank 9")

    # int-07akh7#ac4 — post-review release medians, user + system CPU.
    cpu = " ".join(git("show", "-s", "--format=%B", "fa2b3304").split())
    contains(cpu, "Medians of user+sys CPU", "CPU after the review, release builds",
             "15 interleaved runs, medians", "`recall --text` 75.8 → 59.0 ms",
             "`check` 153.8 → 150.0 ms", "`digest` 204.7 → 174.9 ms")

    # int-mga244#ac2 — default-model rows, before corpus pinning.
    rev = "0cd51527"
    contains(git("show", f"{rev}:scripts/bench-recall.py"), '"recall": {1: 0.62, 5: 0.86}')
    contains(git("show", "-s", "--format=%B", rev),
             "| main (v0.0.29) | 62% | 74% | 86% | 0.712 | 86% |",
             "| this PR | 67% | 81% | 86% | 0.746 | 86% |")
    contains(git("show", f"{rev}:.ktesio/decisions/dec-haw8kc.md"),
             "Hit@1 gains three questions", "Pack hit@5 stays 86%", "50 of 58")
    pin = json.loads(git("show", "ee6e4422:scripts/bench-recall.json"))["corpus"]
    contains(pin, "37a6724c")

    # int-66hah2#ac4 — #295 described both groups but omitted two field labels.
    for name in ("records", "cli", "agents"):
        contains(page(name, "d2e73709"), "`built_on`", "cite", "paths")
        paragraph = next(p for p in current(name).split("\n\n") if "`built_on`" in p)
        contains(paragraph, "`commits` lists commits that touch the decision's paths and cite it",
                 "`path_only` counts commits that touch those paths without citing it")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as home:
        def git(*args):
            return subprocess.check_output(
                ["git", "-c", "commit.gpgSign=false", *args], cwd=ROOT, text=True,
                env=dict(HOME=home, PATH=os.environ["PATH"], GIT_CONFIG_NOSYSTEM="1",
                         GIT_CONFIG_GLOBAL=os.devnull, GIT_NO_LAZY_FETCH="1"),
            )

        audit(git)
    print("Historical evidence checked")
