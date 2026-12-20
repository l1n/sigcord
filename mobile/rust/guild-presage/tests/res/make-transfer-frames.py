"""Encode transfer-frames.txtpb with protoc into transfer-frames.bin:
varint-length-prefixed messages, as in a Signal backup before gzip.
Usage: python3 make-transfer-frames.py PROTOC DIR_WITH_BACKUP_PROTO"""
import subprocess, sys, pathlib
protoc, protodir = sys.argv[1], sys.argv[2]
here = pathlib.Path(__file__).parent
blocks = [b.strip() for b in (here / "transfer-frames.txtpb").read_text().split("\n---\n")]
blocks = ["\n".join(l for l in b.splitlines() if not l.startswith("#")).strip() for b in blocks]
out = bytearray()
for i, b in enumerate(blocks):
    kind = "signal.backup.BackupInfo" if i == 0 else "signal.backup.Frame"
    enc = subprocess.run([protoc, f"--encode={kind}", f"-I{protodir}", "backup.proto"], input=b.encode(), capture_output=True, check=True).stdout
    n = len(enc)
    while True:
        byte = n & 0x7F
        n >>= 7
        out.append(byte | (0x80 if n else 0))
        if not n:
            break
    out += enc
(here / "transfer-frames.bin").write_bytes(out)
print(len(blocks), "messages,", len(out), "bytes")
