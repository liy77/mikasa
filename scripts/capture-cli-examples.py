#!/usr/bin/env python3
"""Run the CLI reference examples in disposable projects and record actual output.
No self-updates, no ambient file grants, no arbitrary shell execution. GitHub's
public pinned source is downloaded only by the package recipes; Cargo examples
use an existing cache. Use --only to rerun selected entries, --jit for a JIT SDK.
"""
import argparse
import functools
import hashlib
import http.server
import json
import os
from pathlib import Path
import platform
import re
import shlex
import shutil
import subprocess
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[1]
CATALOG = ROOT / "scripts/cli-examples.json"
FIXTURES = ROOT / "examples/cli-reference"
DEFAULT_OUTPUT = ROOT / "docs/cli-example-results.json"
COPIES = {
    "service.mika": "examples/native/data_buffer_roundtrip.mika",
    "contracts.mika": "examples/mikasa/verify_damage.mika",
    "proof.mproof": "examples/proof/self-equality.mproof",
    "borrow-error.mika": "tests/fixtures/borrow-explain/live.mika",
    "addon.mika": "examples/mikasa/js-lib/math.mika",
    "ffi.mika": "examples/mikasa/c-lib/counter.mika",
    "named-tests.mika": "examples/mikasa/named_tests.mika",
    "property.mika": "examples/mikasa/property/bounded.mika",
    "hosted-json.mika": "tests/fixtures/hosted_json_main.mika",
    "hosted-csv.mika": "tests/fixtures/hosted_csv_main.mika",
    "read-jit.mika": "tests/fixtures/hosted_file_main.mika",
    "pqc.mika": "examples/mikasa/ml-kem-768-hosted-aot.mika",
    "pqc-jit.mika": "examples/mikasa/ml-kem-768-jit.mika",
    "cargo-main.mika": "examples/native/cargo-libm/main.mika",
    "exports.json": "examples/native/cargo-libm/exports.json",
}
ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")

