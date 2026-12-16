//! The MODX and Montage's library files: `.X8U`, `.X8L` and `.X8A` (MODX)
//! and `.X7U`, `.X7L` and `.X7A` (Montage). They are all one format, which
//! starts with "YAMAHA-YSFC".
//!
//! The layout follows Chris Webb's notes on the Montage's files
//! (github.com/arachsys/montage, docs/files/structure.md) and what
//! ConvertWithMoss (github.com/git-moss/ConvertWithMoss) does with them,
//! checked against real MODX and Montage files.
//!
//! ```text
//! 0x00  "YAMAHA-YSFC"
//! 0x10  version, e.g. "5.0.1" (MODX) or "4.0.5" (Montage)
//! 0x20  catalogue size, u32 big-endian
//! 0x30  library info size, u32 big-endian
//! 0x40  catalogue: 8 bytes a block, its id and file offset
//!       library info
//!       blocks
//! ```
//!
//! A block is its id ("EPFM", "DWIM", ...), the size of the rest, a count,
//! then that many items. The blocks come in pairs: an entry list `Exxx`
//! names each item and the data block `Dxxx` holds it, in the same order.
//!
//! [`File::read`] keeps every byte, and [`File::write`] gives back the very
//! same file when nothing was changed.

pub mod build;
pub mod dpfm;
pub mod import;
pub mod perf;
pub mod shape;
pub mod update;
pub mod wav;
pub mod wave;

use std::fmt;

pub use wave::{Keybank, Waveform};

/// What went wrong reading a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn err<T>(s: impl Into<String>) -> Result<T> {
    Err(Error(s.into()))
}

pub const MAGIC: &[u8] = b"YAMAHA-YSFC";
const HEADER: usize = 0x40;

/// A whole library file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// The first 0x40 bytes. The two sizes in it are worked out again on
    /// writing.
    pub(crate) header: [u8; HEADER],
    /// The order the catalogue lists the blocks in, which need not be the
    /// order they are in.
    pub(crate) catalogue: Vec<[u8; 4]>,
    /// The library info area, kept as it is.
    pub info: Vec<u8>,
    /// The blocks, in the order they are in the file.
    pub blocks: Vec<Block>,
}

/// One block: an entry list or a data block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: [u8; 4],
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Entry(Entry),
    Data(Vec<u8>),
    /// An item that is neither, kept as it is: its tag and bytes.
    Other([u8; 4], Vec<u8>),
}

/// One line of an entry list: what an item of the matching data block is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The size of the item's data.
    pub size: u32,
    /// Where the item starts in its data block, counted from the block's id.
    pub offset: u32,
    /// Which slot it is: for a Performance 0x3f bank slot, for a waveform
    /// bank (1 User, 2..9 Library 1..8) << 16 | number.
    pub program: u32,
    pub flags: [u8; 6],
    /// The entry's own number, unique in the file; the header keeps the
    /// next free one.
    pub id: u32,
    /// "category:name", e.g. "81:Seattle Cellos" or "256:Gong.wav".
    pub name: Vec<u8>,
    pub title: Vec<u8>,
    /// What follows the title, kept as it is.
    pub extra: Vec<u8>,
}

impl Entry {
    /// The name without its category number and padding.
    pub fn label(&self) -> String {
        let s = text(&self.name);
        let s = match s.split_once(':') {
            Some((c, n)) if c.chars().all(|c| c.is_ascii_digit()) => n.to_string(),
            _ => s,
        };
        s.trim_end().to_string()
    }

    /// The number before the colon, if there is one.
    pub fn category(&self) -> Option<u32> {
        text(&self.name).split_once(':')?.0.parse().ok()
    }

