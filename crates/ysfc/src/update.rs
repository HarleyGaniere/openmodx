//! Updating a MODX file of format 5.0.0 to 5.0.1, the format MODX
//! firmware saves today and the one the rest of this crate reads.
//!
//! Worked out from the same Performances saved in both formats (62 of
//! them, in two packs) and checked against every byte the 5.0.1 files at
//! hand hold there: 5.0.1 inserts new settings, 0 when off, at fixed
//! places, and numbers some effects differently.
//!
//! - Performance common block (432 → 512 bytes): each of the 8 Scenes
//!   grows from 11 to 21 bytes, the 10 new ones at its end.
//! - Part (755 → 763): each of its 8 Scenes grows from 21 to 22 bytes,
//!   the new one at its end.
//! - AWM2 Element and drum key (146 → 149): three bytes, before the
//!   waveform number for an Element, at 132 for a drum key.
//! - FM-X common block (67 → 70): three bytes at its end.
//! - System settings (655 → 704): four bytes at 44 and a tail of 45 bytes,
//!   the same in every 5.0.1 file.
//! - Effects: next to its category and type, an insertion effect (Part
//!   bytes 171 and 229) and the Variation effect keep a running number,
//!   and 5.0.1 has three more category 13 types (40, 41 and 42, numbered
//!   81 to 83), so types 48, 64, 80 and 96 go from 81..84 to 84..87.
//!
//! Waveforms and user arpeggios are the same in both formats. Live Sets,
//! Patterns and Songs aren't: they are left out of the updated file.
//!
//! Montage files (format 4.0.5) are closer: worked out from the same 502
//! Performances in a MODX backup and its Montage-format copy, only two
//! bytes are new, and the rest is as in 5.0.1, effect numbers included.
//!
//! - Part (762 → 763): a byte at 304, 1 on Part 1 and 0 on the others, as
//!   the MODX had them.
//! - A/D Part (142 → 143): a byte at 140, always 1.
//! - The system settings are the Montage's own (they name it), so they
//!   are left out: a MODX keeps its own.

use crate::{err, Block, File, Item, Result};

/// What updating a file did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub performances: usize,
    /// The kinds of things left out, e.g. "Live Sets".
    pub left_out: Vec<String>,
}

/// The blocks a 5.0.1 file lays out differently, left out of an updated
/// 5.0.0 file.
const LEFT_OUT: [(&[u8; 3], &str); 3] = [
    (b"LST", "Live Sets (their newer layout isn't known yet)"),
    (b"PTN", "Patterns (their newer layout isn't known yet)"),
    (b"SNG", "Songs (their newer layout isn't known yet)"),
];

/// Left out of an updated Montage file.
const LEFT_OUT_MONTAGE: [(&[u8; 3], &str); 1] = [(
    b"SYS",
    "the Montage's system settings (a MODX keeps its own)",
)];

/// Left out of an updated 4.0.4 file: what 5.0.0 files leave out, and a
/// Montage's system settings.
const LEFT_OUT_4_0_4: [(&[u8; 3], &str); 4] =
    [LEFT_OUT[0], LEFT_OUT[1], LEFT_OUT[2], LEFT_OUT_MONTAGE[0]];

const MONTAGE_PART: (usize, usize) = (762, 763);
/// A 4.0.4 Part and A/D Part: a 5.0.0 one without the byte a Montage's
/// 4.0.5 files added at the same place.
const PART_4_0_4: (usize, usize) = (754, 755);
const AD_4_0_4: (usize, usize) = (142, 143);
const MONTAGE_AD: (usize, usize) = (142, 143);

const COMMON: (usize, usize) = (432, 512);
const PART: (usize, usize) = (755, 763);
const ELEMENT: (usize, usize) = (146, 149);
const FM_COMMON: (usize, usize) = (67, 70);
const SYSTEM: (usize, usize) = (655, 704);

/// Where a Part keeps its insertion effects A and B.
const INSERTIONS: [usize; 2] = [171, 229];

/// Effects numbered anew: (category, type, old number, new number).
const RENUMBERED: [(u8, u8, u8, u8); 4] = [
    (13, 48, 81, 84),
    (13, 64, 82, 85),
    (13, 80, 83, 86),
    (13, 96, 84, 87),
];

/// Gives the effect at `at` (category, _, type, _, number) its 5.0.1
/// number.
fn renumber(b: &mut [u8], at: usize) {
    let Some(e) = b.get_mut(at..at + 5) else {
        return;
    };
    if let Some(&(.., new)) = RENUMBERED
        .iter()
        .find(|&&(c, t, old, _)| (e[0], e[2], e[4]) == (c, t, old))
    {
        e[4] = new;
    }
}

