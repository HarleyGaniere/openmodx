//! Live Sets: banks of 16 pages of 16 slots, each slot a Performance with
//! a name, a colour and a volume.
//!
//! The MODX has one Preset bank, 8 User banks and a bank for each Library
//! that brought one. Parameter `09 00 00` says which bank the Live Set
//! addresses mean (0 Preset, 1..8 User, 9..16 Library 1..8; a Library
//! with no Live Set keeps the bank as it was). A bulk request for `0E 51 00`
//! then reads that whole bank: its name (`02 00`), the 16 page names
//! (`03 0p`) and the 256 slots (`04 ps` for pages 1..8, `05 ps` for 9..16),
//! between header `0E 51 00` and footer `0F 51 00`. Parameter changes to
//! the same addresses change a User bank there and then.

use crate::performance::Slot;
use crate::{Address, BulkDump};

/// Which bank `09 00 00` points the Live Set addresses at.
pub const SELECT: Address = Address::new(0x09, 0x00, 0x00);
/// Asking for this reads the whole bank chosen.
pub const HEADER: Address = Address::new(0x0E, 0x51, 0x00);
pub const FOOTER: Address = Address::new(0x0F, 0x51, 0x00);
/// One page (`0E 54 pp`): its name and its 16 slots.
pub fn page_header(page: u8) -> Address {
    Address::new(0x0E, 0x54, page)
}

pub const BANK_NAME: Address = Address::new(0x02, 0x00, 0x00);

pub fn page_name(page: u8) -> Address {
    Address::new(0x03, page & 0x0F, 0x00)
}

/// Slot `slot` (0..16) of page `page` (0..16).
pub fn slot_address(page: u8, slot: u8) -> Address {
    Address::new(
        0x04 + (page & 0x0F) / 8,
        ((page % 8) << 4) | (slot & 0x0F),
        0x00,
    )
}

pub const NAME_LEN: usize = 20;
/// A slot's block: its name, then colour, Bank Select MSB and LSB,
/// Program, volume, a switch that's on when the slot holds a Performance,
/// and 4 bytes kept as they are.
pub const SLOT_LEN: usize = 30;

/// A Live Set bank, as `09 00 00` numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Bank {
    Preset,
    /// 1..8.
    User(u8),
    /// 1..8.
    Library(u8),
}

impl Bank {
    pub fn all() -> impl Iterator<Item = Bank> {
        std::iter::once(Bank::Preset)
            .chain((1..=8).map(Bank::User))
            .chain((1..=8).map(Bank::Library))
    }

    pub fn number(self) -> u8 {
        match self {
            Bank::Preset => 0,
            Bank::User(n) => n,
            Bank::Library(n) => 8 + n,
        }
    }

    pub fn of_number(n: u8) -> Option<Bank> {
        match n {
            0 => Some(Bank::Preset),
            1..=8 => Some(Bank::User(n)),
            9..=16 => Some(Bank::Library(n - 8)),
            _ => None,
        }
    }

    /// Only the User banks can be changed.
    pub fn writable(self) -> bool {
        matches!(self, Bank::User(_))
    }

    pub fn name(self) -> String {
        match self {
            Bank::Preset => "Preset".into(),
            Bank::User(n) => format!("User {n}"),
            Bank::Library(n) => format!("Library {n}"),
        }
    }
}

/// One slot of a Live Set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveSlot {
    /// The bytes of the slot's block.
    pub bytes: [u8; SLOT_LEN],
}

impl Default for LiveSlot {
    /// An empty slot, as the MODX keeps one: volume 100, nothing else.
    fn default() -> Self {
        let mut bytes = [0; SLOT_LEN];
        bytes[0x18] = 100;
        LiveSlot { bytes }
    }
}

impl LiveSlot {
    pub fn from_bytes(data: &[u8]) -> Self {
        let mut s = LiveSlot::default();
        let n = data.len().min(SLOT_LEN);
        s.bytes[..n].copy_from_slice(&data[..n]);
        s
    }

    /// The name given in the Live Set; empty when it shows the
    /// Performance's own.
    pub fn name(&self) -> String {
        text(&self.bytes[..NAME_LEN])
    }

    pub fn set_name(&mut self, name: &str) {
        self.bytes[..NAME_LEN].copy_from_slice(&padded(name));
    }

    pub fn color(&self) -> u8 {
        self.bytes[0x14]
    }

    pub fn set_color(&mut self, c: u8) {
        self.bytes[0x14] = c & 0x7F;
    }

    pub fn volume(&self) -> u8 {
        self.bytes[0x18]
    }

