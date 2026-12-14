//! Motion Sequencer sequences.
//!
//! Every Motion SEQ lane has 8 sequences, each a 50-byte block with the same
//! layout ([`FIELDS`]). Mapped in the editor's "Super Knob Motion SEQ" window
//! (sequences 1 and 2 of the Super Knob lane, `30 60` and `30 61`). The A/D
//! Input's and the Parts' lanes are inferred from blocks of the same size and
//! default contents: `30 ls` for A/D lane l + 1, sequence s + 1, and `3l sP`
//! (l = 2..5 for lanes 1..4) for Part P.

use crate::params::Kind;
use crate::Address;

/// Whose Motion SEQ lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// The Super Knob's single lane.
    SuperKnob,
    /// A/D Input lane 0..=3 (inferred).
    AdInput(u8),
    /// Part 0..=15, lane 0..=3 (inferred).
    Part { part: u8, lane: u8 },
}

/// One field of a sequence.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    /// The byte within the sequence's block.
    pub offset: u8,
    pub kind: Kind,
    /// Not moved in the editor: follows from its neighbours.
    pub inferred: bool,
}

/// The address of sequence `seq` (0..=7) of `lane`, at the start of its block.
pub fn block(lane: Lane, seq: u8) -> Option<Address> {
    if seq > 7 {
        return None;
    }
    match lane {
        Lane::SuperKnob => Some(Address::new(0x30, 0x60 | seq, 0)),
        Lane::AdInput(l) if l < 4 => Some(Address::new(0x30, (l << 4) | seq, 0)),
        Lane::Part { part, lane } if part < 16 && lane < 4 => {
            Some(Address::new(0x32 + lane, (seq << 4) | part, 0))
        }
        _ => None,
    }
}

/// The address of `field` in sequence `seq` of `lane`.
pub fn address(lane: Lane, seq: u8, field: &Field) -> Option<Address> {
    block(lane, seq).map(|a| Address::new(a.high(), a.mid(), field.offset))
}

/// The fields of a sequence. Total Steps is the number of steps less one.
/// Step curves are 0 for A, 1 for B.
pub const FIELDS: &[Field] = &[
    Field {
        name: "Amp",
        offset: 0x00,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Smooth",
        offset: 0x01,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Total Steps",
        offset: 0x02,
        kind: Kind::Plain { max: 15 },
        inferred: false,
    },
    Field {
        name: "Polarity Bi",
        offset: 0x03,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 1 Level",
        offset: 0x04,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 2 Level",
        offset: 0x05,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 3 Level",
        offset: 0x06,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 4 Level",
        offset: 0x07,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 5 Level",
        offset: 0x08,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 6 Level",
        offset: 0x09,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 7 Level",
        offset: 0x0A,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 8 Level",
        offset: 0x0B,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 9 Level",
        offset: 0x0C,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 10 Level",
        offset: 0x0D,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 11 Level",
        offset: 0x0E,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 12 Level",
        offset: 0x0F,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 13 Level",
        offset: 0x10,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 14 Level",
        offset: 0x11,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 15 Level",
        offset: 0x12,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 16 Level",
        offset: 0x13,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Step 1 Curve B",
        offset: 0x14,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 2 Curve B",
        offset: 0x15,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 3 Curve B",
        offset: 0x16,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 4 Curve B",
        offset: 0x17,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 5 Curve B",
        offset: 0x18,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 6 Curve B",
        offset: 0x19,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 7 Curve B",
        offset: 0x1A,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 8 Curve B",
        offset: 0x1B,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 9 Curve B",
        offset: 0x1C,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 10 Curve B",
        offset: 0x1D,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 11 Curve B",
        offset: 0x1E,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 12 Curve B",
        offset: 0x1F,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 13 Curve B",
        offset: 0x20,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 14 Curve B",
        offset: 0x21,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 15 Curve B",
        offset: 0x22,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Step 16 Curve B",
        offset: 0x23,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Pulse A Bank",
        offset: 0x24,
        kind: Kind::List,
        inferred: true,
    },
    Field {
        name: "Pulse A Curve",
        offset: 0x25,
        kind: Kind::List,
        inferred: false,
    },
    Field {
        name: "Pulse A Param 1",
        offset: 0x26,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Pulse A Param 2",
        offset: 0x27,
        kind: Kind::Plain { max: 127 },
        inferred: true,
    },
    Field {
        name: "Pulse A Param 1 Ctrl",
        offset: 0x28,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Pulse A Param 2 Ctrl",
        offset: 0x29,
        kind: Kind::Switch,
        inferred: true,
    },
    Field {
        name: "Pulse A Reverse",
        offset: 0x2A,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Pulse B Bank",
        offset: 0x2B,
        kind: Kind::List,
        inferred: true,
    },
    Field {
        name: "Pulse B Curve",
        offset: 0x2C,
        kind: Kind::List,
        inferred: false,
    },
    Field {
        name: "Pulse B Param 1",
        offset: 0x2D,
        kind: Kind::Plain { max: 127 },
        inferred: false,
    },
    Field {
        name: "Pulse B Param 2",
        offset: 0x2E,
        kind: Kind::Plain { max: 127 },
        inferred: true,
    },
    Field {
        name: "Pulse B Param 1 Ctrl",
        offset: 0x2F,
        kind: Kind::Switch,
        inferred: false,
    },
    Field {
        name: "Pulse B Param 2 Ctrl",
        offset: 0x30,
        kind: Kind::Switch,
        inferred: true,
    },
    Field {
        name: "Pulse B Reverse",
        offset: 0x31,
        kind: Kind::Switch,
        inferred: true,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn field(n: &str) -> &'static Field {
        FIELDS.iter().find(|f| f.name == n).unwrap()
    }

    #[test]
    fn addresses() {
        let step = field("Step 16 Level");
        assert_eq!(
            address(Lane::SuperKnob, 1, step),
            Some(Address::new(0x30, 0x61, 0x13))
        );
        assert_eq!(
            address(Lane::Part { part: 4, lane: 3 }, 7, field("Pulse B Reverse")),
            Some(Address::new(0x35, 0x74, 0x31))
        );
        assert_eq!(
            address(Lane::AdInput(2), 5, field("Amp")),
            Some(Address::new(0x30, 0x25, 0x00))
        );
        assert_eq!(block(Lane::AdInput(4), 0), None);
        assert_eq!(block(Lane::SuperKnob, 8), None);
    }

    #[test]
    fn fifty_bytes_each_used_once() {
        let mut seen: Vec<u8> = FIELDS.iter().map(|f| f.offset).collect();
        seen.sort();
        assert_eq!(seen, (0..50).collect::<Vec<u8>>());
    }
}
