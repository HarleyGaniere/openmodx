//! Performances in a file (`DPFM` items).
//!
//! A `DPFM` item is a run of blocks, each a u32 big-endian size and its
//! bytes:
//!
//! ```text
//! common          name (21 bytes, zero-padded), then the common settings
//! 4 effects       reverb, variation, master EQ, master effect
//! u32 Part count, then a block a Part: name (20, space-padded, and a
//!                 zero), type, categories, switches, ranges, levels, ...
//! A/D Part, digital input Part
//! for each Part:  u32 type (0 AWM2, 1 drum, 2 FM-X), then for AWM2 and
//!                 drum a u32 Element count and a block an Element: byte 0
//!                 its switch, byte 1 its waveform bank (0 Preset, 1 the
//!                 file's own, User, 2..9 Library 1..8), the last two bytes
//!                 its waveform number (u16 little-endian); for FM-X a u32
//!                 operator count, a common block and a block an operator
//! the rest        Super Knob and arpeggio settings
//! ```
//!
//! This follows what ConvertWithMoss reads and writes (see the crate's
//! notes).

use crate::{Entry, File, Item, Kind};

const INIT_MODX: &[u8] = include_bytes!("../templates/init-modx.bin");
const INIT_MONTAGE: &[u8] = include_bytes!("../templates/init-montage.bin");

/// Where the parts of a `DPFM` item are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// The common block's bytes.
    pub common: (usize, usize),
    /// Each Part's block.
    pub parts: Vec<(usize, usize)>,
    /// Each Part's type and its Elements' (or operators') blocks.
    pub voices: Vec<(u32, Vec<(usize, usize)>)>,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// A block at `*p`: its bytes' place, moving `*p` past it.
fn block(b: &[u8], p: &mut usize) -> Option<(usize, usize)> {
    let len = be32(b, *p)? as usize;
    let start = *p + 4;
    b.get(start..start + len)?;
    *p = start + len;
    Some((start, len))
}

impl Layout {
    pub fn of(b: &[u8]) -> Option<Layout> {
        let mut p = 0;
        let common = block(b, &mut p)?;
        for _ in 0..4 {
            block(b, &mut p)?;
        }
        let count = be32(b, p)? as usize;
        p += 4;
        if count > 64 {
            return None;
        }
        let parts = (0..count)
            .map(|_| block(b, &mut p))
            .collect::<Option<Vec<_>>>()?;
        block(b, &mut p)?;
        block(b, &mut p)?;
        let mut voices = Vec::new();
        for _ in 0..count {
            let kind = be32(b, p)?;
            let n = be32(b, p + 4)? as usize;
            p += 8;
            if n > 128 {
                return None;
            }
            let blocks = match kind {
                0 | 1 => (0..n)
                    .map(|_| block(b, &mut p))
                    .collect::<Option<Vec<_>>>()?,
                2 => (0..n + 1)
                    .map(|_| block(b, &mut p))
                    .collect::<Option<Vec<_>>>()?,
                _ => return None,
            };
            voices.push((kind, blocks));
        }
        Some(Layout {
            common,
            parts,
            voices,
        })
    }
}

/// A Performance's name from its `DPFM` item.
pub fn name(b: &[u8]) -> Option<String> {
    let l = Layout::of(b)?;
    let n = &b[l.common.0..l.common.0 + 21.min(l.common.1)];
    let end = n.iter().position(|&c| c == 0).unwrap_or(n.len());
    Some(crate::text(&n[..end]).trim_end().to_string())
}

/// The waveforms a Performance's AWM2 Elements play that are on: bank and
/// number.
pub fn waveforms(b: &[u8]) -> Vec<(u8, u16)> {
    let Some(l) = Layout::of(b) else {
        return Vec::new();
    };
    l.voices
        .iter()
        .filter(|(kind, _)| *kind <= 1)
        .flat_map(|(_, els)| els.iter())
        .filter(|(at, len)| *len >= 4 && b[*at] == 1)
        .map(|(at, len)| {
            (
                b[at + 1],
                u16::from_le_bytes([b[at + len - 2], b[at + len - 1]]),
            )
        })
        .collect()
}

fn ascii(name: &str, len: usize) -> Vec<u8> {
    name.chars()
        .map(|c| {
            if (' '..='~').contains(&c) {
                c as u8
            } else {
                b'_'
            }
        })
        .take(len)
        .collect()
}

