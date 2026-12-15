//! The current Performance, read whole with a bulk request.
//!
//! What a MODX sends for `bulk request 0E 25 00`, from a capture:
//!
//! ```text
//! 0E 25 00           header (no data)
//! 00 7F 00           4 bytes
//! 30 mm 00           Performance common, in blocks; 30 40 00 starts
//!                    with the Performance's name (20 characters)
//! 31 tP 00           Part P's common blocks, t = 0..6;
//!                    31 0P 00 starts with the Part's name (20 characters)
//! 32..36 eP 00       Part P's AWM2 elements, e = 0..7
//! 37 0P 00, 38 tP 00 more of Part P
//! 41 oP 00, 42 oP 00 Part P's FM-X operators, o = 0..7
//! 48 0P 00, 49 tP 00 a drum Part's blocks
//! 0F 25 00           footer (no data)
//! ```
//!
//! `P` is the Part, 0..F, in the low nibble of the middle byte; only the
//! Parts in use are sent. The same addresses with any last byte are the
//! single parameters inside each block, which parameter changes and
//! requests use.

use std::collections::BTreeMap;

use crate::{Address, BulkDump};

/// The bulk request for the current Performance (the edit buffer).
pub const EDIT_BUFFER: Address = Address::new(0x0E, 0x25, 0x00);
/// The bulk dump that ends it.
pub const EDIT_BUFFER_END: Address = Address::new(0x0F, 0x25, 0x00);
/// The header of a single Part's dump, as the MODX sends one.
pub const PART_DUMP: Address = Address::new(0x0E, 0x52, 0x00);

pub const NAME_LEN: usize = 20;

/// Where a whole Performance lives: its bulk header is `0E mm nn` and its
/// footer `0F mm nn` (Data List, Bulk Control table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The Performance being played and edited.
    Edit,
    /// Preset bank 1..32, number 1..128 (read only).
    Preset(u8, u8),
    /// User bank 1..5, number 1..128.
    User(u8, u8),
    /// Library bank 1..40 (Library 1..8, 5 banks each, in order: see
    /// `library_bank`), number 1..128.
    Library(u8, u8),
    /// GM 1..128.
    Gm(u8),
    GmDrum,
}

impl Slot {
    fn mm_nn(self) -> (u8, u8) {
        match self {
            Slot::Edit => (0x25, 0),
            Slot::Preset(b, n) => (b - 1, n - 1),
            Slot::User(b, n) => (0x20 + b - 1, n - 1),
            Slot::Library(b, n) => (0x28 + b - 1, n - 1),
            Slot::Gm(n) => (0x26, n - 1),
            Slot::GmDrum => (0x27, 0),
        }
    }

    pub fn header(self) -> Address {
        let (m, n) = self.mm_nn();
        Address::new(0x0E, m, n)
    }

    pub fn footer(self) -> Address {
        let (m, n) = self.mm_nn();
        Address::new(0x0F, m, n)
    }

    /// The slot a Performance bulk header names, if it names one.
    pub fn of_header(a: Address) -> Option<Slot> {
        if a.high() != 0x0E {
            return None;
        }
        let (m, n) = (a.mid(), a.low());
        Some(match m {
            0x00..=0x1F => Slot::Preset(m + 1, n + 1),
            0x20..=0x24 => Slot::User(m - 0x20 + 1, n + 1),
            0x25 if n == 0 => Slot::Edit,
            0x26 => Slot::Gm(n + 1),
            0x27 if n == 0 => Slot::GmDrum,
            0x28..=0x4F => Slot::Library(m - 0x28 + 1, n + 1),
            _ => return None,
        })
    }

    /// How to choose this Performance on the MODX: Bank Select MSB and LSB
    /// and the Program Change number, sent on the MODX's MIDI channel (the
    /// Data List's "Available Bank Select/Program Change", Multi Part). The
    /// LSB is the bulk header's bank byte. None for the edit buffer and GM.
    pub fn bank_select(self) -> Option<(u8, u8, u8)> {
        match self {
            Slot::Preset(..) | Slot::User(..) | Slot::Library(..) => {
                let (m, n) = self.mm_nn();
                Some((64, m, n))
            }
            _ => None,
        }
    }

