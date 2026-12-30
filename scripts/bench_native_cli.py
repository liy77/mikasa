#!/usr/bin/env python3
"""Reproducible, byte-checked end-to-end CLI comparison (Python 3.10+).

Run on an idle host, with release builds of all tools on PATH:
    python3 scripts/bench_native_cli.py --mikasa target/release/mikasa --output native-cli.json
See docs/native-cli-benchmarks.md for protocol and equivalent operations.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import shutil
import statistics
import subprocess
import tempfile
import time


TOOL_LABELS = {
    "mikasa": "Mikasa", "jq": "jq", "bjq": "Blood bjq", "ripgrep": "ripgrep",
    "bgrep": "Blood bgrep", "gawk": "GNU awk", "bawk": "Blood bawk",
}
TOOL_BINARIES = {**{tool: tool for tool in TOOL_LABELS}, "ripgrep": "rg"}
WORKLOADS = {
    "json-project": ("JSONL field projection", "events.jsonl", "messages.txt", {
        "mikasa": ["jq", "-r", ".message"], "jq": ["-r", ".message"], "bjq": ["-r", ".message"],
    }),
    "json-select": ("JSONL filter and projection", "events.jsonl", "warnings.txt", {
        tool: (["jq"] if tool == "mikasa" else []) + ["-r", 'select(.level == "WARN") | .message']
        for tool in ("mikasa", "jq", "bjq")
    }),
    "literal-search": ("Literal search in one log file", "messages.txt", "warnings.txt", {
        "mikasa": ["grep", "-F", "WARN"], "ripgrep": ["-F", "WARN"], "bgrep": ["-F", "WARN"],
    }),
    "awk-fields": ("Simple delimiter field extraction", "fields.txt", "second.txt", {
        tool: (["awk"] if tool == "mikasa" else []) + ["-F", ",", "{print $2}"]
        for tool in ("mikasa", "gawk", "bawk")
    }),
}


def digest(path):
    with path.open("rb") as f:
        h = hashlib.sha256()
        for block in iter(lambda: f.read(1024 * 1024), b""):
            h.update(block)
        return h.hexdigest()


def fixture(dirpath, rows):
    """One source of truth for input and expected output; no competitor creates it."""
    names = ("events.jsonl", "messages.txt", "warnings.txt", "fields.txt", "second.txt")
    import contextlib
    with contextlib.ExitStack() as stack:
        event, message, warning, fields, second = (stack.enter_context((dirpath / n).open("wb")) for n in names)
        for i in range(1, rows + 1):
            level = "WARN" if i % 4 == 0 else "INFO"
            detail = ("decode", "São Paulo", 'quote="ok"', "path=\\data")[i % 4]
            text = f"{level} event-{i:08d} source=unit-07 subsystem=ingest operation={detail}"
            event.write((json.dumps({"message": text, "level": level, "index": i, "tags": ["demo", "stream"]}, ensure_ascii=False, separators=(",", ":")) + "\n").encode())
            record = (text + "\n").encode()
            message.write(record)
            if level == "WARN":
                warning.write(record)
            # Literal separator, not CSV quoting. Place empty fields and Unicode in the workload.
            column = (f"{i * 7919 % 100000}", "", "東京", "two words")[i % 4]
            fields.write((f"row-{i},{column},fixed,{level}\n").encode())
            second.write((column + "\n").encode())


def invoke(executable, args, cwd, env, stdout, timeout):
    started = time.perf_counter_ns()
    process = subprocess.run([executable, *args], cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                             stdout=stdout, stderr=subprocess.PIPE, timeout=timeout, check=False)
    elapsed = (time.perf_counter_ns() - started) / 1e6
    if process.returncode:
        raise RuntimeError(f"exit {process.returncode}: {process.stderr.decode(errors='replace').strip()[:500]}")
    return elapsed


def invoke_to_file(executable, args, cwd, env, sink, timeout, expected_size):
    """Time one run that writes to a regular file and check that it wrote everything."""
    with open(sink, "wb") as f:
        elapsed = invoke(executable, args, cwd, env, f, timeout)
        written = os.fstat(f.fileno()).st_size
    if written != expected_size:
        raise RuntimeError(f"timed run wrote {written} bytes; expected {expected_size}")
    return elapsed


def verify(executable, args, cwd, env, timeout, expected_sha, expected_size):
    with tempfile.TemporaryDirectory(prefix="verify-", dir=cwd) as check_dir:
        output = Path(check_dir) / "output.bin"
        with output.open("wb") as f:
            invoke(executable, args, cwd, env, f, timeout)
        actual_sha, actual_size = digest(output), output.stat().st_size
        if actual_sha != expected_sha or actual_size != expected_size:
            raise RuntimeError(f"output mismatch: {actual_size} bytes, sha256={actual_sha}; expected {expected_size} bytes, sha256={expected_sha}")
        return actual_sha


def finite_p95(samples):
    return sorted(samples)[math.ceil(len(samples) * .95) - 1]


def environment(path):
    cpu = platform.processor() or platform.machine()
    ram = None
    filesystem = None
    if platform.system() == "Linux":
        cpuinfo = Path("/proc/cpuinfo").read_text()
        cpu = next((line.split(":", 1)[1].strip() for line in cpuinfo.splitlines() if line.startswith("model name")), cpu)
        meminfo = Path("/proc/meminfo").read_text()
        total = next((int(line.split()[1]) for line in meminfo.splitlines() if line.startswith("MemTotal:")), None)
        ram = total * 1024 if total is not None else None
        try:
            filesystem = subprocess.check_output(["stat", "-f", "-c", "%T", str(path)], text=True).strip()
        except (OSError, subprocess.CalledProcessError):
            pass
    return {"platform": platform.platform(), "cpu": cpu, "logical_cpus": os.cpu_count(),
            "ram_bytes": ram, "filesystem": filesystem, "locale": "C"}


def git_revision():
    try:
        return subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=Path(__file__).resolve().parent.parent,
                                       text=True, stderr=subprocess.DEVNULL).strip()
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def verify_sdk_manifest(manifest_path, executable, expected_revision):
    """Verify actual installed package identity, not a standalone benchmark binary."""
    manifest_path = manifest_path.resolve()
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    candidate = Path(executable).resolve()
    bin_dir = manifest_path.parent / "bin"
    if candidate.parent != bin_dir.resolve() or candidate.name not in ("mikasa", "mikasa.exe"):
        raise ValueError("candidate is not the SDK's installed bin/mikasa frontend")
    if manifest.get("revision") != expected_revision:
        raise ValueError("SDK revision differs from benchmark source revision")
    core_name = manifest["core"]
    suffix = ".exe" if candidate.name.endswith(".exe") else ""
    if core_name != f'mikasa-core-{manifest["core_sha256"]}{suffix}' or Path(core_name).name != core_name:
        raise ValueError("invalid SDK core filename")
    core = bin_dir / core_name
    if digest(candidate) != manifest["files"][candidate.name] or digest(core) != manifest["core_sha256"]:
        raise ValueError("SDK executable hash differs from package manifest")
    return {"manifest_sha256": digest(manifest_path), "target": manifest["target"],
            "revision": manifest["revision"], "frontend_sha256": digest(candidate),
            "core_name": core_name, "core_sha256": digest(core),
            "profile": "complete opt-in paired frontend SDK; core delegated for compiler commands"}

def options():
    parser = argparse.ArgumentParser(description=__doc__)
    for tool, default in TOOL_BINARIES.items():
        parser.add_argument("--" + tool, default=default, help=f"path/name of {TOOL_LABELS[tool]} executable")
    parser.add_argument("--mikasa-tools", help="optional standalone mikasa-tools executable measured in the same rounds")
    parser.add_argument("--grep", help="optional GNU grep executable for the literal search workload")
    parser.add_argument("--sink", choices=("null", "file"),
                        help="where timed runs write stdout (default: file with --grep, otherwise null)")
    parser.add_argument("--build-flags", action="append", default=[], metavar="TOOL=FLAGS",
                        help="record how a measured executable was built; repeat for several tools")
    parser.add_argument("--baseline-mikasa", help="optional prior Mikasa executable measured in the same randomized rounds")
    parser.add_argument("--baseline-revision", help="source commit of the prior binary (required with --baseline-mikasa)")
    parser.add_argument("--mikasa-grep-adaptive", action="store_true", help="record online worker-width adaptation in candidate metadata")
    parser.add_argument("--mikasa-grep-hybrid", action="store_true", help="record sequential-block/dense-worker transitions and direct literal dispatch in candidate metadata")
    parser.add_argument("--mikasa-grep-redirected-stdin", action="store_true", help="record adaptive redirected regular-file stdin and sequential pipe streaming")
    parser.add_argument("--sdk-manifest", type=Path, help="verify that candidate is a complete packaged frontend SDK")
    parser.add_argument("--mikasa-label", default="Mikasa", help="label for a historical binary (e.g. Astra baseline)")
    parser.add_argument("--revision", default=None, help="source commit of measured Mikasa binary (default: current repository HEAD)")
    parser.add_argument("--rows", type=int, default=400000)
    parser.add_argument("--samples", type=int, default=20)
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--timeout", type=float, default=120)
    parser.add_argument("--seed", type=int, default=20261224)
    parser.add_argument("--workload", choices=WORKLOADS, action="append", help="subset; repeat for multiple workloads")
    parser.add_argument("--output", type=Path, help="write JSON receipt to this path; omit for stdout")
    parser.add_argument("--workspace", type=Path, help="parent directory for temporary data; default system temp")
    parser.add_argument("--mikasa-jq-available-parallelism", type=int, default=None,
                        help="record measured Rust available_parallelism for a candidate with parallel raw projection (metadata only; does not set threads)")
    parser.add_argument("--mikasa-grep-available-parallelism", type=int, default=None,
                        help="record measured Rust available_parallelism for the pipelined literal grep candidate (metadata only)")
    parser.add_argument("--mikasa-awk-available-parallelism", type=int, default=None,
                        help="record measured Rust available_parallelism for the pipelined single-field awk candidate (metadata only)")
    args = parser.parse_args()
    if not (4 <= args.rows <= 2_000_000 and 1 <= args.samples <= 1000 and 0 <= args.warmup <= 100 and 0 < args.timeout <= 3600):
        parser.error("require 4..2000000 rows, 1..1000 samples, 0..100 warmups, and timeout 0..3600 seconds")
    flags = {}
    for item in args.build_flags:
        tool, sep, value = item.partition("=")
        tool = tool.replace("-", "_")
        if not sep or not value or tool not in (*TOOL_BINARIES, "mikasa_tools", "grep", "baseline_mikasa"):
            parser.error(f"--build-flags expects TOOL=FLAGS, got {item!r}")
        flags[tool] = value
    args.build_flags = flags
    # GNU grep stops at the first match when stdout is /dev/null.
    args.sink = args.sink or ("file" if args.grep else "null")
    if args.grep and args.sink == "null":
        parser.error("--grep needs --sink file: GNU grep exits early when stdout is the null device")
    if bool(args.baseline_mikasa) != bool(args.baseline_revision):
        parser.error("--baseline-mikasa and --baseline-revision must be supplied together")
    if args.mikasa_grep_redirected_stdin and not args.mikasa_grep_hybrid:
        parser.error("--mikasa-grep-redirected-stdin requires --mikasa-grep-hybrid")
    if args.mikasa_grep_hybrid and not args.mikasa_grep_adaptive:
        parser.error("--mikasa-grep-hybrid requires --mikasa-grep-adaptive")
    if args.mikasa_grep_adaptive and args.mikasa_grep_available_parallelism is None:
        parser.error("--mikasa-grep-adaptive requires --mikasa-grep-available-parallelism")
    if args.mikasa_jq_available_parallelism is not None and args.mikasa_jq_available_parallelism < 1:
        parser.error("--mikasa-jq-available-parallelism must be positive")
    if args.mikasa_grep_available_parallelism is not None and args.mikasa_grep_available_parallelism < 1:
        parser.error("--mikasa-grep-available-parallelism must be positive")
    if args.mikasa_awk_available_parallelism is not None and args.mikasa_awk_available_parallelism < 1:
        parser.error("--mikasa-awk-available-parallelism must be positive")
    return args


def commands(wid, args):
    """Commands of one workload, with the optional tools that were requested."""
    specs = dict(WORKLOADS[wid][3])
    if args.mikasa_tools:
        specs["mikasa_tools"] = specs["mikasa"]
    if args.grep and wid == "literal-search":
        specs["grep"] = ["-F", "WARN"]
    if args.baseline_mikasa:
        specs["baseline_mikasa"] = specs["mikasa"]
    return specs


def main():
    args = options()
    tool_paths = {tool: shutil.which(getattr(args, tool)) for tool in TOOL_BINARIES}
    tool_paths = {tool: str(Path(path).resolve()) if path else None for tool, path in tool_paths.items()}
    if not tool_paths["mikasa"]:
        raise SystemExit("Mikasa executable not found; pass --mikasa /path/to/release/mikasa")
    for tool in ("mikasa_tools", "grep"):
        requested = getattr(args, tool)
        if requested:
            found = shutil.which(requested)
            if not found:
                raise SystemExit(f"{requested} not found")
            tool_paths[tool] = str(Path(found).resolve())
    if args.baseline_mikasa:
        baseline = shutil.which(args.baseline_mikasa)
        if not baseline:
            raise SystemExit("Baseline Mikasa executable not found")
        tool_paths["baseline_mikasa"] = str(Path(baseline).resolve())
    # Disable user CLI config/color and locale differences, but preserve dynamic linker setup.
    env = dict(os.environ)
    env.pop("RIPGREP_CONFIG_PATH", None)
    env.update(LC_ALL="C", NO_COLOR="1", CLICOLOR="0", TERM="dumb")
    labels = {**TOOL_LABELS, "mikasa": args.mikasa_label, "baseline_mikasa": "Mikasa baseline",
              "mikasa_tools": "mikasa-tools", "grep": "GNU grep"}
    tools = {}
    for tool, path in tool_paths.items():
        if path is None:
            continue
        try:
            p = subprocess.run([path, "--version"], env=env, capture_output=True, timeout=min(args.timeout, 30))
            lines = (p.stdout + p.stderr).decode(errors="replace").strip().splitlines()
            version = lines[0] if p.returncode == 0 and lines else "unavailable (--version not supported)"
        except (OSError, subprocess.TimeoutExpired):
            version = "unavailable (--version failed)"
        if tool == "mikasa_tools" and version.startswith("unavailable"):
            version = f"mikasa-tools {args.revision or git_revision()}"
        tools[tool] = {"version": version, "binary_sha256": digest(Path(path)), "binary_size_bytes": Path(path).stat().st_size}
        if tool in args.build_flags:
            tools[tool]["build_flags"] = args.build_flags[tool]
    report = {"schema_version": 1, "recorded_at": datetime.now(timezone.utc).isoformat(),
              "mikasa_revision": args.revision or git_revision(),
              "methodology": {"rows": args.rows, "samples": args.samples, "warmup": args.warmup,
                              "seed": args.seed, "description": "Wall time includes process startup, read, transform and stdout writes to the null device. Warm-cache, randomized interleaved sequential runs. Nearest-rank p95. Byte-identical expected stdout checked before and after each workload."},
              "workloads": []}
    if args.sink == "file":
        report["methodology"]["sink"] = "file"
        report["methodology"]["description"] = report["methodology"]["description"].replace(
            "stdout writes to the null device.",
            "stdout writes to a regular file, emptied before each run; the byte count of every timed run is checked.")
    if args.mikasa_tools:
        report["methodology"]["mikasa_tools"] = "The standalone mikasa-tools runs the same commands with the same engine as mikasa; parallelism metadata applies to both."
    if args.baseline_mikasa:
        report["baseline_mikasa_revision"] = args.baseline_revision
        report["methodology"]["baseline_comparison"] = "Baseline binary uses the same fixture and is randomized within every warmup/measurement round alongside the candidate and rivals."
    if args.sdk_manifest:
        report["methodology"]["sdk_frontend"] = verify_sdk_manifest(args.sdk_manifest, tool_paths["mikasa"], report["mikasa_revision"])
    if args.mikasa_jq_available_parallelism is not None:
        report["methodology"]["mikasa_jq_parallelism"] = {
            "mode": "default ordered parallel projection of large raw regular files",
            "rust_available_parallelism": args.mikasa_jq_available_parallelism,
            "worker_cap": 8,
            "max_workers_per_full_batch": min(8, args.mikasa_jq_available_parallelism),
            "max_batch_bytes": 4 * 1024 * 1024,
            "target_min_partition_bytes": 256 * 1024,
            "min_regular_file_bytes": 1024 * 1024,
            "raw_output": True,
            "unbuffered": False,
            "explicit_thread_flag": None,
            "sequential_routes": ["stdin", "--unbuffered", "non-raw", "general filters", "fallback from incomplete/non-line-delimited/complex input"],
        }
    if args.mikasa_grep_available_parallelism is not None:
        workers = min(4, args.mikasa_grep_available_parallelism - 1)
        report["methodology"]["mikasa_grep_parallelism"] = {
            "mode": "ordered reusable literal-search workers for large regular files",
            "rust_available_parallelism": args.mikasa_grep_available_parallelism,
            "worker_cap": 4,
            "max_workers": workers if workers >= 2 else 0,
            "medium_input_block_bytes": 256 * 1024,
            "large_input_block_bytes": 512 * 1024,
            "large_file_threshold_bytes": 64 * 1024 * 1024,
            "min_regular_file_bytes": 8 * 1024 * 1024,
            "explicit_thread_flag": None,
            "sequential_routes": ["stdin", "small files", "regex", "line numbers", "filename prefixes", "invert", "count", "quiet", "empty or CR-containing patterns", "long-record fallback"],
        }
    if args.mikasa_grep_adaptive:
        grep = report["methodology"]["mikasa_grep_parallelism"]
        grep.update(mode="ordered reusable literal-search workers with online output-density adaptation",
                    adaptive_min_file_bytes=16 * 1024 * 1024, adaptive_min_worker_cap=3,
                    adaptive_initial_workers=2 if grep["max_workers"] >= 3 else grep["max_workers"],
                    adaptive_low_output_block_bytes=512 * 1024, adaptive_widen_output_fraction=0.5)
    if args.mikasa_grep_hybrid:
        grep = report["methodology"]["mikasa_grep_parallelism"]
        grep.update(mode="sequential literal blocks with adaptive ordered workers for dense output",
                    sequential_block_bytes=128 * 1024, sequential_min_block_bytes=4096,
                    parallel_entry_output_fraction=1/8, parallel_leave_output_fraction=1/32,
                    parallel_leave_streak=4, parallel_session_cap=2,
                    direct_simple_literal_dispatch=True)
        grep["sequential_routes"].append("low-output regular-file sections")
    if args.mikasa_grep_redirected_stdin:
        grep = report["methodology"]["mikasa_grep_parallelism"]
        grep["sequential_routes"] = ["stdin pipes/terminals" if route == "stdin" else route for route in grep["sequential_routes"]]
        grep.update(redirected_regular_stdin_adaptive=True, stdin_descriptor_metadata_only=True)
    if args.mikasa_awk_available_parallelism is not None:
        workers = min(4, args.mikasa_awk_available_parallelism - 1)
        report["methodology"]["mikasa_awk_parallelism"] = {
            "mode": "ordered reusable UTF-8 validated single-field projection workers",
            "rust_available_parallelism": args.mikasa_awk_available_parallelism,
            "worker_cap": 4,
            "max_workers": workers if workers >= 2 else 0,
            "input_block_bytes": 512 * 1024,
            "min_regular_file_bytes": 4 * 1024 * 1024,
            "explicit_thread_flag": None,
            "sequential_routes": ["stdin", "small/nonregular files", "multiple fields", "NR/NF", "multi-byte separators (except whole record)", "long-record fallback"],
        }
    rng = random.Random(args.seed)
    with tempfile.TemporaryDirectory(prefix="mikasa-cli-benchmark-", dir=args.workspace) as tmp:
        cwd = Path(tmp)
        report["environment"] = environment(cwd)
        fixture(cwd, args.rows)
        for wid in args.workload or WORKLOADS:
            name, infile, outfile, _ = WORKLOADS[wid]
            specs = commands(wid, args)
            expected_size, expected_sha = (cwd / outfile).stat().st_size, digest(cwd / outfile)
            nbytes = (cwd / infile).stat().st_size
            workload = {"id": wid, "name": name, "input_bytes": nbytes, "input_sha256": digest(cwd / infile),
                        "expected_output_bytes": expected_size, "expected_output_sha256": expected_sha, "results": []}
            report["workloads"].append(workload)
            active = {}
            for tool, command in specs.items():
                argv = command + [infile]
                result = {"tool": tool, "label": labels[tool], "version": "not installed", "argv": [Path(getattr(args, tool)).name, *argv]}
                if tool == "baseline_mikasa":
                    workload["baseline_mikasa"] = result
                else:
                    workload["results"].append(result)
                executable = tool_paths[tool]
                if executable is None:
                    result.update(status="skipped", reason="executable not found")
                    continue
                result.update(tools[tool])
                try:
                    result["output_sha256"] = verify(executable, argv, cwd, env, args.timeout, expected_sha, expected_size)
                    active[tool] = (executable, argv, result, [])
                except (OSError, RuntimeError, subprocess.TimeoutExpired) as e:
                    result.update(status="error", reason=str(e))
            for n in range(args.warmup + args.samples):
                order = list(active)
                rng.shuffle(order)
                for tool in order:
                    executable, argv, result, samples = active[tool]
                    try:
                        if args.sink == "file":
                            elapsed = invoke_to_file(executable, argv, cwd, env, cwd / "sink.bin", args.timeout, expected_size)
                        else:
                            elapsed = invoke(executable, argv, cwd, env, subprocess.DEVNULL, args.timeout)
                        if n >= args.warmup:
                            samples.append(elapsed)
                    except (OSError, RuntimeError, subprocess.TimeoutExpired) as e:
                        result.update(status="error", reason=str(e))
                        del active[tool]
            for executable, argv, result, samples in active.values():
                try:
                    verify(executable, argv, cwd, env, args.timeout, expected_sha, expected_size)
                    median = statistics.median(samples)
                    result.update(status="ok", median_ms=median, p95_ms=finite_p95(samples), samples_ms=samples,
                                  mib_per_second=nbytes / (2**20) / (median / 1000))
                except (OSError, RuntimeError, subprocess.TimeoutExpired) as e:
                    result.update(status="error", reason=str(e))
    output = json.dumps(report, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(output, encoding="utf-8")
    else:
        print(output, end="")
    return int(any(r["tool"] in ("mikasa", "mikasa_tools") and r["status"] != "ok" for w in report["workloads"] for r in w["results"])
               or any(w.get("baseline_mikasa", {}).get("status", "ok") != "ok" for w in report["workloads"]))


if __name__ == "__main__":
    raise SystemExit(main())
