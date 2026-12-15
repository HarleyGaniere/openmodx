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
6. the rest (Super Knob, arpeggios and so on).

The values are those the SysEx parameters carry, but laid out and packed
differently; the full map isn't done yet. A new Performance starts from
an initial one (`crates/ysfc/templates`, from ConvertWithMoss), named and
pointed at the waveform in Element 1.