    /// The part of `program` that numbers the item in its bank.
    pub fn number(&self) -> u32 {
        self.program & 0xFFFF
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let mut body = Vec::new();
        for v in [self.size, self.offset, self.program] {
            body.extend(v.to_be_bytes());
        }
        body.extend(self.flags);
        body.extend(self.id.to_be_bytes());
        body.extend(&self.name);
        body.push(0);
        body.extend(&self.title);
        body.push(0);
        body.extend(&self.extra);
        out.extend(b"Entr");
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
    }

    fn decode(b: &[u8]) -> Option<Entry> {
        if b.len() < 22 {
            return None;
        }
        let rest = &b[22..];
        let n = rest.iter().position(|&c| c == 0)?;
        let after = &rest[n + 1..];
        let t = after.iter().position(|&c| c == 0)?;
        Some(Entry {
            size: be32(&b[0..]),
            offset: be32(&b[4..]),
            program: be32(&b[8..]),
            flags: b[12..18].try_into().ok()?,
            id: be32(&b[18..]),
            name: rest[..n].to_vec(),
            title: after[..t].to_vec(),
            extra: after[t + 1..].to_vec(),
        })
    }
}

/// Which instrument a file is for, by its extension: .X8x is the MODX,
/// .X7x the Montage.
pub fn instrument_of(path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_uppercase();
    match ext.get(..2)? {
        "X8" => Some("MODX"),
        "X7" => Some("Montage"),
        _ => None,
    }
}

/// Latin-1 text, as the files use.
pub fn text(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// What a pair of blocks holds, by the three letters after E or D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Performance,
    /// A waveform's keybanks (key and velocity ranges, tuning, loops).
    Waveform,
    /// A waveform's sound.
    Sound,
    Arpeggio,
    MotionSequence,
    LiveSet,
    Curve,
    Pattern,
    Song,
    System,
    Other([u8; 3]),
}

impl Kind {
    pub fn of(id: &[u8; 4]) -> Kind {
        match &id[1..] {
            b"PFM" => Kind::Performance,
            b"WFM" => Kind::Waveform,
            b"WIM" => Kind::Sound,
            b"ARP" => Kind::Arpeggio,
            b"MSQ" => Kind::MotionSequence,
            b"LST" => Kind::LiveSet,
            b"CRV" => Kind::Curve,
            b"PTN" | b"PAT" | b"PCH" => Kind::Pattern,
            b"SNG" => Kind::Song,
            b"SYS" => Kind::System,
            o => Kind::Other([o[0], o[1], o[2]]),
        }
    }

    pub fn name(&self) -> String {
        match self {
            Kind::Performance => "Performances".into(),
            Kind::Waveform => "Waveforms".into(),
            Kind::Sound => "Sounds".into(),
            Kind::Arpeggio => "Arpeggios".into(),
            Kind::MotionSequence => "Motion Sequences".into(),
            Kind::LiveSet => "Live Sets".into(),
            Kind::Curve => "Curves".into(),
            Kind::Pattern => "Patterns".into(),
            Kind::Song => "Songs".into(),
            Kind::System => "Settings".into(),
            Kind::Other(o) => text(o),
        }
    }
}

impl File {
    pub fn read(b: &[u8]) -> Result<File> {
        if b.len() < HEADER || !b.starts_with(MAGIC) {
            return err("not a MODX or Montage library file");
        }
        let header: [u8; HEADER] = b[..HEADER].try_into().unwrap();
        let cat_size = be32(&b[0x20..]) as usize;
        let info_size = be32(&b[0x30..]) as usize;
        let info_at = HEADER + cat_size;
        let blocks_at = info_at + info_size;
        if !cat_size.is_multiple_of(8) || blocks_at > b.len() {
            return err("the file's header doesn't fit the file");
        }
        let mut catalogue = Vec::new();
        let mut places = Vec::new();
        for c in b[HEADER..info_at].chunks(8) {
            let id: [u8; 4] = c[..4].try_into().unwrap();
            catalogue.push(id);
            places.push((be32(&c[4..]) as usize, id));
        }
        places.sort();
        let mut pos = blocks_at;
        let mut blocks = Vec::new();
        for (at, id) in places {
            if at != pos {
                return err(format!("block {} isn't where expected", text(&id)));
            }
            let (block, len) = Block::decode(&b[at..], id)?;
            blocks.push(block);
            pos += len;
        }
        if pos != b.len() {
            return err(format!("{} bytes left over at the end", b.len() - pos));
        }
        Ok(File {
            header,
            catalogue,
            info: b[info_at..blocks_at].to_vec(),
            blocks,
        })
    }

