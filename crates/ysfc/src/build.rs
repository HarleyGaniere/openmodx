//! Making files and changing them: a new empty file, and adding, changing,
//! renaming and removing waveforms.
//!
//! What a new file holds follows what ConvertWithMoss writes (see the
//! crate's notes): the library info area is 80 bytes of FF and a zero
//! count, entries are numbered from 10001, and the header keeps the next
//! free number at 0x3C.

use crate::wave::{sound_item, Keybank, Waveform};
use crate::{Block, Entry, File, Item, Kind, HEADER};

/// The versions written for new files.
pub const MODX_VERSION: &str = "5.0.1";
pub const MONTAGE_VERSION: &str = "4.0.5";

/// The longest waveform name written.
pub const NAME_LENGTH: usize = 20;

/// The most keybanks a waveform can have.
pub const MAX_KEYBANKS: usize = 256;

/// The category number for "no category".
pub const NO_CATEGORY: u32 = 256;

const FIRST_ID: u32 = 10001;

impl File {
    /// An empty file of `version` (see [`MODX_VERSION`] and
    /// [`MONTAGE_VERSION`]).
    pub fn new(version: &str) -> File {
        let mut header = [0xFFu8; HEADER];
        header[..16].fill(0);
        header[..11].copy_from_slice(crate::MAGIC);
        header[0x10..0x20].fill(0);
        let v = version.as_bytes();
        header[0x10..0x10 + v.len().min(16)].copy_from_slice(&v[..v.len().min(16)]);
        header[0x3C..0x40].copy_from_slice(&FIRST_ID.to_be_bytes());
        let mut info = vec![0xFF; 80];
        info.push(0);
        File {
            header,
            catalogue: Vec::new(),
            info,
            blocks: Vec::new(),
        }
    }

