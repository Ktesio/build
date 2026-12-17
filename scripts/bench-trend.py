#!/usr/bin/env python3
"""Show benchmark figures, and find one that drifted up over main's runs.

The bench scripts append their BENCH lines to the file BENCH_OUT names. CI's
`check` job keeps that file as the artifact `bench` of each run (dec-5zr3bq).

Usage: bench-trend.py show FILE  one run's figures as a Markdown table
       bench-trend.py pick DIR   the ids of the runs to compare, from
                                 DIR/runs.json (`gh run list --json
                                 databaseId,createdAt`)
       bench-trend.py DIR        compare them: DIR/<run id>/bench.jsonl
The median of the last 7 runs is held against the median of a baseline: the
last run of each day, from 7 to 60 days before the newest run. Days and not a
count of runs, because main gets from none to 47 runs a day and the job looks once
a week: the baseline has to be older than the last look.
Exit for DIR: 1 when that rise is at least 2 times for a time, or 1.25 times
for a size in MB. With under 7 days in the baseline it only shows.
"""
import json, os, statistics, sys
from datetime import datetime, timedelta

RECENT, ENOUGH = 7, 7  # runs, and days in the baseline
NEAR, FAR = timedelta(days=7), timedelta(days=60)
# Times double between hosted runners on the same code (dec-ghxnrr: 5.3 to 10.5
# ms); sizes do not. Other units have an exact cap or a floor of their own.
RISE = {"ms": 2.0, "MB": 1.25}


def load(path):
    """{name: (value, unit)} of one run; a figure printed twice keeps the last."""
    with open(path, encoding="utf-8") as f:
        rows = [json.loads(line) for line in f if line.strip()]
    return {r["name"]: (r["value"], r["unit"]) for r in rows}


def show(path):
    figures = load(path) if os.path.exists(path) else {}
    print("| Figure | Value |\n| --- | --- |")
    for name, (value, unit) in figures.items():
        print(f"| {cell(name)} | {value:g} {unit} |")


def cell(name):
    return name.replace("<", "&lt;").replace("|", "\\|")


def pick(root):
    """(ids of the baseline's runs, ids of the last runs), oldest first."""
    with open(os.path.join(root, "runs.json"), encoding="utf-8") as f:
        runs = sorted((datetime.fromisoformat(r["createdAt"].replace("Z", "+00:00")), r["databaseId"])
                      for r in json.load(f))
    last = runs[-RECENT:]
    days = {at.date(): run for at, run in runs[:-RECENT] if NEAR <= last[-1][0] - at <= FAR}
    return list(days.values()), [run for _, run in last]


def trend(root):
    """Print the table; the names of the figures that rose."""
    series, kept = {}, 0  # (name, unit) -> (values of the baseline, of the last runs)
    for part, ids in enumerate(pick(root)):
        for path in (os.path.join(root, str(i), "bench.jsonl") for i in ids):
            if not os.path.exists(path):
                continue  # from before CI kept figures
            kept += 1
            for name, (value, unit) in load(path).items():
                series.setdefault((name, unit), ([], []))[part].append(value)
    rose = []
    print(f"{kept} runs of main.\n\n| Figure | Runs | Latest | Last {RECENT} | Before | Rise |")
    print("| --- | --- | --- | --- | --- | --- |")
    for (name, unit), (before, last) in series.items():
        if not last:
            continue  # no longer measured
        now = statistics.median(last)
        was = statistics.median(before) if before else None
        rise = now / was if was else 1.0
        over = unit in RISE and len(before) >= ENOUGH and rise >= RISE[unit]
        if over:
            rose.append(f"{name}: {was:g} to {now:g} {unit}, {rise:.2f} times")
        print(f"| {cell(name)} | {len(before) + len(last)} | {last[-1]:g} {unit} | {now:g} | "
              f"{'none' if was is None else f'{was:g}'} | {rise:.2f}x{' **rose**' if over else ''} |")
    return rose


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "show":
        show(sys.argv[2])
        return 0
    if len(sys.argv) == 3 and sys.argv[1] == "pick":
        print(*(i for ids in pick(sys.argv[2]) for i in ids), sep="\n")
        return 0
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    rose = trend(sys.argv[1])
    for r in rose:
        print(f"rose: {r}", file=sys.stderr)
    return 1 if rose else 0


if __name__ == "__main__":
    sys.exit(main())