    /// The same number in another bank of the same kind.
    pub fn number(self) -> Option<u8> {
        match self {
            Slot::Preset(_, n) | Slot::User(_, n) | Slot::Library(_, n) | Slot::Gm(n) => Some(n),
            _ => None,
        }
    }

    /// Whether a Performance may be written here: the edit buffer or a User slot.
    pub fn writable(self) -> bool {
        matches!(self, Slot::Edit | Slot::User(..))
    }
}

/// The MODX holds 8 Libraries, each of up to 5 banks of 128 Performances
/// (640). Their 40 banks are `mm` = `28`..`4F` in order: Library 1 bank 1
/// is `28`, Library 7 bank 1 is `46`.
pub const LIBRARIES: u8 = 8;
pub const LIBRARY_BANKS: u8 = 5;

/// Which Library (1..8) and which of its banks (1..5) a Library bank
/// 1..40 is.
pub fn library_bank(b: u8) -> (u8, u8) {
    let i = b.max(1) - 1;
    (i / LIBRARY_BANKS + 1, i % LIBRARY_BANKS + 1)
}

impl std::fmt::Display for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Slot::Edit => write!(f, "EDIT"),
            Slot::Preset(b, n) => write!(f, "PRE{b}:{n}"),
            Slot::User(b, n) => write!(f, "USER{b}:{n}"),
            Slot::Library(b, n) => {
                let (l, k) = library_bank(*b);
                write!(f, "LIB{l}-{k}:{n}")
            }
            Slot::Gm(n) => write!(f, "GM:{n}"),
            Slot::GmDrum => write!(f, "GMDRUM"),
        }
    }
}

impl std::str::FromStr for Slot {
    type Err = String;

    /// EDIT, PRE1:1 .. PRE32:128, USER1:1 .. USER5:128, LIB1-1:1 ..
    /// LIB8-5:128 (Library 1..8, bank 1..5; LIB7:1 is LIB7-1:1), GM:1 ..
    /// GM:128 or GMDRUM.
    fn from_str(s: &str) -> Result<Self, String> {
        let u = s.trim().to_ascii_uppercase();
        let bad =
            || format!("not a Performance slot: {s} (e.g. EDIT, PRE1:1, USER1:1, LIB7-1:1, GM:1)");
        if u == "EDIT" {
            return Ok(Slot::Edit);
        }
        if u == "GMDRUM" {
            return Ok(Slot::GmDrum);
        }
        let (bank, num) = u.split_once(':').ok_or_else(bad)?;
        let num: u8 = num.parse().map_err(|_| bad())?;
        if !(1..=128).contains(&num) {
            return Err(bad());
        }
        let n = |prefix: &str, max: u8| -> Option<u8> {
            let b: u8 = bank.strip_prefix(prefix)?.parse().ok()?;
            (1..=max).contains(&b).then_some(b)
        };
        if bank == "GM" {
            Ok(Slot::Gm(num))
        } else if let Some(b) = n("PRE", 32) {
            Ok(Slot::Preset(b, num))
        } else if let Some(b) = n("USER", 5) {
            Ok(Slot::User(b, num))
        } else if let Some(rest) = bank.strip_prefix("LIB") {
            let (l, k) = rest.split_once('-').unwrap_or((rest, "1"));
            let l: u8 = l.parse().map_err(|_| bad())?;
            let k: u8 = k.parse().map_err(|_| bad())?;
            if !(1..=LIBRARIES).contains(&l) || !(1..=LIBRARY_BANKS).contains(&k) {
                return Err(bad());
            }
            Ok(Slot::Library((l - 1) * LIBRARY_BANKS + k, num))
        } else {
            Err(bad())
        }
    }
}

/// Where Part `part`'s common block starts.
pub fn part_common(part: u8) -> Address {
    Address::new(0x31, part & 0x0F, 0x00)
}

pub const PERFORMANCE_COMMON: Address = Address::new(0x30, 0x40, 0x00);

/// A Performance as its bulk dumps: each block by its address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Performance {
    pub blocks: BTreeMap<Address, Vec<u8>>,
    /// Where it came from, as its bulk header says.
    pub slot: Option<Slot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PerformanceError {
    BadChecksum(Address),
    NoHeader,
    NoFooter,
}