impl File {
    /// Adds a one-Part Performance named `name` whose first Element plays
    /// the file's own waveform `number` over every key, as the file's next
    /// Performance. Gives its place: bank (1 = the first User bank, or a
    /// Library file's first) and number, from 1.
    pub fn add_performance(&mut self, name: &str, waveform: u32) -> (u32, u32) {
        let modx = self.version().starts_with('5');
        let mut item = if modx { INIT_MODX } else { INIT_MONTAGE }.to_vec();
        let l = Layout::of(&item).expect("the starting Performance reads");
        // The Performance's name: zero-padded.
        let mut n = ascii(name, 20);
        n.resize(21, 0);
        item[l.common.0..l.common.0 + 21].copy_from_slice(&n);
        // The Part's name: space-padded, then a zero.
        let mut n = ascii(name, 20);
        n.resize(20, b' ');
        n.push(0);
        let (part, _) = l.parts[0];
        item[part..part + 21].copy_from_slice(&n);
        // Element 1: on, the file's own waveform.
        let (el, len) = l.voices[0].1[0];
        item[el] = 1;
        item[el + 1] = 1;
        item[el + len - 2..el + len].copy_from_slice(&(waveform as u16).to_le_bytes());

        let used = self.entries(Kind::Performance).len() as u32;
        let (bank, slot) = (used / 128, used % 128);
        let program = 0x3F_0000 | ((0x20 + bank) << 8) | slot;
        let mut flags = [0u8; 6];
        // One Part; no category.
        flags[3] = 2;
        let mut padded = ascii(name, 20);
        padded.resize(20, b' ');
        let mut entry_name = format!("{}:", crate::build::NO_CATEGORY).into_bytes();
        entry_name.extend(padded);
        let id = self.next_id();
        self.block_or_new(*b"EPFM").items.push(Item::Entry(Entry {
            size: 0,
            offset: 0,
            program,
            flags,
            id,
            name: entry_name,
            title: ascii(name, 20),
            extra: (0x1_0000 | waveform).to_be_bytes().to_vec(),
        }));
        self.block_or_new(*b"DPFM").items.push(Item::Data(item));
        self.fix_entries();
        (bank + 1, slot + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starting_performances_read() {
        for t in [INIT_MODX, INIT_MONTAGE] {
            let l = Layout::of(t).unwrap();
            assert_eq!(l.parts.len(), 1);
            assert_eq!(l.voices[0].1.len(), 8);
            assert_eq!(waveforms(t).len(), 1);
        }
        assert_eq!(waveforms(INIT_MODX), vec![(0, 1)]);
        assert_eq!(name(INIT_MODX).unwrap(), "Init AWM2");
    }

    #[test]
    fn adds_a_performance() {
        let mut f = File::new(crate::build::MODX_VERSION);
        let k = crate::Keybank::new(44100, 2, 60, 1);
        let w = f.add_waveform("Bells", 256, &[k], &[vec![1, 2]]);
        assert_eq!(f.add_performance("My Bells", w), (1, 1));
        assert_eq!(f.add_performance("Second", w), (1, 2));
        let g = File::read(&f.write()).unwrap();
        let e = g.entries(Kind::Performance);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].program, 0x3F2000);
        assert_eq!(e[1].program, 0x3F2001);
        assert_eq!(crate::text(&e[0].title), "My Bells");
        assert_eq!(crate::text(&e[0].name), "256:My Bells            ");
        assert_eq!(e[0].extra, vec![0, 1, 0, 1]);
        let d = g.data(Kind::Performance)[0];
        assert_eq!(name(d).unwrap(), "My Bells");
        assert_eq!(waveforms(d), vec![(1, 1)]);
        let l = Layout::of(d).unwrap();
        assert_eq!(
            &d[l.parts[0].0..l.parts[0].0 + 21],
            b"My Bells            \0"
        );
        // Performances come first, as in the instruments' own files.
        let ids: Vec<&[u8]> = g.blocks.iter().map(|b| &b.id[..]).collect();
        assert_eq!(ids, [b"EPFM", b"EWFM", b"EWIM", b"DPFM", b"DWFM", b"DWIM"]);
        assert_eq!(g.catalogue.iter().map(|c| &c[..]).collect::<Vec<_>>(), ids);
        // Entry numbers keep counting.
        assert!(e[0].id > g.entries(Kind::Waveform)[0].id);
    }
}
