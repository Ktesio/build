#!/usr/bin/env python3
"""Independent, report-only retrieval and planned pack holdouts. See dec-ve7aw6."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

from bench_lines import bench

TIERS = ("fast", "balanced", "deep")
KINDS = {"int": "intent", "dec": "decision", "con": "contract", "les": "lesson"}


def guard_model(expected, actual):
    want = "off (off in ktesio.toml)" if expected == "off" else f"on ({expected})"
    if actual != want:
        raise ValueError(f"expected embeddings {want}, got {actual!r}")


def cached_model(spec):
    """Use the same cache lookup as ktesio-embed, before isolating HOME."""
    if os.getenv("KTESIO_HOME"):
        base = Path(os.environ["KTESIO_HOME"])
    elif os.getenv("XDG_CACHE_HOME"):
        base = Path(os.environ["XDG_CACHE_HOME"]) / "ktesio"
    else:
        cache = "Library/Caches" if sys.platform == "darwin" else ".cache"
        base = Path.home() / cache / "ktesio"
    folder = base / "models" / spec.replace("/", "--")
    v2 = folder / "model.kte2"
    return v2 if v2.is_file() else folder / "model.kte"


def environment(home, model):
    home.mkdir()
    if model != "off":
        source = cached_model(model)
        if not source.is_file():
            raise ValueError(f"missing cached {source}, use --model off to disable embeddings")
        dest = home / "models" / source.parent.name
        dest.mkdir(parents=True)
        shutil.copyfile(source, dest / source.name)

    # No inherited Git config, signing, hooks, worktree paths or network fetches.
    env = {k: os.environ[k] for k in ("PATH", "LLVM_PROFILE_FILE") if k in os.environ}
    env.update(HOME=str(home), KTESIO_HOME=str(home), KTESIO_APPS_DIR=str(home / "apps"),
               KTESIO_HF_ENDPOINT="file:///nonexistent", KTESIO_NO_UPDATE_CHECK="1",
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
               GIT_AUTHOR_DATE="2026-01-01T00:00:00Z", GIT_COMMITTER_DATE="2026-01-01T00:00:00Z")
    return env


def record(root, rid, title, body, **meta):
    kind = KINDS[rid[:3]]
    folder = root / ".ktesio" / (kind + "s")
    folder.mkdir(parents=True, exist_ok=True)
    fields = dict(id=rid, kind=kind, title=title, created="2026-01-01", **meta)
    header = "".join(f"{key} = {json.dumps(value)}\n" for key, value in fields.items())
    (folder / f"{rid}.md").write_text(f"+++\n{header}+++\n\n{body}\n", encoding="utf-8")


def module(task, helpers):
    """Give directory scopes enough other signatures to compete for space."""
    path = Path(task["file"])
    if path.suffix == ".rs":
        template = "/// {doc}\npub fn {name}(row: &[u32]) -> u32 {{ row[{i}] }}\n"
    else:
        template = 'def {name}(row):\n    """{doc}"""\n    return row[{i}]\n\n'
    source = template.format(doc=task["doc"], name=task["symbol"], i=0)
    for i in range(1, helpers + 1):
        source += template.format(name=f"{path.stem}_field_{i}", i=i,
                                  doc=f"Read field {i} from the {path.stem} record.")
    return source


def fixture(root, repo, helpers, model, env):
    (root / "src").mkdir(parents=True)
    config = '[index]\nmodel = "off"\n' if model == "off" else ""
    (root / "ktesio.toml").write_text(config, encoding="utf-8")
    for _, rid, title, body in repo["recall"]:
        record(root, rid, title, body)
    for task in repo["tasks"]:
        (root / task["file"]).write_text(module(task, helpers), encoding="utf-8")
        number = task["id"]
        decision = "dec-" + number
        record(root, decision, task["title"] + " policy", task["decision"], paths=[task["file"]])
        prior = []
        if "old" in task:
            prior.append("int-9" + number[1:])
            record(root, prior[0], task["title"], "ac1: " + task["old"])
        body = f"Out of scope: {task['exclusion']}\n\nac1: {task['ac']}"
        record(root, "int-" + number, task["title"], body,
               links=["depends_on:" + decision], supersedes=prior)
    for args in (["init", "-q", "-b", "main"], ["add", "-A"],
                 ["-c", "user.name=Holdout", "-c", "user.email=test@example.com",
                  "commit", "--no-gpg-sign", "-qm", "Fixture"]):
        subprocess.run(["git", *args], cwd=root, env=env, check=True)


def rank(values, expected):
    return values.index(expected) + 1 if expected in values else None


def duplicate_bytes(pack):
    seen = set()
    duplicate = 0
    for line in pack.splitlines():
        line = re.sub(r"^(?:- int-\w+#)?ac\d+:\s*", "", line.strip())
        line = " ".join(line.split())
        if line in seen:
            duplicate += len(line.encode())
        seen.add(line)
    return duplicate


def score(task, out):
    pack = out["pack"]
    symbol = re.escape(task["symbol"])
    return dict(file_rank=rank(out["files"], task["file"]), tokens=out["tokens"],
                duplicate_bytes=duplicate_bytes(pack),
                decision=task["decision"] in pack, exclusion=task["exclusion"] in pack,
                check=f"`{task['check']}`" in pack, acceptance=task["ac"] in pack,
                stale="old" in task and task["old"] in pack,
                symbol=bool(re.search(rf"\b(?:fn|def) {symbol}\(", pack)))


def measure(ktb, model, data):
    recall, tasks = [], []
    with tempfile.TemporaryDirectory(prefix="ktb-holdout-") as tmp:
        env = environment(Path(tmp) / "home", model)
        for language, repo in data["repos"].items():
            root = Path(tmp) / language
            fixture(root, repo, data["helpers_per_module"], model, env)

            def call(*args, plan=None):
                out = subprocess.run([ktb, *args, "--json"], cwd=root, env=env, text=True,
                                     input=json.dumps(plan) if plan else "", capture_output=True)
                if out.returncode:
                    raise ValueError(f"{language} {args}: {out.stderr}{out.stdout}")
                return json.loads(out.stdout)

            guard_model(model, call("sync").get("embeddings"))
            # A broken fixture is not a retrieval miss.
            targets = [row[1] for row in repo["recall"]]
            missing = call("recall", *targets).get("missing")
            if missing:
                raise ValueError(f"{language} missing recall targets: {missing}")
            for question, rid, _, _ in repo["recall"]:
                result = call("recall", "--text", question, "--limit", "10")
                ids = [r["id"] for r in result["records"]]
                recall.append(dict(repo=language, question=question, expected=rid,
                                   rank=rank(ids, rid), top=ids[:3]))
            for task in repo["tasks"]:
                intent = "int-" + task["id"]
                spec = dict(goal=task["goal"], files=task["scope"], check=task["check"], acs=["ac1"])
                plan = call("plan", plan=dict(intent=intent, tasks=[spec]))
                tid = plan["tasks"][0]["id"]
                tiers = {t: score(task, call("pack", tid, "--tier", t)) for t in TIERS}
                tasks.append(dict(repo=language, intent=intent, goal=task["goal"], file=task["file"],
                                  rewritten="old" in task, tiers=tiers))
    return recall, tasks


def summary(report):
    model = report["model"]
    recall, tasks = report["recall"], report["tasks"]
    rewritten = sum(t["rewritten"] for t in tasks)
    print(f"Holdout {report['fixture_sha256']} model {model}")
    for k in (1, 5):
        bench(f"{model} recall hit@{k} of {len(recall)}",
              sum(bool(r["rank"] and r["rank"] <= k) for r in recall), "hits")
    for q in recall:
        if not q["rank"] or q["rank"] > 5:
            print(f"miss {q['question']} expected {q['expected']}, top three {q['top']}")
    required = ("decision", "exclusion", "check", "acceptance", "symbol")
    for tier in TIERS:
        rows = [t["tiers"][tier] for t in tasks]
        name = f"{model} {tier}"
        for key in required:
            bench(f"{name} {key} of {len(rows)}", sum(r[key] for r in rows), "packs")
        bench(f"{name} stale of {rewritten} rewrites", sum(r["stale"] for r in rows), "packs")
        bench(f"{name} file hit@5 of {len(rows)}",
              sum(bool(r["file_rank"] and r["file_rank"] <= 5) for r in rows), "hits")
        bench(f"{name} tokens", sum(r["tokens"] for r in rows), "tokens")
        bench(f"{name} duplicates", sum(r["duplicate_bytes"] for r in rows), "bytes")
        for task, row in zip(tasks, rows):
            missing = [key for key in required if not row[key]]
            print(f"{tier} {task['intent']} {task['file']} rank {row['file_rank']}, "
                  f"{row['tokens']} tokens, {row['duplicate_bytes']} repeated bytes, "
                  f"missing {missing}, stale {row['stale']}")
    bench(f"{model} elapsed", report["elapsed_seconds"], "seconds")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ktb", type=Path)
    parser.add_argument("--model", choices=["default", "off"], default="default")
    parser.add_argument("--json", action="store_true", help="print individual results as one JSON object")
    args = parser.parse_args()
    start = time.perf_counter()
    raw = Path(__file__).with_suffix(".json").read_bytes()
    data = json.loads(raw)
    model = data["model"] if args.model == "default" else "off"
    try:
        recall, tasks = measure(args.ktb.resolve(), model, data)
    except ValueError as err:
        sys.exit(str(err))
    report = dict(model=model, fixture_sha256=hashlib.sha256(raw).hexdigest(),
                  elapsed_seconds=round(time.perf_counter() - start, 3), recall=recall, tasks=tasks)
    if args.json:
        print(json.dumps(report))
    else:
        summary(report)


if __name__ == "__main__":
    main()
