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
| `00 7F 00`   | 4     | not in the Data List. `01 00 00 00` in all 23 Performances read (User, Preset banks 1..16, GM, GM Drum); a parameter request for it answers `01`, so it is a live value, likely a format version. Left alone: it is outside the Performance area |
| `30 70 00`, `30 71 00` | 4 | reserved: all 0 in every Performance read; the MODX ignores parameter changes and requests for them, and zeroes them when a full dump carries other values (checked) |
| `30 mm 00`   | 4–128 | Performance common, 58 blocks |
| `30 ls 00`, l = 0..3, s = 0..7 | 50 | A/D Input Motion SEQ lane l + 1, sequence s + 1 |
| `30 43 00`, `30 44 00` | 68 | A/D Input Insertion Effect A and B |
| `30 50 00`   | 128   | the 8 Assignable Knob names, 16 characters each |
| `30 6s 00`   | 50    | Super Knob Motion SEQ sequence s + 1 |
| `30 40 00`   | 94    | starts with the Performance's name, 20 characters |
| `31 tP 00`   | 17–121| Part P common, t = 0..6 |
| `31 0P 00`   | 121   | starts with Part P's name, 20 characters |
| `32 sP 00` .. `35 sP 00` | 50 each | Part P's Motion SEQ lanes 1..4, sequence s + 1 (see [Motion sequences](#motion-sequences)) |
| `36 sP 00`   | 26    | Part P's mixing for Scene s + 1 (see [Scene mixing](#scene-mixing)) |
| `37 0P 00`   | 128   | Part P's 8 Assignable Knob names, 16 characters each ("Assigned" is the default) |
| `38 0P 00`, `38 1P 00` | 117, 27 | Part P's Control Sets 1..13 and 14..16 |
| `41 oP 00`, `42 oP 00` | 103, 70 | AWM2 element o + 1 of Part P (absent on an FM-X Part); see [AWM2 elements](#awm2-elements) |
| `48 0P 00`   | 86    | FM-X Part P common (confirmed: see FM-X below) |
| `49 tP 00`   | 47    | FM-X Part P, operator t + 1 |
| `5P kk 00`   | 47    | Drum Part P, key kk (0 = C0 .. 48 = C6); see [The Data List](#the-data-list) |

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

## Parameters (confirmed)

Mapped from the MODX Performance Editor running in Xephyr: each control
moved once with `tools/xdrive` while `openmodx relay` logged what the
editor sent (`tools/mapping/map.sh`), then put back and the whole
Performance compared with a dump taken before; or its values matched
against a bulk dump (`tools/mapping/match-values.py`). The tables are
`params::PERFORMANCE` and `params::PART` in `modx-sysex`; `openmodx
performance --all` shows every one. `P` is the Part, 0..F.

Inferred, not moved: Knobs 3..7 and Part Knobs 3..7 (between 1/2 and 8),
Receive Knobs 3..7 (bits 1..5, between Knob 2 and Knob 8), and Velocity
Limit High (next to Low, 127 in every dump).

- The editor's wheel moves list entries the other way from numbers: up
  goes towards the first entry.
- Solo is not a parameter: the editor sets Mute on all 16 Parts.
- The "Ins" box on the General page and "Enable" on InsFX are the same
  parameter, `31 0P 19`.

### Performance

| Page | Parameter | Address | Values |
|---|---|---|---|
| Common | Volume | `30 40 38` | 0..127 |
| Common | Tempo | `30 40 2C` | 2 bytes, 7 bits each |
| Common | Reverb | `30 41 46` | 0/1 |
| Common | Variation | `30 42 47` | 0/1 |
| Common | Master Effect | `30 46 47` | 0/1 |
| Common | Arpeggio | `30 47 03` | 0/1 |
| Common | Arpeggio Select | `30 47 00` | list, from 0 |
| Common | Motion Seq | `30 48 00` | 0/1 |
| Common | Motion Seq Select | `30 48 01` | list, from 0 |
| Knobs | Knob 1 | `30 40 53` | 0..127 |
| Knobs | Knob 2 | `30 40 54` | 0..127 |
| Knobs | Knob 3 | `30 40 55` | 0..127 |
| Knobs | Knob 4 | `30 40 56` | 0..127 |
| Knobs | Knob 5 | `30 40 57` | 0..127 |
| Knobs | Knob 6 | `30 40 58` | 0..127 |
| Knobs | Knob 7 | `30 40 59` | 0..127 |
| Knobs | Knob 8 | `30 40 5A` | 0..127 |
| Knobs | Super Knob | `30 4B 00` | 0..127 |

### Performance dialogs

The editor's General, Effects Settings, Master EQ, Super Knob, Inputs
Settings, Scenes and Performance Control dialogs.

- Side Chain is 7F for off. Master EQ frequency and Q are indexes into the
  MODX's tables.
- Super Knob links: links 1, 2 and 8 were moved; the rest and the Range
  highs follow the spacing. Switching the Super Knob's Motion SEQ on lets the
  MODX move the Super Knob value (and the knobs linked to it) by itself.
- Inputs: Digital in `30 4F` (the USB audio input: the Data List's bulk
  table calls it "Audio In Part2 (USB)"), A/D in `30 4E`. The sends only act while
  Output is Main L&R (00).
- Scenes (Common and Parts tabs): block `30 4C`, 16 bytes a Scene. Scenes 1,
  2 and 8 were moved; 3..7 follow the spacing.
- Control Sets: see "Control Sets" below. The eight knob names are in
  `30 50 00`, 16 characters each.

| Page | Parameter | Address | Values |
|------|-----------|---------|--------|
| General | Pan | `30 40 1F` | 64 = centre |
| General | Knob Function | `30 40 1C` | list, from 0 |
| General | Slider Function | `30 40 1D` | list, from 0 |
| General | Filter Offset Attack | `30 40 25` | 64 = 0 |
| General | Filter Offset Decay | `30 40 26` | 64 = 0 |
| General | Filter Offset Release | `30 40 28` | 64 = 0 |
| General | Filter Offset FEG Depth | `30 40 29` | 64 = 0 |
| General | Filter Offset Cutoff | `30 40 2A` | 64 = 0 |
| General | Filter Offset Resonance | `30 40 2B` | 64 = 0 |
| General | Amp Offset Attack | `30 40 21` | 64 = 0 |
| General | Amp Offset Decay | `30 40 22` | 64 = 0 |
| General | Amp Offset Sustain | `30 40 23` | 64 = 0 |
| General | Amp Offset Release | `30 40 24` | 64 = 0 |
| General | Portamento | `30 40 3A` | 0/1 |
| General | Portamento Time Offset | `30 40 39` | 64 = 0 |
| General | USB Monitor Volume | `30 40 3B` | 0..127 |
| General | Assign Switch 1 Mode | `30 40 3D` | list, from 0 |
| General | Assign Switch 2 Mode | `30 40 3E` | list, from 0 |
| General | Motion Seq Hold Mode | `30 40 3F` | list, from 0 |
| General | Motion Seq Master Flag | `30 40 18` | 0/1 |
| General | Arp Gate Time Offset | `30 47 07` | 2 bytes, 128 = 0 |
| General | Arp Velocity Offset | `30 47 09` | 2 bytes, 128 = 0 |
| General | Motion Seq Sync Part | `30 4B 12` | list, from 0 |
| General | Motion Seq Amplitude | `30 48 02` | 64 = 0 |
| General | Motion Seq Shape | `30 48 03` | 64 = 0 |
| General | Motion Seq Smooth | `30 48 04` | 64 = 0 |
| General | Motion Seq Random | `30 48 05` | 0..127 |
| Effects | Reverb Return | `30 41 44` | 0..127 |
| Effects | Reverb Pan | `30 41 45` | 64 = centre |
| Effects | Variation Return | `30 42 44` | 0..127 |
| Effects | Variation Pan | `30 42 45` | 64 = centre |
| Effects | Variation Send To Reverb | `30 42 46` | 0..127 |
| Effects | Variation Side Chain | `30 42 43` | list, from 0 |
| Effects | Master Effect Side Chain | `30 46 43` | list, from 0 |
| Master EQ | Master EQ | `30 45 14` | 0/1 |
| Master EQ | Master EQ Low Shape | `30 45 03` | list, from 0 |
| Master EQ | Master EQ High Shape | `30 45 13` | list, from 0 |
| Master EQ | Master EQ Low Gain | `30 45 00` | 64 = 0 |
| Master EQ | Master EQ Low Freq | `30 45 01` | list, from 0 |
| Master EQ | Master EQ Low Q | `30 45 02` | list, from 0 |
| Master EQ | Master EQ Low Mid Gain | `30 45 04` | 64 = 0 |
| Master EQ | Master EQ Low Mid Freq | `30 45 05` | list, from 0 |
| Master EQ | Master EQ Low Mid Q | `30 45 06` | list, from 0 |
| Master EQ | Master EQ Mid Gain | `30 45 08` | 64 = 0 |
| Master EQ | Master EQ Mid Freq | `30 45 09` | list, from 0 |
| Master EQ | Master EQ Mid Q | `30 45 0A` | list, from 0 |
| Master EQ | Master EQ High Mid Gain | `30 45 0C` | 64 = 0 |
| Master EQ | Master EQ High Mid Freq | `30 45 0D` | list, from 0 |
| Master EQ | Master EQ High Mid Q | `30 45 0E` | list, from 0 |
| Master EQ | Master EQ High Gain | `30 45 10` | 64 = 0 |
| Master EQ | Master EQ High Freq | `30 45 11` | list, from 0 |
| Master EQ | Master EQ High Q | `30 45 12` | list, from 0 |
| Super Knob | Super Knob Glow | `30 4B 11` | list, from 0 |
| Super Knob | Super Knob Motion Seq | `30 4A 00` | 0/1 |
| Super Knob | Super Knob Motion Seq Random | `30 4B 1B` | 0..127 |
| Super Knob | Super Knob Link 1 Enable | `30 4B 13` | 0/1 |
| Super Knob | Super Knob Link 1 Range Low | `30 4B 01` | 64 = 0 |
| Super Knob | Super Knob Link 1 Range High | `30 4B 02` | 64 = 0 |
| Super Knob | Super Knob Link 2 Enable | `30 4B 14` | 0/1 |
| Super Knob | Super Knob Link 2 Range Low | `30 4B 03` | 64 = 0 |
| Super Knob | Super Knob Link 2 Range High | `30 4B 04` | 64 = 0 |
| Super Knob | Super Knob Link 3 Enable | `30 4B 15` | 0/1 |
| Super Knob | Super Knob Link 3 Range Low | `30 4B 05` | 64 = 0 |
| Super Knob | Super Knob Link 3 Range High | `30 4B 06` | 64 = 0 |
| Super Knob | Super Knob Link 4 Enable | `30 4B 16` | 0/1 |
| Super Knob | Super Knob Link 4 Range Low | `30 4B 07` | 64 = 0 |
| Super Knob | Super Knob Link 4 Range High | `30 4B 08` | 64 = 0 |
| Super Knob | Super Knob Link 5 Enable | `30 4B 17` | 0/1 |
| Super Knob | Super Knob Link 5 Range Low | `30 4B 09` | 64 = 0 |
| Super Knob | Super Knob Link 5 Range High | `30 4B 0A` | 64 = 0 |
| Super Knob | Super Knob Link 6 Enable | `30 4B 18` | 0/1 |
| Super Knob | Super Knob Link 6 Range Low | `30 4B 0B` | 64 = 0 |
| Super Knob | Super Knob Link 6 Range High | `30 4B 0C` | 64 = 0 |
| Super Knob | Super Knob Link 7 Enable | `30 4B 19` | 0/1 |
| Super Knob | Super Knob Link 7 Range Low | `30 4B 0D` | 64 = 0 |
| Super Knob | Super Knob Link 7 Range High | `30 4B 0E` | 64 = 0 |
| Super Knob | Super Knob Link 8 Enable | `30 4B 1A` | 0/1 |
| Super Knob | Super Knob Link 8 Range Low | `30 4B 0F` | 64 = 0 |
| Super Knob | Super Knob Link 8 Range High | `30 4B 10` | 64 = 0 |
| Inputs | Digital Input Mode | `30 4F 00` | list, from 0 |
| Inputs | Digital Input Volume | `30 4F 01` | 0..127 |
| Inputs | Digital Input Pan | `30 4F 02` | 64 = centre |
| Inputs | Digital Input Reverb Send | `30 4F 03` | 0..127 |
| Inputs | Digital Input Output | `30 4F 16` | list, from 0 |
| Inputs | A/D Input Mode | `30 4E 00` | list, from 0 |
| Inputs | A/D Input Volume | `30 4E 01` | 0..127 |
| Inputs | A/D Input Pan | `30 4E 02` | 64 = centre |
| Inputs | A/D Input Reverb Send | `30 4E 03` | 0..127 |
| Inputs | A/D Input Output | `30 4E 16` | list, from 0 |
| Inputs | Digital Input Variation Send | `30 4F 04` | 0..127 |
| Inputs | Digital Input Dry Level | `30 4F 07` | 0..127 |
| Inputs | A/D Input Variation Send | `30 4E 04` | 0..127 |
| Inputs | A/D Input Dry Level | `30 4E 07` | 0..127 |
| Scenes | Scene 1 Arp | `30 4C 05` | 0/1 |
| Scenes | Scene 1 Motion Seq | `30 4C 06` | 0/1 |
| Scenes | Scene 1 Super Knob | `30 4C 07` | 0/1 |
| Scenes | Scene 1 Super Knob Value | `30 4C 0B` | 0..127 |
| Scenes | Scene 1 Knob Link | `30 4C 0C` | 0/1 |
| Scenes | Scene 2 Arp | `30 4C 15` | 0/1 |
| Scenes | Scene 2 Motion Seq | `30 4C 16` | 0/1 |
| Scenes | Scene 2 Super Knob | `30 4C 17` | 0/1 |
| Scenes | Scene 2 Super Knob Value | `30 4C 1B` | 0..127 |
| Scenes | Scene 2 Knob Link | `30 4C 1C` | 0/1 |
| Scenes | Scene 3 Arp | `30 4C 25` | 0/1 |
| Scenes | Scene 3 Motion Seq | `30 4C 26` | 0/1 |
| Scenes | Scene 3 Super Knob | `30 4C 27` | 0/1 |
| Scenes | Scene 3 Super Knob Value | `30 4C 2B` | 0..127 |
| Scenes | Scene 3 Knob Link | `30 4C 2C` | 0/1 |
| Scenes | Scene 4 Arp | `30 4C 35` | 0/1 |
| Scenes | Scene 4 Motion Seq | `30 4C 36` | 0/1 |
| Scenes | Scene 4 Super Knob | `30 4C 37` | 0/1 |
| Scenes | Scene 4 Super Knob Value | `30 4C 3B` | 0..127 |
| Scenes | Scene 4 Knob Link | `30 4C 3C` | 0/1 |
| Scenes | Scene 5 Arp | `30 4C 45` | 0/1 |
| Scenes | Scene 5 Motion Seq | `30 4C 46` | 0/1 |
| Scenes | Scene 5 Super Knob | `30 4C 47` | 0/1 |
| Scenes | Scene 5 Super Knob Value | `30 4C 4B` | 0..127 |
| Scenes | Scene 5 Knob Link | `30 4C 4C` | 0/1 |
| Scenes | Scene 6 Arp | `30 4C 55` | 0/1 |
| Scenes | Scene 6 Motion Seq | `30 4C 56` | 0/1 |
| Scenes | Scene 6 Super Knob | `30 4C 57` | 0/1 |
| Scenes | Scene 6 Super Knob Value | `30 4C 5B` | 0..127 |
| Scenes | Scene 6 Knob Link | `30 4C 5C` | 0/1 |
| Scenes | Scene 7 Arp | `30 4C 65` | 0/1 |
| Scenes | Scene 7 Motion Seq | `30 4C 66` | 0/1 |
| Scenes | Scene 7 Super Knob | `30 4C 67` | 0/1 |
| Scenes | Scene 7 Super Knob Value | `30 4C 6B` | 0..127 |
| Scenes | Scene 7 Knob Link | `30 4C 6C` | 0/1 |
| Scenes | Scene 8 Arp | `30 4C 75` | 0/1 |
| Scenes | Scene 8 Motion Seq | `30 4C 76` | 0/1 |
| Scenes | Scene 8 Super Knob | `30 4C 77` | 0/1 |
| Scenes | Scene 8 Super Knob Value | `30 4C 7B` | 0..127 |
| Scenes | Scene 8 Knob Link | `30 4C 7C` | 0/1 |
| Scenes | Scene 1 Mixing Memory | `30 4C 08` | 0/1 |
| Scenes | Scene 1 AEG Memory | `30 4C 09` | 0/1 |
| Scenes | Scene 1 Arp/MS FX Memory | `30 4C 0A` | 0/1 |
| Scenes | Scene 1 Keyboard Control Memory | `30 4C 0F` | 0/1 |
| Scenes | Scene 2 Mixing Memory | `30 4C 18` | 0/1 |
| Scenes | Scene 2 AEG Memory | `30 4C 19` | 0/1 |
| Scenes | Scene 2 Arp/MS FX Memory | `30 4C 1A` | 0/1 |
| Scenes | Scene 2 Keyboard Control Memory | `30 4C 1F` | 0/1 |
| Scenes | Scene 3 Mixing Memory | `30 4C 28` | 0/1 |
| Scenes | Scene 3 AEG Memory | `30 4C 29` | 0/1 |
| Scenes | Scene 3 Arp/MS FX Memory | `30 4C 2A` | 0/1 |
| Scenes | Scene 3 Keyboard Control Memory | `30 4C 2F` | 0/1 |
| Scenes | Scene 4 Mixing Memory | `30 4C 38` | 0/1 |
| Scenes | Scene 4 AEG Memory | `30 4C 39` | 0/1 |
| Scenes | Scene 4 Arp/MS FX Memory | `30 4C 3A` | 0/1 |
| Scenes | Scene 4 Keyboard Control Memory | `30 4C 3F` | 0/1 |
| Scenes | Scene 5 Mixing Memory | `30 4C 48` | 0/1 |
| Scenes | Scene 5 AEG Memory | `30 4C 49` | 0/1 |
| Scenes | Scene 5 Arp/MS FX Memory | `30 4C 4A` | 0/1 |
| Scenes | Scene 5 Keyboard Control Memory | `30 4C 4F` | 0/1 |
| Scenes | Scene 6 Mixing Memory | `30 4C 58` | 0/1 |
| Scenes | Scene 6 AEG Memory | `30 4C 59` | 0/1 |
| Scenes | Scene 6 Arp/MS FX Memory | `30 4C 5A` | 0/1 |
| Scenes | Scene 6 Keyboard Control Memory | `30 4C 5F` | 0/1 |
| Scenes | Scene 7 Mixing Memory | `30 4C 68` | 0/1 |
| Scenes | Scene 7 AEG Memory | `30 4C 69` | 0/1 |
| Scenes | Scene 7 Arp/MS FX Memory | `30 4C 6A` | 0/1 |
| Scenes | Scene 7 Keyboard Control Memory | `30 4C 6F` | 0/1 |
| Scenes | Scene 8 Mixing Memory | `30 4C 78` | 0/1 |
| Scenes | Scene 8 AEG Memory | `30 4C 79` | 0/1 |
| Scenes | Scene 8 Arp/MS FX Memory | `30 4C 7A` | 0/1 |
| Scenes | Scene 8 Keyboard Control Memory | `30 4C 7F` | 0/1 |
| Inputs | A/D Input Gain | `30 4E 15` | 64 = 0 |
| Inputs | A/D Input Motion Seq | `30 4E 17` | 0/1 |
| Inputs | A/D Input Motion Seq Random | `30 4E 1B` | 0..127 |
| Inputs | A/D Input Env Follower Gain | `30 4E 08` | 64 = 0 |
| Inputs | A/D Input Env Follower Attack | `30 4E 09` | 0..127 |
| Inputs | A/D Input Env Follower Release | `30 4E 0A` | 0..127 |
| Inputs | A/D Input Motion Seq Lane 1 | `30 49 00` | 0/1 |
| Inputs | A/D Input Motion Seq Lane 2 | `30 49 10` | 0/1 |
| Inputs | A/D Input Motion Seq Lane 3 | `30 49 20` | 0/1 |
| Inputs | A/D Input Motion Seq Lane 4 | `30 49 30` | 0/1 |

### Control Sets

Sixteen Control Sets of nine bytes each, for the Performance (sets 1..13 at
`30 51 00`, 14..16 at `30 52 00`) and for each Part (sets 1..13 at `38 0P 00`,
14..16 at `38 1P 00`). Set n starts at 9 × (n − 1) in its block (n − 14 for
sets 14..16). Part sets 1 and 2 were moved field by field; the Performance
sets were moved for Source and Destination and match the same layout in the
dump.

| Offset | Field | Values |
|--------|-------|--------|
| `00` | Source | list |
| `01` | Destination | 2 bytes, 7 bits each |
| `03` | Curve Bank | list (changing it resets Curve Type) |
| `04` | Curve Type | list |
| `05` | Param 1 | number |
| `06` | Param 2 | number |
| `07` | Polarity | 0 uni, 1 bi |
| `08` | Ratio | 64 = 0 |

Source and Destination name entries in the Data List's Control List
(`crates/modx-sysex/src/control.rs`). Sources are 0..41 and the same for
both. A Part's Destinations are 0..116, with flags for which Part types (AWM2,
Drum, FM-X) each works on. The Performance's sets work on the Audio Part and
number their Destinations differently, 0..251: 1..48 the A/D Input Insertion
Effects (inferred: the Data List calls them Insertion Effect A and B), 49..120
the Reverb, Variation and Master Effect, 121..123 the A/D Part's Volume and
sends, and 124..251 the eight Assignable Knobs of each Part. A Part LFO Box
Destination (`31 4P 0B`, `0E`, `11`) is one byte naming an entry of a third
list, 0..69, where 24..31 and 56..63 are reserved.

### Part

| Page | Parameter | Address | Values |
|---|---|---|---|
| General | Mute | `31 0P 18` | 0/1 |
| General | Volume | `31 0P 24` | 0..127 |
| General | Pan | `31 0P 25` | 64 = C |
| General | Reverb Send | `31 0P 29` | 0..127 |
| General | Variation Send | `31 0P 2A` | 0..127 |
| General | Arpeggio | `31 6P 00` | 0/1 |
| Modes | Keyboard Control | `31 0P 17` | 0/1 |
| Modes | Mono/Poly | `31 0P 36` | list, from 0 |
| Modes | Key Assign | `31 0P 35` | list, from 0 |
| Modes | Portamento | `31 0P 31` | 0/1 |
| Modes | Portamento Time | `31 0P 32` | 0..127 |
| Modes | Portamento Mode | `31 0P 33` | list, from 0 |
| Modes | Portamento Time Mode | `31 0P 34` | list, from 0 |
| Modes | Legato Slope | `31 0P 3A` | 0..127 |
| Modes | Element Pan | `31 0P 45` | 0/1 |
| Modes | Output | `31 0P 3F` | list, from 0 |
| Pitch | Note Shift | `31 0P 2D` | 64 = 0 |
| Pitch | Detune | `31 0P 27` | 2 bytes of 4 bits, 0x80 = 0, tenths of a Hz |
| Pitch | Pitch Bend Upper | `31 0P 20` | 64 = 0 |
| Pitch | Pitch Bend Lower | `31 0P 21` | 64 = 0 |
| Pitch | Micro Tuning | `31 0P 37` | 2 bytes, 7 bits each |
| Pitch | Micro Tuning Root | `31 0P 39` | list, from 0 |
| Filter | Cutoff | `31 0P 50` | 64 = 0 |
| Filter | Resonance | `31 0P 51` | 64 = 0 |
| Filter | Filter EG Attack | `31 0P 4A` | 64 = 0 |
| Filter | Filter EG Decay | `31 0P 4B` | 64 = 0 |
| Filter | Filter EG Sustain | `31 0P 4C` | 64 = 0 |
| Filter | Filter EG Release | `31 0P 4D` | 64 = 0 |
| Filter | Filter EG Depth | `31 0P 4E` | 64 = 0 |
| Amp | Dry Level | `31 0P 2C` | 0..127 |
| Amp | Velocity Depth | `31 0P 22` | 0..127 |
| Amp | Velocity Offset | `31 0P 23` | 0..127 |
| Amp | Amp EG Attack | `31 0P 46` | 64 = 0 |
| Amp | Amp EG Decay | `31 0P 47` | 64 = 0 |
| Amp | Amp EG Sustain | `31 0P 48` | 64 = 0 |
| Amp | Amp EG Release | `31 0P 49` | 64 = 0 |
| Ranges | Note Limit Low | `31 0P 1E` | MIDI note, 0 = C-2 |
| Ranges | Note Limit High | `31 0P 1F` | MIDI note, 0 = C-2 |
| Ranges | Velocity Limit Low | `31 0P 1C` | 0..127 |
| Ranges | Velocity Limit High | `31 0P 1D` | 0..127 |
| 3-band EQ | EQ Low Freq | `31 0P 53` | 2 bytes, 7 bits each |
| 3-band EQ | EQ Low Gain | `31 0P 55` | 64 = 0 |
| 3-band EQ | EQ Mid Freq | `31 0P 57` | 2 bytes, 7 bits each |
| 3-band EQ | EQ Mid Gain | `31 0P 59` | 64 = 0 |
| 3-band EQ | EQ Mid Q | `31 0P 5A` | 0..127 |
| 3-band EQ | EQ High Freq | `31 0P 5B` | 2 bytes, 7 bits each |
| 3-band EQ | EQ High Gain | `31 0P 5D` | 64 = 0 |
| InsFX | Insertion Effects | `31 0P 19` | 0/1 |
| InsFX | Insertion A/B | `31 0P 26` | bit 0 A, bit 1 B |
| InsFX | Insertion Connect | `31 0P 3B` | list, from 0 |
| InsFX | Ins A Side Chain | `31 2P 43` | list; 7F off |
| InsFX | Ins B Side Chain | `31 3P 43` | list; 7F off |
| 2-band EQ | Output Level | `31 0P 69` | 64 = 0 |
| Control | Part Knob 1 | `31 0P 6A` | 0..127 |
| Control | Part Knob 2 | `31 0P 6B` | 0..127 |
| Control | Part Knob 3 | `31 0P 6C` | 0..127 |
| Control | Part Knob 4 | `31 0P 6D` | 0..127 |
| Control | Part Knob 5 | `31 0P 6E` | 0..127 |
| Control | Part Knob 6 | `31 0P 6F` | 0..127 |
| Control | Part Knob 7 | `31 0P 70` | 0..127 |
| Control | Part Knob 8 | `31 0P 71` | 0..127 |
| Control | Envelope Follower Gain | `31 0P 2E` | 64 = 0 |
| Control | Envelope Follower Attack | `31 0P 2F` | 0..127 |
| Control | Envelope Follower Release | `31 0P 30` | 0..127 |
| Motion SEQ | Motion Seq | `31 0P 74` | 0/1 |
| Motion SEQ | Motion Seq Lane 1 | `31 1P 00` | 0/1 |
| Motion SEQ | Motion Seq Lane 2 | `31 1P 10` | 0/1 |
| Motion SEQ | Swing (shared with the arpeggio) | `31 0P 72` | 2 bytes, 7 bits each |
| Motion SEQ | Unit Multiply (shared with the arpeggio) | `31 6P 08` | list, from 0 |
| Motion SEQ | Quantize (shared with the arpeggio) | `31 6P 10` | list, from 0 |
| Motion SEQ | Motion Seq Amplitude | `31 0P 75` | 64 = 0 |
| Motion SEQ | Motion Seq Shape | `31 0P 76` | 64 = 0 |
| Motion SEQ | Motion Seq Smooth | `31 0P 77` | 64 = 0 |
| Motion SEQ | Motion Seq Random | `31 0P 78` | 0..127 |
| Receive | Receive Bank Select | `31 0P 40` | bit 3 |
| Receive | Receive Program Change | `31 0P 40` | bit 4 |
| Receive | Receive Control Change | `31 0P 40` | bit 2 |
| Receive | Receive Pitch Bend | `31 0P 40` | bit 6 |
| Receive | Receive Aftertouch | `31 0P 40` | bit 5 |
| Receive | Receive Volume | `31 0P 42` | bit 0 |
| Receive | Receive Pan | `31 0P 42` | bit 1 |
| Receive | Receive Sustain | `31 0P 42` | bit 2 |
| Receive | Receive Mod Wheel | `31 0P 42` | bit 3 |
| Receive | Receive Foot Controller 1 | `31 0P 42` | bit 4 |
| Receive | Receive Foot Controller 2 | `31 0P 42` | bit 5 |
| Receive | Receive Knob 1 | `31 0P 42` | bit 6 |
| Receive | Receive Knob 2 | `31 0P 41` | bit 0 |
| Receive | Receive Knob 3 | `31 0P 41` | bit 1 |
| Receive | Receive Knob 4 | `31 0P 41` | bit 2 |
| Receive | Receive Knob 5 | `31 0P 41` | bit 3 |
| Receive | Receive Knob 6 | `31 0P 41` | bit 4 |
| Receive | Receive Knob 7 | `31 0P 41` | bit 5 |
| Receive | Receive Knob 8 | `31 0P 41` | bit 6 |
| Receive | Receive Foot Switch | `31 0P 43` | bit 4 |
| Receive | Receive Breath | `31 0P 43` | bit 5 |
| Receive | Receive Ribbon | `31 0P 43` | bit 6 |
| Receive | Receive Assign Switch 1 | `31 0P 44` | bit 3 |
| Receive | Receive Assign Switch 2 | `31 0P 44` | bit 4 |
| Receive | Receive Motion Seq Hold | `31 0P 44` | bit 5 |
| Receive | Receive Motion Seq Trigger | `31 0P 44` | bit 6 |

### Part LFO

Block `31 4P`, found through the FM-X Editor's "Part LFO" dialog. Key On
Reset 2 is "1st-On". Box destinations are lists whose entries depend on the
Part.

| Parameter | Address | Values |
|-----------|---------|--------|
| Wave | `31 4P 01` | list, from 0 |
| Phase | `31 4P 00` | list, from 0 |
| Tempo Sync | `31 4P 04` | 0/1 |
| Speed | `31 4P 02` | 0..127 |
| Delay Time | `31 4P 05` | 0..127 |
| Fade In Time | `31 4P 06` | 0..127 |
| Hold Time | `31 4P 07` | 0..127 |
| Fade Out Time | `31 4P 08` | 0..127 |
| Key On Reset | `31 4P 09` | list, from 0 |
| Play Mode | `31 4P 0A` | list, from 0 |
| Random Speed | `31 4P 26` | 0..127 |
| Box 1 Destination | `31 4P 0B` | list, from 0 |
| Box 1 Depth | `31 4P 0C` | 0..127 |
| Box 2 Destination | `31 4P 0E` | list, from 0 |
| Box 2 Depth | `31 4P 0F` | 0..127 |
| Box 3 Destination | `31 4P 11` | list, from 0 |
| Box 3 Depth | `31 4P 12` | 0..127 |

### Zones

Block `31 5P`: Zone n is stored with Part n. The editor greys these out
while Zones are off, but they still change. Zones 1 and 2 were moved; Key
High is inferred. The Transmit switches are bits of `0C`..`10`, laid out
like the Part's Receive switches; Knobs 3..7 are inferred.

| Parameter | Address | Values |
|-----------|---------|--------|
| Zone Use | `31 5P 00` | 0/1 |
| Zone Channel | `31 5P 01` | 0..15, 7F off |
| Zone Octave | `31 5P 02` | 64 = 0 |
| Zone Semitone | `31 5P 03` | 64 = 0 |
| Zone Key Low | `31 5P 04` | note |
| Zone Key High | `31 5P 05` | note |
| Zone Internal | `31 5P 06` | 0/1 |
| Zone Volume | `31 5P 07` | 0..127 |
| Zone Pan | `31 5P 08` | 64 = centre |
| Zone Bank MSB | `31 5P 09` | 0..127 |
| Zone Bank LSB | `31 5P 0A` | 0..127 |
| Zone Program | `31 5P 0B` | 0..127, shown from 1 |
| Zone Transmit Control Change | `31 5P 0C` | bit 2 |
| Zone Transmit Bank Select | `31 5P 0C` | bit 3 |
| Zone Transmit Program Change | `31 5P 0C` | bit 4 |
| Zone Transmit Aftertouch | `31 5P 0C` | bit 5 |
| Zone Transmit Pitch Bend | `31 5P 0C` | bit 6 |
| Zone Transmit Knob 2 | `31 5P 0D` | bit 0 |
| Zone Transmit Knob 3 | `31 5P 0D` | bit 1 |
| Zone Transmit Knob 4 | `31 5P 0D` | bit 2 |
| Zone Transmit Knob 5 | `31 5P 0D` | bit 3 |
| Zone Transmit Knob 6 | `31 5P 0D` | bit 4 |
| Zone Transmit Knob 7 | `31 5P 0D` | bit 5 |
| Zone Transmit Knob 8 | `31 5P 0D` | bit 6 |
| Zone Transmit Volume | `31 5P 0E` | bit 0 |
| Zone Transmit Pan | `31 5P 0E` | bit 1 |
| Zone Transmit Sustain | `31 5P 0E` | bit 2 |
| Zone Transmit Mod Wheel | `31 5P 0E` | bit 3 |
| Zone Transmit Foot Controller 1 | `31 5P 0E` | bit 4 |
| Zone Transmit Foot Controller 2 | `31 5P 0E` | bit 5 |
| Zone Transmit Knob 1 | `31 5P 0E` | bit 6 |
| Zone Transmit Foot Switch | `31 5P 0F` | bit 4 |
| Zone Transmit Assign Switch 1 | `31 5P 10` | bit 3 |
| Zone Transmit Assign Switch 2 | `31 5P 10` | bit 4 |
| Zone Transmit Motion Seq Hold | `31 5P 10` | bit 5 |
| Zone Transmit Motion Seq Trigger | `31 5P 10` | bit 6 |

### Arpeggio

Block `31 6P`, by the editor's "Arpeggiator Parts" tab. The Arpeggio switch
is `31 6P 00` (Part General above).

| Page | Parameter | Address | Values |
|------|-----------|---------|--------|
| Modes | Play | `31 6P 03` | 0/1 |
| Modes | Change Timing | `31 6P 0F` | 0 real-time, 1 measure |
| Modes | Hold | `31 6P 07` | list, from 0 |
| Modes | Loop | `31 6P 06` | 0/1 |
| Modes | Trigger | `31 6P 20` | list, from 0 |
| Modes | Key Mode | `31 6P 0D` | list, from 0 |
| Modes | Velocity Mode | `31 6P 0E` | list, from 0 |
| Groove | Velocity Rate | `31 6P 12` | 2 bytes, percent |
| Groove | Gate Time Rate | `31 6P 14` | 2 bytes, percent |
| Groove | Quantize Strength | `31 6P 11` | 0..100 |
| Ranges | Note Limit Low | `31 6P 09` | note |
| Ranges | Note Limit High | `31 6P 0A` | note (inferred) |
| Ranges | Velocity Limit Low | `31 6P 0B` | 1..127 |
| Ranges | Velocity Limit High | `31 6P 0C` | 1..127 (inferred) |
| Effects | Random SFX | `31 6P 21` | 0/1 |
| Effects | Random SFX Key On Ctrl | `31 6P 22` | 0/1 |
| Effects | Random SFX Velocity Offset | `31 6P 23` | 64 = 0 |
| Effects | Accent Velocity Threshold | `31 6P 1C` | 0 = off |
| Effects | Accent Start Quantize | `31 6P 1D` | 0/1 |
| Output | Octave Range | `31 6P 1E` | 64 = 0 |
| Output | Unit Octave | `31 6P 1F` | 64 = 0 |
| Arp n | Velocity Offset | `31 6P 24`+4(n−1) | 2 bytes, 128 = 0 (n = 1..8; 3..8 inferred) |
| Arp n | Gate Time Offset | `31 6P 26`+4(n−1) | 2 bytes, 128 = 0 |

### Effect parameters

Every effect block has the same shape:

| Bytes | What |
|-------|------|
| `00`..`01` | Effect Type: category, then type (Data List Effect Type List) |
| `02` | Preset (from the Data List) |
| `03` + 2(n − 1) | Parameter n, n = 1..24, 2 bytes each (`33`..`42` reserved) |
| `43` | Side Chain (7F off); the editor shows none for the Reverb |

| Effect | Block |
|--------|-------|
| Reverb | `30 41` (Return `44`, Pan `45`) |
| Variation | `30 42` (Return `44`, Pan `45`, Send to Reverb `46`) |
| Master Effect | `30 46` |
| Part Insertion A | `31 2P` |
| Part Insertion B | `31 3P` |
| A/D Input Insertion A | `30 43` |
| A/D Input Insertion B | `30 44` |

What each slot means depends on the effect type. Mapped on Insertion A and
the Variation (both VCM EQ 501), Insertion B (Damper Resonance) and the
Reverb (Space Simulator), and the Master Effect (Delay LR).

VCM EQ 501: 1 EQ1 Freq, 2 EQ1 Gain, 3 EQ2 Q, 4 EQ2 Freq, 5 EQ2 Gain, 6 EQ3 Q,
7 EQ3 Freq, 8 EQ3 Gain, 9 EQ4 Q, 10 EQ4 Freq, 11 EQ4 Gain, 12 EQ5 Freq,
13 EQ5 Gain, 14 Output.

Damper Resonance: 10 Dry/Wet Balance, 16 Damper Control.

Delay LR: 1 Time L, 2 Time R, 3 Feedback Time 1, 5 Feedback Level,
6 Feedback Hi Damp, 13 Low Freq, 16 High Gain.

Space Simulator: 1 Reverb Time, 3 Initial Delay, 4 HPF Cutoff,
8 Depth, 9 Wall Vary, 11 Reverb Delay, 12 Density.

These all match the Data List's Effect Parameter List, so
`crates/modx-sysex/src/effects.rs` carries that list whole: all 99 types with
their Type bytes, which blocks may use each (and its number in that block's
list), and every slot's name, range, raw values and Effect Data Assign Table.
The reverb types that the other blocks can also use (SPX Hall, Room, Stage)
lay their slots out differently in the Reverb block. Type `00 00` is No Effect
in the Reverb and Variation blocks and Thru in the others.
It also carries the 64 Effect Data Assign Tables, which turn raw values into
Hz, ms, dB, note lengths and names. Where no table is named, a slot's value
reads from its range: a list of names, an even line between the two ends, or
a balance around 64 (`D63>W`, `D=W`, `D<W63`). Reverb Time on REV-X Hall uses
Table 23, on REV-X Room Table 24. `openmodx performance --all` names each slot
by its block's Type and shows its value as the instrument does.

### Motion sequences

Every Motion SEQ lane has 8 sequences, each a 50-byte block. Mapped in the
editor's Motion SEQ windows (Super Knob dialog, Lane...; Inputs dialog,
Lane n...; the Part Motion SEQ tab's Lane n buttons) on sequences 1 and 2 of
the Super Knob lane, sequence 3 of A/D lane 2 and sequence 3 of Part 1's
lane 2 (`modx_sysex::sequence`). A lane's Lane button only works while the
lane is on.

| Lane | Sequence s + 1 (s = 0..7) |
|------|---------------------------|
| Super Knob | `30 6s` |
| A/D Input lane l + 1 (l = 0..3) | `30 ls` |
| Part P lane 1..4 | `32 sP` .. `35 sP` |

| Byte | What |
|------|------|
| `00` | Amp |
| `01` | Smooth |
| `02` | Total Steps, less one (`0F` = 16) |
| `03` | Polarity: 0 Uni, 1 Bi |
| `04`..`13` | Step 1..16 Level (64 by default) |
| `14`..`23` | Step 1..16 Curve: 0 A, 1 B |
| `24`..`2A` | Pulse A: Bank (inferred), Curve, Param 1, Param 2 (inferred), Param 1 Ctrl, Param 2 Ctrl (inferred), Direction (0 Forward, 1 Reverse) |
| `2B`..`31` | Pulse B, the same (Direction inferred) |

The Super Knob lane's own settings are in `30 4A`: Motion SEQ `00`, MS FX
`01`, Trigger `02`, Sync `03` (list), Speed `04`, Key On Reset `06` (list),
Loop `07`, Velocity Limit Low `08` (High `09`, inferred). Part P's lanes have
the same settings at `31 1P`, 16 bytes a lane from `00` (`00` is the lane's
switch), and the A/D Input's at `30 49`.

#### Scene mixing

Block `36 sP`, 26 bytes: Part P's mixing for Scene s + 1, used while the
Scene's Mixing switch is on (Scenes dialog, Parts tab). Mapped on Scene 3,
Part 2.

| Byte | What |
|------|------|
| `00` | Mute |
| `01` | Volume |
| `02` | Pan (64 centre) |
| `03` | Reverb Send |
| `04` | Variation Send |
| `05` | Dry Level |
| `06` | Cutoff (64 = 0) |
| `07` | Resonance (64 = 0) |
| `08` | FEG Depth (64 = 0) |

Bytes `09`..`19` are not mapped: probably the Scene's AEG, Keyboard Control
and ARP/MS FX memories, whose Parts windows were covered.

The A/D Input's Insertion Effects are blocks `30 43` (A) and `30 44` (B),
laid out like every other effect block (see [Effect parameters](#effect-parameters));
their switches are bits 0 and 1 of `30 4E 06`, Connect is `30 4E 05`, Side
Chain `43` in each block.

The Assignable Knob names are 8 × 16 characters in `30 50` (Performance)
and `37 0P` (Part P); the editor shows a knob's name as its title unless it
is "Assigned".

### FM-X Part

Block `48 0P`, sent only for an FM-X Part. Mapped on Part 5.

| Page | Parameter | Address | Values |
|------|-----------|---------|--------|
| General | Algorithm | `48 0P 4F` | list, from 0 (shown from 1) |
| General | Feedback | `48 0P 50` | 0..7 |
| General | Random Pan | `48 0P 00` | 0..127 |
| General | Alternate Pan | `48 0P 01` | 64 = 0 |
| General | Scaling Pan | `48 0P 02` | 64 = 0 |
| General | Delay Time | `48 0P 03` | 0..127 |
| General | Tempo Sync | `48 0P 04` | 0/1 |
| Pitch | PEG Depth | `48 0P 45` | list, from 0 |
| Pitch | Pitch Random | `48 0P 07` | 0..127 |
| Filter | Filter Type | `48 0P 0B` | list, from 0 |
| Filter | Cutoff | `48 0P 0C` | two bytes, 0..255 |
| Filter | Resonance | `48 0P 0F` | 0..127 |
| Filter | HPF Cutoff | `48 0P 11` | two bytes |
| Filter | Filter Gain | `48 0P 15` | two bytes, 0..255 |
| Filter | FEG Depth | `48 0P 26` | 64 = 0 (guess) |
| 2nd LFO | Wave | `48 0P 47` | list, from 0 |
| 2nd LFO | Speed | `48 0P 48` | 0..63 |
| 2nd LFO | Phase | `48 0P 49` | list, from 0 |
| 2nd LFO | Delay | `48 0P 4A` | 0..127 |
| 2nd LFO | Key On Reset | `48 0P 4B` | 0/1 |
| 2nd LFO | Pitch Mod | `48 0P 4C` | 0..127 |
| 2nd LFO | Amp Mod | `48 0P 4D` | 0..127 |
| 2nd LFO | Filter Mod | `48 0P 4E` | 0..127 |
| 2nd LFO | Ext Sync | `48 0P 52` | 0/1 |
| 2nd LFO | Ext Speed | `48 0P 53` | two bytes; switching Ext Sync on copies Speed here |
| Pitch | Pitch Velocity Sensitivity | `48 0P 06` | 64 = 0 |
| Pitch | PEG Velocity Sensitivity | `48 0P 44` | 0..127 |
| Pitch | Pitch Key Follow | `48 0P 08` | 64 = 0%, steps of 3.125% |
| Pitch | Pitch Key Follow Center | `48 0P 09` | note |
| Pitch | PEG Time Key Follow | `48 0P 46` | 0..127 |
| Filter | Cutoff Velocity Sensitivity | `48 0P 0E` | 64 = 0 |
| Filter | Resonance Velocity Sensitivity | `48 0P 10` | 64 = 0 |
| Filter | Velocity Curve | `48 0P 2A` | list, from 0 |
| Filter | FEG Time Velocity Destination | `48 0P 27` | list, from 0 (4 = all) |
| Filter | FEG Time Velocity Sensitivity | `48 0P 28` | 64 = 0 |
| Filter | FEG Level Velocity Sensitivity | `48 0P 29` | 64 = 0 |
| Filter | FEG Time Key Follow | `48 0P 2B` | 64 = 0 |
| Filter | FEG Time Key Follow Center | `48 0P 2C` | note |
| Filter | LPF Cutoff Key Follow | `48 0P 2D` | 64 = 0 |
| Filter | HPF Cutoff Key Follow | `48 0P 3A` | 64 = 0 |
| Filter | Cutoff Scaling Point 1 Note | `48 0P 2E` | note |
| Filter | Cutoff Scaling Point 1 Offset | `48 0P 32` | 2 bytes, 128 = 0 |
| Filter | Cutoff Scaling Point 2 Note | `48 0P 2F` | note |
| Filter | Cutoff Scaling Point 2 Offset | `48 0P 34` | 2 bytes, 128 = 0 |
| Filter | Cutoff Scaling Point 3 Note | `48 0P 30` | note |
| Filter | Cutoff Scaling Point 3 Offset | `48 0P 36` | 2 bytes, 128 = 0 |
| Filter | Cutoff Scaling Point 4 Note | `48 0P 31` | note |
| Filter | Cutoff Scaling Point 4 Offset | `48 0P 38` | 2 bytes, 128 = 0 |
| Pitch EG | Hold Level | `48 0P 3B` | 50 = 0 |
| Pitch EG | Attack Time | `48 0P 40` | 0..127 |
| Pitch EG | Attack Level | `48 0P 3C` | 50 = 0 |
| Pitch EG | Decay 1 Time | `48 0P 41` | 0..127 |
| Pitch EG | Decay 1 Level | `48 0P 3D` | 50 = 0 |
| Pitch EG | Decay 2 Time | `48 0P 42` | 0..127 |
| Pitch EG | Decay 2 Level | `48 0P 3E` | 50 = 0 |
| Pitch EG | Release Time | `48 0P 43` | 0..127 |
| Pitch EG | Release Level | `48 0P 3F` | 50 = 0 |
| Filter EG | Hold Time | `48 0P 17` | 0..127 |
| Filter EG | Hold Level | `48 0P 1C` | 2 bytes, 128 = 0 |
| Filter EG | Attack Time | `48 0P 18` | 0..127 |
| Filter EG | Attack Level | `48 0P 1E` | 2 bytes, 128 = 0 |
| Filter EG | Decay 1 Time | `48 0P 19` | 0..127 |
| Filter EG | Decay 1 Level | `48 0P 20` | 2 bytes, 128 = 0 |
| Filter EG | Decay 2 Time | `48 0P 1A` | 0..127 |
| Filter EG | Decay 2 Level | `48 0P 22` | 2 bytes, 128 = 0 |
| Filter EG | Release Time | `48 0P 1B` | 0..127 |
| Filter EG | Release Level | `48 0P 24` | 2 bytes, 128 = 0 |

### FM-X operators

Block `49 tP`, 47 bytes: operator t + 1 (t = 0..7) of Part P. Opened in the
editor with the Part's right-click menu, Edit. Operators 1, 2 and 8 were moved;
3..7 follow. Mute and Solo in the editor only set Level to 0; they are not
parameters. Switching Freq Mode makes the editor resend Coarse and Fine, and
switching back from Fixed it sends Coarse 1, Fine 0, not the earlier values.
Pitch Key and Pitch Velocity Sensitivity only act in Fixed mode. Which Part
Control Sets act on the operator are bits of `27`..`29`: sets 1..7 in `29`,
8..14 in `28`, 15..16 in `27`; the editor sends the five bytes from `25`
together. Not mapped yet: `00`, `02`, `25`, `26` and `2A`..`2E`.

| Parameter | Address | Values |
|-----------|---------|--------|
| Key On Reset | `49 tP 01` | 0/1 |
| Freq Mode | `49 tP 03` | list, from 0 |
| Coarse | `49 tP 04` | number |
| Fine | `49 tP 05` | number |
| Detune | `49 tP 06` | 15 = 0 |
| Pitch Key Sensitivity | `49 tP 07` | number |
| Pitch Velocity Sensitivity | `49 tP 08` | 7 = 0 |
| Form | `49 tP 09` | list, from 0 |
| Skirt | `49 tP 0A` | number |
| Resonance | `49 tP 0B` | number |
| PEG Initial Level | `49 tP 0C` | 50 = 0 |
| PEG Attack Level | `49 tP 0D` | 50 = 0 |
| PEG Attack Time | `49 tP 0E` | number |
| PEG Decay Time | `49 tP 0F` | number |
| EG Attack Level | `49 tP 10` | number |
| EG Decay 1 Level | `49 tP 11` | number |
| EG Decay 2 Level | `49 tP 12` | number |
| EG Release Level | `49 tP 13` | number |
| EG Attack Time | `49 tP 14` | number |
| EG Decay 1 Time | `49 tP 15` | number |
| EG Decay 2 Time | `49 tP 16` | number |
| EG Release Time | `49 tP 17` | number |
| EG Hold Time | `49 tP 18` | number |
| EG Time Key Scaling | `49 tP 19` | number |
| Level | `49 tP 1A` | number |
| Break Point | `49 tP 1B` | number |
| Level Scaling Low Depth | `49 tP 1C` | number |
| Level Scaling High Depth | `49 tP 1D` | number |
| Level Scaling Low Curve | `49 tP 1E` | list, from 0 |
| Level Scaling High Curve | `49 tP 1F` | list, from 0 |
| Level Velocity Sensitivity | `49 tP 20` | 7 = 0 |
| Pitch 2nd LFO Depth | `49 tP 21` | number |
| Amp 2nd LFO Depth | `49 tP 22` | number |
| Pitch Controller Sensitivity | `49 tP 23` | 7 = 0 |
| Amp Controller Sensitivity | `49 tP 24` | 7 = 0 |

### AWM2 elements

Blocks `41 eP` (103 bytes) and `42 eP` (70 bytes): element e + 1 (e = 0..7)
of Part P, only on an AWM2 Part. Opened in the editor with the Part's
right-click menu, Edit. Elements 1, 2 and 6 were moved on the General tab,
element 1 or 6 on the others; the rest follow. The 2-byte levels of the
envelopes and the cutoff scaling offsets read 128 as 0. Key Follow values step
3.125% from 64.

- Key Limit High (`0E`) and Velocity Limit High (`10`) are inferred: the
  editor's range sliders only moved their low ends.
- In P.EQ mode the EQ's Frequency and Gain are the Low band's bytes and `33`
  is its Q.
- Turning LFO Ext Sync on makes the MODX copy LFO Speed into Ext Speed;
  turning it off, the editor sends Ext Speed as Speed.
- The Pitch Sensitivity, AEG and Amp Scaling panels share their windows
  with the FM-X and filter panels: each opens only in an editor that hasn't
  opened the other yet.

| Parameter | Address | Values |
|-----------|---------|--------|
| Element Switch | `41 eP 00` | 0/1 |
| Element Group | `41 eP 02` | number |
| Waveform | `41 eP 03` | 2 bytes |
| Pan | `41 eP 08` | 64 = centre |
| Random Pan | `41 eP 09` | number |
| Alternate Pan | `41 eP 0A` | 64 = 0 |
| Scaling Pan | `41 eP 0B` | 64 = 0 |
| XA Control | `41 eP 0C` | list, from 0 |
| Key Limit Low | `41 eP 0D` | note, 0 = C-2 |
| Key Limit High | `41 eP 0E` | note, 0 = C-2 |
| Velocity Limit Low | `41 eP 0F` | number |
| Velocity Limit High | `41 eP 10` | number |
| Velocity Cross Fade | `41 eP 11` | number |
| Key On Delay | `41 eP 12` | number |
| Delay Tempo Sync | `41 eP 13` | 0/1 |
| Insertion Effect | `41 eP 17` | list, from 0 |
| LFO Ext Sync | `41 eP 1F` | 0/1 |
| LFO Ext Speed | `41 eP 20` | 2 bytes |
| Delay Tempo | `41 eP 25` | list, from 0 |
| Half Damper | `41 eP 26` | 0/1 |
| Level | `41 eP 28` | number |
| Level Velocity Sensitivity | `41 eP 29` | 64 = 0 |
| Amp Velocity Curve | `41 eP 2B` | list, from 0 |
| AEG Attack Time | `41 eP 2D` | number |
| AEG Decay 1 Time | `41 eP 2E` | number |
| AEG Decay 2 Time | `41 eP 2F` | number |
| Half Damper Time | `41 eP 30` | number |
| AEG Release Time | `41 eP 31` | number |
| AEG Initial Level | `41 eP 32` | number |
| AEG Attack Level | `41 eP 33` | number |
| AEG Decay 1 Level | `41 eP 34` | number |
| AEG Decay 2 Level | `41 eP 35` | number |
| AEG Time Velocity Destination | `41 eP 37` | list, from 0 |
| AEG Time Velocity Sensitivity | `41 eP 38` | 64 = 0 |
| AEG Time Key Follow | `41 eP 39` | 64 = 0 |
| AEG Time Center Key | `41 eP 3A` | note, 0 = C-2 |
| Amp Scaling Point 1 | `41 eP 3B` | note, 0 = C-2 |
| Amp Scaling Point 2 | `41 eP 3C` | note, 0 = C-2 |
| Amp Scaling Point 3 | `41 eP 3D` | note, 0 = C-2 |
| Amp Scaling Point 4 | `41 eP 3E` | note, 0 = C-2 |
| Amp Scaling Offset 1 | `41 eP 3F` | 2 bytes, 128 = 0 |
| Amp Scaling Offset 2 | `41 eP 41` | 2 bytes, 128 = 0 |
| Amp Scaling Offset 3 | `41 eP 43` | 2 bytes, 128 = 0 |
| Amp Scaling Offset 4 | `41 eP 45` | 2 bytes, 128 = 0 |
| Level Key Follow | `41 eP 47` | 64 = 0 |
| AEG Release Key Follow | `41 eP 48` | 64 = 0 |
| Coarse | `41 eP 49` | 64 = 0 |
| Fine | `41 eP 4A` | 64 = 0 |
| Pitch Velocity Sensitivity | `41 eP 4B` | 64 = 0 |
| Pitch Random | `41 eP 4D` | number |
| Pitch Key Follow | `41 eP 4E` | 64 = 0 |
| Pitch Center Key | `41 eP 4F` | note, 0 = C-2 |
| Fine Scaling | `41 eP 50` | 64 = 0 |
| PEG Hold Time | `41 eP 51` | number |
| PEG Attack Time | `41 eP 52` | number |
| PEG Decay 1 Time | `41 eP 53` | number |
| PEG Decay 2 Time | `41 eP 54` | number |
| PEG Release Time | `41 eP 55` | number |
| PEG Hold Level | `41 eP 56` | 2 bytes, 128 = 0 |
| PEG Attack Level | `41 eP 58` | 2 bytes, 128 = 0 |
| PEG Decay 1 Level | `41 eP 5A` | 2 bytes, 128 = 0 |
| PEG Decay 2 Level | `41 eP 5C` | 2 bytes, 128 = 0 |
| PEG Release Level | `41 eP 5E` | 2 bytes, 128 = 0 |
| PEG Depth | `41 eP 60` | 64 = 0 |
| PEG Time Velocity Destination | `41 eP 61` | list, from 0 |
| PEG Time Velocity Sensitivity | `41 eP 62` | 64 = 0 |
| PEG Level Velocity Sensitivity | `41 eP 63` | 64 = 0 |
| Pitch Velocity Curve | `41 eP 64` | list, from 0 |
| PEG Time Key Follow | `41 eP 65` | 64 = 0 |
| PEG Time Center Key | `41 eP 66` | note, 0 = C-2 |
| Filter Type | `42 eP 00` | list, from 0 |
| Cutoff | `42 eP 01` | 2 bytes |
| Cutoff Velocity Sensitivity | `42 eP 03` | 64 = 0 |
| Resonance | `42 eP 05` | number |
| Resonance Velocity Sensitivity | `42 eP 06` | 64 = 0 |
| HPF Cutoff | `42 eP 07` | 2 bytes |
| Filter Gain | `42 eP 0C` | 2 bytes |
| FEG Hold Time | `42 eP 0E` | number |
| FEG Attack Time | `42 eP 0F` | number |
| FEG Decay 1 Time | `42 eP 10` | number |
| FEG Decay 2 Time | `42 eP 11` | number |
| FEG Release Time | `42 eP 12` | number |
| FEG Hold Level | `42 eP 13` | 2 bytes, 128 = 0 |
| FEG Attack Level | `42 eP 15` | 2 bytes, 128 = 0 |
| FEG Decay 1 Level | `42 eP 17` | 2 bytes, 128 = 0 |
| FEG Decay 2 Level | `42 eP 19` | 2 bytes, 128 = 0 |
| FEG Release Level | `42 eP 1B` | 2 bytes, 128 = 0 |
| FEG Depth | `42 eP 1D` | 64 = 0 |
| FEG Time Velocity Destination | `42 eP 1E` | list, from 0 |
| FEG Time Velocity Sensitivity | `42 eP 1F` | 64 = 0 |
| FEG Level Velocity Sensitivity | `42 eP 20` | 64 = 0 |
| Filter Velocity Curve | `42 eP 21` | list, from 0 |
| FEG Time Key Follow | `42 eP 22` | 64 = 0 |
| FEG Time Center Key | `42 eP 23` | note, 0 = C-2 |
| Cutoff Scaling Point 1 | `42 eP 24` | note, 0 = C-2 |
| Cutoff Scaling Point 2 | `42 eP 25` | note, 0 = C-2 |
| Cutoff Scaling Point 3 | `42 eP 26` | note, 0 = C-2 |
| Cutoff Scaling Point 4 | `42 eP 27` | note, 0 = C-2 |
| Cutoff Scaling Offset 1 | `42 eP 28` | 2 bytes, 128 = 0 |
| Cutoff Scaling Offset 2 | `42 eP 2A` | 2 bytes, 128 = 0 |
| Cutoff Scaling Offset 3 | `42 eP 2C` | 2 bytes, 128 = 0 |
| Cutoff Scaling Offset 4 | `42 eP 2E` | 2 bytes, 128 = 0 |
| Cutoff Key Follow | `42 eP 30` | 64 = 0 |
| HPF Key Follow | `42 eP 31` | 64 = 0 |
| EQ Type | `42 eP 32` | list, from 0 |
| EQ Resonance | `42 eP 33` | number |
| EQ Low Frequency | `42 eP 34` | 2 bytes |
| EQ Low Gain | `42 eP 36` | 64 = 0 |
| EQ High Frequency | `42 eP 37` | 2 bytes |
| EQ High Gain | `42 eP 39` | 64 = 0 |
| LFO Wave | `42 eP 3A` | list, from 0 |
| LFO Key On Reset | `42 eP 3B` | 0/1 |
| LFO Key On Delay | `42 eP 3C` | number |
| LFO Speed | `42 eP 3D` | number |
| LFO Amp Mod | `42 eP 3E` | number |
| LFO Pitch Mod | `42 eP 3F` | number |
| LFO Filter Mod | `42 eP 40` | number |
| LFO Fade In Time | `42 eP 41` | number |

## The Data List

Yamaha's "MODX Data List" (its "MIDI Data Format" section) has a parameter
change table for every block. Read with `pdftotext -layout`, its two
columns split apart and its rows compared with the tables in `modx-sysex`:

- Every mapped address is in it with the same meaning, except the ones
  under "Disagreements" below.
- What it has that the editor never sent is now in the tables too, marked
  "From the Data List": Performance controller CC numbers (`30 40 43`..`52`),
  Swing Offset and Unit Multiply (`30 40 5B`, `5D`), effect Presets (`02` of
  every effect block), Master Effect envelope follower (`30 46 44`..`46`),
  Arp Synchro Quantize (`30 47 04`), lane Unit Multiply (`05` of every lane),
  Scene Arp/Motion SEQ select and switches (`30 4C` s1..s4) and Scene Select
  (`30 4C 00`), Audition (`30 4D`), the A/D Input 2-band EQ (`30 4E 0B`..`14`),
  Part Category and Part Switch (`31 0P 14`..`16`), Insertion to Reverb and
  Variation for Drum Parts (`31 0P 3C`, `3D`), the Part 2-band EQ
  (`31 0P 5F`..`68`), Part LFO Tempo Speed and user LFO (`31 4P 03`,
  `14`..`25`), Arp Fixed SD/BD and Arp 1..8 numbers (`31 6P 04`, `45` + 3n),
  the rest of the Scene Part block (`36 sP 09`..`19`: AEG, Swing, Unit
  Multiply, Arp rates, Motion SEQ offsets), AWM2 Wave Bank, Level Velocity
  Offset, Part LFO box switches, Filter Distance and Part LFO depth ratios
  (`41 eP 01`, `2A`, `24`; `42 eP 0A`, `42`..`45`) and FM-X Key On Delay
  Length and Filter Distance (`48 0P 05`, `13`).
- Motion SEQ sequences (all four kinds of lane): the inferred Pulse fields
  are right. Pulse A and B are Bank, Type, Param 1, Param 2, Shape Control
  SW1, SW2 and Direction; steps 1..16 pick curve A (0) or B (1).

- List settings show their names, from the Data List's descriptions
  (`modx-sysex::values`): modes, waves, Unit Multiply, Key On Reset, banks,
  note lengths and so on. Side Chain, Output Select and Zone Channel have
  gaps (Off is `7F`; Output has USB pairs at `09`..`0C`, single USB outs
  at `42`..`49`, Off at `7D` and Drum at `7F`). Master EQ frequencies use
  effect value table 3 (Hz), and the EQ Qs are tenths. Arp, Motion SEQ and
  Scene selects and the FM-X Algorithm count from 1.
- Filter Type: the MODX lists the Data List's 19 filters in the Data
  List's order, but the numbers skip 9, 18 and 20, which the MODX ignores:
  0 LPF24D, 1 LPF24A, 2 LPF18, 3 LPF18s, 4 LPF12+HPF12, 5 LPF6+HPF12,
  6 HPF24D, 7 HPF12, 8 BPF12D, 10 BPFw, 11 BPF6, 12 BEF12, 13 BEF6,
  14 DualLPF, 15 DualHPF, 16 DualBPF, 17 DualBEF, 19 LPF12+BPF6, 21 Thru
  (confirmed by setting each on the MODX, except 1..3, which follow the
  screen's list).
- Velocity curves (Amp, Pitch, Filter EG Velocity Curve) are numbered 0..4
  in the Data List and stay numbers.
- Control Set Curve Type depends on the Curve Bank byte before it. Preset
  curves 0..17 (from the screen's list): Standard, Sigmoid, Threshold, Bell,
  Dogleg, FM, AM, M, Discrete Saw, Smooth Saw, Triangle, Square, Trapezoid,
  Tilt Sine, Bounce, Resonance, Sequence, Hold. User curves are User 1 ..
  User 32 (0..31).
- Part Main Category (`31 0P 14`) is the Performance Category List's order,
  Piano (0) to Ethnic (15), with 16 for No Assign. Sub Category (`15`) is
  named from the Main Category's row. Bass and Drum/Perc have seven, so
  their 7 is unused. No Assign is 8 for every row (confirmed), although the
  Data List gives the range as 0..7, which has no room for it after eight
  names. Checked on the MODX with "CFX + FM EP": the PIANO Parts read
  Piano / Acoustic (0 / 0) and the KEYBOARD Part Keyboard / FM Piano
  (1 / 1), and 8 shows as No Assign.

- Catalogs (`modx-sysex::catalog`, lists in `crates/modx-sysex/data`): the
  Waveform List (6347 waves), the Arpeggio Type List (10239 types) and the
  Effect Preset List (97 Types, 501 Presets). A preset Wave Number
  (`41 eP 03`, Wave Bank Preset) shows its wave's name. Arp 1..8 Number
  (`31 6P 45` + 3n) shows 0 as Off, then the preset Types, User 001..256 from
  10240 and Library1..8 001..256 from 10496. An effect Preset shows its name
  under the block's Type, counted from 0 (checked: VCM EQ 501 Preset 0
  is Flat, Damper Resonance Preset 0 is Basic).

### Disagreements

- Reserved in the Data List, but sent by the editor and kept: Motion Seq
  Master Flag `30 40 18`, Scene Knob Link and Keyboard Control Memory
  (`30 4C` sC, sF), A/D and Part Insertion A/B (`30 4E 06`, `31 0P 26`),
  AWM2 and FM-X LFO Ext Sync/Speed (`41 eP 1F`, `20`; `48 0P 52`, `53`) and
  Zone Transmit Aftertouch (`31 5P 0C` bit 5).
- Effect parameters 25..32 were mapped by spacing only; the Data List has 24
  and calls the rest reserved, so they are gone from the tables.
- Part Detune is two 4-bit bytes (`08 00` = 0), not two 7-bit ones; the
  tables now read it that way. Only values near 0 had been checked.
- Motion Seq Pulse Shape (`30 48 03`, `31 0P 76`, `36 sP 17`) is
  -100..+100 in steps of 2 and envelope follower Gain is -24..+24 dB in
  half steps; the tables now show them that way.

### Other blocks

Not in a Performance dump; from the Data List only. Tables in
`modx_sysex::system` and `modx_sysex::drum`.

| Address | Size | What |
|---------|------|------|
| `00 00 00` | 60 | System: volume, transpose, tune (4 bytes of 4 bits, 0x400 = 0), MIDI and power-on settings |
| `00 05 00` | 22 | Sequencer: click, recording count, MIDI sync |
| `00 3n 00` | 24 | Micro Tuning table n + 1: 12 notes, 2 bytes each, 128 = 0 cents |
| `00 5n 00` | 20 | Micro Tuning table n + 1 name |
| `01 nn 00` | 37 | User Curve nn + 1: name, 8 inputs `14`..`1B`, 8 outputs `1C`..`23`, Step `24` |
| `02 00 00` | 20 | Live Set bank name |
| `03 0p 00` | 20 | Live Set page p + 1 name |
| `04 ps 00`, `05 ps 00` | 26 | Live Set slot s + 1 of page p + 1 (`05` for pages 9..16): name, colour, bank, Performance, volume, switch |
| `5P kk 00` | 47 | Drum Part P key kk: wave, pan, sends, level, AEG, tune, filters, EQ |

### Finding where a panel setting lives

`openmodx watch` reads the System (`00 00 00`, 60 addresses) and
Sequencer (`00 05 00`, 22) settings with parameter requests every 1.5 s,
and with `--performance` the Performance playing as bulk dumps, and
prints each byte that changes between reads. Change one setting on the
panel at a time, a few seconds apart, and the line printed is its
address. It only reads. Next to find this way: the Effect Switch page
(UTILITY), so the sampler can record dry.

## Writing a Performance back (confirmed)

Sending the edit buffer's dumps back, header `0E 25 00` to footer
`0F 25 00`, with the device number in each, replaces the edit buffer
(`openmodx write FILE --yes`, 20 ms between dumps). Checked with
"CFX + FM EP" written over itself: 387 dumps sent, and all 385 blocks read
back the same. A Performance with fewer Parts replaces one with more
completely: "Init Normal (AWM2)" (1 Part, 130 dumps) written over
"CFX + FM EP" (5 Parts) read back as that one Part alone, all 128 blocks
the same. Writing "CFX + FM EP" again brought all 5 Parts back.

## Performance slots (confirmed)

Every Performance has its own bulk header `0E mm nn` and footer `0F mm nn`:
Preset banks 1..32 are `mm` = `00`..`1F`, User banks 1..5 `20`..`24`, the
edit buffer `25 00`, GM `26`, GM Drum `27 00` and the Libraries `28`..`4F`:
8 Libraries of 5 banks each (640 Performances), in order, so Library 1
bank 1 is `28` and Library 7 bank 1 is `46` (confirmed: LIB7-1:1 read back
as "FATAL PKS SOLO", where another editor shows it too);
`nn` is the number less 1. A dump request for a header reads that slot
(PRE1:1 came back as "CFX + FM EP"). An empty User slot gets no answer at
all. `openmodx list USER1` lists a bank's names.

Sending the blocks between a User slot's header and footer stores them
there, straight away, with no Store button: "CFX + FM EP" sent to the empty
USER1:9 read back 385 of 385 blocks the same. `openmodx write FILE --slot
USER1:9 --name "New name"` does it, renaming on the way (the name is the
first 20 bytes of `30 40 00`, padded with spaces), and saves what the slot
held first. Renaming is confirmed too: the same file stored again with
`--name "OpenMODX Test"` read back under that name, 385 of 385 blocks the same.

## Choosing a Performance (confirmed)

Plain MIDI on channel 1: Bank Select MSB (CC 0) 64, Bank Select LSB
(CC 32), then Program Change. The editor sent LSB 0 with programs 0 and 1,
and LSB 79 with program 127.

## Live Sets (confirmed)

From a relay capture of another Live Set editor, then read back.

- Parameter `09 00 00` says which Live Set bank the addresses below mean:
  0 Preset, 1..8 User 1..8, 9..16 Library 1..8. It can't be read back. A
  Library with no Live Set ignores it, so the bank stays as it was (here
  Library 7 = 0F was "SFAM" and Library 8 = 10 "IMAGES&WORDS"; 9..0E left
  it on the bank before). The other editor also sets `09 00 01` = 0 now
  and then; what it does isn't known.
- A bulk request for `0E 51 00` reads that bank whole: 275 dumps, the
  header, the bank name `02 00`, the 16 page names `03 0p`, the 256 slots
  `04 ps` (pages 1..8) and `05 ps` (9..16), the footer `0F 51 00`.
  `0E 54 pp` reads page pp + 1 alone (its name and 16 slots). Asking for
  `02 00 00` etc. by bulk request gets no answer; by parameter request
  one byte at a time it does.
- A slot is 30 bytes: name (20, empty for the Performance's own), colour
  `14` (0..15; the Preset bank uses 1..15), Bank Select MSB `15` (64) and
  LSB `16` (the Performance bulk header's bank byte), Program `17`, volume
  `18`, `19` 1 when the slot holds a Performance, and 4 bytes `1A`..`1D`
  left at 0. An empty slot is all 0 but volume 100.
- Parameter changes to these addresses change a User bank straight away:
  the other editor wrote one byte at a time, a name as 20 bytes padded
  with spaces, and MSB, LSB and Program together. Bank 2 renamed "Test",
  its pages "Test Page" and "Test Page 2", and slot 1 "Test Live Set Name"
  playing PRE8:1 all read back so.
- The other editor plays a slot with Bank Select MSB 62 (`3E`), LSB the
  page (0..15) and Program Change the slot, and plays a Performance with
  MSB 64 as usual.