/// The end of the system settings in every 5.0.1 file.
const SYSTEM_TAIL: [u8; 45] = [
    0x00, 0x00, 0x00, 0x29, 0x00, 0x00, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18,
    0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x48, 0x49, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50,
    0x51, 0x52, 0x53, 0x55, 0x56, 0x57, 0x58, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,
];

/// The formats a file can be updated from.
#[derive(Clone, Copy, PartialEq)]
enum From {
    /// An older MODX file.
    Modx500,
    /// A Montage file.
    Montage405,
    /// An older Montage file: 5.0.0's layout but for two bytes.
    Montage404,
}

/// A copy of `file` in format 5.0.1. The file must be of format 5.0.0
/// (an older MODX file), 4.0.5 or 4.0.4 (Montage files).
pub fn to_5_0_1(file: &File) -> Result<(File, Report)> {
    let from = match file.version().as_str() {
        "5.0.0" => From::Modx500,
        "4.0.5" => From::Montage405,
        "4.0.4" => From::Montage404,
        v => {
            return err(format!(
                "this file is of format {v}: only 5.0.0, 4.0.5 and 4.0.4 files can be updated"
            ))
        }
    };
    let mut out = file.clone();
    let mut report = Report::default();
    let left_out: &[(&[u8; 3], &str)] = match from {
        From::Modx500 => &LEFT_OUT,
        From::Montage405 => &LEFT_OUT_MONTAGE,
        From::Montage404 => &LEFT_OUT_4_0_4,
    };
    for &(kind, what) in left_out {
        let had = out
            .blocks
            .iter()
            .any(|b| &b.id[1..] == kind && has_items(b));
        out.blocks.retain(|b| &b.id[1..] != kind);
        out.catalogue.retain(|id| &id[1..] != kind);
        if had {
            report.left_out.push(what.to_string());
        }
    }
    for block in &mut out.blocks {
        let pfm = &block.id == b"DPFM";
        let sys = &block.id == b"DSYS";
        if !pfm && !sys {
            continue;
        }
        for item in &mut block.items {
            if let Item::Data(d) = item {
                if pfm {
                    *d = match from {
                        From::Modx500 => performance(d, true)?,
                        From::Montage405 => montage_performance(d)?,
                        // Its effects are numbered as in 5.0.1 already.
                        From::Montage404 => performance(&from_4_0_4(d)?, false)?,
                    };
                    report.performances += 1;
                } else {
                    *d = system(d)?;
                }
            }
        }
    }
    out.header[0x10..0x20].fill(0);
    out.header[0x10..0x15].copy_from_slice(b"5.0.1");
    out.fix_entries();
    Ok((out, report))
}

fn has_items(b: &Block) -> bool {
    !b.items.is_empty()
}

/// `b` with a zero inserted at each of `at`: positions in the result,
/// ascending.
fn insert(b: &[u8], at: impl IntoIterator<Item = usize>) -> Vec<u8> {
    let mut v = b.to_vec();
    for p in at {
        v.insert(p.min(v.len()), 0);
    }
    v
}

fn check(what: &str, b: &[u8], size: (usize, usize)) -> Result<()> {
    if b.len() != size.0 {
        return err(format!(
            "a Performance's {what} is {} bytes, not {} as its format has it",
            b.len(),
            size.0
        ));
    }
    Ok(())
}

/// One Performance item, its effects given their 5.0.1 numbers when
/// `renumbered`.
fn performance(d: &[u8], renumbered: bool) -> Result<Vec<u8>> {
    let mut r = Reader { b: d, at: 0 };
    let mut out = Vec::with_capacity(d.len() + 512);
    let common = r.block()?;
    check("common block", common, COMMON)?;
    put(
        &mut out,
        &insert(
            common,
            (0..8).flat_map(|s| (0..10).map(move |i| 64 + 21 * s + 11 + i)),
        ),
    );
    for n in 0..4 {
        let mut b = r.block()?.to_vec();
        if n == 1 && renumbered {
            renumber(&mut b, 0);
        }
        put(&mut out, &b);
    }
    let count = r.u32()?;
    out.extend(count.to_be_bytes());
    for _ in 0..count {
        let mut part = r.block()?.to_vec();
        check("Part", &part, PART)?;
        if renumbered {
            for at in INSERTIONS {
                renumber(&mut part, at);
            }
        }
        put(&mut out, &insert(&part, (0..8).map(|s| 307 + 22 * s + 21)));
    }
    for _ in 0..2 {
        put(&mut out, r.block()?);
    }
    for _ in 0..count {
        let kind = r.u32()?;
        let n = r.u32()?;
        out.extend(kind.to_be_bytes());
        out.extend(n.to_be_bytes());
        for e in 0..n + u32::from(kind == 2) {
            let b = r.block()?;
            let b = match (kind, e) {
                (0, _) => {
                    check("Element", b, ELEMENT)?;
                    insert(b, 144..147)
                }
                (1, _) => {
                    check("drum key", b, ELEMENT)?;
                    insert(b, 132..135)
                }
                (2, 0) => {
                    check("FM-X common block", b, FM_COMMON)?;
                    insert(b, 67..70)
                }
                _ => b.to_vec(),
            };
            put(&mut out, &b);
        }
    }
    out.extend(&d[r.at..]);
    Ok(out)
}

