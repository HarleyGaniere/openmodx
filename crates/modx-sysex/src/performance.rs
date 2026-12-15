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

/// Where Part `part`'s common block starts.
pub fn part_common(part: u8) -> Address {
    Address::new(0x31, part & 0x0F, 0x00)
}

pub const PERFORMANCE_COMMON: Address = Address::new(0x30, 0x40, 0x00);

/// A Performance as its bulk dumps: each block by its address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Performance {
    pub blocks: BTreeMap<Address, Vec<u8>>,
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
    /// From the dumps between the edit buffer's header and footer.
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
                EDIT_BUFFER => header = true,
                EDIT_BUFFER_END => footer = true,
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
            _ => None,
        }
    }

    pub fn part_name(&self, part: u8) -> Option<String> {
        self.blocks.get(&part_common(part)).map(|d| text(d))
    }
}

/// A name: the first 20 bytes as ASCII, trailing spaces trimmed.
fn text(data: &[u8]) -> String {
    data.iter()
        .take(NAME_LEN)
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
