#!/usr/bin/env python3
"""Pack one trusted freestanding Linux amd64 ELF in a deterministic scratch OCI layout.

No engine/daemon, image pull, network, subprocess or root privileges required.
This checks ELF shape, not the behavior or security of the supplied program.
"""
import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path
import stat
import struct
import tarfile

MAX_ELF = 256 * 1024 * 1024
OCI_CONFIG = "application/vnd.oci.image.config.v1+json"
OCI_MANIFEST = "application/vnd.oci.image.manifest.v1+json"
OCI_LAYER = "application/vnd.oci.image.layer.v1.tar+gzip"
OCI_INDEX = "application/vnd.oci.image.index.v1+json"


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def json_bytes(value):
    return json.dumps(value, ensure_ascii=True, sort_keys=True, separators=(",", ":")).encode("ascii")


def checked_elf(path):
    meta = path.lstat()
    if not stat.S_ISREG(meta.st_mode) or meta.st_size > MAX_ELF:
        raise ValueError("input must be a regular ELF file of at most 256 MiB")
    with path.open("rb") as stream:
        data = stream.read(MAX_ELF + 1)
    if len(data) < 64 or len(data) > MAX_ELF:
        raise ValueError("ELF size is invalid")
    if data[:7] != b"\x7fELF\x02\x01\x01":
        raise ValueError("expected little-endian ELF64")
    # Linux/x86-64 Astra can generate static position-independent ET_DYN.
    # A valid entry in an executable load and absence of PT_INTERP/PT_DYNAMIC
    # distinguish the accepted freestanding image shape from shared libraries.
    e_type, machine, version, entry, phoff, _, _, ehsize, phentsize, phnum, _, _, _ = struct.unpack_from("<HHIQQQIHHHHHH", data, 16)
    if e_type not in (2, 3) or machine != 62 or version != 1 or ehsize != 64 or phentsize != 56 or not 1 <= phnum <= 128:
        raise ValueError("expected static Linux amd64 ELF executable with valid program headers")
    if phoff < 64 or phoff + phentsize * phnum > len(data):
        raise ValueError("program headers exceed file")
    has_load = False
    entry_loaded = False
    for i in range(phnum):
        p_type, flags, offset, vaddr, _, filesz, memsz, _ = struct.unpack_from("<IIQQQQQQ", data, phoff + i * phentsize)
        if p_type in (2, 3):
            raise ValueError("dynamic segment or ELF interpreter is incompatible with scratch")
        if p_type == 1:
            if offset + filesz > len(data) or filesz > memsz:
                raise ValueError("invalid load segment")
            has_load = True
            if flags & 1 and vaddr <= entry < vaddr + filesz:
                entry_loaded = True
    if not has_load or not entry_loaded:
        raise ValueError("entry must lie in an executable file-backed load segment")
    return data


def create_layout(elf_path, output, tag="local"):
    elf = checked_elf(elf_path)
    if not tag or len(tag) > 128 or any(c not in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.-" for c in tag) or tag[0] in ".-":
        raise ValueError("invalid OCI reference tag")
    tar = io.BytesIO()
    with tarfile.open(fileobj=tar, mode="w", format=tarfile.USTAR_FORMAT) as archive:
        info = tarfile.TarInfo("app")
        info.size, info.mode, info.mtime = len(elf), 0o555, 0
        info.uid = info.gid = 0
        info.uname = info.gname = ""
        archive.addfile(info, io.BytesIO(elf))
    raw_layer = tar.getvalue()
    compressed = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=compressed, mtime=0, compresslevel=9) as gz:
        gz.write(raw_layer)
    layer = compressed.getvalue()
    config = json_bytes({
        "architecture":"amd64","os":"linux",
        "config":{"User":"65532:65532","Entrypoint":["/app"],"WorkingDir":"/"},
        "rootfs":{"type":"layers","diff_ids":[digest(raw_layer)]},
        "history":[{"created_by":"mikasa pack-native-oci"}],
    })
    def descriptor(media, data):
        return {"mediaType":media,"digest":digest(data),"size":len(data)}
    manifest = json_bytes({"schemaVersion":2,"mediaType":OCI_MANIFEST,
        "config":descriptor(OCI_CONFIG,config),"layers":[descriptor(OCI_LAYER,layer)]})
    index = json_bytes({"schemaVersion":2,"mediaType":OCI_INDEX,"manifests":[{
        **descriptor(OCI_MANIFEST,manifest),"platform":{"architecture":"amd64","os":"linux"},
        "annotations":{"org.opencontainers.image.ref.name":tag}}]})
    layout=json_bytes({"imageLayoutVersion":"1.0.0"})

    # Fail rather than overwrite an existing layout or follow a destination symlink.
    output.mkdir(exist_ok=False)
    blobs=output/"blobs"/"sha256"
    blobs.mkdir(parents=True)
    for data in (config,layer,manifest):
        (blobs/digest(data).split(":")[1]).write_bytes(data)
    (output/"index.json").write_bytes(index)
    (output/"oci-layout").write_bytes(layout)
    return {"elf_bytes":len(elf),"layer_bytes":len(layer),"layout_bytes":sum(map(len,(config,layer,manifest,index,layout))),"manifest":digest(manifest),"layer":digest(layer)}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf",type=Path,help="trusted freestanding Linux x86-64 AOT executable")
    parser.add_argument("output",type=Path,help="new OCI layout directory (must not exist)")
    parser.add_argument("--tag",default="local")
    args=parser.parse_args()
    try:
        result=create_layout(args.elf,args.output,args.tag)
    except (OSError,ValueError,struct.error) as error:
        parser.exit(1,f"pack-native-oci: {error}\n")
    print(json.dumps(result,indent=2,sort_keys=True))

if __name__=="__main__":
    main()
