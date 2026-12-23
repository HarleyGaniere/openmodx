# The MODX and Montage's library files

`.X8U` (User), `.X8L` (Library) and `.X8A` (All) from the MODX, and
`.X7U`, `.X7L` and `.X7A` from the Montage, are one format. They start
with `YAMAHA-YSFC`, followed by a version: 5.0.0 or 5.0.1, or 4.0.4 or
4.0.5 (the version doesn't say which synth: packs ship .X7L files with
5.0.0 inside and .X8L files with 4.0.5). The `ysfc` crate reads and writes them,
keeping every byte. It follows Chris Webb's notes on the Montage's files
(github.com/arachsys/montage, `docs/files/structure.md`) and what
ConvertWithMoss (github.com/git-moss/ConvertWithMoss) does with them. Its
layout was checked against dozens of real MODX and Montage files: all
match it, with nothing left over.

## Layout

All sizes and offsets are u32 big-endian unless said otherwise.

| Offset | What |
|---|---|
| 0x00 | `YAMAHA-YSFC`, zero-padded to 16 bytes |
| 0x10 | version, e.g. `5.0.1`, zero-padded to 16 bytes |
| 0x20 | catalogue size |
| 0x24 | FF × 12 |
| 0x30 | library info size |
| 0x34 | FF × 8 (written as is) |
| 0x3C | timestamp |
| 0x40 | catalogue: 8 bytes a block, its id then its offset in the file |
| | library info |
| | blocks, one after another |

The catalogue's order need not be the blocks' order (`.X8A` files list
them in pairs, E then D, but store them in another order).

A block is its id (4 letters), the size of what follows it, a count, and
that many items. Each item is a 4-letter tag (`Entr` or `Data`), a size,
then that many bytes. Blocks come in pairs: `Exxx` is the list of entries,
and `Dxxx` holds the data, in the same order.

An entry (`Entr`): size of its data, offset of its `Data` item counted
from its data block's id, program number, 6 flag bytes, 4 bytes of time,
then the name and title, each ending in a zero byte, and more bytes that
differ by kind.

