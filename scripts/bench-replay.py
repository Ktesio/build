#!/usr/bin/env python3
"""Replay PR titles on their parents. Use full local history and a cached model."""
import argparse
import json
from pathlib import Path
import re
import runpy
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
RECALL = runpy.run_path(str(HERE / "bench-recall.py"))
HOLDOUT = runpy.run_path(str(HERE / "bench-holdout.py"))


def git(root, *args):
    return subprocess.check_output(["git", *args], cwd=root, text=True).strip()


def history(repo, row):
    """Derive the prompt from the title alone. Validate the frozen labels separately."""
    commit, parent = row["commit"], row["parent"]
    for sha in (commit, parent):
        if not re.fullmatch("[a-f0-9]{40}", sha):
            raise ValueError(f"invalid revision {sha!r}")
    meta = git(repo, "show", "-s", "--format=%P%n%s", commit).splitlines()
    if meta != [parent, row["title"]]:
        raise ValueError(f"wrong parent or title for {commit}")
    title = re.sub(r" \(#\d+\)$", "", meta[1])
    query = re.sub(r"^[\w-]+(?:\(([^)]+)\))?!?:\s*", r"\1 ", title).strip()
    if query != row["q"] or set(row) != {"commit", "parent", "title", "q", "targets"}:
        raise ValueError(f"unexpected query or hint for {commit}")
    diff = git(repo, "diff", "--name-only", "--no-renames", parent, commit, "--", "crates")
    files = [p for p in diff.splitlines() if re.fullmatch(r"crates/[^/]+/src/.+\.rs", p)]
    if not files or files != row["targets"]:
        raise ValueError(f"unexpected changed paths for {commit}")
    return query


def checkout(repo, root, sha, env):
    # A shallow local fetch keeps later objects, refs and untracked files out.
    root.mkdir()
    for args in (["init", "-q"], ["fetch", "-q", "--depth=1", "--no-tags", str(repo), sha],
                 ["checkout", "-q", "--detach", "FETCH_HEAD"]):
        subprocess.run(["git", *args], cwd=root, env=env, check=True)
    if git(root, "rev-parse", "HEAD") != sha:
        raise ValueError(f"unexpected checkout for {sha}")


def score(files, targets):
    ranks = [HOLDOUT["rank"](files, target) for target in targets]
    return dict(ranks=ranks, first=1 in ranks, any5=any(r and r <= 5 for r in ranks),
                all5=all(r and r <= 5 for r in ranks), top=files[:5])


def compare(rows, key):
    before = [bool(r["baseline"][key]) for r in rows]
    after = [bool(r["candidate"][key]) for r in rows]
    pairs = list(zip(before, after))
    return dict(n=len(rows), baseline=sum(before), candidate=sum(after),
                gains=pairs.count((False, True)), losses=pairs.count((True, False)))


def probe(binary, root, env, model, prompts, records):
    def call(*args):
        return json.loads(subprocess.check_output([binary, *args, "--json"], cwd=root, env=env))

    if model == "off":
        RECALL["set_model"](root / "ktesio.toml", model)
    sync = call("sync")
    HOLDOUT["guard_model"](model, sync.get("embeddings"))
    if sync["synced"] != git(root, "rev-parse", "HEAD"):
        raise ValueError("sync did not index the expected snapshot")
    data = {"pack": [(q, path) for q, paths in prompts for path in paths], "recall": records}
    _, missing = RECALL["targets"](root, data)
    if missing:
        raise ValueError("\n".join(missing))
    packs, recall = [], []
    for query, paths in prompts:
        out = call("pack", query)
        packs.append(dict(score(out["files"], paths), tokens=out["tokens"]))
    for query, ids in records:
        got = call("recall", "--text", query, "--limit", "10")["records"]
        recall.append(next((i for i, r in enumerate(got, 1) if r["id"] in ids), None))
    return packs, recall


def pair(name, prompts, records, runs):
    packs, recall = [], []
    for i, (q, paths) in enumerate(prompts):
        packs.append(dict(snapshot=name, query=q, targets=paths,
                          **{k: v[0][i] for k, v in runs.items()}))
    for i, (q, _) in enumerate(records):
        row = dict(snapshot=name, query=q)
        for k, v in runs.items():
            r = v[1][i]
            row[k] = dict(rank=r, first=r == 1, any5=r is not None and r <= 5)
        recall.append(row)
    return packs, recall


def report(packs, records):
    return dict(files={k: compare(packs, k) for k in ("first", "any5", "all5")},
                records={k: compare(records, k) for k in ("first", "any5")},
                pack_rows=packs, record_rows=records)

def replay(repo, binaries, model, cases, data, holdout):
    parents = cases["history"]
    if len(parents) != 20 or len({r["commit"] for r in parents}) != 20:
        raise ValueError("expected twenty distinct historical cases")
    revisions = {cases["release"], data["corpus"]}
    revisions.update(r[key] for r in parents for key in ("parent", "commit"))
    missing = [sha for sha in sorted(revisions)
               if not re.fullmatch("[a-f0-9]{40}", sha) or
               RECALL["git"](repo, "cat-file", "-e", sha + "^{commit}").returncode]
    if missing:
        raise ValueError("unavailable local history (not a retrieval miss): " + ", ".join(missing))

    def measure(sha, prompts, records):
        runs = {}
        for label, binary in binaries.items():
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp) / "tree"
                env = HOLDOUT["environment"](Path(tmp) / "home", model)
                env["GIT_ALLOW_PROTOCOL"] = "file"
                checkout(repo, root, sha, env)
                runs[label] = probe(binary, root, env, model, prompts, records)
        return pair(sha, prompts, records, runs)

    rows = []
    for row in parents:
        query = history(repo, row)
        packs, _ = measure(row["parent"], [(query, row["targets"])], [])
        rows.extend(packs)
    result = {"model": model, "history": report(rows, [])}
    probes = [(q, [path]) for q, path in data["pack"]]
    for name, sha in (("pinned", data["corpus"]), ("release", cases["release"])):
        result[name] = report(*measure(sha, probes, data["recall"]))

    # Use the same independent task and recall fixtures as the report in CI.
    runs = {}
    for label, binary in binaries.items():
        questions, tasks = HOLDOUT["measure"](binary, model, holdout)
        runs[label] = ([], [r["rank"] for r in questions])
    result["holdout"] = report(*pair("holdout", [], [(q["question"], [q["expected"]])
                                                     for q in questions], runs))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--model", choices=["default", "off"], default="default")
    args = parser.parse_args()
    binaries = dict(baseline=args.baseline.resolve(), candidate=args.candidate.resolve())
    holdout = json.loads((HERE / "bench-holdout.json").read_text())
    model = "off" if args.model == "off" else holdout["model"]
    try:
        result = replay(HERE.parent, binaries, model,
                        json.loads((HERE / "bench-replay.json").read_text()),
                        json.loads((HERE / "bench-recall.json").read_text()), holdout)
    except (ValueError, subprocess.CalledProcessError) as err:
        parser.exit(1, f"{err}\n")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