    pub(crate) fn next_id(&mut self) -> u32 {
        let mut id = crate::be32(&self.header[0x3C..]);
        if id == u32::MAX || id < FIRST_ID {
            id = FIRST_ID;
        }
        let used = self
            .blocks
            .iter()
            .flat_map(|b| b.items.iter())
            .filter_map(|i| match i {
                Item::Entry(e) if e.id != u32::MAX => Some(e.id + 1),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let id = id.max(used);
        self.header[0x3C..0x40].copy_from_slice(&(id + 1).to_be_bytes());
        id
    }

    /// The block `id`, made if missing. Entry lists come before data
    /// blocks, and among each, Performances, then waveforms' keybanks,
    /// then their sound, then the rest, as in the instruments' own files.
    pub(crate) fn block_or_new(&mut self, id: [u8; 4]) -> &mut Block {
        if let Some(i) = self.blocks.iter().position(|b| b.id == id) {
            return &mut self.blocks[i];
        }
        let rank = |b: &[u8; 4]| {
            let kind = match &b[1..] {
                b"PFM" => 0,
                b"WFM" => 1,
                b"WIM" => 2,
                _ => 3,
            };
            (b[0] != b'E', kind)
        };
        let me = rank(&id);
        let at = self
            .blocks
            .iter()
            .position(|b| rank(&b.id) > me)
            .unwrap_or(self.blocks.len());
        // The catalogue lists it before the block it goes before, if that
        // one's listed.
        let cat_at = self
            .blocks
            .get(at)
            .and_then(|next| self.catalogue.iter().position(|c| *c == next.id))
            .unwrap_or(self.catalogue.len());
        self.catalogue.insert(cat_at, id);
        self.blocks.insert(
            at,
            Block {
                id,
                items: Vec::new(),
            },
        );
        &mut self.blocks[at]
    }

    fn entries_mut(&mut self, id: &[u8; 4]) -> Vec<&mut Entry> {
        self.blocks
            .iter_mut()
            .filter(|b| &b.id == id)
            .flat_map(|b| b.items.iter_mut())
            .filter_map(|i| match i {
                Item::Entry(e) => Some(e),
                _ => None,
            })
            .collect()
    }

    fn data_mut(&mut self, id: &[u8; 4], n: usize) -> Option<&mut Vec<u8>> {
        self.blocks
            .iter_mut()
            .filter(|b| &b.id == id)
            .flat_map(|b| b.items.iter_mut())
            .filter_map(|i| match i {
                Item::Data(d) => Some(d),
                _ => None,
            })
            .nth(n)
    }

    /// The first sample number not used by any keybank.
    pub fn next_sample_number(&self) -> u32 {
        self.waveforms()
            .iter()
            .flat_map(|w| w.keybanks.iter())
            .map(|k| k.sample_number() + 1)
            .max()
            .unwrap_or(1)
    }

    /// Adds a waveform as the last User waveform: its keybanks, and each
    /// keybank's samples. Gives its number.
    pub fn add_waveform(
        &mut self,
        name: &str,
        category: u32,
        keybanks: &[Keybank],
        sounds: &[Vec<i16>],
    ) -> u32 {
        let number = self
            .entries(Kind::Waveform)
            .iter()
            .filter(|e| e.program >> 16 == 1)
            .map(|e| e.number() + 1)
            .max()
            .unwrap_or(1);
        let program = 0x10000 | number;
        let full = entry_name(category, name);
        for id in [*b"EWFM", *b"EWIM"] {
            let eid = self.next_id();
            self.block_or_new(id).items.push(Item::Entry(Entry {
                size: 0,
                offset: 0,
                program,
                flags: [0; 6],
                id: eid,
                name: full.clone(),
                title: Vec::new(),
                extra: Vec::new(),
            }));
        }
        let w = Waveform {
            name: String::new(),
            category: Some(category),
            program,
            head: [0, 0],
            keybanks: keybanks.to_vec(),
            sounds: None,
        };
        self.block_or_new(*b"DWFM").items.push(Item::Data(w.map()));
        self.block_or_new(*b"DWIM")
            .items
            .push(Item::Data(sound_item(sounds)));
        self.fix_entries();
        number
    }

    /// Changes waveform `i`'s keybanks, keeping its sound. The count must
    /// stay the same.
    pub fn set_keybanks(&mut self, i: usize, keybanks: &[Keybank]) -> bool {
        let Some(old) = self.waveforms().into_iter().nth(i) else {
            return false;
        };
        if old.keybanks.len() != keybanks.len() {
            return false;
        }
        let w = Waveform {
            keybanks: keybanks.to_vec(),
            ..old
        };
        let Some(d) = self.data_mut(b"DWFM", i) else {
            return false;
        };
        *d = w.map();
        true
    }

    /// Changes waveform `i`'s keybanks and sound together.
    pub fn set_waveform(&mut self, i: usize, keybanks: &[Keybank], sounds: &[Vec<i16>]) -> bool {
        let Some(old) = self.waveforms().into_iter().nth(i) else {
            return false;
        };
        let w = Waveform {
            keybanks: keybanks.to_vec(),
            ..old
        };
        match self.data_mut(b"DWFM", i) {
            Some(d) => *d = w.map(),
            None => return false,
        }
        match self.data_mut(b"DWIM", i) {
            Some(d) => *d = sound_item(sounds),
            None => return false,
        }
        self.fix_entries();
        true
    }

    /// Renames waveform `i`, keeping its category.
    pub fn rename_waveform(&mut self, i: usize, name: &str) {
        for id in [*b"EWFM", *b"EWIM"] {
            if let Some(e) = self.entries_mut(&id).into_iter().nth(i) {
                let category = e.category().unwrap_or(NO_CATEGORY);
                e.name = entry_name(category, name);
            }
        }
        self.fix_entries();
    }

    /// Removes waveform `i`. Performances that play it lose it.
    pub fn remove_waveform(&mut self, i: usize) {
        for id in [*b"EWFM", *b"EWIM", *b"DWFM", *b"DWIM"] {
            for b in self.blocks.iter_mut().filter(|b| b.id == id) {
                let mut n = 0;
                b.items.retain(|item| {
                    let wanted = matches!(item, Item::Entry(_) | Item::Data(_));
                    let keep = !(wanted && n == i);
                    if wanted {
                        n += 1;
                    }
                    keep
                });
            }
        }
        self.fix_entries();
    }
}

/// "category:name", the name cut to [`NAME_LENGTH`] plain characters.
fn entry_name(category: u32, name: &str) -> Vec<u8> {
    let clean: String = name
        .chars()
        .map(|c| if (' '..='~').contains(&c) { c } else { '_' })
        .take(NAME_LENGTH)
        .collect();
    format!("{category}:{}", clean.trim_end()).into_bytes()
}