impl std::fmt::Display for PerformanceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PerformanceError::BadChecksum(a) => write!(f, "bad checksum in the block at {a}"),
            PerformanceError::NoHeader => write!(f, "no 0E 25 00 header"),
            PerformanceError::NoFooter => write!(f, "no 0F 25 00 footer"),
        }
    }
}

impl std::error::Error for PerformanceError {}

impl Performance {
    /// From the dumps between a Performance's header and footer (the edit
    /// buffer's or a slot's).
    pub fn from_dumps<'a>(
        dumps: impl IntoIterator<Item = &'a BulkDump>,
    ) -> Result<Self, PerformanceError> {
        let mut p = Performance::default();
        let (mut header, mut footer) = (false, false);
        for d in dumps {
            if !d.checksum_ok() {
                return Err(PerformanceError::BadChecksum(d.address));
            }
            match d.address {
                a if !header && Slot::of_header(a).is_some() => {
                    p.slot = Slot::of_header(a);
                    header = true;
                }
                a if header && p.slot.is_some_and(|s| s.footer() == a) => footer = true,
                a if header && !footer => {
                    p.blocks.insert(a, d.data.clone());
                }
                _ => {}
            }
        }
        match (header, footer) {
            (false, _) => Err(PerformanceError::NoHeader),
            (true, false) => Err(PerformanceError::NoFooter),
            _ => Ok(p),
        }
    }

    pub fn name(&self) -> Option<String> {
        self.blocks.get(&PERFORMANCE_COMMON).map(|d| text(d))
    }

    /// The bulk dumps that send this Performance to `slot`: its header,
    /// every block, then its footer. Blocks go in `order` (say, the order a
    /// file had them in) and any others after, by address.
    pub fn dumps(&self, device: u8, slot: Slot, order: &[Address]) -> Vec<BulkDump> {
        let mut out = vec![BulkDump::new(device, slot.header(), vec![])];
        let mut seen = std::collections::BTreeSet::new();
        for a in order.iter().chain(self.blocks.keys()) {
            if let Some(data) = self.blocks.get(a) {
                if seen.insert(*a) {
                    out.push(BulkDump::new(device, *a, data.clone()));
                }
            }
        }
        out.push(BulkDump::new(device, slot.footer(), vec![]));
        out
    }

    /// Rename the Performance: up to 20 printable ASCII characters,
    /// padded with spaces as the MODX does.
    pub fn set_name(&mut self, name: &str) -> Result<(), String> {
        if name.len() > NAME_LEN || !name.bytes().all(|c| (0x20..0x7F).contains(&c)) {
            return Err(format!(
                "a name is up to {NAME_LEN} plain ASCII characters: {name:?}"
            ));
        }
        let block = self
            .blocks
            .get_mut(&PERFORMANCE_COMMON)
            .ok_or("the Performance has no Common block")?;
        if block.len() < NAME_LEN {
            return Err("the Common block is too short".into());
        }
        let mut bytes = name.as_bytes().to_vec();
        bytes.resize(NAME_LEN, b' ');
        block[..NAME_LEN].copy_from_slice(&bytes);
        Ok(())
    }

    /// The Parts in use, 0..15.
    pub fn parts(&self) -> Vec<u8> {
        (0..16)
            .filter(|&p| self.blocks.contains_key(&part_common(p)))
            .collect()
    }

    /// A single parameter's byte: the block its address is in, at the
    /// address's last byte.
    pub fn value(&self, address: Address) -> Option<u8> {
        let block = Address::new(address.high(), address.mid(), 0);
        self.blocks
            .get(&block)
            .and_then(|d| d.get(address.low() as usize))
            .copied()
    }

    /// A parameter's value, for Part `part` (ignored for Performance
    /// parameters).
    pub fn param(&self, param: &crate::params::Param, part: u8) -> Option<u16> {
        let a = param.address(part);
        let block = Address::new(a.high(), a.mid(), 0);
        let start = a.low() as usize;
        let end = start + param.kind.size() as usize;
        let bytes = self.blocks.get(&block)?.get(start..end)?;
        param.value(bytes)
    }

    /// What an effect parameter means under its block's current Type.
    pub fn effect_slot(
        &self,
        param: &crate::params::Param,
        part: u8,
    ) -> Option<&'static crate::effects::Slot> {
        let a = param.address(part);
        let block = Address::new(a.high(), a.mid(), 0);
        let t = self
            .blocks
            .get(&block)?
            .get(crate::effects::TYPE_OFFSET as usize..2)?;
        crate::effects::slot_at(a, (t[0] as u16) << 7 | t[1] as u16)
    }

    /// The effect Type a Type parameter holds.
    pub fn effect_type(
        &self,
        param: &crate::params::Param,
        part: u8,
    ) -> Option<&'static crate::effects::EffectType> {
        let a = param.address(part);
        if a.low() != crate::effects::TYPE_OFFSET {
            return None;
        }
        crate::effects::find(crate::effects::Block::of(a)?, self.param(param, part)?)
    }

    /// The Sub Category's name, for the Sub Category parameter: it depends
    /// on the Part's Main Category.
    pub fn sub_category(&self, param: &crate::params::Param, part: u8) -> Option<&'static str> {
        let a = param.address(part);
        if a.high() != 0x31 || a.mid() >> 4 != 0 || a.low() != 0x15 {
            return None;
        }
        let d = self.blocks.get(&part_common(part))?;
        crate::values::sub_category(*d.get(0x14)? as u16, *d.get(0x15)? as u16)
    }

    /// A catalog name for the parameter's value, where it has one: the
    /// preset Waveform of an AWM2 element, an Arp 1..8 Number, or an effect
    /// block's Preset under its current Type.
    pub fn catalog_name(&self, param: &crate::params::Param, part: u8) -> Option<String> {
        let a = param.address(part);
        let v = self.param(param, part)?;
        let block = self.blocks.get(&Address::new(a.high(), a.mid(), 0))?;
        match (a.high(), a.low()) {
            (0x41, 0x03) => Some(match *block.get(0x01)? {
                0 => crate::catalog::wave(v)?.name.to_string(),
                1 => format!("User {v}"),
                b => format!("Library{} {v}", b - 1),
            }),
            (0x31, low)
                if a.mid() >> 4 == 6 && (0x45..=0x5A).contains(&low) && (low - 0x45) % 3 == 0 =>
            {
                Some(crate::catalog::arp_number(v))
            }
            (_, 0x02) if crate::effects::Block::of(a).is_some() => {
                let t = block.get(crate::effects::TYPE_OFFSET as usize..2)?;
                let t = crate::effects::find(
                    crate::effects::Block::of(a)?,
                    (t[0] as u16) << 7 | t[1] as u16,
                )?;
                crate::catalog::effect_presets(t.name)?
                    .get(v as usize)
                    .map(|p| p.to_string())
            }
            (_, low) if param.name.ends_with("Curve Type") && low > 0 => {
                Some(crate::values::curve_type(*block.get(low as usize - 1)?, v))
            }
            _ => None,
        }
    }

    /// A parameter's value as an editor would show it, with the effect
    /// Type's name, the effect parameter's meaning, the sub category's or
    /// the catalog entry's name when it has one.
    pub fn show(&self, param: &crate::params::Param, part: u8, v: u16) -> String {
        if let Some(t) = self.effect_type(param, part) {
            return format!("{} ({})", param.show(v), t.name);
        }
        if let Some(name) = self.sub_category(param, part) {
            return name.to_string();
        }
        if let Some(name) = self.catalog_name(param, part) {
            return format!("{} ({name})", param.show(v));
        }
        match self.effect_slot(param, part) {
            Some(s) => format!("{:8} {}  ({}: {})", s.format(v), s.name, v, s.range),
            None => param.show(v),
        }
    }

    pub fn part_name(&self, part: u8) -> Option<String> {
        self.blocks.get(&part_common(part)).map(|d| text(d))
    }

    /// "Init Normal (AWM2)", as a MODX sends it: one AWM2 Part, Part 1.
    pub fn init() -> Performance {
        let dumps: Vec<BulkDump> = crate::SysexAssembler::new()
            .push(INIT_NORMAL_AWM2)
            .iter()
            .filter_map(|m| match crate::Message::decode(m) {
                Ok(crate::Message::BulkDump(d)) => Some(d),
                _ => None,
            })
            .collect();
        Performance::from_dumps(&dumps).expect("the Init Normal (AWM2) capture reads")
    }

    /// Part `part`'s blocks, by address.
    pub fn part_blocks(&self, part: u8) -> BTreeMap<Address, Vec<u8>> {
        self.blocks
            .iter()
            .filter(|(a, _)| part_of(**a) == Some(part))
            .map(|(a, d)| (*a, d.clone()))
            .collect()
    }

    /// Takes Part `part` out; the others stay where they are.
    pub fn remove_part(&mut self, part: u8) {
        self.blocks.retain(|a, _| part_of(*a) != Some(part));
    }

    /// Puts Part `from` of `source` in as Part `to`, in place of what was
    /// there.
    pub fn insert_part(&mut self, to: u8, source: &Performance, from: u8) {
        let blocks = source.part_blocks(from);
        self.remove_part(to);
        for (a, d) in blocks {
            self.blocks.insert(readdress(a, to), d);
        }
    }

    /// Moves Part `from` to `to`; a Part already at `to` goes to `from`.
    pub fn move_part(&mut self, from: u8, to: u8) {
        if from == to {
            return;
        }
        let a = self.part_blocks(from);
        let b = self.part_blocks(to);
        self.remove_part(from);
        self.remove_part(to);
        for (addr, d) in a {
            self.blocks.insert(readdress(addr, to), d);
        }
        for (addr, d) in b {
            self.blocks.insert(readdress(addr, from), d);
        }
    }

    /// The first Part not in use, 0..15.
    pub fn free_part(&self) -> Option<u8> {
        let used = self.parts();
        (0..16).find(|p| !used.contains(p))
    }
}

