"""One benchmark figure as a line a machine can read."""
import json, os


def bench(name, value, unit):
    """Print `BENCH {"name", "value", "unit"}` and, when BENCH_OUT names a
    file, append the same JSON to it as one line."""
    line = json.dumps({"name": name, "value": round(value, 3), "unit": unit})
    print(f"BENCH {line}")
    if os.environ.get("BENCH_OUT"):
        with open(os.environ["BENCH_OUT"], "a", encoding="utf-8") as f:
            f.write(line + "\n")
