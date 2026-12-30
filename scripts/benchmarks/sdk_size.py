#!/usr/bin/env python3
"""Measure the size of the host tools under release profiles and feature sets.

    python3 scripts/benchmarks/sdk_size.py --work /tmp/sdk-size --output sdk-size.json

Each variant builds one executable with `cargo build --locked --release` and
the listed overrides, records bytes and SHA-256, and runs a smoke test.
"strip" runs GNU strip on the built file, as the Linux release job does.
Variants already present in --work are reused, so an interrupted run resumes.
"""
import argparse
import datetime
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TOOLS = {"mikasa": "mikasa", "astra": "astra-vm", "mikasa-tools": "mikasa-tools"}
STRIP = {"strip": "gnu"}
PROFILES = {
    "release": {},
    "strip": STRIP,
    "strip+cgu1": {**STRIP, "codegen-units": "1"},
    "strip+thinlto": {**STRIP, "lto": '"thin"'},
    "strip+fatlto": {**STRIP, "lto": '"fat"'},
    "strip+abort": {**STRIP, "panic": '"abort"'},
    "strip+cgu1+fatlto": {**STRIP, "codegen-units": "1", "lto": '"fat"'},
    "strip+cgu1+fatlto+abort": {**STRIP, "codegen-units": "1", "lto": '"fat"', "panic": '"abort"'},
}
SERVICES = ["gpu", "image", "pdf", "db", "quic"]
FEATURES = {
    "default": None,
    "none": [],
    "services": SERVICES,
    **{f"only-{name}": [name] for name in ["jit", *SERVICES]},
}
PROGRAM = 'func int answer() { return 42 }\nfunc main() { println!("{}", answer()) }\n'


def identity(path):
    data = Path(path).read_bytes()
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def command(tool, profile, features):
    argv = ["cargo", "build", "--locked", "--release", "-p", TOOLS[tool], "--bin", tool]
    for key, value in PROFILES[profile].items():
        if key != "strip":
            argv += ["--config", f"profile.release.{key}={value}"]
    chosen = FEATURES[features]
    if chosen is not None:
        argv.append("--no-default-features")
        if chosen:
            argv += ["--features", ",".join(chosen)]
    return argv


def plan(spec):
    """Parse TOOL:PROFILE[:FEATURES]."""
    tool, profile, *rest = spec.split(":")
    features = rest[0] if rest else "default"
    if tool not in TOOLS or profile not in PROFILES or features not in FEATURES:
        raise ValueError(f"unknown variant {spec!r}")
    if tool == "mikasa-tools" and features != "default":
        raise ValueError("mikasa-tools has no features")
    return tool, profile, features


def describe(tool, profile, features):
    text = " ".join(command(tool, profile, features))
    return text + " && strip" if "strip" in PROFILES[profile] else text


def default_plan():
    single = ["release", "strip", "strip+cgu1", "strip+thinlto", "strip+fatlto", "strip+abort"]
    specs = [f"{tool}:{profile}" for tool in ("mikasa", "astra") for profile in single]
    specs += [f"mikasa-tools:{profile}" for profile in PROFILES]
    specs += [f"astra:strip:{name}" for name in FEATURES if name != "default"]
    specs += ["mikasa:strip:none", "mikasa:strip:services"]
    return specs + ["astra:strip+cgu1:none", "mikasa:strip+cgu1:none"]


def smoke(tool, exe):
    """Run one fixed job; return the emitted image identity for astra."""
    def run(argv, data=None):
        done = subprocess.run(argv, cwd=cwd, input=data, capture_output=True, timeout=120)
        if done.returncode:
            raise RuntimeError(f"{argv[1:]}: {done.stderr.decode(errors='replace')[:300]}")
        return done.stdout.decode().strip()

    with tempfile.TemporaryDirectory(prefix="sdk-size-") as cwd:
        Path(cwd, "answer.mika").write_text(PROGRAM)
        emitted = None
        if tool == "mikasa-tools":
            out = run([exe, "jq", "-r", ".a"], b'{"a":"42"}\n')
        elif tool == "mikasa":
            json.loads(run([exe, "inspect", "answer.mika", "--function", "answer", "--format", "json"]))
            out = run([exe, "run", "--backend", "vm", "answer.mika"])
        else:
            out = run([exe, "run", "answer.mika"])
            image = Path(cwd, "answer" + (".exe" if os.name == "nt" else ""))
            run([exe, "native", "answer.mika", "-o", str(image)])
            emitted = identity(image)
            if run([str(image)]) != "42":
                raise RuntimeError("emitted program printed the wrong answer")
        if out != "42":
            raise RuntimeError(f"unexpected output {out!r}")
        return emitted


def text(argv):
    return subprocess.run(argv, cwd=ROOT, capture_output=True, text=True).stdout.strip()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--work", type=Path, required=True, help="directory for built executables")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--variant", action="append", help="TOOL:PROFILE[:FEATURES]; repeatable")
    parser.add_argument("--revision", help="source commit of the measured builds (default: HEAD)")
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    parser.add_argument("--clean", action="store_true", help="remove CARGO_TARGET_DIR after each build to save disk")
    args = parser.parse_args(argv)
    variants = [plan(spec) for spec in args.variant or default_plan()]
    work = args.work.resolve()
    work.mkdir(parents=True, exist_ok=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
    report = {
        "schema": "mikasa-sdk-size/1",
        "date": datetime.date.today().isoformat(),
        "revision": args.revision or text(["git", "rev-parse", "HEAD"]) or "unknown",
        "dirty": not args.revision and bool(text(["git", "status", "--porcelain", "--untracked-files=no"])),
        "rustc": text(["rustc", "-vV"]),
        "platform": platform.platform(),
        "method": "Uncompressed bytes on disk of each executable. Build seconds are single wall-clock "
                  "observations with whatever cache CARGO_TARGET_DIR held; they are not a benchmark.",
        "builds": [],
    }
    for tool, profile, features in variants:
        name = f"{tool}.{profile}.{features}".replace("+", "_")
        exe = work / (name + (".exe" if os.name == "nt" else ""))
        note = work / (name + ".json")
        argv_build = command(tool, profile, features)
        if note.exists():
            entry = json.loads(note.read_text())
        else:
            entry = {"tool": tool, "profile": profile, "features": features, "command": describe(tool, profile, features)}
            started = time.monotonic()
            with (work / (name + ".log")).open("wb") as log:
                code = subprocess.run([*argv_build, "-j", str(args.jobs)], cwd=ROOT, stdout=log, stderr=log).returncode
            entry["build_seconds"] = round(time.monotonic() - started)
            if code:
                entry.update(status="build failed", exit_code=code)
            else:
                shutil.copy2(target / "release" / (tool + (".exe" if os.name == "nt" else "")), exe)
                if "strip" in PROFILES[profile]:
                    subprocess.run(["strip", str(exe)], check=True)
                entry.update(identity(exe))
                try:
                    emitted = smoke(tool, str(exe))
                    entry["status"] = "ok"
                    if emitted:
                        entry["emitted"] = emitted
                except (RuntimeError, ValueError, OSError, subprocess.TimeoutExpired) as error:
                    entry.update(status="smoke failed", error=str(error))
            note.write_text(json.dumps(entry))
            if args.clean:
                shutil.rmtree(target, ignore_errors=True)
        print(f"{name}: {entry['status']} {entry.get('bytes', '-')} bytes, {entry['build_seconds']} s", flush=True)
        report["builds"].append(entry)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
    return int(any(entry["status"] != "ok" for entry in report["builds"]))


if __name__ == "__main__":
    sys.exit(main())
