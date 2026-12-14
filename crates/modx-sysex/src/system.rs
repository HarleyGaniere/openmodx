//! System settings, Micro Tuning tables, user Curves and Live Sets.
//!
//! From the parameter change tables of the Data List; not moved in the editor.
//! Names (Micro Tuning, Curve, Live Set bank, page and slot) are 20 ASCII
//! bytes from `00`, as Performance and Part names are.

use crate::params::{f, p, Field, Kind, Param, AW, L, PLAIN, S, SW};
use crate::Address;

/// Bytes in a name.
pub const NAME_LEN: u8 = 20;

/// System settings, block `00 00`. Tune is -102.4..+102.3 cents in tenths.
pub const SYSTEM: &[Param] = &[
    p("Volume", "System", [0x00, 0x00, 0x00], PLAIN),
    p("Note Shift", "System", [0x00, 0x00, 0x01], S),
    p(
        "Tune",
        "System",
        [0x00, 0x00, 0x02],
        Kind::Nibbles {
            count: 4,
            zero: 1024,
        },
    ),
    p("Controller Reset", "System", [0x00, 0x00, 0x06], L),
    p("Keyboard Transpose", "System", [0x00, 0x00, 0x07], S),
    p("Keyboard Octave", "System", [0x00, 0x00, 0x08], S),
    p("Local Control", "System", [0x00, 0x00, 0x09], SW),
    p("Touch Panel Sound", "System", [0x00, 0x00, 0x0C], SW),
    p("Analog Output Gain", "System", [0x00, 0x00, 0x0D], L),
    p("USB Main Output Gain", "System", [0x00, 0x00, 0x0F], L),
    p(
        "USB Individual Output Gain",
        "System",
        [0x00, 0x00, 0x10],
        L,
    ),
    p("Velocity Curve", "System", [0x00, 0x00, 0x11], L),
    p("Fixed Velocity", "System", [0x00, 0x00, 0x12], PLAIN),
    p("Bank Select", "System", [0x00, 0x00, 0x14], SW),
    p("Program Change", "System", [0x00, 0x00, 0x15], SW),
    p("Foot Switch CC", "System", [0x00, 0x00, 0x16], PLAIN),
    p("Super Knob CC", "System", [0x00, 0x00, 0x17], PLAIN),
    p("MIDI In/Out", "System", [0x00, 0x00, 0x18], L),
    p("Scene Select CC", "System", [0x00, 0x00, 0x19], PLAIN),
    p("Audition Lock", "System", [0x00, 0x00, 0x1D], SW),
    p("Power On Mode", "System", [0x00, 0x00, 0x1E], L),
    p("Bulk Interval", "System", [0x00, 0x00, 0x1F], L),
    p("Power On Live Set Bank", "System", [0x00, 0x00, 0x20], L),
    p("Power On Live Set Page", "System", [0x00, 0x00, 0x21], L),
    p("Power On Live Set Slot", "System", [0x00, 0x00, 0x22], L),
    p("A/D Input Gain", "System", [0x00, 0x00, 0x24], L),
    p("LED Half Glow", "System", [0x00, 0x00, 0x26], L),
    p("Direct Monitor", "System", [0x00, 0x00, 0x27], SW),
    p("Arp MIDI Out", "System", [0x00, 0x00, 0x28], SW),
    p("MIDI Thru", "System", [0x00, 0x00, 0x29], SW),
    p("MIDI I/O Mode", "System", [0x00, 0x00, 0x30], L),
    p("MIDI I/O Channel", "System", [0x00, 0x00, 0x31], L),
    p("Sustain Pedal", "System", [0x00, 0x00, 0x3B], L),
];

/// Sequencer settings, block `00 05`.
pub const SEQUENCER: &[Param] = &[
    p("Click Mode", "Sequencer", [0x00, 0x05, 0x00], L),
    p("Click Output", "Sequencer", [0x00, 0x05, 0x01], L),
    p("Click Volume", "Sequencer", [0x00, 0x05, 0x02], PLAIN),
    p("Click Type", "Sequencer", [0x00, 0x05, 0x03], L),
    p("Click Beat", "Sequencer", [0x00, 0x05, 0x04], L),
    p("Recording Count", "Sequencer", [0x00, 0x05, 0x05], L),
    p(
        "Transmit Sequencer Control",
        "Sequencer",
        [0x00, 0x05, 0x07],
        SW,
    ),
    p(
        "Receive Sequencer Control",
        "Sequencer",
        [0x00, 0x05, 0x08],
        SW,
    ),
    p("Song Event Chase", "Sequencer", [0x00, 0x05, 0x09], L),
    p("MIDI Sync", "Sequencer", [0x00, 0x05, 0x0B], L),
    p("MIDI Clock Out", "Sequencer", [0x00, 0x05, 0x0C], SW),
];

