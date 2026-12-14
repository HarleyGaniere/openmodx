"""Compare two Performance dumps byte by byte.

    python3 -I tools/mapping/diff-dumps.py before.syx after.syx
"""
import sys


def load(path):
    blocks = {}
    for msg in open(path, "rb").read().split(b"\xf7"):
        if msg.startswith(b"\xf0\x43"):
            blocks[msg[8:11]] = msg[11:-1]
    return blocks


a, b = load(sys.argv[1]), load(sys.argv[2])
for addr in sorted(set(a) | set(b)):
    x, y = a.get(addr), b.get(addr)
    if x is None or y is None:
        print(f"  NOT BACK: block {addr.hex(' ').upper()} only in one dump")
        continue
    for i, (p, q) in enumerate(zip(x, y)):
        if p != q:
            print(f"  NOT BACK: {addr[:2].hex(' ').upper()} {i:02X} was {p:02X}, now {q:02X}")
