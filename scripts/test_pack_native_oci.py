"""Daemon-free OCI packer regression tests."""
import gzip
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import struct
import tarfile
import tempfile
import unittest

spec=importlib.util.spec_from_file_location("pack_native_oci",Path(__file__).with_name("pack-native-oci.py"))
pack=importlib.util.module_from_spec(spec)
spec.loader.exec_module(pack)


def sample_elf(program_type=1):
    # Structural witness only; integration uses an actual emitted Astra ELF.
    header = b"\x7fELF\x02\x01\x01" + bytes(9)
    header += struct.pack("<HHIQQQIHHHHHH",2,62,1,0x400078,64,0,0,64,56,1,0,0,0)
    ph = struct.pack("<IIQQQQQQ",program_type,5,0x78,0x400078,0x400078,1,1,0x1000)
    return header+ph+b"\xc3"


class OciTests(unittest.TestCase):
    def test_repeatable_digest_and_single_nonroot_layer(self):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp); elf=root/"app";elf.write_bytes(sample_elf())
            first=pack.create_layout(elf,root/"one")
            second=pack.create_layout(elf,root/"two")
            self.assertEqual(first,second)
            layout=root/"one";index=json.loads((layout/"index.json").read_text())
            manifest_desc=index["manifests"][0]
            manifest_data=(layout/"blobs/sha256"/manifest_desc["digest"].split(":")[1]).read_bytes()
            self.assertEqual(pack.digest(manifest_data),manifest_desc["digest"])
            self.assertEqual(len(manifest_data),manifest_desc["size"])
            manifest=json.loads(manifest_data)
            config=json.loads((layout/"blobs/sha256"/manifest["config"]["digest"].split(":")[1]).read_bytes())
            self.assertEqual(config["config"]["User"],"65532:65532")
            self.assertEqual(config["config"]["Entrypoint"],["/app"])
            layer=(layout/"blobs/sha256"/manifest["layers"][0]["digest"].split(":")[1]).read_bytes()
            raw=gzip.decompress(layer)
            self.assertEqual(config["rootfs"]["diff_ids"],[pack.digest(raw)])
            with tarfile.open(fileobj=io.BytesIO(raw)) as archive:
                self.assertEqual(archive.getnames(),["app"])
                self.assertEqual(archive.getmember("app").mode,0o555)
                self.assertEqual(archive.extractfile("app").read(),elf.read_bytes())
            with self.assertRaises(FileExistsError):
                pack.create_layout(elf,layout)
    def test_reject_dynamic_interpreter_and_truncated_elf(self):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp)
            for data in (sample_elf(3),sample_elf(2),b"bad"):
                elf=root/"app";elf.write_bytes(data)
                with self.assertRaises(ValueError):
                    pack.create_layout(elf,root/"out")
                self.assertFalse((root/"out").exists())

if __name__=="__main__":
    unittest.main()
