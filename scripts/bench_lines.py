"""One benchmark figure as a line a machine can read."""
import json, os, sys


def bench(name, value, unit):
    """Print `BENCH {"name", "value", "unit"}`, the name after the script's,
    and, when BENCH_OUT names a file, append the same JSON to it as one line.
    CI shows that file and keeps it; bench-trend.py reads it."""
    script = os.path.basename(sys.argv[0]).removesuffix(".py")
    line = json.dumps({"name": f"{script}: {name}", "value": round(value, 3), "unit": unit})
    print(f"BENCH {line}")
    if os.environ.get("BENCH_OUT"):
        with open(os.environ["BENCH_OUT"], "a", encoding="utf-8") as f:
            f.write(line + "\n")