def sanitize(data, project, work):
    text = ANSI.sub("", data.decode("utf-8", errors="replace")).replace("\r\n", "\n")
    for path, label in [(project, "."), (work, "<scratch>"), (ROOT, "<repo>"),
                        (Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")), "<cargo-cache>"),
                        (Path.home(), "<home>")]:
        text = text.replace(str(path), label)
    text = "".join(char for char in text if char in "\n\t" or ord(char) >= 32)
    lines = [x.rstrip() for x in text.strip().splitlines()]
    # Keep a short, faithful excerpt. Full output is available by running this script.
    length = len(lines)
    if length > 10:
        lines = lines[:7] + [f"[… {length - 9} lines omitted …]"] + lines[-2:]
    return "\n".join(lines)[:2400]

def setup(project, mikasa, env, fresh):
    if fresh:
        return
    subprocess.run([str(mikasa), "init"], cwd=project, env=env, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=15)
    for path in FIXTURES.iterdir():
        if path.is_file() and path.name not in {"README.md"}:
            shutil.copyfile(path, project / path.name)
    for dest, src in COPIES.items():
        shutil.copyfile(ROOT / src, project / dest)
    shutil.copytree(ROOT / "examples/native/cargo-libm/adapter", project / "adapter",
                    ignore=shutil.ignore_patterns("target", ".git", ".mikasa"))
    (project / "jit-granted.txt").write_bytes("é\0Z".encode("utf-8"))
    (project / "directory").mkdir()
    for name in ("a.txt", "z.txt"):
        (project / "directory" / name).write_text(name, encoding="utf-8")

def capture(key, item, args, env, work, bins):
    skip = item.get("skip")
    if skip == "updates-installation" or (skip == "jit" and not args.jit) or (
        skip == "rust-backend" and not args.rust_backend
    ):
        return {"state": "not-run", "reason": skip}
    project = work / key.replace(" ", "-")
    project.mkdir()
    setup(project, bins["mikasa"], env, not item.get("init", True))
    if key == "mikasa prepare":
        shutil.copytree(ROOT/"examples/native/rust-imports", project, dirs_exist_ok=True,
                        ignore=shutil.ignore_patterns("target", ".git", ".mikasa", "guest.elf", "guest.exe"))

    steps=[]
    native_adapters={}
    state="passed"
    for command in item["commands"]:
        argv = [v.replace("$PWD", str(project)) for v in shlex.split(command)]
        if argv[0] in bins:
            argv[0] = str(bins[argv[0]])
        elif argv[0] == "./hello.elf":
            argv[0] = str(project / "hello.elf")
        else:
            raise ValueError(f"Unsupported executable in catalog: {argv[0]}")
        try:
            proc = subprocess.run(argv, env=env, cwd=project, capture_output=True,
                                  timeout=150 if key in {"mikasa package add", "mikasa run-guarded-rust"} else 90)
        except subprocess.TimeoutExpired as exc:
            steps.append({"command": command, "exit": None, "stdout": sanitize(exc.stdout or b"",project,work),"stderr":"Timed out"})
            state="failed"
            break
        step={"command":command,"exit":proc.returncode,
              "stdout":sanitize(proc.stdout, project,work),"stderr":sanitize(proc.stderr,project,work)}
        steps.append(step)
        if not proc.returncode and key in {"mikasa rust bind","mikasa cargo bind","mikasa cargo unbind","mikasa prepare"}:
            for wrapper in sorted(project.glob(".mikasa/cargo/*/adapter-*.mika")):
                for name in re.findall(r'CLibrary::open_verified_linked\("([^"]+)"\)',wrapper.read_text(encoding="utf-8")):
                    binary=Path(name)
                    cache=Path(env.get("CARGO_HOME",Path.home()/".cargo")).resolve()
                    if not binary.resolve().is_relative_to(cache/"mikasa-native-adapters"/"artifacts"):
                        raise RuntimeError("adapter did not point into the shared cache")
                    if binary not in native_adapters:
                        data=binary.read_bytes()
                        native_adapters[binary]={"path":f"Rust adapter {len(native_adapters)+1}",
                                                 "bytes":len(data),"sha256":hashlib.sha256(data).hexdigest()}
        if proc.returncode:
            if key == "mikasa fix" and b"mikasa.fix.explain.v1" in proc.stdout:
                state="expected-diagnostic"
            else:
                state="failed"
                break
    artifacts=list(native_adapters.values())
    for name in item.get("artifacts", []):
        p=project / name
        if not p.is_file():
            state="failed"
            artifacts.append({"path":name,"missing":True})
            continue
        data=p.read_bytes()
        artifacts.append({"path":name,"bytes":len(data),"sha256":hashlib.sha256(data).hexdigest()})
    # A native guest must really execute and print its answer.
    if key in {"mikasa run","mikasa build","astra native","astra run","astra build","mikasa rust bind"} and state=="passed":
        if steps[-1]["stdout"] != "42":
            state="failed"
    if key == "astra native-services" and state == "passed":
        if steps[-1]["stdout"] != hashlib.sha256(b"abc").hexdigest()+"\ntrue":
            state="failed"
    if key == "astra native-hosted-write" and state == "passed":
        if (project/"approved.txt").read_text(encoding="utf-8")!="Mikasa wrote this":
            state="failed"
    return {"state":state,"steps":steps,"artifacts":artifacts}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mikasa",type=Path)
    parser.add_argument("astra",type=Path)
    parser.add_argument("--output",type=Path,default=DEFAULT_OUTPUT)
    parser.add_argument("--only",action="append",help="exact command key (repeatable)")
    parser.add_argument("--fixture-dir",type=Path,help="create one new prepared example directory; run no example")
    parser.add_argument("--jit",action="store_true")
    parser.add_argument("--rust-backend",action="store_true")
    args=parser.parse_args()
    bins={"mikasa":args.mikasa.resolve(strict=True),"astra":args.astra.resolve(strict=True)}
    if args.fixture_dir:
        project=args.fixture_dir.resolve()
        project.mkdir()  # Refuse an existing directory. Never overwrite the user's files.
        env=os.environ.copy()
        env["PATH"]=str(bins["mikasa"].parent)+os.pathsep+env.get("PATH","")
        setup(project,bins["mikasa"],env,False)
        print(f"Prepared {project}")
        return 0
    entries=json.loads(CATALOG.read_text(encoding="utf-8"))
    results={}
    host=platform.system()+" "+platform.machine()
    recorded=host
    version=subprocess.check_output(["git","rev-parse","HEAD"],cwd=ROOT,text=True).strip()
    sdk_version=subprocess.check_output([bins["mikasa"],"--version"],text=True).strip()
    if args.only and args.output.exists():
        previous=json.loads(args.output.read_text(encoding="utf-8"))
        results=previous["results"]
        for result in results.values():
            result.setdefault("source_base",previous["source"])
            result.setdefault("sdk_version",previous.get("mikasa_version",""))
        # Entries kept from another system stay attributed to it.
        recorded=previous.get("host",host)
    unknown=set(args.only or ())-entries.keys()
    if unknown:parser.error(f"unknown entries {unknown}")
    with tempfile.TemporaryDirectory(prefix="mikasa-cli-examples-") as tmp:
        work=Path(tmp).resolve()
        env=os.environ.copy()
        env.update({"NO_COLOR":"1","CLICOLOR_FORCE":"0","TERM":"dumb","LANG":"C.UTF-8",
                    "PATH":str(bins["mikasa"].parent)+os.pathsep+env.get("PATH",""),
                    "MIKASA_PACKAGE_CACHE":str(work/"package-cache"),
                    "ASTRA_CACHE_DIR":str(work/"astra-cache")})
        # SDK binaries and cache are explicit; writes in examples stay under the temporary directory.
        class Handler(http.server.SimpleHTTPRequestHandler):
            def log_message(self,*_):pass
        server=None
        if any(item.get("local_http") for key,item in entries.items() if not args.only or key in args.only):
            handler=functools.partial(Handler,directory=str(FIXTURES))
            server=http.server.ThreadingHTTPServer(("127.0.0.1",18080),handler)
            thread=threading.Thread(target=server.serve_forever,daemon=True)
            thread.start()
        try:
            for key,item in entries.items():
                if args.only and key not in args.only:continue
                result=capture(key,item,args,env,work,bins)
                result["source_base"]=version
                result["sdk_version"]=sdk_version
                if recorded!=host:result["host"]=host
                results[key]=result
                print(f"{key}: {result['state']}",flush=True)
                if result["state"]=="failed":
                    print(json.dumps(result,ensure_ascii=False),flush=True)
        finally:
            if server:server.shutdown();server.server_close()
    receipt={"source":version,"working_tree_modified":bool(subprocess.check_output(["git","status","--porcelain"],cwd=ROOT,text=True).strip()),"host":recorded,
             "mikasa_version":sdk_version,
             "results":results}
    args.output.write_text(json.dumps(receipt,ensure_ascii=False,indent=2)+"\n",encoding="utf-8",newline="\n")
    return 1 if any(x["state"]=="failed" for x in results.values()) else 0

if __name__=="__main__":
    raise SystemExit(main())
