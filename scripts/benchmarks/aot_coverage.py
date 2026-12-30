#!/usr/bin/env python3
"""Measure Native AOT coverage over examples/**/*.mika that declare `func main`.

Each example is compiled with `mikasa build FILE -o OUT` and never executed.
Outputs go to a temporary directory. Failures are grouped by their first
diagnostic line.
"""
import argparse
import concurrent.futures
import datetime
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MAIN = re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?func\s+(?:[^\s(]+\s+)?main\s*\(", re.M)
ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")


def examples(root):
    found = []
    for path in sorted((root / "examples").rglob("*.mika")):
        text = path.read_text(encoding="utf-8", errors="replace")
        if MAIN.search(text):
            found.append(path.relative_to(root).as_posix())
    return found


def diagnostic(output, example):
    lines = [ANSI.sub("", line).strip() for line in output.splitlines()]
    lines = [line for line in lines if line]
    chosen = next((line for line in lines if "error" in line.lower()), lines[0] if lines else "(no output)")
    chosen = chosen.replace(example, "<file>").replace(example.replace("/", "\\"), "<file>")
    chosen = re.sub(r"(?:[A-Za-z]:)?[^\s\"'`]*examples[\\/][^\s\"'`]*?\.mika", "<file>", chosen)
    return chosen


def group_key(message):
    key = re.sub(r"<file>:\d+(?::\d+)?", "<file>", message)
    key = re.sub(r"\b(?:line|col|column|at)\s+\d+(?::\d+)?", lambda m: m.group(0).split()[0] + " N", key)
    key = re.sub(r"^\d+:\d+:\s*", "", key)
    key = re.sub(r"\b\d+\.\.\d+", "N..N", key)
    key = re.sub(r"(not prepared for this target: ).*?;", r"\1<path>;", key)
    key = re.sub(r'(rust bind )"[^"]*"', r'\1"<path>"', key)
    return re.sub(r"\b\d+:\d+\b", "N:N", key)


def build(mikasa, root, example, scratch, index, timeout):
    out = Path(scratch) / f"out{index}{'.exe' if os.name == 'nt' else ''}"
    try:
        proc = subprocess.run(
            [mikasa, "build", example, "-o", str(out)],
            cwd=root, stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        return {"example": example, "ok": False, "error": f"timeout after {timeout}s"}
    finally:
        try:
            out.unlink()
        except OSError:
            pass
    if proc.returncode == 0:
        return {"example": example, "ok": True}
    text = (proc.stderr + b"\n" + proc.stdout).decode("utf-8", "replace")
    return {"example": example, "ok": False, "error": diagnostic(text, example)}


def summarize(results):
    groups = defaultdict(list)
    for item in results:
        if not item["ok"]:
            groups[group_key(item["error"])].append(item["example"])
    ok = sum(item["ok"] for item in results)
    return {
        "total": len(results),
        "ok": ok,
        "rejected": len(results) - ok,
        "groups": [
            {"error": error, "examples": files}
            for error, files in sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[0]))
        ],
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mikasa", required=True)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--jobs", type=int, default=min(8, os.cpu_count() or 1))
    parser.add_argument("--timeout", type=int, default=120)
    parser.add_argument("--filter", default="")
    args = parser.parse_args(argv)
    mikasa = str(Path(args.mikasa).resolve())
    root = args.root.resolve()
    files = [f for f in examples(root) if args.filter in f]
    with tempfile.TemporaryDirectory(prefix="aot-coverage-") as scratch:
        with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
            results = list(pool.map(
                lambda pair: build(mikasa, root, pair[1], scratch, pair[0], args.timeout),
                enumerate(files)))
    report = summarize(results)
    for group in report["groups"]:
        print(f"[{len(group['examples'])}] {group['error']}")
        for name in group["examples"]:
            print(f"    {name}")
    print(f"{report['ok']} ok, {report['rejected']} rejected of {report['total']}")
    if args.output:
        data = Path(mikasa).read_bytes()
        rev = subprocess.run(["git", "rev-parse", "HEAD"], cwd=root, capture_output=True, text=True)
        report = {
            "schema": "mikasa-aot-coverage/1",
            "date": datetime.date.today().isoformat(),
            "revision": rev.stdout.strip() or "unknown",
            "platform": f"{platform.system()} {platform.machine()}",
            "command": "mikasa build <example> -o <tmp>",
            "selection": "examples/**/*.mika declaring func main",
            "compiler": {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()},
            **report,
        }
        args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