/// One Performance item of a Montage file.
fn montage_performance(d: &[u8]) -> Result<Vec<u8>> {
    let mut r = Reader { b: d, at: 0 };
    let mut out = Vec::with_capacity(d.len() + 32);
    let common = r.block()?;
    check("common block", common, (COMMON.1, COMMON.1))?;
    put(&mut out, common);
    for _ in 0..4 {
        put(&mut out, r.block()?);
    }
    let count = r.u32()?;
    out.extend(count.to_be_bytes());
    for k in 0..count {
        let mut part = r.block()?.to_vec();
        check("Part", &part, MONTAGE_PART)?;
        part.insert(304, u8::from(k == 0));
        put(&mut out, &part);
    }
    let mut ad = r.block()?.to_vec();
    check("A/D Part", &ad, MONTAGE_AD)?;
    ad.insert(140, 1);
    put(&mut out, &ad);
    put(&mut out, r.block()?);
    for _ in 0..count {
        let kind = r.u32()?;
        let n = r.u32()?;
        out.extend(kind.to_be_bytes());
        out.extend(n.to_be_bytes());
        for e in 0..n + u32::from(kind == 2) {
            let b = r.block()?;
            let size = match (kind, e) {
                (0 | 1, _) => ELEMENT.1,
                (2, 0) => FM_COMMON.1,
                _ => b.len(),
            };
            check("voice block", b, (size, size))?;
            put(&mut out, b);
        }
    }
    out.extend(&d[r.at..]);
    Ok(out)
}

/// A 4.0.4 Performance item in format 5.0.0: a byte at 304 in each Part
/// (1 on Part 1) and at 140 in the A/D Part (1), as for 4.0.5.
fn from_4_0_4(d: &[u8]) -> Result<Vec<u8>> {
    let mut r = Reader { b: d, at: 0 };
    let mut out = Vec::with_capacity(d.len() + 32);
    for _ in 0..5 {
        put(&mut out, r.block()?);
    }
    let count = r.u32()?;
    out.extend(count.to_be_bytes());
    for k in 0..count {
        let mut part = r.block()?.to_vec();
        check("Part", &part, PART_4_0_4)?;
        part.insert(304, u8::from(k == 0));
        put(&mut out, &part);
    }
    let mut ad = r.block()?.to_vec();
    check("A/D Part", &ad, AD_4_0_4)?;
    ad.insert(140, 1);
    put(&mut out, &ad);
    out.extend(&d[r.at..]);
    Ok(out)
}

/// The system settings item.
fn system(d: &[u8]) -> Result<Vec<u8>> {
    if d.len() != SYSTEM.0 {
        return err(format!(
            "the system settings are {} bytes, not {} as in format 5.0.0",
            d.len(),
            SYSTEM.0
        ));
    }
    let mut v = insert(d, 44..48);
    v.extend(SYSTEM_TAIL);
    debug_assert_eq!(v.len(), SYSTEM.1);
    Ok(v)
}

