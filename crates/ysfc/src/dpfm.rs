//! A Performance in a file (a `DPFM` item) as the SysEx blocks the MODX
//! sends and takes for it.
//!
//! The file keeps one byte a setting, in the order of the Data List, so
//! most SysEx blocks are runs of file bytes copied as they are. The rest:
//!
//! - a value over 127 is one file byte, or two (16-bit little-endian), and
//!   two SysEx bytes of 7 bits, high first;
//! - an effect's settings are 16-bit little-endian in the file;
//! - a Control Set is `switch, source, destination, 6 more` in the file,
//!   and `source, destination (2 bytes), 6 more` in SysEx, where a set
//!   that is off has destination 0;
//! - motion sequences, the Super Knob's and the arpeggio settings are in
//!   blocks after the Parts' Elements (see [`Item`]).
//!
//! The map was learnt by comparing Performances read from a MODX with the
//! same Performances in a library file, every byte checked. Bytes it
//! doesn't place keep the value of the Performance it starts from (the
//! MODX's Init Performance), so the result is always a whole Performance.

use std::collections::BTreeMap;

/// A SysEx block's address (high, mid, low) and its bytes.
pub type Blocks = BTreeMap<[u8; 3], Vec<u8>>;

/// A `DPFM` item split into its blocks.
#[derive(Debug, Clone)]
pub struct Item<'a> {
    pub common: &'a [u8],
    /// Reverb, variation, master EQ, master effect.
    pub effects: [&'a [u8]; 4],
    pub parts: Vec<&'a [u8]>,
    pub ad: &'a [u8],
    pub digital: &'a [u8],
    /// Each Part's type (0 AWM2, 1 drum, 2 FM-X) and its Element blocks
    /// (for FM-X, the common block and then the operators).
    pub voices: Vec<(u32, Vec<&'a [u8]>)>,
    /// The Super Knob: its settings (28 bytes), its motion sequence lane
    /// (10) and its 8 sequences (50 each).
    pub super_knob: &'a [u8],
    /// The common motion sequence settings (6 bytes), then the 8 knobs.
    pub motion: &'a [u8],
    /// Each Part's motion sequences, then the Performance's: a header (13
    /// bytes), then 4 lanes, each 10 bytes of settings and 8 sequences.
    pub sequences: Vec<&'a [u8]>,
    /// Arpeggio switch and offsets, Unit Multiply, the arpeggio and tempo.
    pub settings: &'a [u8],
    /// Each Part's arpeggio settings.
    pub arps: Vec<&'a [u8]>,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn block<'a>(b: &'a [u8], p: &mut usize) -> Option<&'a [u8]> {
    let len = be32(b, *p)? as usize;
    let out = b.get(*p + 4..*p + 4 + len)?;
    *p += 4 + len;
    Some(out)
}

impl<'a> Item<'a> {
    pub fn parse(b: &'a [u8]) -> Option<Item<'a>> {
        let mut p = 0;
        let common = block(b, &mut p)?;
        let effects = [
            block(b, &mut p)?,
            block(b, &mut p)?,
            block(b, &mut p)?,
            block(b, &mut p)?,
        ];
        let count = be32(b, p)? as usize;
        p += 4;
        if count == 0 || count > 16 {
            return None;
        }
        let parts = (0..count)
            .map(|_| block(b, &mut p))
            .collect::<Option<Vec<_>>>()?;
        let ad = block(b, &mut p)?;
        let digital = block(b, &mut p)?;
        let mut voices = Vec::new();
        for _ in 0..count {
            let kind = be32(b, p)?;
            let n = be32(b, p + 4)? as usize + usize::from(kind == 2);
            p += 8;
            if kind > 2 || n > 129 {
                return None;
            }
            let els = (0..n)
                .map(|_| block(b, &mut p))
                .collect::<Option<Vec<_>>>()?;
            voices.push((kind, els));
        }
        let super_knob = block(b, &mut p)?;
        let motion = block(b, &mut p)?;
        let sequences = (0..=count)
            .map(|_| block(b, &mut p))
            .collect::<Option<Vec<_>>>()?;
        let settings = block(b, &mut p)?;
        let arps = (0..count)
            .map(|_| block(b, &mut p))
            .collect::<Option<Vec<_>>>()?;
        Some(Item {
            common,
            effects,
            parts,
            ad,
            digital,
            voices,
            super_knob,
            motion,
            sequences,
            settings,
            arps,
        })
    }
}

/// A Part's bytes, and the A/D Part's, in a file of format 5.0.1.
const PART: usize = 763;
const AD: usize = 143;

/// Where a run's file bytes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Src {
    Common,
    Effect(u8),
    Part,
    SuperKnob,
    Motion,
    /// The block's own motion sequences: the Part's, or the Performance's.
    Sequences,
    Settings,
    /// The Part's arpeggio settings.
    Arp,
    /// The block's voice block: an AWM2 Element, the FM-X common
    /// block or an operator, or a drum key.
    Element,
}

/// How file bytes become SysEx bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    /// `n` bytes as they are.
    Copy(u8),
    /// One byte, as two of 7 bits, high first.
    Wide,
    /// Two bytes, 16-bit little-endian, as two of 7 bits, high first.
    Le16,
    /// `n` SysEx bytes of 0, from nothing in the file.
    Zero(u8),
    /// One SysEx byte of this value, from nothing in the file.
    Value(u8),
    /// A Control Set's destination: the file's switch, source and
    /// destination, as two SysEx bytes (0 when the switch is off).
    ControlDest,
    /// A Performance's name of `n` characters: up to the first zero,
    /// without trailing spaces, the rest zeros.
    Name(u8),
    /// A Part's name of `n` characters: up to the first zero (keeping its
    /// spaces), the rest zeros.
    PartName(u8),
    /// One byte of `n` switches: file byte k gives bit k.
    Bits(u8),
    /// One byte as two of 4 bits, high first.
    Nibbles,
    /// An Element's waveform bank: 0 for a Preset waveform, 8 for one
    /// of the file's own.
    WaveBank,
    /// An Element's waveform number, 16-bit little-endian, as two of 7
    /// bits: a Preset waveform's as it is, one of the file's own as the
    /// MODX numbers it (see [`own_waveforms`]).
    WaveNumber,
}

impl How {
    /// How many SysEx bytes it sets.
    fn len(self) -> usize {
        match self {
            How::Copy(n) | How::Zero(n) | How::Name(n) | How::PartName(n) => n as usize,
            How::Wide | How::Le16 | How::ControlDest | How::Nibbles | How::WaveNumber => 2,
            How::Value(_) | How::Bits(_) | How::WaveBank => 1,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Run {
    at: u8,
    how: How,
    src: Src,
    from: u16,
}

const fn run(at: u8, how: How, src: Src, from: u16) -> Run {
    Run { at, how, src, from }
}

fn copy(at: u8, src: Src, from: u16, n: u8) -> Run {
    run(at, How::Copy(n), src, from)
}

fn zero(at: u8, n: u8) -> Run {
    run(at, How::Zero(n), Src::Common, 0)
}

/// SysEx sequence `s` of lane `lane`, in a 1653-byte block of sequences.
fn sequence(lane: u16, s: u16) -> Vec<Run> {
    vec![copy(0, Src::Sequences, 13 + 410 * lane + 10 + 50 * s, 50)]
}

/// The 4 lanes' settings: 10 bytes each, then 6 of nothing.
fn lanes() -> Vec<Run> {
    (0..4u8)
        .flat_map(|l| {
            [
                copy(16 * l, Src::Sequences, 13 + 410 * l as u16, 10),
                zero(16 * l + 10, 6),
            ]
        })
        .collect()
}

/// `n` Control Sets from file byte `at`.
fn control_sets(src: Src, at: u16, n: u8) -> Vec<Run> {
    (0..n)
        .flat_map(|c| {
            let j = at + 9 * c as u16;
            [
                copy(9 * c, src, j + 1, 1),
                run(9 * c + 1, How::ControlDest, src, j),
                copy(9 * c + 3, src, j + 3, 6),
            ]
        })
        .collect()
}

/// A Part's Scene `s`: 22 file bytes from 307.
fn scene(s: u16) -> Vec<Run> {
    let at = 307 + 22 * s;
    vec![
        copy(0, Src::Part, at, 13),
        copy(13, Src::Part, at + 21, 1),
        zero(14, 1),
        run(15, How::Wide, Src::Part, at + 13),
        copy(17, Src::Part, at + 14, 1),
        run(18, How::Wide, Src::Part, at + 15),
        run(20, How::Wide, Src::Part, at + 16),
        copy(22, Src::Part, at + 17, 4),
    ]
}

/// An effect: type, preset and 24 settings (16-bit little-endian in the
/// file), then its last few bytes, `tail` (SysEx byte, file byte).
fn effect(n: u8, tail: &[(u8, u16)]) -> Vec<Run> {
    let src = Src::Effect(n);
    let mut r = vec![copy(0, src, 0, 1), copy(1, src, 2, 1), copy(2, src, 8, 1)];
    r.extend((0..24u8).map(|k| run(3 + 2 * k, How::Le16, src, 10 + 2 * k as u16)));
    let mut end = 51;
    for &(at, from) in tail {
        if at > end {
            r.push(zero(end, at - end));
        }
        r.push(copy(at, src, from, 1));
        end = at + 1;
    }
    r
}

/// The common block, 30 40.
fn common() -> Vec<Run> {
    use Src::{Common as C, Motion, Settings};
    vec![
        run(0, How::Name(20), C, 0),
        zero(20, 4),
        copy(24, C, 21, 1),
        zero(25, 3),
        copy(28, C, 22, 2),
        zero(30, 1),
        copy(31, C, 24, 1),
        zero(32, 1),
        copy(33, C, 25, 6),
        zero(39, 1),
        copy(40, C, 31, 4),
        run(44, How::Le16, Settings, 8),
        zero(46, 10),
        copy(56, C, 35, 3),
        run(59, How::Value(127), C, 0),
        zero(60, 1),
        copy(61, C, 38, 4),
        zero(65, 2),
        copy(67, C, 42, 16),
        copy(83, Motion, 6, 8),
        run(91, How::Wide, Settings, 2),
        copy(93, Settings, 6, 1),
    ]
}

/// A Part's common block, 31 0P.
fn part_common() -> Vec<Run> {
    use Src::{Arp, Part as P, Sequences as M};
    vec![
        run(0, How::PartName(20), P, 0),
        copy(20, P, 22, 4),
        copy(24, P, 92, 1),
        copy(28, P, 26, 10),
        run(38, How::Bits(2), P, 287),
        run(39, How::Nibbles, P, 36),
        copy(41, P, 37, 2),
        copy(44, P, 39, 2),
        copy(49, P, 41, 4),
        copy(53, P, 93, 1),
        copy(54, P, 45, 1),
        run(55, How::Wide, P, 94),
        copy(58, P, 96, 1),
        copy(59, P, 289, 1),
        run(65, How::Bits(7), P, 53),
        run(66, How::Bits(7), P, 61),
        copy(70, P, 74, 8),
        copy(80, P, 83, 2),
        run(83, How::Wide, P, 85),
        copy(85, P, 86, 1),
        run(87, How::Wide, P, 87),
        copy(89, P, 88, 2),
        run(91, How::Wide, P, 90),
        copy(93, P, 91, 1),
        copy(95, P, 290, 1),
        run(96, How::Wide, P, 291),
        copy(98, P, 292, 3),
        run(101, How::Wide, P, 295),
        copy(103, P, 296, 3),
        copy(106, M, 5, 8),
        run(114, How::Wide, Arp, 33),
        copy(116, M, 0, 5),
    ]
}

/// One of a Part's insertion effects, from file byte `at`: laid out as
/// the Performance's effects, without their last bytes.
fn insertion(at: u16) -> Vec<Run> {
    let mut r = vec![
        copy(0, Src::Part, at, 1),
        copy(1, Src::Part, at + 2, 1),
        copy(2, Src::Part, at + 8, 1),
    ];
    r.extend((0..24u8).map(|k| run(3 + 2 * k, How::Le16, Src::Part, at + 10 + 2 * k as u16)));
    r
}

/// 31 4P, from Part byte 97.
fn part_4() -> Vec<Run> {
    use Src::Part as P;
    vec![
        copy(0, P, 97, 13),
        run(13, How::Wide, P, 110),
        copy(15, P, 111, 1),
        run(16, How::Wide, P, 112),
        copy(18, P, 113, 1),
        run(19, How::Wide, P, 114),
        copy(21, P, 115, 18),
    ]
}

/// A Part's arpeggio block, 31 6P: its switches and settings, then 8
/// arpeggio numbers (16-bit in the file).
fn arp() -> Vec<Run> {
    use Src::Arp as A;
    let mut r = vec![
        copy(0, A, 16, 1),
        zero(1, 2),
        copy(3, A, 17, 1),
        zero(4, 2),
        copy(6, A, 19, 12),
        run(18, How::Wide, A, 31),
        run(20, How::Wide, A, 32),
        zero(22, 6),
        copy(28, A, 36, 2),
        copy(30, A, 34, 2),
        copy(32, A, 38, 4),
    ];
    r.extend((0..16u8).map(|k| run(36 + 2 * k, How::Wide, A, 42 + k as u16)));
    for k in 0..8u8 {
        r.push(zero(68 + 3 * k, 1));
        r.push(run(69 + 3 * k, How::Le16, A, 2 * k as u16));
    }
    r
}

/// An AWM2 Element's first block, 41 eP. The waveform's number is right
/// for Preset waveforms; the MODX numbers a Library's own waveforms when
/// it loads the Library.
fn element() -> Vec<Run> {
    use Src::Element as E;
    let mut r = vec![
        copy(0, E, 0, 1),
        run(1, How::WaveBank, E, 1),
        copy(2, E, 2, 1),
        run(3, How::WaveNumber, E, 147),
        copy(5, E, 3, 15),
        copy(23, E, 20, 2),
        run(27, How::Bits(2), E, 36),
        run(28, How::Bits(7), E, 29),
        run(29, How::Bits(7), E, 22),
        copy(37, E, 38, 2),
        copy(40, E, 40, 4),
        copy(45, E, 44, 9),
        copy(55, E, 53, 4),
        copy(59, E, 58, 4),
    ];
    r.extend((0..4u8).map(|k| run(63 + 2 * k, How::Wide, E, 62 + k as u16)));
    r.extend([
        copy(71, E, 66, 1),
        copy(72, E, 57, 1),
        copy(73, E, 67, 3),
        copy(77, E, 70, 9),
    ]);
    r.extend((0..5u8).map(|k| run(86 + 2 * k, How::Wide, E, 79 + k as u16)));
    r.push(copy(96, E, 84, 7));
    r
}

/// An AWM2 Element's second block, 42 eP, from Element byte 91.
fn element_2() -> Vec<Run> {
    use Src::Element as E;
    let w = |at: u8, from: u16| run(at, How::Wide, E, from);
    vec![
        copy(0, E, 91, 1),
        w(1, 92),
        copy(3, E, 93, 1),
        copy(5, E, 94, 2),
        w(7, 96),
        w(10, 97),
        w(12, 98),
        copy(14, E, 99, 5),
        w(19, 104),
        w(21, 105),
        w(23, 106),
        w(25, 107),
        w(27, 108),
        copy(29, E, 109, 11),
        w(40, 120),
        w(42, 121),
        w(44, 122),
        w(46, 123),
        copy(48, E, 124, 4),
        w(52, 128),
        copy(54, E, 129, 1),
        w(55, 130),
        copy(57, E, 131, 10),
    ]
}

/// An FM-X Part's common block, 48 0P, from the file's first voice block.
fn fm_common() -> Vec<Run> {
    use Src::Element as E;
    let w = |at: u8, from: u16| run(at, How::Wide, E, from);
    let mut r = vec![
        copy(0, E, 0, 10),
        zero(10, 1),
        copy(11, E, 10, 1),
        w(12, 11),
        copy(14, E, 12, 3),
        w(17, 15),
        w(19, 16),
        w(21, 17),
        zero(23, 5),
    ];
    r.extend((0..5u8).map(|k| w(28 + 2 * k, 23 + k as u16)));
    r.push(copy(38, E, 28, 12));
    r.extend((0..4u8).map(|k| w(50 + 2 * k, 40 + k as u16)));
    r.extend([
        copy(58, E, 44, 1),
        copy(59, E, 49, 5),
        copy(64, E, 45, 4),
        copy(68, E, 54, 16),
        zero(84, 2),
    ]);
    r
}

/// An FM-X operator, 49 tP, from the file's voice block 1 + t. Bytes 38
/// and 41..46 aren't placed yet (41 is a small signed value).
fn operator() -> Vec<Run> {
    use Src::Element as E;
    vec![
        zero(0, 1),
        copy(1, E, 0, 1),
        zero(2, 1),
        copy(3, E, 1, 13),
        copy(16, E, 19, 3),
        copy(19, E, 14, 2),
        copy(21, E, 16, 3),
        copy(24, E, 22, 13),
        zero(37, 1),
        run(39, How::Bits(2), E, 38),
        run(40, How::Bits(7), E, 40),
    ]
}

/// A drum key, 5P kk, from the file's voice block kk. Like an Element's,
/// the waveform's number is right for Preset waveforms.
fn drum_key() -> Vec<Run> {
    use Src::Element as E;
    vec![
        copy(0, E, 0, 1),
        run(1, How::WaveBank, E, 1),
        zero(2, 1),
        copy(3, E, 3, 3),
        run(6, How::WaveNumber, E, 147),
        copy(8, E, 6, 3),
        copy(11, E, 18, 2),
        run(14, How::Bits(7), E, 20),
        copy(15, E, 39, 3),
        copy(18, E, 43, 4),
        copy(22, E, 48, 4),
        copy(26, E, 65, 5),
        copy(31, E, 91, 1),
        run(32, How::Wide, E, 92),
        copy(34, E, 93, 2),
        copy(36, E, 122, 8),
        run(44, How::Wide, E, 130),
        copy(46, E, 131, 1),
    ]
}

/// What a block is, for finding its file bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Performance,
    Part(u8),
    /// Voice block e of Part p: AWM2 Element e, FM-X block e (0 the
    /// common block, 1 + t operator t) or drum key e.
    Element(u8, u8),
}

/// Every block the map covers, with its owner, size and runs.
fn map(parts: &[(u8, u32, usize)]) -> Vec<([u8; 3], Owner, usize, Vec<Run>)> {
    let mut out = Vec::new();
    let mut perf = |mid: u8, size: usize, runs: Vec<Run>| {
        out.push(([0x30, mid, 0], Owner::Performance, size, runs));
    };
    for lane in 0..4u8 {
        for s in 0..8u8 {
            perf(lane << 4 | s, 50, sequence(lane as u16, s as u16));
        }
    }
    perf(0x40, 94, common());
    perf(0x41, 71, effect(0, &[(68, 59), (69, 60), (70, 58)]));
    perf(
        0x42,
        72,
        effect(1, &[(67, 62), (68, 59), (69, 60), (70, 61), (71, 58)]),
    );
    let mut eq = vec![copy(0, Src::Effect(2), 1, 4)];
    for b in 0..4u8 {
        eq.push(copy(4 + 4 * b, Src::Effect(2), 5 + 3 * b as u16, 3));
        eq.push(zero(7 + 4 * b, 1));
    }
    eq.push(copy(20, Src::Effect(2), 0, 1));
    perf(0x45, 21, eq);
    perf(
        0x46,
        72,
        effect(3, &[(67, 62), (68, 59), (69, 60), (70, 61), (71, 58)]),
    );
    perf(
        0x47,
        13,
        vec![
            copy(0, Src::Settings, 7, 1),
            zero(1, 2),
            copy(3, Src::Settings, 0, 2),
            zero(5, 2),
            run(7, How::Wide, Src::Settings, 3),
            run(9, How::Wide, Src::Settings, 4),
            zero(11, 2),
        ],
    );
    perf(0x48, 6, vec![copy(0, Src::Motion, 0, 6)]);
    perf(
        0x4D,
        4,
        vec![
            run(0, How::Le16, Src::Common, 62),
            copy(2, Src::Common, 60, 2),
        ],
    );
    perf(0x49, 64, lanes());
    perf(0x51, 117, control_sets(Src::Common, 368, 13));
    perf(0x52, 27, control_sets(Src::Common, 368 + 9 * 13, 3));
    for s in 0..8u8 {
        perf(
            0x60 | s,
            50,
            vec![copy(0, Src::SuperKnob, 38 + 50 * s as u16, 50)],
        );
    }
    use Src::SuperKnob as K;
    perf(0x4A, 15, vec![copy(0, K, 28, 10), zero(10, 5)]);
    perf(
        0x4B,
        28,
        vec![
            copy(0, K, 18, 1),
            copy(1, K, 2, 16),
            copy(17, K, 0, 1),
            copy(18, K, 19, 10),
        ],
    );
    // The common Scenes: 21 file bytes each from 64.
    perf(
        0x4C,
        128,
        (0..8u8)
            .flat_map(|s| {
                [
                    zero(16 * s, 1),
                    copy(16 * s + 1, Src::Common, 64 + 21 * s as u16, 14),
                ]
            })
            .collect(),
    );
    perf(
        0x50,
        128,
        (0..8u8)
            .map(|k| copy(16 * k, Src::Common, 232 + 17 * k as u16, 16))
            .collect(),
    );
    perf(0x70, 4, vec![zero(0, 4)]);
    perf(0x71, 4, vec![zero(0, 4)]);
    for &(p, kind, els) in parts {
        match kind {
            0 => {
                for e in 0..els.min(8) as u8 {
                    out.push(([0x41, e << 4 | p, 0], Owner::Element(e, p), 103, element()));
                    out.push(([0x42, e << 4 | p, 0], Owner::Element(e, p), 70, element_2()));
                }
            }
            1 => {
                for k in 0..els.min(73) as u8 {
                    out.push(([0x50 | p, k, 0], Owner::Element(k, p), 47, drum_key()));
                }
            }
            _ => {
                if els > 0 {
                    out.push(([0x48, p, 0], Owner::Element(0, p), 86, fm_common()));
                }
                for t in 0..els.saturating_sub(1).min(8) as u8 {
                    out.push((
                        [0x49, t << 4 | p, 0],
                        Owner::Element(t + 1, p),
                        47,
                        operator(),
                    ));
                }
            }
        }
        let mut part = |high: u8, mid: u8, size: usize, runs: Vec<Run>| {
            out.push(([high, mid | p, 0], Owner::Part(p), size, runs));
        };
        part(0x31, 0x00, 121, part_common());
        part(0x31, 0x20, 68, insertion(171));
        part(0x31, 0x30, 68, insertion(229));
        part(0x31, 0x40, 39, part_4());
        part(0x31, 0x60, 92, arp());
        part(0x31, 0x10, 64, lanes());
        for lane in 0..4u8 {
            for s in 0..8u8 {
                part(0x32 + lane, s << 4, 50, sequence(lane as u16, s as u16));
            }
        }
        for s in 0..8u8 {
            part(0x36, s << 4, 26, scene(s as u16));
        }
        part(
            0x37,
            0,
            128,
            (0..8u8)
                .map(|k| copy(16 * k, Src::Part, 483 + 17 * k as u16, 16))
                .collect(),
        );
        part(0x38, 0x00, 117, control_sets(Src::Part, 619, 13));
        part(0x38, 0x10, 27, control_sets(Src::Part, 619 + 9 * 13, 3));
    }
    out
}

/// Reads one run's bytes, or `None` when the file is too short.
fn take(r: &Run, b: &[u8], own: &Numbers) -> Option<Vec<u8>> {
    let j = r.from as usize;
    let byte = |k: usize| b.get(j + k).copied();
    Some(match r.how {
        How::Copy(n) => b.get(j..j + n as usize)?.to_vec(),
        How::Wide => {
            let v = byte(0)?;
            vec![v >> 7, v & 127]
        }
        How::Le16 => {
            let v = u16::from_le_bytes([byte(0)?, byte(1)?]);
            vec![(v >> 7) as u8 & 127, v as u8 & 127]
        }
        How::Zero(n) => vec![0; n as usize],
        How::Bits(n) => vec![(0..n as usize)
            .map(|k| byte(k).map(|v| (v & 1) << k))
            .sum::<Option<u8>>()?],
        How::Nibbles => {
            let v = byte(0)?;
            vec![v >> 4, v & 15]
        }
        How::WaveBank => vec![if byte(0)? == 0 { 0 } else { 8 }],
        How::WaveNumber => {
            let mut v = u16::from_le_bytes([byte(0)?, byte(1)?]);
            if b.get(1).is_some_and(|&bank| bank != 0) {
                v = own.get(&v).copied().unwrap_or(v);
            }
            vec![(v >> 7) as u8 & 127, v as u8 & 127]
        }
        How::PartName(n) => {
            let s = b.get(j..j + n as usize)?;
            let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
            let mut v = s[..end].to_vec();
            v.resize(n as usize, 0);
            v
        }
        How::Value(v) => vec![v],
        How::ControlDest => {
            let d = if byte(0)? != 0 { byte(2)? } else { 0 };
            vec![d >> 7, d & 127]
        }
        How::Name(n) => {
            let s = b.get(j..j + n as usize)?;
            let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
            let mut v = s[..end].to_vec();
            while v.last() == Some(&b' ') {
                v.pop();
            }
            v.resize(n as usize, 0);
            v
        }
    })
}

/// The SysEx blocks for a `DPFM` item, starting from `base` (a whole
/// Performance, e.g. the MODX's Init): every byte the map places is set
/// from the file, the rest keep `base`'s values. A Part's blocks missing
/// from `base` start from its Part 1's; voice blocks (Elements,
/// operators, drum keys) only in a Part of their kind. Voice blocks
/// still missing start from zeros, which is what the unplaced FM-X and
/// drum bytes nearly always are. The file's own waveforms get the
/// numbers in `own` (from [`own_waveforms`]); without one there, they
/// keep the file's. The error says the item doesn't read.
pub fn to_blocks(item: &[u8], base: &Blocks, own: &Numbers) -> Result<Blocks, String> {
    let it = Item::parse(item).ok_or("the Performance in the file doesn't read")?;
    // The map is for files of format 5.0.1. Older files lay a Part out
    // shorter (5.0.0: 755 bytes, 4.0.5: 762), so their bytes would land
    // in the wrong places.
    if it.parts.iter().any(|p| p.len() != PART) || it.ad.len() != AD {
        return Err(format!(
            "this file is in an older format (Parts of {} bytes, not {PART}): \
             only files of format 5.0.1 can be sent so far",
            it.parts.first().map_or(0, |p| p.len())
        ));
    }
    // The file keeps the Parts up to the last one used: Part k is the k-th.
    // Parts it doesn't use keep what they held before; byte 24 says
    // which are used, and only those are sent.
    let parts: Vec<(u8, u32, usize)> = it
        .voices
        .iter()
        .enumerate()
        .filter(|(k, _)| it.parts[*k].get(24) != Some(&0))
        .map(|(k, (kind, els))| (k as u8, *kind, els.len()))
        .collect();
    let mut out: Blocks = base
        .iter()
        .filter(|(a, _)| !is_part_block(**a))
        .map(|(a, d)| (*a, d.clone()))
        .collect();
    for &(p, kind, _) in &parts {
        // The Part's own blocks first, then Part 1's for those it lacks.
        for q in [p, 0] {
            for (a, d) in base
                .iter()
                .filter(|(a, _)| part_of(**a) == Some(q) && fits(**a, kind))
            {
                out.entry(with_part(*a, p)).or_insert_with(|| d.clone());
            }
        }
    }
    for (addr, owner, size, runs) in map(&parts) {
        let data = out.entry(addr).or_insert_with(|| vec![0; size]);
        data.resize(size, 0);
        for r in &runs {
            let src: &[u8] = match (r.src, owner) {
                (Src::Common, _) => it.common,
                (Src::Effect(n), _) => it.effects[n as usize],
                (Src::SuperKnob, _) => it.super_knob,
                (Src::Motion, _) => it.motion,
                (Src::Settings, _) => it.settings,
                (Src::Sequences, Owner::Performance) => it.sequences[it.parts.len()],
                (Src::Sequences, Owner::Part(p)) => it.sequences[p as usize],
                (Src::Part, Owner::Part(p)) => it.parts[p as usize],
                (Src::Arp, Owner::Part(p)) => it.arps[p as usize],
                (Src::Element, Owner::Element(e, p)) => {
                    match it.voices[p as usize].1.get(e as usize) {
                        Some(b) => b,
                        None => continue,
                    }
                }
                _ => continue,
            };
            if let Some(bytes) = take(r, src, own) {
                let at = r.at as usize;
                let end = (at + bytes.len()).min(size);
                // SysEx data bytes are 7-bit, whatever the file holds.
                for (d, b) in data[at..end].iter_mut().zip(&bytes) {
                    *d = b & 0x7F;
                }
            }
        }
    }
    Ok(out)
}

/// The MODX's numbers for a file's own waveforms, by the file's numbers.
pub type Numbers = BTreeMap<u16, u16>;

/// How the MODX numbers a file's own waveforms when it loads the file:
/// 1, 2, 3… in the order its Performances (`items`, in the file's order)
/// first play them, Part by Part and Element (or drum key) by Element;
/// waveforms no Performance plays get none. Checked against a Library
/// of 92 Performances.
pub fn own_waveforms<'a>(items: impl IntoIterator<Item = &'a [u8]>) -> Numbers {
    let mut out = Numbers::new();
    for item in items {
        let Some(it) = Item::parse(item) else {
            continue;
        };
        for (kind, blocks) in &it.voices {
            if *kind == 2 {
                continue;
            }
            for b in blocks {
                if b.get(1).is_some_and(|&bank| bank != 0) && b.len() >= 149 {
                    let n = u16::from_le_bytes([b[147], b[148]]);
                    let next = out.len() as u16 + 1;
                    out.entry(n).or_insert(next);
                }
            }
        }
    }
    out
}

/// A Performance's blocks from the bytes of a `.syx` file: every bulk
/// dump of a Performance block (header, footer and others left out).
pub fn read_syx(raw: &[u8]) -> Blocks {
    let mut out = Blocks::new();
    let mut i = 0;
    while let Some(n) = raw[i..].iter().position(|&b| b == 0xF7) {
        let m = &raw[i..i + n + 1];
        i += n + 1;
        if let Some(s) = m.iter().position(|&b| b == 0xF0) {
            let m = &m[s..];
            if m.len() > 13 && m[1] == 0x43 && (0x30..=0x5F).contains(&m[8]) {
                out.insert([m[8], m[9], m[10]], m[11..m.len() - 2].to_vec());
            }
        }
    }
    out
}

/// The MODX's own Init Performance, as it sends it: what a file's
/// Performance starts from when it's sent.
pub fn init() -> Blocks {
    read_syx(include_bytes!(
        "../../modx-sysex/tests/data/edit-buffer.syx"
    ))
}

/// The Part a block belongs to (0..15), for Part, Element, operator and
/// drum key blocks.
fn part_of(a: [u8; 3]) -> Option<u8> {
    match a[0] {
        0x31..=0x38 | 0x41 | 0x42 | 0x48 | 0x49 => Some(a[1] & 0x0F),
        0x50..=0x5F => Some(a[0] & 0x0F),
        _ => None,
    }
}

/// Whether a Part block belongs in a Part of `kind`: voice blocks only
/// in Parts of their kind.
fn fits(a: [u8; 3], kind: u32) -> bool {
    match a[0] {
        0x41 | 0x42 => kind == 0,
        0x48 | 0x49 => kind == 2,
        0x50..=0x5F => kind == 1,
        _ => true,
    }
}

fn is_part_block(a: [u8; 3]) -> bool {
    part_of(a).is_some()
}

fn with_part(a: [u8; 3], p: u8) -> [u8; 3] {
    match a[0] {
        0x50..=0x5F => [0x50 | p, a[1], a[2]],
        _ => [a[0], a[1] & 0xF0 | p, a[2]],
    }
}

/// How much of a block the map places: (bytes placed, block size), for
/// the blocks it covers. For reports.
pub fn coverage() -> Vec<([u8; 3], usize, usize)> {
    map(&[(0, 0, 8), (1, 2, 9), (2, 1, 1)])
        .into_iter()
        .map(|(a, _, size, runs)| {
            let mut placed = vec![false; size];
            for r in &runs {
                let n = r.how.len();
                let end = (r.at as usize + n).min(size);
                placed[r.at as usize..end].fill(true);
            }
            (a, placed.iter().filter(|&&p| p).count(), size)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const INIT: &[u8] = include_bytes!("../templates/init-modx.bin");

    #[test]
    fn the_init_template_reads() {
        let it = Item::parse(INIT).expect("reads");
        assert_eq!(it.parts.len(), 1);
        assert_eq!(it.voices[0].0, 0);
        assert_eq!(it.voices[0].1.len(), 8);
        assert_eq!(it.super_knob.len(), 438);
        assert_eq!(it.motion.len(), 14);
        assert_eq!(it.sequences.len(), 2);
        assert!(it.sequences.iter().all(|s| s.len() == 1653));
        assert_eq!(it.settings.len(), 10);
        assert_eq!(it.arps[0].len(), 58);
    }

    #[test]
    fn runs_stay_inside_their_blocks() {
        for (a, placed, size) in coverage() {
            assert!(placed <= size, "{a:02X?}");
        }
        for (a, _, size, runs) in map(&[(0, 0, 8), (1, 2, 9), (2, 1, 73)]) {
            for r in &runs {
                assert!(r.at as usize + r.how.len() <= size, "{a:02X?} {r:?}");
            }
        }
    }

    #[test]
    fn the_init_template_gives_the_modx_init() {
        let sysex = init();
        // Start from nothing, so every byte compared came from the map.
        let empty: Blocks = sysex
            .keys()
            .map(|a| (*a, vec![0; sysex[a].len()]))
            .collect();
        let made = to_blocks(INIT, &empty, &Numbers::new()).expect("converts");
        let mut wrong = Vec::new();
        for (a, _, size, runs) in map(&[(0, 0, 8)]) {
            let want = &sysex[&a];
            assert_eq!(want.len(), size, "{a:02X?}");
            for r in &runs {
                if r.how == How::Name(20) {
                    continue; // "Init AWM2" against "Init Normal (AWM2)"
                }
                let n = r.how.len();
                for k in r.at as usize..r.at as usize + n {
                    if made[&a][k] != want[k] {
                        wrong.push(format!("{a:02X?}[{k}] {} not {}", made[&a][k], want[k]));
                    }
                }
            }
        }
        // Where ConvertWithMoss's template isn't the MODX's Init: the
        // Part's name, the knob names, the Super Knob's value and glow, a
        // Variation effect, knobs at 0, Control Set 1 on,
        // and two bytes of each unused motion sequence.
        wrong.retain(|w| {
            !(w.starts_with("[30, 42, 00]")
                || [
                    "[83]", "[84]", "[85]", "[86]", "[87]", "[88]", "[89]", "[90]",
                ]
                .iter()
                .any(|k| w.starts_with(&format!("[30, 40, 00]{k}")))
                || w.starts_with("[30, 51, 00][2]")
                || w.starts_with("[30, 50, 00]")
                || w.starts_with("[30, 4B, 00][0]")
                || w.starts_with("[30, 4B, 00][17]")
                || (w.starts_with("[31, 00, 00][")
                    && w[13..].split(']').next().unwrap().parse::<u8>().unwrap() < 20)
                || (w.starts_with("[30, ")
                    && (w.contains("][40] 0 not 1") || w.contains("][47] 0 not 1"))))
        });
        assert!(
            wrong.is_empty(),
            "{} bytes differ: {:?}",
            wrong.len(),
            wrong
        );
    }

    /// Converts each Performance of a library and compares it with what
    /// the MODX sent for it, starting from the capture itself so that
    /// every difference is a byte the map places wrongly. Run with
    /// OPENMODX_LIBRARY (an .X8L) and OPENMODX_CAPTURES (a folder of
    /// .syx files, one Performance each, matched by name).
    #[test]
    #[ignore]
    fn the_map_matches_captures() {
        let (Ok(lib), Ok(dir)) = (
            std::env::var("OPENMODX_LIBRARY"),
            std::env::var("OPENMODX_CAPTURES"),
        ) else {
            panic!("set OPENMODX_LIBRARY and OPENMODX_CAPTURES");
        };
        let file = crate::File::read(&std::fs::read(lib).unwrap()).unwrap();
        let own = own_waveforms(file.data(crate::Kind::Performance));
        let items: BTreeMap<String, &[u8]> = file
            .data(crate::Kind::Performance)
            .into_iter()
            .filter_map(|d| Some((crate::perf::name(d)?, d)))
            .collect();
        let mut wrong: BTreeMap<String, BTreeMap<usize, usize>> = BTreeMap::new();
        let (mut checked, mut blocks) = (0, 0);
        for e in std::fs::read_dir(dir).unwrap() {
            let sx = read_syx(&std::fs::read(e.unwrap().path()).unwrap());
            let Some(name) = sx.get(&[0x30, 0x40, 0]).map(|d| crate::text(&d[..20])) else {
                continue;
            };
            let Some(item) = items.get(name.trim_end_matches(['\0', ' '])) else {
                println!("no item named {name:?}");
                continue;
            };
            let out = to_blocks(item, &sx, &own).unwrap();
            checked += 1;
            let parts = |b: &Blocks| {
                b.keys()
                    .filter(|a| a[0] == 0x31 && a[1] >> 4 == 0)
                    .map(|a| a[1])
                    .collect::<Vec<_>>()
            };
            if parts(&out) != parts(&sx) {
                println!("{name:?}: Parts {:?}, sent {:?}", parts(&sx), parts(&out));
                *wrong
                    .entry("Parts".into())
                    .or_default()
                    .entry(0)
                    .or_default() += 1;
            }
            for (a, d) in &sx {
                blocks += 1;
                let o = &out[a];
                for k in 0..d.len() {
                    if o.get(k) != d.get(k) {
                        let g = match a[0] {
                            0x30 => format!("30 {:02X}", a[1]),
                            0x50..=0x5F => "5P kk".into(),
                            h => format!("{h:02X} {:X}P", a[1] >> 4),
                        };
                        *wrong.entry(g).or_default().entry(k).or_default() += 1;
                    }
                }
            }
        }
        println!("{checked} Performances, {blocks} blocks");
        for (g, w) in &wrong {
            println!(
                "{g}: wrong (byte, times) {:?}",
                w.iter().collect::<Vec<_>>()
            );
        }
        assert!(checked > 0);
        assert!(wrong.is_empty(), "bytes placed wrongly");
    }

    /// The Init item with Part 1 turned into a Part of `kind`, keeping
    /// the number of voice blocks (an FM-X Part has one more than its
    /// count says).
    fn init_as(kind: u32) -> (Vec<u8>, usize) {
        let mut item = INIT.to_vec();
        // The Part's type and count come just before its first block
        // (after the block's own length).
        let l = crate::perf::Layout::of(&item).unwrap();
        let blocks = l.voices[0].1.len();
        let at = l.voices[0].1[0].0 - 12;
        let n = blocks as u32 - u32::from(kind == 2);
        item[at..at + 4].copy_from_slice(&kind.to_be_bytes());
        item[at + 4..at + 8].copy_from_slice(&n.to_be_bytes());
        (item, blocks)
    }

    #[test]
    fn a_drum_part_gets_drum_keys_and_no_elements() {
        let (item, blocks) = init_as(1);
        let out = to_blocks(&item, &init(), &Numbers::new()).unwrap();
        assert!(!out.keys().any(|a| a[0] == 0x41 && a[1] & 15 == 0));
        let keys = out.keys().filter(|a| a[0] == 0x50).count();
        assert_eq!(keys, blocks.min(73));
        assert!(out.values().all(|d| d.iter().all(|&b| b < 128)));
    }

    #[test]
    fn an_fm_x_part_gets_its_common_block_and_operators() {
        let (item, blocks) = init_as(2);
        let out = to_blocks(&item, &init(), &Numbers::new()).unwrap();
        assert!(!out.keys().any(|a| a[0] == 0x41 && a[1] & 15 == 0));
        assert_eq!(out.get(&[0x48, 0, 0]).map(Vec::len), Some(86));
        let ops = out.keys().filter(|a| a[0] == 0x49).count();
        assert_eq!(ops, (blocks - 1).min(8));
        assert!(out.values().all(|d| d.iter().all(|&b| b < 128)));
    }

    #[test]
    fn an_older_format_is_refused() {
        // A Part one byte shorter, as in a 4.0.5 file.
        let l = crate::perf::Layout::of(INIT).unwrap();
        let (at, len) = l.parts[0];
        assert_eq!(len, PART);
        let mut item = INIT[..at - 4].to_vec();
        item.extend_from_slice(&((len - 1) as u32).to_be_bytes());
        item.extend_from_slice(&INIT[at..at + len - 1]);
        item.extend_from_slice(&INIT[at + len..]);
        let e = to_blocks(&item, &init(), &Numbers::new()).unwrap_err();
        assert!(e.contains("older format"), "{e}");
    }

    #[test]
    fn own_waveforms_are_numbered_by_first_use() {
        // Two items playing own waveforms 7, then 3 and 7: 7 is first.
        let item = |waves: &[u16]| {
            let mut v = INIT.to_vec();
            let l = crate::perf::Layout::of(&v).unwrap();
            for (e, &w) in waves.iter().enumerate() {
                let at = l.voices[0].1[e].0;
                v[at + 1] = 1;
                v[at + 147..at + 149].copy_from_slice(&w.to_le_bytes());
            }
            v
        };
        let (a, b) = (item(&[7]), item(&[3, 7]));
        let own = own_waveforms([a.as_slice(), b.as_slice()]);
        assert_eq!(own, Numbers::from([(7, 1), (3, 2)]));
        let out = to_blocks(&b, &init(), &own).unwrap();
        let el = |e: u8| out[&[0x41, e << 4, 0]][1..5].to_vec();
        assert_eq!(el(0), [8, 0, 0, 2]);
        assert_eq!(el(1), [8, 0, 0, 1]);
    }

    #[test]
    fn a_name_drops_what_follows_its_end() {
        let r = run(0, How::Name(8), Src::Common, 0);
        assert_eq!(
            take(&r, b"Pad  \0xy", &Numbers::new()).unwrap(),
            b"Pad\0\0\0\0\0"
        );
    }

    #[test]
    fn a_control_set_that_is_off_has_no_destination() {
        let r = run(0, How::ControlDest, Src::Common, 0);
        assert_eq!(take(&r, &[1, 8, 200], &Numbers::new()).unwrap(), [1, 72]);
        assert_eq!(take(&r, &[0, 8, 1], &Numbers::new()).unwrap(), [0, 0]);
    }

    #[test]
    fn a_wide_effect_value_is_little_endian() {
        let r = run(0, How::Le16, Src::Common, 0);
        assert_eq!(take(&r, &[0x2C, 0x01], &Numbers::new()).unwrap(), [2, 0x2C]);
    }
}