/// The edit buffer captured while the MODX held "Init Normal (AWM2)".
const INIT_NORMAL_AWM2: &[u8] = include_bytes!("../tests/data/edit-buffer.syx");

/// The Part a block or parameter address belongs to, if it belongs to one:
/// in the middle byte's low nibble for a Part's own blocks, in the high
/// byte's for a drum Part's keys (`5P kk`).
pub fn part_of(a: Address) -> Option<u8> {
    match a.high() {
        0x31..=0x38 | 0x41 | 0x42 | 0x48 | 0x49 => Some(a.mid() & 0x0F),
        h if h & 0xF0 == 0x50 => Some(h & 0x0F),
        _ => None,
    }
}

/// `a` moved to Part `part`.
pub fn readdress(a: Address, part: u8) -> Address {
    let part = part & 0x0F;
    match a.high() {
        0x31..=0x38 | 0x41 | 0x42 | 0x48 | 0x49 => {
            Address::new(a.high(), (a.mid() & 0xF0) | part, a.low())
        }
        h if h & 0xF0 == 0x50 => Address::new(0x50 | part, a.mid(), a.low()),
        _ => a,
    }
}

#[cfg(test)]
mod part_tests {
    use super::*;

    #[test]
    fn parts_move_and_go() {
        let init = Performance::init();
        assert_eq!(init.name().as_deref(), Some("Init Normal (AWM2)"));
        assert_eq!(init.parts(), vec![0]);
        let part = init.part_blocks(0);
        // 7 common, 40 element, 1 + 2 more, 16 operator blocks.
        assert_eq!(part.len(), 66);

        let mut p = init.clone();
        p.insert_part(9, &init, 0);
        assert_eq!(p.parts(), vec![0, 9]);
        assert_eq!(p.part_blocks(9).len(), 66);
        assert!(p.blocks.contains_key(&Address::new(0x32, 0x79, 0x00)));
        assert_eq!(p.part_name(9), p.part_name(0));
        assert_eq!(p.free_part(), Some(1));

        p.move_part(9, 2);
        assert_eq!(p.parts(), vec![0, 2]);
        p.move_part(0, 2);
        assert_eq!(p.parts(), vec![0, 2]);
        p.remove_part(0);
        assert_eq!(p.parts(), vec![2]);
        // The Performance's own blocks stay.
        assert_eq!(p.blocks.len(), init.blocks.len());
        assert_eq!(p.name(), init.name());

        assert_eq!(part_of(Address::new(0x57, 0x30, 0x02)), Some(7));
        assert_eq!(
            readdress(Address::new(0x57, 0x30, 0x02), 3),
            Address::new(0x53, 0x30, 0x02)
        );
        assert_eq!(part_of(Address::new(0x30, 0x41, 0x00)), None);
        assert_eq!(
            readdress(Address::new(0x49, 0x74, 0x1A), 2),
            Address::new(0x49, 0x72, 0x1A)
        );
    }
}