| Pair | What |
|---|---|
| EPFM / DPFM | Performances; program 0x3F, bank (0x20 = User 1, or a Library file's first bank), number |
| EWFM / DWFM | Waveforms' keybanks; program bank (1 User, 2..9 Library 1..8) << 16, number |
| EWIM / DWIM | Waveforms' sound |
| ELST / DLST | Live Sets |
| EARP / DARP | Arpeggios |
| ECRV / DCRV | Curves |
| EMSQ / DMSQ | Motion Sequences |
| ESYS / DSYS | Settings |
| EPTN, EPAT, EPCH, ESNG, ESPG, ESOM, EFVT | Patterns, Songs and the rest |

Names have a category number in front: `81:Seattle Cellos`,
`256:Gong.wav`.

## Waveforms

A `DWFM` item: a u16 little-endian keybank count, 2 more bytes (always 0
so far), then 64 bytes a keybank. The u32s in a keybank are
little-endian.

| Byte | What |
|---|---|
| 0, 1 | lowest and highest key (60 = C3) |
| 2, 3 | lowest and highest velocity |
| 4 | level: 255 is 0 dB, 0.375 dB a step |
| 5 | pan, 64 centre |
| 7 | 1 mostly (0 or 255 now and then) |
| 8 | root key |
| 9, 10 | coarse and fine tune, 64 = 0 |
| 11 | channels: 2 for each half of a stereo pair |
| 13 | 2 |
| 14 | 5: 16-bit samples (all seen so far) |
| 15 | loop: 0 forward, 1 off, 2 backward |
| 16 | encrypted |
| 18 | loop start % 16 |
| 19 | 1, then 12 zeros |
| 32 | 00 00 FF FF mostly |
| 36 | sample rate (44100, 48000 or 22050 seen) |
| 40 | where it starts |
| 44 | loop start / 16 |
| 48 | loop end, the last sample played |
| 56 | sample number |
| 60 | length in samples |

A stereo zone is two keybanks in a row with the same ranges, left then
right.

A `DWIM` item: a u32 big-endian count (one a keybank), then for each a
u32 big-endian size and that many bytes of 16-bit little-endian mono
samples.

One Library file seen has a waveform whose `DWIM` item is damaged (its
sizes don't add up). It is kept as it is, and its sound shows as
damaged.

## New files

A new file (`File::new`) is the header with its sizes, an empty
catalogue, and a library info area of 80 bytes of FF and a zero count.
Blocks are added as needed. Entries get numbers counting up from 10001,
and the header keeps the next free one at 0x3C. A new User waveform is
numbered after the file's own, and its keybanks get sample numbers after
the file's highest. Each channel of a WAV is a keybank of its own, as in
the MODX's own files. This follows what ConvertWithMoss writes when it
makes waveform-only files.

## Performances

A Performance's entry has the program `0x3F` `0x20+bank` `slot`, so 1:1
is `3F 20 00`. Its name is the category and its first Part's name,
padded to 20 characters (`256:My Bells            `); its title is the
Performance's own name. Flag 3 is 2 for a one-Part Performance, flags 4
and 5 hold the category bit (0 with no category), and the extra bytes
list the waveforms it uses, a u32 BE each (`0x1_0000 | n` for User n).

Its data item is a run of blocks, each a u32 BE length then its bytes:

1. the common settings (512 bytes on the MODX), starting with the name in
   21 bytes, zero-padded;
2. four effect blocks (61, 63, 18 and 63 bytes);
3. a u32 Part count, then a block per Part (763 bytes), starting with its
   name in 20 bytes, space-padded, and a zero; then its type and
   categories;
4. the A/D Part (143) and the digital Part (7);
5. for each Part, a u32 type (0 AWM2, 1 drum, 2 FM-X) and a u32 count n,
   then n element blocks (149 bytes) for AWM2 and drum Parts, n+1 for
   FM-X. Byte 0 of an element is its switch, byte 1 its waveform's bank
   (0 Preset, 1 the file's own, 2 to 9 a Library) and its last two bytes
   the waveform's number, u16 LE;
6. the rest, blocks of their own: the Super Knob (438 bytes), the common
   motion sequence settings and knob values (14), a motion sequence block
   for each Part and then the Performance's (1653 each), more common
   settings (10) and each Part's arpeggio settings (58).

### From the file to SysEx

The values are those the SysEx parameters carry, one byte a setting in
Data List order, so most SysEx blocks are runs of file bytes copied as
they are. `crates/ysfc/src/dpfm.rs` holds the map, learnt by reading
Performances from a MODX and comparing them with the same ones in a
library file, byte for byte. What it knows so far:

- A Part's 763 bytes: name and settings to byte 306, then 8 Scenes of 22
  bytes (SysEx `36 sP`), 8 knob names of 17 (`37 0P`, 16 each), then 16
  Control Sets of 9 (`38 0P`, `38 1P`). The common block is laid out the
  same way: 64 bytes of settings, 8 Scenes of 21, 8 knob names of 17 from
  232, 16 Control Sets from 368.
- A Control Set is `switch, source, destination, 6 more` in the file and
  `source, destination (2 bytes), 6 more` in SysEx; a set that is off
  has destination 0 in SysEx (and 1 in the file).
- An effect block is the type's two bytes and the preset as 16-bit
  little-endian values (with two values SysEx doesn't have between
  them), the 24 settings the same way from byte 10, then a few bytes in
  another order than SysEx's.
- A motion sequence block is a 13-byte header, then 4 lanes, each 10
  bytes of settings (`30 49` / `31 1P`, each lane followed by 6 zeros in
  SysEx) and 8 sequences of 50 bytes, copied as they are (`30 Ls`,
  `32+L sP`). The Super Knob's block is its settings (28), its lane (10)
  and its 8 sequences (`30 6s`).
- Tempo is 16-bit little-endian at byte 8 of the 10-byte block; the eight
  knob values are bytes 6 to 13 of the 14-byte block.
- A Part's settings (`31 0P`) are spread over its first 307 bytes (its
  two insertion effects at 171 and 229, laid out like the Performance's
  effects); its knob values and motion sequence switch are in the head of
  its motion sequence block, its swing in its arpeggio block.
- A Part's arpeggio block (58 bytes): the 8 arpeggio numbers (16-bit
  little-endian, three SysEx bytes each in `31 6P`), then its switches
  and settings, with offsets centred on 128 as two SysEx bytes.
- An AWM2 Element (149 bytes) gives `41 eP` and `42 eP` (from byte 91).
  Its 16 Control Set switches are a byte each (22 to 37), 7 to a SysEx
  byte; its waveform is bank 0 for a Preset waveform and 8 for one of the
  file's own, the number u16 LE in the last two bytes. Preset waveforms
  keep their numbers. The MODX numbers a file's own waveforms when it
  loads the file: 1, 2, 3… in the order its Performances first play them
  (Performance by Performance in the file's order, Part by Part, Element
  or drum key by Element, on or off), and waveforms nothing plays get no
  number. Sent to the edit buffer, bank 8 plays the loaded Library's
  waveforms: a Performance using them plays right while its Library is
  loaded (tried on the MODX).
- A Part the file keeps but doesn't use has 0 in Part byte 24; only the
  used Parts are sent.
- Names: past the zero that ends them the file has leftover bytes. A
  Performance's name drops its trailing spaces in SysEx, a Part's keeps
  them.
- All of this is format 5.0.1. Older files lay a Performance out
  differently: a Part is 755 bytes in 5.0.0 and 762 in 4.0.5 (whose A/D
  Part is 142), so the conversion refuses them. The MODX itself refuses
  to load a 4.0.5 Library ("Illegal file").
- From 5.0.0 to 5.0.1 new settings were added, 0 when off (found by comparing packs
  shipped in both formats, checked on 58 Performances):
  - Performance common, 432 to 512 bytes: the 8 groups of 11 bytes from
    64 become groups of 21, the 11 bytes then 10 zeros;
  - Part, 755 to 763: the 8 groups of 21 bytes from 307 become groups of
    22, the new byte (0 or 1) at the end;
  - Element and drum key, 146 to 149: three zeros at 144 (Element) or 132
    (drum key);
  - FM-X common, 67 to 70: three zeros at its end; operators are the same;
  - System, 655 to 704: four zeros at 44 and a fixed 45-byte tail.
  - effects: an insertion effect (Part bytes 171 and 229) and the
    Variation effect (the second effect block) keep a running number at
    byte 4, after category (byte 0) and type (byte 2). 5.0.1 adds category
    13 types 40, 41 and 42 as 81 to 83, so types 48, 64, 80 and 96 go from
    81..84 to 84..87. The Reverb and Master effects number theirs apart.
  Arpeggios and waveforms are the same. Live Sets changed size and
  Patterns and Songs changed kind (`DPTN`/`DSNG` became `DPAT`/`DPCH`), so
  `openmodx update` leaves those out. An updated copy of a 38-Performance
  5.0.0 Library loads and plays on the MODX.
- From 4.0.5 (Montage) to 5.0.1, found from the same 502 Performances in
  a MODX backup and its Montage-format copy: a Part gains a byte at 304
  (1 on Part 1, 0 on the others there; MODX packs often have 1 on the
  others too, and nothing else in the Part says which), and the A/D Part
  one at 140 (always 1). Everything else is laid out as in 5.0.1: the
  common block, effects and their numbers, Elements, drum keys, FM-X, Live
  Sets, arpeggios and waveforms. The system settings (709 bytes) are the
  Montage's own, naming it, so `openmodx update` leaves them out. An
  updated copy of a 4.0.5 Library the MODX had refused ("Illegal file")
  loads on the MODX, and its multi-Part Performances play every Part.
- From 4.0.4 (older Montage) to 5.0.1: a 4.0.4 Performance is a 5.0.0
  one without the same two bytes 4.0.5 has (a Part of 754 bytes gains one
  at 304, 1 on Part 1; the A/D Part of 142 one at 140, 1), but its effects
  are numbered as in 5.0.1 already. With those added it updates as a 5.0.0
  one, effects left as they are. Live Sets, Patterns, Songs and system
  settings are left out. Checked against a MODX backup holding the same
  pack: all 112 shared Performances come out the same, once the pack's own
  waveforms (bank 1 in the file, a Library bank once loaded, numbered by
  the MODX) are left out of the comparison.
- The file keeps every Part up to the last one in use (a Performance
  using Parts 1, 2 and 9 has nine), so file Part k is Part k.

- An FM-X Part's voice blocks are its common block (`48 0P`) and its 8
  operators (`49 tP`, operator t from block 1 + t). A drum Part's are its
  73 keys (`5P kk`, key kk from block kk), laid out like an Element's
  first bytes: the waveform the same way, its Control Set switches 7 to
  a byte.
- Not placed yet: operator bytes 38 and 41 to 46 (0 nearly always; 41
  is a small signed value), drum key byte 13 (always 0 so far), some
  constants of `31 0P`, the A/D and digital input Parts (`30 43`/`44`,
  `30 4E`/`4F`) and the Part's zones (`31 5P`): in the 92 Performances
  they never or hardly ever vary, so they keep the Init's values.

Every byte placed, own waveform numbers included, has been checked
against what the MODX sends for 92 Performances of a third-party
Library. Played on the MODX from the file, Performances with FM-X, drum
and own-waveform Parts sound as the originals do.
FM-X and drum blocks the starting Performance lacks start from zeros.

Bytes the map doesn't place yet keep the values of the Performance the
conversion starts from (the MODX's Init). A new Performance starts from
an initial one (`crates/ysfc/templates`, from ConvertWithMoss), named and
pointed at the waveform in Element 1.

