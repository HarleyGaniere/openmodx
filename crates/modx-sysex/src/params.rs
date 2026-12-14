//! Named parameters, as mapped so far.
//!
//! Each was found by moving one control in another editor and reading what
//! it sent through `openmodx relay`, or by matching values the editor
//! showed against a bulk dump of the same Performance. `P` in an address is
//! the Part, 0..F.

use crate::Address;

/// How a parameter's byte turns into what an editor shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 0..=max as is.
    Plain { max: u8 },
    /// 64 is 0; shown as -63..+63.
    Signed,
    /// 64 is centre; shown as L63..C..R63.
    Pan,
    /// A MIDI note, 0 = C-2.
    Note,
    /// 0 off, 1 on.
    Switch,
    /// Two switches in bits 0 and 1.
    Bits2 {
        low: &'static str,
        high: &'static str,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct PartParam {
    pub name: &'static str,
    /// The middle address byte without the Part: `0x00` for `31 0P ..`.
    pub group: u8,
    /// The last address byte.
    pub offset: u8,
    pub kind: Kind,
}

impl PartParam {
    pub fn address(&self, part: u8) -> Address {
        Address::new(0x31, self.group | (part & 0x0F), self.offset)
    }

    /// The value as an editor would show it.
    pub fn show(&self, v: u8) -> String {
        match self.kind {
            Kind::Plain { .. } => v.to_string(),
            Kind::Signed => match v as i16 - 64 {
                0 => "0".into(),
                d => format!("{d:+}"),
            },
            Kind::Pan => match v as i16 - 64 {
                0 => "C".into(),
                d if d < 0 => format!("L{}", -d),
                d => format!("R{d}"),
            },
            Kind::Note => note_name(v),
            Kind::Switch => if v != 0 { "on" } else { "off" }.into(),
            Kind::Bits2 { low, high } => {
                let s = |on: bool| if on { "on" } else { "off" };
                format!("{low} {} {high} {}", s(v & 1 != 0), s(v & 2 != 0))
            }
        }
    }
}

/// C-2 for 0, G8 for 127.
pub fn note_name(n: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", NAMES[n as usize % 12], n as i16 / 12 - 2)
}

/// The Part parameters on the "Performance Parts - General" page of the
/// MODX Performance Editor, in its column order.
pub const PART_GENERAL: &[PartParam] = &[
    PartParam {
        name: "Mute",
        group: 0x00,
        offset: 0x18,
        kind: Kind::Switch,
    },
    PartParam {
        name: "Volume",
        group: 0x00,
        offset: 0x24,
        kind: Kind::Plain { max: 127 },
    },
    PartParam {
        name: "Pan",
        group: 0x00,
        offset: 0x25,
        kind: Kind::Pan,
    },
    PartParam {
        name: "Note Shift",
        group: 0x00,
        offset: 0x2D,
        kind: Kind::Signed,
    },
    PartParam {
        name: "Reverb Send",
        group: 0x00,
        offset: 0x29,
        kind: Kind::Plain { max: 127 },
    },
    PartParam {
        name: "Variation Send",
        group: 0x00,
        offset: 0x2A,
        kind: Kind::Plain { max: 127 },
    },
    PartParam {
        name: "Insertion A/B",
        group: 0x00,
        offset: 0x26,
        kind: Kind::Bits2 {
            low: "A",
            high: "B",
        },
    },
    PartParam {
        name: "Cutoff",
        group: 0x00,
        offset: 0x50,
        kind: Kind::Signed,
    },
    PartParam {
        name: "Resonance",
        group: 0x00,
        offset: 0x51,
        kind: Kind::Signed,
    },
    PartParam {
        name: "Attack",
        group: 0x00,
        offset: 0x46,
        kind: Kind::Signed,
    },
    PartParam {
        name: "Release",
        group: 0x00,
        offset: 0x49,
        kind: Kind::Signed,
    },
    PartParam {
        name: "Note Limit Low",
        group: 0x00,
        offset: 0x1E,
        kind: Kind::Note,
    },
    PartParam {
        name: "Note Limit High",
        group: 0x00,
        offset: 0x1F,
        kind: Kind::Note,
    },
    PartParam {
        name: "Arpeggio",
        group: 0x60,
        offset: 0x00,
        kind: Kind::Switch,
    },
    PartParam {
        name: "Motion Seq",
        group: 0x00,
        offset: 0x74,
        kind: Kind::Switch,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_values_as_the_editor_does() {
        let by = |n: &str| PART_GENERAL.iter().find(|p| p.name == n).unwrap();
        assert_eq!(by("Cutoff").show(104), "+40");
        assert_eq!(by("Pan").show(0x43), "R3");
        assert_eq!(by("Pan").show(64), "C");
        assert_eq!(by("Note Limit Low").show(8), "G#-2");
        assert_eq!(by("Note Limit High").show(127), "G8");
        assert_eq!(by("Note Limit High").show(99), "D#6");
        assert_eq!(by("Insertion A/B").show(2), "A off B on");
        assert_eq!(by("Release").address(3), Address::new(0x31, 0x03, 0x49));
        assert_eq!(by("Arpeggio").address(4), Address::new(0x31, 0x64, 0x00));
    }
}
