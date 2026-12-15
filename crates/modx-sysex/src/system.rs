//! System settings, Micro Tuning tables, user Curves and Live Sets.
//!
//! From the parameter change tables of the Data List; not moved in the editor.
//! Names (Micro Tuning, Curve, Live Set bank, page and slot) are 20 ASCII
//! bytes from `00`, as Performance and Part names are.

use std::ops::RangeInclusive;

use crate::params::{f, p, Field, Kind, Param, AW, L, PLAIN, S, SW};
use crate::Address;

/// Bytes in a name.
pub const NAME_LEN: u8 = 20;

const GAIN: Kind = Kind::Names(&["-6dB", "+0dB", "+6dB", "+12dB"]);

/// Bulk Interval, 0..900 ms in steps of 50.
const BULK_INTERVAL: &[&str] = &[
    "0ms", "50ms", "100ms", "150ms", "200ms", "250ms", "300ms", "350ms", "400ms", "450ms", "500ms",
    "550ms", "600ms", "650ms", "700ms", "750ms", "800ms", "850ms", "900ms",
];

const LIVE_SET_BANK: &[&str] = &[
    "Preset",
    "User 1",
    "User 2",
    "User 3",
    "User 4",
    "User 5",
    "User 6",
    "User 7",
    "User 8",
    "Library 1",
    "Library 2",
    "Library 3",
    "Library 4",
    "Library 5",
    "Library 6",
    "Library 7",
    "Library 8",
];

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
    p(
        "Controller Reset",
        "System",
        [0x00, 0x00, 0x06],
        Kind::Names(&["Hold", "Reset"]),
    ),
    p("Keyboard Transpose", "System", [0x00, 0x00, 0x07], S),
    p("Keyboard Octave", "System", [0x00, 0x00, 0x08], S),
    p("Local Control", "System", [0x00, 0x00, 0x09], SW),
    p("Touch Panel Sound", "System", [0x00, 0x00, 0x0C], SW),
    p("Analog Output Gain", "System", [0x00, 0x00, 0x0D], GAIN),
    p("USB Main Output Gain", "System", [0x00, 0x00, 0x0F], GAIN),
    p(
        "USB Individual Output Gain",
        "System",
        [0x00, 0x00, 0x10],
        GAIN,
    ),
    p(
        "Velocity Curve",
        "System",
        [0x00, 0x00, 0x11],
        Kind::Names(&["Normal", "Soft", "Hard", "Wide", "Fixed"]),
    ),
    p("Fixed Velocity", "System", [0x00, 0x00, 0x12], PLAIN),
    p("Bank Select", "System", [0x00, 0x00, 0x14], SW),
    p("Program Change", "System", [0x00, 0x00, 0x15], SW),
    p(
        "Foot Switch CC",
        "System",
        [0x00, 0x00, 0x16],
        Kind::ControlNumber(&[
            "Arp SW",
            "MS SW",
            "Play/Stop",
            "Live Set +",
            "Live Set -",
            "Oct Reset",
        ]),
    ),
    p(
        "Super Knob CC",
        "System",
        [0x00, 0x00, 0x17],
        Kind::ControlNumber(&[]),
    ),
    p(
        "MIDI In/Out",
        "System",
        [0x00, 0x00, 0x18],
        Kind::Names(&["MIDI", "USB"]),
    ),
    p(
        "Scene Select CC",
        "System",
        [0x00, 0x00, 0x19],
        Kind::ControlNumber(&[]),
    ),
    p("Audition Lock", "System", [0x00, 0x00, 0x1D], SW),
    p(
        "Power On Mode",
        "System",
        [0x00, 0x00, 0x1E],
        Kind::Names(&["Performance", "Live Set"]),
    ),
    p(
        "Bulk Interval",
        "System",
        [0x00, 0x00, 0x1F],
        Kind::Names(BULK_INTERVAL),
    ),
    p(
        "Power On Live Set Bank",
        "System",
        [0x00, 0x00, 0x20],
        Kind::Names(LIVE_SET_BANK),
    ),
    p(
        "Power On Live Set Page",
        "System",
        [0x00, 0x00, 0x21],
        Kind::Number,
    ),
    p(
        "Power On Live Set Slot",
        "System",
        [0x00, 0x00, 0x22],
        Kind::Number,
    ),
    p(
        "A/D Input Gain",
        "System",
        [0x00, 0x00, 0x24],
        Kind::Names(&["Mic", "Line"]),
    ),
    p(
        "LED Half Glow",
        "System",
        [0x00, 0x00, 0x26],
        Kind::Names(&["Off", "1/4", "1/2"]),
    ),
    p("Direct Monitor", "System", [0x00, 0x00, 0x27], SW),
    p("Arp MIDI Out", "System", [0x00, 0x00, 0x28], SW),
    p("MIDI Thru", "System", [0x00, 0x00, 0x29], SW),
    p(
        "MIDI I/O Mode",
        "System",
        [0x00, 0x00, 0x30],
        Kind::Names(&["Multi", "Single"]),
    ),
    p(
        "MIDI I/O Channel",
        "System",
        [0x00, 0x00, 0x31],
        Kind::Number,
    ),
    p(
        "Sustain Pedal",
        "System",
        [0x00, 0x00, 0x3B],
        Kind::Names(&["FC3A (Half On)", "FC3A (Half Off)", "FC4A/FC5"]),
    ),
];