    pub fn set_volume(&mut self, v: u8) {
        self.bytes[0x18] = v.min(127);
    }

    /// Whether the slot holds a Performance.
    pub fn used(&self) -> bool {
        self.bytes[0x19] != 0 && self.bytes[0x15] == 64
    }

    /// The Performance the slot plays.
    pub fn performance(&self) -> Option<Slot> {
        if !self.used() {
            return None;
        }
        Slot::of_header(Address::new(0x0E, self.bytes[0x16], self.bytes[0x17]))
            .filter(|s| !matches!(s, Slot::Edit | Slot::Gm(_) | Slot::GmDrum))
    }

    /// Plays `slot` from here; `None` empties the slot.
    pub fn set_performance(&mut self, slot: Option<Slot>) {
        match slot.and_then(|s| s.bank_select()) {
            Some((msb, lsb, pc)) => {
                self.bytes[0x15] = msb;
                self.bytes[0x16] = lsb;
                self.bytes[0x17] = pc;
                self.bytes[0x19] = 1;
            }
            None => *self = LiveSlot::default(),
        }
    }
}

/// A whole Live Set bank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveSet {
    pub name: String,
    pub pages: Vec<String>,
    /// 256 slots, page by page.
    pub slots: Vec<LiveSlot>,
}

impl Default for LiveSet {
    fn default() -> Self {
        LiveSet {
            name: String::new(),
            pages: vec![String::new(); 16],
            slots: vec![LiveSlot::default(); 256],
        }
    }
}

impl LiveSet {
    /// A bank from the dumps that answer `0E 51 00`, or `0E 54 pp` for one
    /// page (the rest left empty).
    pub fn from_dumps(dumps: &[BulkDump]) -> Result<Self, String> {
        let mut set = LiveSet::default();
        let mut seen = 0;
        for d in dumps {
            let a = d.address;
            match a.high() {
                0x02 if a.mid() == 0 => set.name = text(&d.data),
                0x03 if a.mid() < 16 => set.pages[a.mid() as usize] = text(&d.data),
                0x04 | 0x05 => {
                    let page = (a.high() - 0x04) * 8 + (a.mid() >> 4);
                    let i = page as usize * 16 + (a.mid() & 0x0F) as usize;
                    set.slots[i] = LiveSlot::from_bytes(&d.data);
                }
                _ => continue,
            }
            seen += 1;
        }
        if seen == 0 {
            return Err("no Live Set blocks in it".into());
        }
        Ok(set)
    }

    pub fn slot(&self, page: u8, slot: u8) -> &LiveSlot {
        &self.slots[page as usize * 16 + slot as usize]
    }

    pub fn slot_mut(&mut self, page: u8, slot: u8) -> &mut LiveSlot {
        &mut self.slots[page as usize * 16 + slot as usize]
    }

    /// Every block as a bulk dump, header to footer, for keeping.
    pub fn dumps(&self, device: u8) -> Vec<BulkDump> {
        let mut out = vec![BulkDump::new(device, HEADER, vec![])];
        out.push(BulkDump::new(
            device,
            BANK_NAME,
            padded(&self.name).to_vec(),
        ));
        for (p, name) in self.pages.iter().enumerate() {
            out.push(BulkDump::new(
                device,
                page_name(p as u8),
                padded(name).to_vec(),
            ));
        }
        for (i, s) in self.slots.iter().enumerate() {
            let a = slot_address((i / 16) as u8, (i % 16) as u8);
            out.push(BulkDump::new(device, a, s.bytes.to_vec()));
        }
        out.push(BulkDump::new(device, FOOTER, vec![]));
        out
    }

    /// The parameter changes that make `self` into `to`: one byte each, as
    /// the MODX takes them. A name that changes is sent whole.
    pub fn changes(&self, to: &LiveSet) -> Vec<(Address, u8)> {
        let mut out = Vec::new();
        let mut name = |at: Address, a: &str, b: &str| {
            if a.trim_end() != b.trim_end() {
                for (i, c) in padded(b).iter().enumerate() {
                    out.push((Address::new(at.high(), at.mid(), i as u8), *c));
                }
            }
        };
        name(BANK_NAME, &self.name, &to.name);
        for p in 0..16 {
            name(page_name(p as u8), &self.pages[p], &to.pages[p]);
        }
        for (i, (a, b)) in self.slots.iter().zip(&to.slots).enumerate() {
            let at = slot_address((i / 16) as u8, (i % 16) as u8);
            if a.name().trim_end() != b.name().trim_end() {
                for (j, c) in b.bytes[..NAME_LEN].iter().enumerate() {
                    out.push((Address::new(at.high(), at.mid(), j as u8), *c));
                }
            }
            // Bank Select and Program go together, as the MODX's editors
            // send them.
            let choice = a.bytes[0x15..=0x17] != b.bytes[0x15..=0x17];
            for j in NAME_LEN..SLOT_LEN {
                if a.bytes[j] != b.bytes[j] || (choice && (0x15..=0x17).contains(&j)) {
                    out.push((Address::new(at.high(), at.mid(), j as u8), b.bytes[j]));
                }
            }
        }
        out
    }
}

