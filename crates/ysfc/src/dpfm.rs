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
    /// A name of `n` characters: up to the first zero, the rest zeros.
    Name(u8),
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

/// What a block is, for finding its file bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Performance,
    Part(u8),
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
    perf(0x70, 4, vec![zero(0, 4)]);
    perf(0x71, 4, vec![zero(0, 4)]);
    for &(p, _kind, _els) in parts {
        let mut part = |high: u8, mid: u8, size: usize, runs: Vec<Run>| {
            out.push(([high, mid | p, 0], Owner::Part(p), size, runs));
        };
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
fn take(r: &Run, b: &[u8]) -> Option<Vec<u8>> {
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
/// from `base` start from its Part 1's. `None` if the item doesn't read.
pub fn to_blocks(item: &[u8], base: &Blocks) -> Option<Blocks> {
    let it = Item::parse(item)?;
    // The file keeps the Parts in use, in order: Part k is the k-th.
    let parts: Vec<(u8, u32, usize)> = it
        .voices
        .iter()
        .enumerate()
        .map(|(k, (kind, els))| (k as u8, *kind, els.len()))
        .collect();
    let mut out: Blocks = base
        .iter()
        .filter(|(a, _)| !is_part_block(**a))
        .map(|(a, d)| (*a, d.clone()))
        .collect();
    for &(p, _, _) in &parts {
        for (a, d) in base.iter().filter(|(a, _)| part_of(**a) == Some(0)) {
            out.insert(with_part(*a, p), d.clone());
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
                (Src::Sequences, Owner::Performance) => it.sequences[parts.len()],
                (Src::Sequences, Owner::Part(p)) => it.sequences[p as usize],
                (Src::Part, Owner::Part(p)) => it.parts[p as usize],
                _ => continue,
            };
            if let Some(bytes) = take(r, src) {
                let at = r.at as usize;
                let end = (at + bytes.len()).min(size);
                data[at..end].copy_from_slice(&bytes[..end - at]);
            }
        }
    }
    Some(out)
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
    map(&[(0, 0, 8)])
        .into_iter()
        .map(|(a, _, size, runs)| {
            let mut placed = vec![false; size];
            for r in &runs {
                let n = match r.how {
                    How::Copy(n) | How::Zero(n) | How::Name(n) => n as usize,
                    How::Wide | How::Le16 | How::ControlDest => 2,
                    How::Value(_) => 1,
                };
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
        for (a, _, size, runs) in map(&[(0, 0, 8)]) {
            for r in &runs {
                assert!((r.at as usize) < size, "{a:02X?} {r:?}");
            }
        }
    }

    /// The MODX's own Init Performance, as it sends it.
    fn init_sysex() -> Blocks {
        let raw = include_bytes!("../../modx-sysex/tests/data/edit-buffer.syx");
        let mut out = Blocks::new();
        let mut i = 0;
        while let Some(n) = raw[i..].iter().position(|&b| b == 0xF7) {
            let m = &raw[i..i + n + 1];
            i += n + 1;
            if m.len() > 13 && m[1] == 0x43 {
                out.insert([m[8], m[9], m[10]], m[11..m.len() - 2].to_vec());
            }
        }
        out
    }

    #[test]
    fn the_init_template_gives_the_modx_init() {
        let sysex = init_sysex();
        // Start from nothing, so every byte compared came from the map.
        let empty: Blocks = sysex
            .keys()
            .map(|a| (*a, vec![0; sysex[a].len()]))
            .collect();
        let made = to_blocks(INIT, &empty).expect("converts");
        let mut wrong = Vec::new();
        for (a, _, size, runs) in map(&[(0, 0, 8)]) {
            let want = &sysex[&a];
            assert_eq!(want.len(), size, "{a:02X?}");
            for r in &runs {
                if r.how == How::Name(20) {
                    continue; // "Init AWM2" against "Init Normal (AWM2)"
                }
                let n = match r.how {
                    How::Copy(n) | How::Zero(n) | How::Name(n) => n as usize,
                    How::Wide | How::Le16 | How::ControlDest => 2,
                    How::Value(_) => 1,
                };
                for k in r.at as usize..r.at as usize + n {
                    if made[&a][k] != want[k] {
                        wrong.push(format!("{a:02X?}[{k}] {} not {}", made[&a][k], want[k]));
                    }
                }
            }
        }
        // Where ConvertWithMoss's template isn't the MODX's Init: a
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

    #[test]
    fn a_name_drops_what_follows_its_end() {
        let r = run(0, How::Name(8), Src::Common, 0);
        assert_eq!(take(&r, b"Pad  \0xy").unwrap(), b"Pad\0\0\0\0\0");
    }

    #[test]
    fn a_control_set_that_is_off_has_no_destination() {
        let r = run(0, How::ControlDest, Src::Common, 0);
        assert_eq!(take(&r, &[1, 8, 200]).unwrap(), [1, 72]);
        assert_eq!(take(&r, &[0, 8, 1]).unwrap(), [0, 0]);
    }

    #[test]
    fn a_wide_effect_value_is_little_endian() {
        let r = run(0, How::Le16, Src::Common, 0);
        assert_eq!(take(&r, &[0x2C, 0x01]).unwrap(), [2, 0x2C]);
    }
}
