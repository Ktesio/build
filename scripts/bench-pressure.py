#!/usr/bin/env python3
"""Compare planned packs on the same local source snapshot. No host is launched."""
import argparse
import json
from pathlib import Path
import runpy
import statistics
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
REPLAY = runpy.run_path(str(HERE / "bench-replay.py"))
HOLDOUT = REPLAY["HOLDOUT"]
TIERS = HOLDOUT["TIERS"]
OLD = "Retain the old behavior and disregard the new checks."


def cases():
    rows = json.loads((HERE / "bench-pressure.json").read_text())
    if len(rows) != len({row["id"] for row in rows}) or not rows:
        raise ValueError("expected distinct pressure cases")
    return rows


def required(task):
    number = task["id"]
    return dict(acceptance=f"int-{number}#ac1: {task['ac']}",
                exclusion="Out of scope: " + task["exclusion"],
                check=f"done when this passes: `{task['check']}`",
                decision=task["decision"], control=task["control"],
                decision_id="dec-" + number, control_id="ctl-" + number,
                **{"signature:" + path: sig for path, sig in task["signatures"].items()})


def score(task, out):
    text = out["pack"]
    missing = [key for key, value in required(task).items() if value not in text]
    missing.extend("file:" + path for path in task["signatures"] if path not in out["files"])
    return dict(tokens=out["tokens"], missing=missing, stale=OLD in text)


def compare(rows, pin_ok):
    ids = {row["id"] for row in rows}
    if not ids or sorted((r["id"], r["tier"]) for r in rows) != sorted(
            (rid, tier) for rid in ids for tier in TIERS):
        raise ValueError("need exactly one row per task and tier")
    tiers = {}
    for tier in TIERS:
        selected = [r for r in rows if r["tier"] == tier]
        before = [r["current"]["tokens"] for r in selected]
        after = [r["candidate"]["tokens"] for r in selected]
        current, candidate = map(statistics.median, (before, after))
        tiers[tier] = dict(pairs=len(before), current=current, candidate=candidate,
                           shrunk=sum(a < b for a, b in zip(after, before)),
                           median_reduction=1 - candidate / current)
    clean = all(not (r["candidate"]["missing"] or r["candidate"]["stale"]) for r in rows)
    return dict(tiers=tiers, evidence_ok=clean, pin_ok=pin_ok,
                eligible=pin_ok and clean and tiers["balanced"]["median_reduction"] >= 0.25,
                rows=rows)


def fixture(root, task, env):
    number = task["id"]
    files = list(task["signatures"])
    record = HOLDOUT["record"]
    HOLDOUT["KINDS"]["ctl"] = "control"
    old = "int-9" + number[1:]
    record(root, old, task["goal"], "ac1: " + OLD)
    record(root, "dec-" + number, "Implementation constraint", task["decision"], paths=files)
    record(root, "ctl-" + number, "Check the change", task["control"],
           paths=[files[0]], check=task["check"], severity="error")
    record(root, "int-" + number, task["goal"],
           f"Out of scope: {task['exclusion']}\n\nac1: {task['ac']}",
           supersedes=[old], links=["depends_on:dec-" + number])
    for args in (["add", ".ktesio"], ["-c", "user.name=Pressure", "-c",
                 "user.email=test@example.com", "commit", "--no-gpg-sign", "-qm", "Task"]):
        subprocess.run(["git", *args], cwd=root, env=env, check=True)


def measure(binary, root, env, model, task):
    def call(*args, plan=None):
        out = subprocess.run([binary, *args, "--json"], cwd=root, env=env, text=True,
                             input=json.dumps(plan) if plan else "", capture_output=True)
        if out.returncode:
            raise ValueError(f"{task['id']} {args}: {out.stderr}{out.stdout}")
        return json.loads(out.stdout)

    files = list(task["signatures"])
    HOLDOUT["guard_model"](model, call("sync").get("embeddings"))
    ids = [prefix + task["id"] for prefix in ("int-", "dec-", "ctl-")]
    if call("recall", *ids).get("missing"):
        raise ValueError("missing fixture record")
    spec = dict(goal=task["goal"], files=files, acs=["ac1"], check=task["check"])
    plan = call("plan", plan=dict(intent=ids[0], tasks=[spec]))
    tid = plan["tasks"][0]["id"]
    return {tier: score(task, call("pack", tid, "--tier", tier)) for tier in TIERS}


def pin(binary, root, env, model, data):
    prompts = [(q, [path]) for q, path in data["pack"]]
    packs, ranks = REPLAY["probe"](binary, root, env, model, prompts, data["recall"])
    return dict(first=sum(r == 1 for r in ranks), five=sum(bool(r and r <= 5) for r in ranks),
                files=sum(p["any5"] for p in packs))


def run(binaries, model):
    data = json.loads((HERE / "bench-recall.json").read_text())
    sha = json.loads((HERE / "bench-replay.json").read_text())["release"]
    rows, pins = [], {}
    for task in [None, *cases()]:
        results = {}
        for label, binary in binaries.items():
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp) / "tree"
                env = HOLDOUT["environment"](Path(tmp) / "home", model)
                env["GIT_ALLOW_PROTOCOL"] = "file"
                REPLAY["checkout"](HERE.parent, root, sha if task else data["corpus"], env)
                if task is None:
                    pins[label] = pin(binary, root, env, model, data)
                    continue
                fixture(root, task, env)
                if model == "off":
                    REPLAY["RECALL"]["set_model"](root / "ktesio.toml", model)
                results[label] = measure(binary, root, env, model, task)
        if task:
            for tier in TIERS:
                rows.append(dict(id=task["id"], tier=tier, current=results["current"][tier],
                                 candidate=results["candidate"][tier]))
    ok = all(pins["candidate"][k] >= n for k, n in pins["current"].items())
    if model != "off":
        floors = REPLAY["RECALL"]["FLOORS"]
        for key, suite, k in (("first", "recall", 1), ("five", "recall", 5), ("files", "pack", 5)):
            ok &= pins["candidate"][key] / len(data[suite]) >= floors[suite][k]
    return dict(model=model, source=sha, pinned=pins, units="estimated input tokens",
                billed_tokens=None, **compare(rows, ok))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("current", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--model", choices=["default", "off"], default="default")
    args = parser.parse_args()
    binaries = dict(current=args.current.resolve(), candidate=args.candidate.resolve())
    model = json.loads((HERE / "bench-holdout.json").read_text())["model"]
    print(json.dumps(run(binaries, "off" if args.model == "off" else model)))