    pub fn write(&self) -> Vec<u8> {
        let blocks: Vec<Vec<u8>> = self.blocks.iter().map(Block::encode).collect();
        let cat_size = self.catalogue.len() * 8;
        let mut out = self.header.to_vec();
        out[0x20..0x24].copy_from_slice(&(cat_size as u32).to_be_bytes());
        out[0x30..0x34].copy_from_slice(&(self.info.len() as u32).to_be_bytes());
        let mut offsets = Vec::new();
        let mut at = HEADER + cat_size + self.info.len();
        for (block, bytes) in self.blocks.iter().zip(&blocks) {
            offsets.push((block.id, at));
            at += bytes.len();
        }
        for id in &self.catalogue {
            let at = offsets.iter().find(|(i, _)| i == id).map_or(0, |o| o.1);
            out.extend(id);
            out.extend((at as u32).to_be_bytes());
        }
        out.extend(&self.info);
        for b in blocks {
            out.extend(b);
        }
        out
    }

    /// The version text, e.g. "5.0.1".
    pub fn version(&self) -> String {
        let v = &self.header[0x10..0x20];
        let end = v.iter().position(|&c| c == 0).unwrap_or(v.len());
        text(&v[..end])
    }

    /// Which instrument made the file, going by its version alone. The
    /// extension says it better (packs often carry .X7L files with MODX
    /// versions and the other way round): see [`instrument_of`].
    pub fn instrument(&self) -> &'static str {
        match self.version().split('.').next() {
            Some("5") => "MODX",
            Some("4") => "Montage",
            _ => "unknown",
        }
    }

    pub fn block(&self, id: &[u8; 4]) -> Option<&Block> {
        self.blocks.iter().find(|b| &b.id == id)
    }

    pub fn block_mut(&mut self, id: &[u8; 4]) -> Option<&mut Block> {
        self.blocks.iter_mut().find(|b| &b.id == id)
    }

    /// What kinds of things the file holds, in the order of its entry lists.
    pub fn kinds(&self) -> Vec<Kind> {
        self.blocks
            .iter()
            .filter(|b| b.id[0] == b'E')
            .map(|b| Kind::of(&b.id))
            .collect()
    }

    /// The entries of one kind.
    pub fn entries(&self, kind: Kind) -> Vec<&Entry> {
        self.blocks
            .iter()
            .filter(|b| b.id[0] == b'E' && Kind::of(&b.id) == kind)
            .flat_map(|b| b.items.iter())
            .filter_map(|i| match i {
                Item::Entry(e) => Some(e),
                _ => None,
            })
            .collect()
    }

    /// The data of one kind, item by item, in the order of its entries.
    pub fn data(&self, kind: Kind) -> Vec<&[u8]> {
        self.blocks
            .iter()
            .filter(|b| b.id[0] == b'D' && Kind::of(&b.id) == kind)
            .flat_map(|b| b.items.iter())
            .filter_map(|i| match i {
                Item::Data(d) => Some(d.as_slice()),
                _ => None,
            })
            .collect()
    }

    /// The file's waveforms: their names, keybanks and sounds.
    pub fn waveforms(&self) -> Vec<Waveform> {
        let entries = self.entries(Kind::Waveform);
        let maps = self.data(Kind::Waveform);
        let sounds = self.data(Kind::Sound);
        entries
            .iter()
            .enumerate()
            .map(|(i, e)| Waveform::read(e, maps.get(i).copied(), sounds.get(i).copied()))
            .collect()
    }

    /// Point every entry at its data again, after data has changed size.
    pub fn fix_entries(&mut self) {
        let mut places = Vec::new();
        for b in self.blocks.iter().filter(|b| b.id[0] == b'D') {
            let mut at = 12u32;
            let list: Vec<(u32, u32)> = b
                .items
                .iter()
                .map(|i| {
                    let len = i.len() as u32;
                    let here = (at, len - 8);
                    at += len;
                    here
                })
                .collect();
            places.push((b.id[1..].to_vec(), list));
        }
        for b in self.blocks.iter_mut().filter(|b| b.id[0] == b'E') {
            let Some((_, list)) = places.iter().find(|(k, _)| k[..] == b.id[1..]) else {
                continue;
            };
            let entries = b.items.iter_mut().filter_map(|i| match i {
                Item::Entry(e) => Some(e),
                _ => None,
            });
            for (e, (at, size)) in entries.zip(list) {
                e.offset = *at;
                e.size = *size;
            }
        }
    }
}