/// A name: the first 20 bytes as ASCII, up to a 00 byte, trailing spaces trimmed.
fn text(data: &[u8]) -> String {
    data.iter()
        .take(NAME_LEN)
        .take_while(|&&c| c != 0)
        .map(|&c| {
            if (0x20..0x7F).contains(&c) {
                c as char
            } else {
                '?'
            }
        })
        .collect::<String>()
        .trim_end()
        .to_string()
}

#[cfg(test)]
mod slot_tests {
    use super::*;

    #[test]
    fn slots_and_headers() {
        assert_eq!(text(b"HG Choir\0\0\0\0\0\0\0\0\0\0\0\0"), "HG Choir");
        let mut p = Performance::default();
        p.blocks.insert(PERFORMANCE_COMMON, vec![0; 32]);
        p.set_name("My Piano").unwrap();
        assert_eq!(p.name().unwrap(), "My Piano");
        assert_eq!(p.blocks[&PERFORMANCE_COMMON][19], b' ');
        assert!(p.set_name("This name is far too long").is_err());
        assert!(p.set_name("Café").is_err());
        assert_eq!(Slot::Preset(1, 1).bank_select(), Some((64, 0, 0)));
        assert_eq!(Slot::User(1, 9).bank_select(), Some((64, 32, 8)));
        assert_eq!(Slot::Library(40, 128).bank_select(), Some((64, 79, 127)));
        assert_eq!(Slot::Edit.bank_select(), None);
        let mut q = Performance::default();
        let (a, b) = (Address::new(0x31, 0, 0), Address::new(0x30, 0x40, 0));
        q.blocks.insert(a, vec![1]);
        q.blocks.insert(b, vec![2]);
        let d = q.dumps(0, Slot::User(1, 1), &[a]);
        let addrs: Vec<Address> = d.iter().map(|d| d.address).collect();
        assert_eq!(
            addrs,
            vec![Slot::User(1, 1).header(), a, b, Slot::User(1, 1).footer()]
        );
        assert!(d.iter().all(|d| d.checksum_ok()));
        // Library 7 bank 1 is mm 46 ("FATAL PKS SOLO" on the MODX tried).
        let s: Slot = "LIB7-1:1".parse().unwrap();
        assert_eq!(s, Slot::Library(31, 1));
        assert_eq!(s.header(), Address::new(0x0E, 0x46, 0x00));
        assert_eq!(s.to_string(), "LIB7-1:1");
        assert_eq!("lib7:2".parse::<Slot>().unwrap(), Slot::Library(31, 2));
        assert!("LIB9-1:1".parse::<Slot>().is_err());
        assert!("LIB1-6:1".parse::<Slot>().is_err());
        let s: Slot = "user2:5".parse().unwrap();
        assert_eq!(s, Slot::User(2, 5));
        assert_eq!(s.header(), Address::new(0x0E, 0x21, 0x04));
        assert_eq!(s.footer(), Address::new(0x0F, 0x21, 0x04));
        assert_eq!(Slot::Edit.header(), EDIT_BUFFER);
        assert_eq!(Slot::Edit.footer(), EDIT_BUFFER_END);
        assert_eq!(
            "PRE1:1".parse::<Slot>().unwrap().header(),
            Address::new(0x0E, 0, 0)
        );
        assert_eq!(
            "LIB8-5:128".parse::<Slot>().unwrap().header(),
            Address::new(0x0E, 0x4F, 0x7F)
        );
        for t in [
            "EDIT",
            "PRE32:128",
            "USER5:1",
            "LIB3-2:7",
            "GM:12",
            "GMDRUM",
        ] {
            let s: Slot = t.parse().unwrap();
            assert_eq!(s.to_string(), t);
            assert_eq!(Slot::of_header(s.header()), Some(s));
        }
        assert!("USER6:1".parse::<Slot>().is_err());
        assert!("PRE1:0".parse::<Slot>().is_err());
        assert!(Slot::User(1, 1).writable() && !Slot::Preset(1, 1).writable());
    }
}
