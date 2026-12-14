# What the MODX says over MIDI

Notes from a relay capture between another editor and a MODX, about
3.5 minutes long. Confirmed means seen in the capture and checked by the
tests in `crates/modx-sysex/tests/capture.rs`; everything else is marked
as a guess.

## The unit

- Identity reply: `F0 7E 7F 06 02 43 00 41 58 06 0F 00 00 7F F7`:
  Yamaha (`43`), family `00 41`, member `58 06`, version `0F 00 00 7F`.
- It answers an identity request sent to its device number
  (`F0 7E 00 06 01 F7` for device 0), and not one sent to all devices
  (`7F`). It replies as device `7F` all the same.
- SysEx model ID `07`, group `7F 1C`, device number 0 in every message.
- The MODX answers parameter requests in 2–3 ms.

## Bulk dumps (confirmed)

- The byte count `bh bl` is the number of bytes from the model ID through
  the last data byte: model ID, three address bytes, then the data.
- The checksum makes the model ID, address, data and checksum add up to 0
  in their lower 7 bits. The byte count is left out.
- Every one of the capture's 2,709 dumps checks out this way.

## Reading the current Performance (confirmed)

`F0 43 20 7F 1C 07 0E 25 00 F7` (a bulk request for `0E 25 00`) gets the
edit buffer back as a run of bulk dumps, from a header `0E 25 00` to a
footer `0F 25 00`, both with no data. The middle byte's low nibble is the
Part (0..F); only Parts in use are sent: 130 dumps for a one-Part
Performance, 387 for five.

| Address      | Size  | What it is |
|--------------|-------|------------|
| `00 7F 00`   | 4     | unknown (`01 00 00 00` every time) |
| `30 mm 00`   | 4–128 | Performance common, 58 blocks |
| `30 40 00`   | 94    | starts with the Performance's name, 20 characters |
| `31 tP 00`   | 17–121| Part P common, t = 0..6 |
| `31 0P 00`   | 121   | starts with Part P's name, 20 characters |
| `32 eP 00` .. `35 eP 00` | 50 each | Part P, element e = 0..7 (guess: AWM2 elements) |
| `36 eP 00`   | 26    | Part P, element e |
| `37 0P 00`   | 128   | Part P |
| `38 0P 00`, `38 1P 00` | 117, 27 | Part P |
| `41 oP 00`, `42 oP 00` | 103, 70 | Part P, o = 0..7 (guess: FM-X operators) |
| `48 0P 00`   | 86    | Part P (guess: a drum Part; seen only on Part 5 of a five-Part Performance, which had no `41`/`42` blocks) |
| `49 tP 00`   | 47    | Part P, t = 0..7, with `48` |

The MODX also sent, without being asked, a run headed `0E 52 00` and
ended by `0F 52 00`: the same Part blocks for Part 1 alone. That was
probably a Part being changed on the instrument.

## Single parameters (confirmed)

Within each block, the last address byte picks the parameter, and
parameter changes and requests use the same addresses. For example, the
MODX sent `31 00 00`..`31 00 07` as `Lo-fi   ` one character each: the
start of Part 1's name, which is where the `31 00 00` block keeps it.

- Setting a value: the editor sends a parameter change, then a parameter
  request for the same address, and the MODX replies with a parameter
  change holding the value it took.
- When something changes on the instrument, the MODX sends parameter
  changes on its own.
- The editor polls these while it's open (guess: knob and meter values
  for its display): `30 40 53`..`30 40 5A` (eight in a row) and
  `31 0P 6A` for every Part in use.

## Part parameters (confirmed)

From the MODX Performance Editor's "Performance Parts - General" page:
each control moved once in the editor, running in Xephyr and driven by
`tools/xdrive` through `openmodx relay` (`tools/mapping/general-tab.sh`),
or its value matched against a bulk dump (`tools/mapping/match-values.py`).
`P` is the Part, 0..F. The table is `params::PART_GENERAL` in
`modx-sysex`.

| Parameter | Address | Values |
|---|---|---|
| Mute | `31 0P 18` | 0/1 |
| Volume | `31 0P 24` | 0..127 |
| Pan | `31 0P 25` | 64 = C, below is L, above is R |
| Reverb Send | `31 0P 29` | 0..127 |
| Variation Send | `31 0P 2A` | 0..127 |
| Insertion A/B | `31 0P 26` | bit 0 A, bit 1 B |
| Note Shift | `31 0P 2D` | 64 = 0 |
| Note Limit Low / High | `31 0P 1E` / `1F` | MIDI note, 0 = C-2 |
| Attack | `31 0P 46` | 64 = 0 |
| Release | `31 0P 49` | 64 = 0 |
| Cutoff | `31 0P 50` | 64 = 0 |
| Resonance | `31 0P 51` | 64 = 0 |
| Motion Seq on | `31 0P 74` | 0/1 |
| Arpeggio on | `31 6P 00` | 0/1 |

- The editor's Solo has no parameter of its own: it sets Mute on all 16
  Parts.
- The "Ins" checkbox sent `31 0P 19 = 00` both when ticked and unticked,
  so it isn't mapped yet.

## Choosing a Performance (confirmed)

Plain MIDI on channel 1: Bank Select MSB (CC 0) 64, Bank Select LSB
(CC 32), then Program Change. The editor sent LSB 0 with programs 0 and 1,
and LSB 79 with program 127.