/// Sequencer settings, block `00 05`.
pub const SEQUENCER: &[Param] = &[
    p(
        "Click Mode",
        "Sequencer",
        [0x00, 0x05, 0x00],
        Kind::Names(&["Off", "Rec", "Rec/Play", "Always"]),
    ),
    p(
        "Click Output",
        "Sequencer",
        [0x00, 0x05, 0x01],
        Kind::Sparse(&[(0, "Main L&R"), (8, "Assign L&R")]),
    ),
    p("Click Volume", "Sequencer", [0x00, 0x05, 0x02], PLAIN),
    p("Click Type", "Sequencer", [0x00, 0x05, 0x03], Kind::Number),
    p(
        "Click Beat",
        "Sequencer",
        [0x00, 0x05, 0x04],
        Kind::Names(&["16th", "8th", "4th", "2nd", "Whole"]),
    ),
    p(
        "Recording Count",
        "Sequencer",
        [0x00, 0x05, 0x05],
        Kind::Names(&[
            "Off", "1 meas", "2 meas", "3 meas", "4 meas", "5 meas", "6 meas", "7 meas", "8 meas",
        ]),
    ),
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
    p(
        "Song Event Chase",
        "Sequencer",
        [0x00, 0x05, 0x09],
        Kind::Names(&["Off", "PC", "PC+PB+Ctrl"]),
    ),
    p(
        "MIDI Sync",
        "Sequencer",
        [0x00, 0x05, 0x0B],
        Kind::Names(&["Internal", "MIDI", "A/D In"]),
    ),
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

/// The values a System or Sequencer setting takes, from the Data List;
/// `None` for one whose values aren't all known (Click Output).
pub fn range(param: &Param) -> Option<RangeInclusive<u16>> {
    let [_, block, at] = param.address.0;
    Some(match (block, at) {
        (0x00, 0x00) => 0..=127,
        (0x00, 0x01) => 0x28..=0x58,
        (0x00, 0x02) => 0..=2047,
        (0x00, 0x07) => 0x35..=0x4B,
        (0x00, 0x08) => 0x3D..=0x43,
        (0x00, 0x0D | 0x0F | 0x10) => 0..=3,
        (0x00, 0x11) => 0..=4,
        (0x00, 0x12) => 1..=127,
        (0x00, 0x16) => 0..=0x65,
        (0x00, 0x17 | 0x19) => 0..=0x5F,
        (0x00, 0x1F) => 0..=0x12,
        (0x00, 0x20) => 0..=0x10,
        (0x00, 0x21 | 0x22 | 0x31) => 0..=0x0F,
        (0x00, 0x26 | 0x3B) => 0..=2,
        (0x05, 0x00) => 0..=3,
        (0x05, 0x01) => return None,
        (0x05, 0x02) => 0..=127,
        (0x05, 0x03) => 0..=9,
        (0x05, 0x04) => 0..=4,
        (0x05, 0x05) => 0..=8,
        (0x05, 0x09 | 0x0B) => 0..=2,
        _ => 0..=1,
    })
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
        assert_eq!(tune.bytes(1023), vec![0, 3, 0x0F, 0x0F]);
        assert_eq!(SYSTEM[0].bytes(100), vec![100]);
    }

    #[test]
    fn names_and_ranges() {
        let find = |n: &str| {
            SYSTEM
                .iter()
                .chain(SEQUENCER)
                .find(|p| p.name == n)
                .unwrap()
        };
        assert_eq!(find("Foot Switch CC").show(0), "off");
        assert_eq!(find("Foot Switch CC").show(95), "95");
        assert_eq!(find("Foot Switch CC").show(0x65), "Oct Reset");
        assert_eq!(find("Bulk Interval").show(0x12), "900ms");
        assert_eq!(find("Power On Live Set Bank").show(0x10), "Library 8");
        assert_eq!(find("MIDI I/O Channel").show(0), "1");
        assert_eq!(find("Keyboard Transpose").show(0x35), "-11");
        assert_eq!(range(find("Keyboard Octave")), Some(0x3D..=0x43));
        assert_eq!(range(find("Local Control")), Some(0..=1));
        assert_eq!(range(find("Click Output")), None);
        // Every name a list setting can take is in its list.
        for p in SYSTEM.iter().chain(SEQUENCER) {
            if let (Kind::Names(names), Some(r)) = (p.kind, range(p)) {
                assert_eq!(names.len(), *r.end() as usize + 1, "{}", p.name);
            }
        }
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