/// A name's text: up to the first 0, without trailing spaces.
fn text(data: &[u8]) -> String {
    let end = data.iter().position(|&c| c == 0).unwrap_or(data.len());
    data[..end]
        .iter()
        .map(|&c| {
            if (0x20..0x7F).contains(&c) {
                c as char
            } else {
                ' '
            }
        })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// A name as the MODX keeps it: ASCII, padded with spaces to 20.
fn padded(name: &str) -> [u8; NAME_LEN] {
    let mut out = [b' '; NAME_LEN];
    for (o, c) in out.iter_mut().zip(
        name.chars()
            .filter(|c| c.is_ascii() && !c.is_ascii_control()),
    ) {
        *o = c as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, SysexAssembler};

    fn user1() -> LiveSet {
        let raw = include_bytes!("../tests/data/liveset-user1.syx");
        let dumps: Vec<BulkDump> = SysexAssembler::new()
            .push(raw)
            .into_iter()
            .filter_map(|m| match Message::decode(&m) {
                Ok(Message::BulkDump(d)) => Some(d),
                _ => None,
            })
            .collect();
        assert_eq!(dumps.len(), 275);
        LiveSet::from_dumps(&dumps).unwrap()
    }

    #[test]
    fn reads_a_user_bank() {
        let s = user1();
        assert_eq!(s.name, "User 1");
        assert_eq!(s.pages[0], "Live Set Page  1");
        assert_eq!(s.pages[15], "Live Set Page 16");
        let first = s.slot(0, 0);
        assert!(first.used());
        assert_eq!(first.name(), "");
        assert_eq!(first.volume(), 127);
        // MSB 64, LSB 4B: Library 8 bank 4, number 10.
        assert_eq!(first.performance(), Some(Slot::Library(36, 10)));
        assert_eq!(s.slot(0, 1).performance(), Some(Slot::User(1, 3)));
        assert_eq!(s.slot(3, 0).performance(), None);
        assert_eq!(s.slot(3, 0).volume(), 100);
    }

    #[test]
    fn round_trips_and_changes() {
        let s = user1();
        let back = LiveSet::from_dumps(&s.dumps(0)).unwrap();
        assert_eq!(back, s);
        assert!(s.changes(&s).is_empty());
        let mut t = s.clone();
        t.slot_mut(0, 1).set_volume(90);
        t.slot_mut(9, 3).set_performance(Some(Slot::Preset(8, 1)));
        t.slot_mut(9, 3).set_name("Test Live Set Name");
        let c = s.changes(&t);
        assert_eq!(c[0], (Address::new(0x04, 0x01, 0x18), 90));
        // Page 10 slot 4 is 05 13; its name, then MSB, LSB, program, switch.
        let rest: Vec<_> = c[1..].iter().filter(|(a, _)| a.low() >= 0x14).collect();
        assert_eq!(
            rest,
            vec![
                &(Address::new(0x05, 0x13, 0x15), 64),
                &(Address::new(0x05, 0x13, 0x16), 7),
                &(Address::new(0x05, 0x13, 0x17), 0),
                &(Address::new(0x05, 0x13, 0x19), 1),
            ]
        );
        assert_eq!(c.iter().filter(|(a, _)| a.low() < 0x14).count(), 20);
        let mut u = t.clone();
        u.slot_mut(9, 3).set_performance(None);
        assert_eq!(u.slot(9, 3), &LiveSlot::default());
    }

    #[test]
    fn banks() {
        assert_eq!(Bank::Library(7).number(), 0x0F);
        assert_eq!(Bank::of_number(16), Some(Bank::Library(8)));
        assert_eq!(Bank::all().count(), 17);
        assert!(!Bank::Preset.writable() && Bank::User(2).writable());
        assert_eq!(slot_address(9, 3), Address::new(0x05, 0x13, 0));
        assert_eq!(page_header(15), Address::new(0x0E, 0x54, 0x0F));
    }
}