impl Item {
    /// Its size in the file.
    fn len(&self) -> usize {
        match self {
            Item::Entry(e) => {
                let mut v = Vec::new();
                e.encode(&mut v);
                v.len()
            }
            Item::Data(d) => 8 + d.len(),
            Item::Other(_, d) => 8 + d.len(),
        }
    }
}

impl Block {
    fn decode(b: &[u8], id: [u8; 4]) -> Result<(Block, usize)> {
        if b.len() < 12 || b[..4] != id {
            return err(format!("block {} is damaged", text(&id)));
        }
        let len = be32(&b[4..]) as usize + 8;
        let count = be32(&b[8..]);
        if len > b.len() {
            return err(format!("block {} runs past the end", text(&id)));
        }
        let mut items = Vec::new();
        let mut p = 12;
        for _ in 0..count {
            if p + 8 > len {
                return err(format!("block {} has fewer items than it says", text(&id)));
            }
            let tag: [u8; 4] = b[p..p + 4].try_into().unwrap();
            let n = be32(&b[p + 4..]) as usize;
            let body = b
                .get(p + 8..p + 8 + n)
                .filter(|_| p + 8 + n <= len)
                .ok_or_else(|| Error(format!("an item of {} runs past it", text(&id))))?;
            let entry = (&tag == b"Entr").then(|| Entry::decode(body)).flatten();
            let entry = entry.filter(|e| {
                let mut v = Vec::new();
                e.encode(&mut v);
                v[8..] == *body
            });
            items.push(match (entry, &tag) {
                (Some(e), _) => Item::Entry(e),
                (None, b"Data") => Item::Data(body.to_vec()),
                (None, _) => Item::Other(tag, body.to_vec()),
            });
            p += 8 + n;
        }
        if p != len {
            return err(format!("block {} has bytes after its items", text(&id)));
        }
        Ok((Block { id, items }, len))
    }

    fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        for i in &self.items {
            match i {
                Item::Entry(e) => e.encode(&mut body),
                Item::Data(d) => {
                    body.extend(b"Data");
                    body.extend((d.len() as u32).to_be_bytes());
                    body.extend(d);
                }
                Item::Other(t, d) => {
                    body.extend(t);
                    body.extend((d.len() as u32).to_be_bytes());
                    body.extend(d);
                }
            }
        }
        let mut out = self.id.to_vec();
        out.extend((body.len() as u32 + 4).to_be_bytes());
        out.extend((self.items.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod name_tests {
    #[test]
    fn instrument_by_extension() {
        use std::path::Path;
        assert_eq!(
            super::instrument_of(Path::new("a/queen usr.X7U")),
            Some("Montage")
        );
        assert_eq!(super::instrument_of(Path::new("b.x8a")), Some("MODX"));
        assert_eq!(super::instrument_of(Path::new("c.syx")), None);
    }
}
