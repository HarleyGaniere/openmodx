"""Find the bytes of a Performance dump that hold values an editor shows.

Read the values off the editor for every Part in use, put them in TARGETS,
save the same Performance with `openmodx performance --save dump.syx`, and:

    python3 -I tools/mapping/match-values.py dump.syx

A list of values that differs between Parts usually matches one address.
"""
import sys

data = open(sys.argv[1], "rb").read()
blocks = {}
for msg in data.split(b"\xf7"):
    if msg.startswith(b"\xf0\x43"):
        blocks[msg[8:11]] = msg[11:-1]  # data, without the checksum

PARTS = range(5)
NOTES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"]


def note(name):
    i = len(name.rstrip("-0123456789"))
    return NOTES.index(name[:i]) + (int(name[i:]) + 2) * 12


def signed(xs):
    return [x + 64 for x in xs]


# "CFX + FM EP", Parts 1-5, as the editor showed them.
TARGETS = {
    "Volume": [53, 106, 127, 127, 62],
    "Cutoff": signed([40, 49, 1, 58, 1]),
    "Reso": signed([2, 1, 63, 63, 2]),
    "Attack": signed([3, 3, 7, 4, 63]),
    "Release": signed([3, 4, 63, 33, 63]),
    "Key low": [note(x) for x in ["G#-2", "G#-2", "C#2", "E6", "C-2"]],
    "Key high": [note(x) for x in ["G8", "G8", "C-2", "F#2", "D#6"]],
    "MS": [1, 1, 0, 0, 0],
}

for name, want in TARGETS.items():
    hits = []
    for hi, mid, lo in list(blocks):
        if hi != 0x31 or mid & 0x0F or lo:
            continue
        t = mid >> 4
        vals = [blocks.get(bytes([0x31, (t << 4) | p, 0])) for p in PARTS]
        if any(v is None for v in vals):
            continue
        for off in range(min(len(v) for v in vals)):
            if [v[off] for v in vals] == want:
                hits.append(f"31 {t}P {off:02X}")
    print(f"{name:9} {want}: {', '.join(hits) or 'no match'}")
