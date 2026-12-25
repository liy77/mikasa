"""Prepare a paired release benchmark of the exact production codec sources.

Usage:
  python production_ab.py --baseline REV --workspace /path/to/scratch
  cd /path/to/scratch
  cargo build --locked --offline --release
  ./target/release/mikasa-zlib-benchmark data 31 > samples.tsv

The only edits to an old/new service source are its module import path.
The same deterministic corpora and reference data as compare.py are used.
No network, new dependency or change to the production library is required.
"""
import argparse
import pathlib
import shutil
import subprocess
import zlib
from compare import corpora

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--baseline",required=True)
    parser.add_argument("--workspace",type=pathlib.Path,required=True)
    args=parser.parse_args()
    here=pathlib.Path(__file__).resolve().parent
    root=here.parent.parent
    target=args.workspace.resolve()
    src=target/"src"
    data=target/"data"
    src.mkdir(parents=True,exist_ok=True);data.mkdir(exist_ok=True)
    shutil.copyfile(here/"Cargo.toml",target/"Cargo.toml")
    shutil.copyfile(here/"Cargo.lock",target/"Cargo.lock")
    shutil.copyfile(here/"src"/"production_ab.rs",src/"main.rs")
    for rev,prefix in [(args.baseline,"old"),(None,"new")]:
        for rel,kind in [("std/zlib_bytes.rs","codec"),("crates/astra-vm/src/native_services/compression.rs","service")]:
            text=(subprocess.check_output(["git","show",f"{rev}:{rel}"],cwd=root).decode()
                  if rev else (root/rel).read_text(encoding="utf-8"))
            if kind=="service":
                text=text.replace("crate::zlib_bytes",f"crate::{prefix}_codec")
            (src/f"{prefix}_{kind}.rs").write_text(text,encoding="utf-8")
    for name,raw in corpora().items():
        (data/f"{name}.raw").write_bytes(raw)
        (data/f"{name}.zlib").write_bytes(zlib.compress(raw,1))
if __name__=="__main__":main()
