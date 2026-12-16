#!/usr/bin/env python3
"""Show benchmark figures, and find one that drifted up over main's runs.

The bench scripts append their BENCH lines to the file BENCH_OUT names. CI's
`check` job keeps that file as the artifact `bench` of each run (dec-5zr3bq).

Usage: bench-trend.py show FILE   one run's figures as a Markdown table
       bench-trend.py DIR         DIR/<run id>/bench.jsonl, the last 30 runs:
                                  latest, median of the last 7, median of all
Exit for DIR: 1 when the 7-run median of a time is at least 2 times, or of a
size in MB 1.25 times, the median of all runs. Under 14 runs only shows.
"""
import glob, json, os, statistics, sys

WINDOW, RECENT, ENOUGH = 30, 7, 14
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


def trend(root):
    """Print the table; the names of the figures that rose."""
    # Run ids grow, so they are the order of the runs.
    paths = sorted(glob.glob(os.path.join(root, "*", "bench.jsonl")),
                   key=lambda p: int(os.path.basename(os.path.dirname(p))))[-WINDOW:]
    series = {}
    for p in paths:
        for name, (value, unit) in load(p).items():
            series.setdefault((name, unit), []).append(value)
    rose = []
    print(f"{len(paths)} runs of main.\n\n| Figure | Runs | Latest | Last {RECENT} | All | Rise |")
    print("| --- | --- | --- | --- | --- | --- |")
    for (name, unit), values in series.items():
        recent, every = statistics.median(values[-RECENT:]), statistics.median(values)
        rise = recent / every if every else 1.0
        over = unit in RISE and len(values) >= ENOUGH and rise >= RISE[unit]
        if over:
            rose.append(f"{name}: {every:g} to {recent:g} {unit}, {rise:.2f} times")
        print(f"| {cell(name)} | {len(values)} | {values[-1]:g} {unit} | {recent:g} | {every:g} | "
              f"{rise:.2f}x{' **rose**' if over else ''} |")
    return rose


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "show":
        show(sys.argv[2])
        return 0
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    rose = trend(sys.argv[1])
    for r in rose:
        print(f"rose: {r}", file=sys.stderr)
    return 1 if rose else 0


if __name__ == "__main__":
    sys.exit(main())