fn put(out: &mut Vec<u8>, b: &[u8]) {
    out.extend((b.len() as u32).to_be_bytes());
    out.extend(b);
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn u32(&mut self) -> Result<u32> {
        let Some(v) = self.b.get(self.at..self.at + 4) else {
            return err("a Performance ends too soon");
        };
        self.at += 4;
        Ok(u32::from_be_bytes([v[0], v[1], v[2], v[3]]))
    }

    fn block(&mut self) -> Result<&'a [u8]> {
        let n = self.u32()? as usize;
        let Some(v) = self.b.get(self.at..self.at + n) else {
            return err("a Performance ends too soon");
        };
        self.at += n;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 5.0.0 Performance made from the 5.0.1 Init by taking the inserted
    /// bytes out again: updating it must give the Init back.
    #[test]
    fn a_performance_comes_back_as_it_was() {
        let new = include_bytes!("../templates/init-modx.bin");
        let old = downdate(new);
        assert_ne!(old.len(), new.len());
        assert_eq!(performance(&old, true).unwrap(), new.to_vec());
    }

    /// The inverse of `performance`, for the test: every inserted byte of
    /// the Init is 0.
    fn downdate(d: &[u8]) -> Vec<u8> {
        let mut r = Reader { b: d, at: 0 };
        let mut out = Vec::new();
        let remove = |b: &[u8], at: Vec<usize>| -> Vec<u8> {
            b.iter()
                .enumerate()
                .filter(|(i, _)| !at.contains(i))
                .map(|(_, &v)| v)
                .collect()
        };
        let c = r.block().unwrap();
        put(
            &mut out,
            &remove(
                c,
                (0..8)
                    .flat_map(|s| (0..10).map(move |i| 64 + 21 * s + 11 + i))
                    .collect(),
            ),
        );
        for _ in 0..4 {
            put(&mut out, r.block().unwrap());
        }
        let count = r.u32().unwrap();
        out.extend(count.to_be_bytes());
        for _ in 0..count {
            let p = r.block().unwrap();
            put(
                &mut out,
                &remove(p, (0..8).map(|s| 307 + 22 * s + 21).collect()),
            );
        }
        for _ in 0..2 {
            put(&mut out, r.block().unwrap());
        }
        for _ in 0..count {
            let kind = r.u32().unwrap();
            let n = r.u32().unwrap();
            out.extend(kind.to_be_bytes());
            out.extend(n.to_be_bytes());
            for _ in 0..n + u32::from(kind == 2) {
                let b = r.block().unwrap();
                assert_eq!(kind, 0, "the Init has AWM2 Parts only");
                assert!(b[144..147].iter().all(|&v| v == 0));
                put(&mut out, &remove(b, vec![144, 145, 146]));
            }
        }
        out.extend(&d[r.at..]);
        out
    }

    #[test]
    fn effects_get_their_new_numbers() {
        let mut b = [13, 0, 48, 0, 81, 0];
        renumber(&mut b, 0);
        assert_eq!(b[4], 84);
        // Already new, another type, or too short: left alone.
        let mut b = [13, 0, 48, 0, 84];
        renumber(&mut b, 0);
        assert_eq!(b[4], 84);
        let mut b = [13, 0, 32, 0, 80];
        renumber(&mut b, 0);
        assert_eq!(b[4], 80);
        renumber(&mut [13, 0, 48, 0], 0);
    }

    #[test]
    fn a_parts_scenes_keep_their_last_byte() {
        // Byte 20 of a Part's first Scene stays at 327; the new byte at
        // 328 is 0.
        let mut p = vec![0u8; PART.0];
        p[327] = 91;
        let v = insert(&p, (0..8).map(|s| 307 + 22 * s + 21));
        assert_eq!(v.len(), PART.1);
        assert_eq!((v[327], v[328]), (91, 0));
    }

    #[test]
    fn the_system_settings_grow_to_their_new_size() {
        let v = system(&[7; 655]).unwrap();
        assert_eq!(v.len(), 704);
        assert_eq!(&v[40..52], &[7, 7, 7, 7, 0, 0, 0, 0, 7, 7, 7, 7]);
        assert_eq!(&v[659..], &SYSTEM_TAIL);
    }

    #[test]
    fn a_montage_performance_gets_its_two_new_bytes() {
        // The Init with the two bytes taken out reads as a Montage one.
        let d: &[u8] = include_bytes!("../templates/init-modx.bin");
        let mut r = Reader { b: d, at: 0 };
        let mut old = Vec::new();
        put(&mut old, r.block().unwrap());
        for _ in 0..4 {
            put(&mut old, r.block().unwrap());
        }
        let count = r.u32().unwrap();
        old.extend(count.to_be_bytes());
        assert_eq!(count, 1);
        let mut p = r.block().unwrap().to_vec();
        assert_eq!(p[304], 1);
        p.remove(304);
        put(&mut old, &p);
        let mut ad = r.block().unwrap().to_vec();
        assert_eq!(ad[140], 1);
        ad.remove(140);
        put(&mut old, &ad);
        old.extend(&d[r.at..]);
        assert_eq!(montage_performance(&old).unwrap(), d);
        // A Montage Performance has 762-byte Parts: a 5.0.1 one is refused.
        assert!(montage_performance(d).is_err());
    }

    #[test]
    fn a_montage_file_loses_its_system_settings() {
        let mut f = crate::File::new("4.0.5");
        f.blocks = vec![Block {
            id: *b"DSYS",
            items: vec![Item::Data(vec![0; 709])],
        }];
        f.catalogue = vec![*b"DSYS"];
        let (up, report) = to_5_0_1(&f).unwrap();
        assert!(up.blocks.is_empty() && up.catalogue.is_empty());
        assert_eq!(report.left_out.len(), 1);
        assert_eq!(up.version(), "5.0.1");
    }

    #[test]
    fn only_older_files_are_updated() {
        let f = crate::File::new(crate::build::MODX_VERSION);
        assert!(to_5_0_1(&f).is_err());
        assert!(to_5_0_1(&crate::File::new("4.0.3")).is_err());
        let mut old = crate::File::new("4.0.4");
        old.blocks.clear();
        assert!(to_5_0_1(&old).is_ok());
        let mut old = crate::File::new("5.0.0");
        old.blocks.clear();
        assert!(to_5_0_1(&old).is_ok());
    }

    /// Updates a 5.0.0 file and compares its Performances, by name, with
    /// the same ones in a 5.0.1 file. Run with OPENMODX_OLD (5.0.0) and
    /// OPENMODX_NEW (5.0.1).
    #[test]
    #[ignore]
    fn an_update_matches_the_newer_file() {
        let (Ok(old), Ok(new)) = (std::env::var("OPENMODX_OLD"), std::env::var("OPENMODX_NEW"))
        else {
            panic!("set OPENMODX_OLD and OPENMODX_NEW");
        };
        let old = crate::File::read(&std::fs::read(old).unwrap()).unwrap();
        let new = crate::File::read(&std::fs::read(new).unwrap()).unwrap();
        let (up, report) = to_5_0_1(&old).unwrap();
        // It writes and reads back as a 5.0.1 file.
        let up = crate::File::read(&up.write()).unwrap();
        assert_eq!(up.version(), "5.0.1");
        // Names can repeat, and two files may list the copies in another
        // order, so each copy is matched with the closest same-named one.
        let by_name = |f: &crate::File| {
            let mut m = std::collections::BTreeMap::<String, Vec<Vec<u8>>>::new();
            for d in f.data(crate::Kind::Performance) {
                if let Some(n) = crate::perf::name(d) {
                    m.entry(n).or_default().push(d.to_vec());
                }
            }
            m
        };
        let differ = |x: &[u8], y: &[u8]| -> Vec<usize> {
            // Some 5.0.1 files fill four A/D bytes twice with 255.
            let it = crate::dpfm::Item::parse(y).unwrap();
            let ad = it.ad.as_ptr() as usize - y.as_ptr() as usize;
            let filler =
                |i: usize| (ad + 11..ad + 15).contains(&i) || (ad + 69..ad + 73).contains(&i);
            // A file's own waveform (bank 1) is in a Library bank, with its
            // own number, once the file is loaded: where depends on the
            // MODX, so its bank and number aren't compared.
            let own: Vec<usize> = crate::dpfm::Item::parse(x)
                .map(|it| {
                    it.voices
                        .iter()
                        .filter(|(kind, _)| *kind < 2)
                        .flat_map(|(_, els)| els.iter())
                        .filter(|e| e.get(1) == Some(&1))
                        .flat_map(|e| {
                            let at = e.as_ptr() as usize - x.as_ptr() as usize;
                            [at + 1, at + 147]
                        })
                        .collect()
                })
                .unwrap_or_default();
            (0..x.len().max(y.len()))
                .filter(|&i| x.get(i) != y.get(i) && !(filler(i) && y.get(i) == Some(&255)))
                .filter(|i| !own.contains(i))
                .collect()
        };
        let (a, b) = (by_name(&up), by_name(&new));
        let (mut same, mut checked, mut sized) = (0, 0, 0);
        for (name, xs) in &a {
            let Some(ys) = b.get(name) else { continue };
            for x in xs {
                checked += 1;
                let diff = ys
                    .iter()
                    .map(|y| differ(x, y))
                    .min_by_key(Vec::len)
                    .unwrap();
                if ys.iter().any(|y| y.len() == x.len()) {
                    sized += 1;
                }
                if diff.is_empty() {
                    same += 1;
                } else {
                    println!(
                        "{name:?}: {} bytes differ: {:?}",
                        diff.len(),
                        &diff[..diff.len().min(8)]
                    );
                }
            }
        }
        println!(
            "{} Performances updated; {same} of {checked} shared ones the same; left out {:?}",
            report.performances, report.left_out
        );
        // Every one has its new size, and differences are rare: a pack's
        // newer file can carry its author's later edits.
        assert!(checked > 0);
        assert_eq!(sized, checked);
        assert!(same * 10 >= checked * 9, "{same} of {checked}");
    }
}