/// A user Micro Tuning table (0..=7), block `00 3n`: each note's offset in
/// cents, -99..+99. Its name is in `00 5n`.
pub fn micro_tuning(table: u8) -> Option<Address> {
    (table < 8).then(|| Address::new(0x00, 0x30 | table, 0))
}

/// The name of user Micro Tuning table `table` (0..=7).
pub fn micro_tuning_name(table: u8) -> Option<Address> {
    (table < 8).then(|| Address::new(0x00, 0x50 | table, 0))
}

/// The fields of a Micro Tuning table.
pub const MICRO_TUNING: &[Field] = &[
    f("C Offset", 0x00, AW),
    f("C# Offset", 0x02, AW),
    f("D Offset", 0x04, AW),
    f("D# Offset", 0x06, AW),
    f("E Offset", 0x08, AW),
    f("F Offset", 0x0A, AW),
    f("F# Offset", 0x0C, AW),
    f("G Offset", 0x0E, AW),
    f("G# Offset", 0x10, AW),
    f("A Offset", 0x12, AW),
    f("A# Offset", 0x14, AW),
    f("B Offset", 0x16, AW),
];

/// User Curve `n` (0..=31), block `01 nn`: name, then 8 input and 8 output
/// points. Input 1 is always 0; Step is off for a linear curve.
pub fn curve(n: u8) -> Option<Address> {
    (n < 32).then(|| Address::new(0x01, n, 0))
}

/// The fields of a Curve after its name.
pub const CURVE: &[Field] = &[
    f("Input 1", 0x14, PLAIN),
    f("Input 2", 0x15, PLAIN),
    f("Input 3", 0x16, PLAIN),
    f("Input 4", 0x17, PLAIN),
    f("Input 5", 0x18, PLAIN),
    f("Input 6", 0x19, PLAIN),
    f("Input 7", 0x1A, PLAIN),
    f("Input 8", 0x1B, PLAIN),
    f("Output 1", 0x1C, PLAIN),
    f("Output 2", 0x1D, PLAIN),
    f("Output 3", 0x1E, PLAIN),
    f("Output 4", 0x1F, PLAIN),
    f("Output 5", 0x20, PLAIN),
    f("Output 6", 0x21, PLAIN),
    f("Output 7", 0x22, PLAIN),
    f("Output 8", 0x23, PLAIN),
    f("Step", 0x24, SW),
];

/// The Live Set bank name, block `02 00`.
pub const LIVE_SET_BANK_NAME: Address = Address::new(0x02, 0x00, 0);

/// The name of Live Set page `page` (0..=15), block `03 0p`.
pub fn live_set_page_name(page: u8) -> Option<Address> {
    (page < 16).then(|| Address::new(0x03, page, 0))
}

/// Live Set slot `slot` (0..=15) of page `page` (0..=15): block `04 ps` for
/// pages 1-8 and `05 ps` for pages 9-16. Its name comes first.
pub fn live_set_slot(page: u8, slot: u8) -> Option<Address> {
    (page < 16 && slot < 16).then(|| Address::new(0x04 + page / 8, ((page % 8) << 4) | slot, 0))
}

/// The fields of a Live Set slot after its name.
pub const LIVE_SET_SLOT: &[Field] = &[
    f("Color", 0x14, L),
    f("Bank MSB", 0x15, PLAIN),
    f("Bank LSB", 0x16, PLAIN),
    f("Performance", 0x17, PLAIN),
    f("Volume", 0x18, PLAIN),
    f("Switch", 0x19, SW),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(live_set_slot(9, 3), Some(Address::new(0x05, 0x13, 0)));
        assert_eq!(live_set_slot(0, 15), Some(Address::new(0x04, 0x0F, 0)));
        assert_eq!(curve(31), Some(Address::new(0x01, 0x1F, 0)));
        assert_eq!(micro_tuning(8), None);
        let tune = SYSTEM.iter().find(|p| p.name == "Tune").unwrap();
        assert_eq!(tune.value(&[0, 4, 0, 0]), Some(1024));
        assert_eq!(tune.show(1024), "0");
        assert_eq!(tune.value(&[0, 3, 0x0F, 0x0F]), Some(1023));
    }

    #[test]
    fn no_overlaps() {
        let mut seen = std::collections::HashSet::new();
        for p in SYSTEM.iter().chain(SEQUENCER) {
            for b in 0..p.kind.size() {
                let a = p.address;
                assert!(seen.insert((a.mid(), a.low() + b)), "{} overlaps", p.name);
            }
        }
    }
}
