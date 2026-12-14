//! Named parameters, as mapped so far.
//!
//! Each was found by moving one control in the MODX Performance Editor and
//! reading what it sent through `openmodx relay` (`tools/mapping/`), or by
//! matching values the editor showed against a bulk dump. A few marked
//! "inferred" follow from their neighbours without having been moved.

use crate::Address;

/// How a parameter's bytes turn into what an editor shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 0..=max as is.
    Plain { max: u8 },
    /// 64 is 0; shown as -64..+63.
    Signed,
    /// 64 is centre; shown as L63..C..R63.
    Pan,
    /// A MIDI note, 0 = C-2.
    Note,
    /// 0 off, 1 on.
    Switch,
    /// One bit of a byte of switches: on when set.
    Bit(u8),
    /// Two switches in bits 0 and 1.
    Bits2 {
        low: &'static str,
        high: &'static str,
    },
    /// An entry in a list, counted from 0. The editor's wheel moves these
    /// the other way from numbers: up goes towards 0.
    List,
    /// One byte with `zero` shown as 0, with a sign.
    Offset { zero: u8 },
    /// Two bytes, 7 bits each, high first; `zero` is the value shown as 0
    /// (with a sign), or 0 for a value shown as it is.
    Wide { zero: u16 },
}

impl Kind {
    /// How many bytes the parameter takes.
    pub fn size(self) -> u8 {
        match self {
            Kind::Wide { .. } => 2,
            _ => 1,
        }
    }
}

/// A parameter: where it is and how to show it.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    /// The editor page it's on.
    pub page: &'static str,
    /// The address, with the Part (for Part parameters) left at 0.
    pub address: Address,
    pub kind: Kind,
}

impl Param {
    /// The address for Part `part` (0..F): the Part goes in the low nibble
    /// of the middle byte (FM-X operators keep theirs in the high nibble). Performance parameters ignore it.
    pub fn address(&self, part: u8) -> Address {
        let a = self.address;
        if matches!(a.high(), 0x31 | 0x48 | 0x49) {
            Address::new(a.high(), a.mid() | (part & 0x0F), a.low())
        } else {
            a
        }
    }

    /// The value from its bytes (one, or two for `Wide`).
    pub fn value(&self, bytes: &[u8]) -> Option<u16> {
        match self.kind {
            Kind::Wide { .. } => match bytes {
                [h, l, ..] => Some(((*h as u16) << 7) | *l as u16),
                _ => None,
            },
            _ => bytes.first().map(|&b| b as u16),
        }
    }

    /// The value as an editor would show it.
    pub fn show(&self, v: u16) -> String {
        let signed = |d: i32| {
            if d == 0 {
                "0".to_string()
            } else {
                format!("{d:+}")
            }
        };
        match self.kind {
            Kind::Plain { .. } => v.to_string(),
            Kind::Signed => signed(v as i32 - 64),
            Kind::Pan => match v as i32 - 64 {
                0 => "C".into(),
                d if d < 0 => format!("L{}", -d),
                d => format!("R{d}"),
            },
            Kind::Note => note_name(v as u8),
            Kind::Switch => on_off(v != 0).into(),
            Kind::Bit(b) => on_off(v & (1 << b) != 0).into(),
            Kind::Bits2 { low, high } => {
                format!("{low} {} {high} {}", on_off(v & 1 != 0), on_off(v & 2 != 0))
            }
            Kind::List => format!("#{v}"),
            Kind::Offset { zero } => signed(v as i32 - zero as i32),
            Kind::Wide { zero: 0 } => v.to_string(),
            Kind::Wide { zero } => signed(v as i32 - zero as i32),
        }
    }
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// C-2 for 0, G8 for 127.
pub fn note_name(n: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", NAMES[n as usize % 12], n as i16 / 12 - 2)
}

const fn p(name: &'static str, page: &'static str, a: [u8; 3], kind: Kind) -> Param {
    Param {
        name,
        page,
        address: Address::new(a[0], a[1], a[2]),
        kind,
    }
}

const PLAIN: Kind = Kind::Plain { max: 127 };
const S: Kind = Kind::Signed;
const SW: Kind = Kind::Switch;
const L: Kind = Kind::List;
const W: Kind = Kind::Wide { zero: 0 };
/// Two bytes, 128 shown as 0.
const AW: Kind = Kind::Wide { zero: 128 };

/// Performance parameters: the "Performance Common" panel and the knobs.
pub const PERFORMANCE: &[Param] = &[
    p("Volume", "Common", [0x30, 0x40, 0x38], PLAIN),
    p("Tempo", "Common", [0x30, 0x40, 0x2C], W),
    p("Reverb", "Common", [0x30, 0x41, 0x46], SW),
    p("Variation", "Common", [0x30, 0x42, 0x47], SW),
    p("Master Effect", "Common", [0x30, 0x46, 0x47], SW),
    p("Arpeggio", "Common", [0x30, 0x47, 0x03], SW),
    p("Arpeggio Select", "Common", [0x30, 0x47, 0x00], L),
    p("Motion Seq", "Common", [0x30, 0x48, 0x00], SW),
    p("Motion Seq Select", "Common", [0x30, 0x48, 0x01], L),
    p("Knob 1", "Knobs", [0x30, 0x40, 0x53], PLAIN),
    p("Knob 2", "Knobs", [0x30, 0x40, 0x54], PLAIN),
    p("Knob 3", "Knobs", [0x30, 0x40, 0x55], PLAIN),
    p("Knob 4", "Knobs", [0x30, 0x40, 0x56], PLAIN),
    p("Knob 5", "Knobs", [0x30, 0x40, 0x57], PLAIN),
    p("Knob 6", "Knobs", [0x30, 0x40, 0x58], PLAIN),
    p("Knob 7", "Knobs", [0x30, 0x40, 0x59], PLAIN),
    p("Knob 8", "Knobs", [0x30, 0x40, 0x5A], PLAIN),
    p("Super Knob", "Knobs", [0x30, 0x4B, 0x00], PLAIN),
    // "General" dialog
    p("Pan", "General", [0x30, 0x40, 0x1F], Kind::Pan),
    p("Knob Function", "General", [0x30, 0x40, 0x1C], L),
    p("Slider Function", "General", [0x30, 0x40, 0x1D], L),
    p("Filter Offset Attack", "General", [0x30, 0x40, 0x25], S),
    p("Filter Offset Decay", "General", [0x30, 0x40, 0x26], S),
    p("Filter Offset Release", "General", [0x30, 0x40, 0x28], S),
    p("Filter Offset FEG Depth", "General", [0x30, 0x40, 0x29], S),
    p("Filter Offset Cutoff", "General", [0x30, 0x40, 0x2A], S),
    p("Filter Offset Resonance", "General", [0x30, 0x40, 0x2B], S),
    p("Amp Offset Attack", "General", [0x30, 0x40, 0x21], S),
    p("Amp Offset Decay", "General", [0x30, 0x40, 0x22], S),
    p("Amp Offset Sustain", "General", [0x30, 0x40, 0x23], S),
    p("Amp Offset Release", "General", [0x30, 0x40, 0x24], S),
    p("Portamento", "General", [0x30, 0x40, 0x3A], SW),
    p("Portamento Time Offset", "General", [0x30, 0x40, 0x39], S),
    p("USB Monitor Volume", "General", [0x30, 0x40, 0x3B], PLAIN),
    p("Assign Switch 1 Mode", "General", [0x30, 0x40, 0x3D], L),
    p("Assign Switch 2 Mode", "General", [0x30, 0x40, 0x3E], L),
    p("Motion Seq Hold Mode", "General", [0x30, 0x40, 0x3F], L),
    p("Motion Seq Master Flag", "General", [0x30, 0x40, 0x18], SW),
    p("Arp Gate Time Offset", "General", [0x30, 0x47, 0x07], AW),
    p("Arp Velocity Offset", "General", [0x30, 0x47, 0x09], AW),
    p("Motion Seq Sync Part", "General", [0x30, 0x4B, 0x12], L),
    p("Motion Seq Amplitude", "General", [0x30, 0x48, 0x02], S),
    p("Motion Seq Shape", "General", [0x30, 0x48, 0x03], S),
    p("Motion Seq Smooth", "General", [0x30, 0x48, 0x04], S),
    p("Motion Seq Random", "General", [0x30, 0x48, 0x05], PLAIN),
    // "Effects Settings" dialog. Side Chain: 7F is off.
    p("Reverb Return", "Effects", [0x30, 0x41, 0x44], PLAIN),
    p("Reverb Pan", "Effects", [0x30, 0x41, 0x45], Kind::Pan),
    p("Variation Return", "Effects", [0x30, 0x42, 0x44], PLAIN),
    p("Variation Pan", "Effects", [0x30, 0x42, 0x45], Kind::Pan),
    p(
        "Variation Send To Reverb",
        "Effects",
        [0x30, 0x42, 0x46],
        PLAIN,
    ),
    p("Variation Side Chain", "Effects", [0x30, 0x42, 0x43], L),
    p("Master Effect Side Chain", "Effects", [0x30, 0x46, 0x43], L),
    // "Master EQ" dialog; frequency and Q are table indexes.
    p("Master EQ", "Master EQ", [0x30, 0x45, 0x14], SW),
    p("Master EQ Low Shape", "Master EQ", [0x30, 0x45, 0x03], L),
    p("Master EQ High Shape", "Master EQ", [0x30, 0x45, 0x13], L),
    p("Master EQ Low Gain", "Master EQ", [0x30, 0x45, 0x00], S),
    p("Master EQ Low Freq", "Master EQ", [0x30, 0x45, 0x01], L),
    p("Master EQ Low Q", "Master EQ", [0x30, 0x45, 0x02], L),
    p("Master EQ Low Mid Gain", "Master EQ", [0x30, 0x45, 0x04], S),
    p("Master EQ Low Mid Freq", "Master EQ", [0x30, 0x45, 0x05], L),
    p("Master EQ Low Mid Q", "Master EQ", [0x30, 0x45, 0x06], L),
    p("Master EQ Mid Gain", "Master EQ", [0x30, 0x45, 0x08], S),
    p("Master EQ Mid Freq", "Master EQ", [0x30, 0x45, 0x09], L),
    p("Master EQ Mid Q", "Master EQ", [0x30, 0x45, 0x0A], L),
    p(
        "Master EQ High Mid Gain",
        "Master EQ",
        [0x30, 0x45, 0x0C],
        S,
    ),
    p(
        "Master EQ High Mid Freq",
        "Master EQ",
        [0x30, 0x45, 0x0D],
        L,
    ),
    p("Master EQ High Mid Q", "Master EQ", [0x30, 0x45, 0x0E], L),
    p("Master EQ High Gain", "Master EQ", [0x30, 0x45, 0x10], S),
    p("Master EQ High Freq", "Master EQ", [0x30, 0x45, 0x11], L),
    p("Master EQ High Q", "Master EQ", [0x30, 0x45, 0x12], L),
    // "Super Knob" dialog. Link n: Enable at 4B 13+(n-1), Range low and
    // high at 4B 01+2(n-1) and 02+2(n-1); links 1, 2 and 8 moved, highs
    // inferred.
    p("Super Knob Glow", "Super Knob", [0x30, 0x4B, 0x11], L),
    p(
        "Super Knob Motion Seq",
        "Super Knob",
        [0x30, 0x4A, 0x00],
        SW,
    ),
    p(
        "Super Knob Motion Seq Random",
        "Super Knob",
        [0x30, 0x4B, 0x1B],
        PLAIN,
    ),
    p(
        "Super Knob Link 1 Enable",
        "Super Knob",
        [0x30, 0x4B, 0x13],
        SW,
    ),
    p(
        "Super Knob Link 1 Range Low",
        "Super Knob",
        [0x30, 0x4B, 0x01],
        S,
    ),
    p(
        "Super Knob Link 1 Range High",
        "Super Knob",
        [0x30, 0x4B, 0x02],
        S,
    ),
    p(
        "Super Knob Link 2 Enable",
        "Super Knob",
        [0x30, 0x4B, 0x14],
        SW,
    ),
    p(
        "Super Knob Link 2 Range Low",
        "Super Knob",
        [0x30, 0x4B, 0x03],
        S,
    ),
    p(
        "Super Knob Link 2 Range High",
        "Super Knob",
        [0x30, 0x4B, 0x04],
        S,
    ),
    p(
        "Super Knob Link 3 Enable",
        "Super Knob",
        [0x30, 0x4B, 0x15],
        SW,
    ),
    p(
        "Super Knob Link 3 Range Low",
        "Super Knob",
        [0x30, 0x4B, 0x05],
        S,
    ),
    p(
        "Super Knob Link 3 Range High",
        "Super Knob",
        [0x30, 0x4B, 0x06],
        S,
    ),
    p(
        "Super Knob Link 4 Enable",
        "Super Knob",
        [0x30, 0x4B, 0x16],
        SW,
    ),
    p(
        "Super Knob Link 4 Range Low",
        "Super Knob",
        [0x30, 0x4B, 0x07],
        S,
    ),
    p(
        "Super Knob Link 4 Range High",
        "Super Knob",
        [0x30, 0x4B, 0x08],
        S,
    ),
    p(
        "Super Knob Link 5 Enable",
        "Super Knob",
        [0x30, 0x4B, 0x17],
        SW,
    ),
    p(
        "Super Knob Link 5 Range Low",
        "Super Knob",
        [0x30, 0x4B, 0x09],
        S,
    ),
    p(
        "Super Knob Link 5 Range High",
        "Super Knob",
        [0x30, 0x4B, 0x0A],
        S,
    ),
    p(
        "Super Knob Link 6 Enable",
        "Super Knob",
        [0x30, 0x4B, 0x18],
        SW,
    ),
    p(
        "Super Knob Link 6 Range Low",
        "Super Knob",
        [0x30, 0x4B, 0x0B],
        S,
    ),
    p(
        "Super Knob Link 6 Range High",
        "Super Knob",
        [0x30, 0x4B, 0x0C],
        S,
    ),
    p(
        "Super Knob Link 7 Enable",
        "Super Knob",
        [0x30, 0x4B, 0x19],
        SW,
    ),
    p(
        "Super Knob Link 7 Range Low",
        "Super Knob",
        [0x30, 0x4B, 0x0D],
        S,
    ),
    p(
        "Super Knob Link 7 Range High",
        "Super Knob",
        [0x30, 0x4B, 0x0E],
        S,
    ),
    p(
        "Super Knob Link 8 Enable",
        "Super Knob",
        [0x30, 0x4B, 0x1A],
        SW,
    ),
    p(
        "Super Knob Link 8 Range Low",
        "Super Knob",
        [0x30, 0x4B, 0x0F],
        S,
    ),
    p(
        "Super Knob Link 8 Range High",
        "Super Knob",
        [0x30, 0x4B, 0x10],
        S,
    ),
    // "Inputs Settings" dialog: Digital in 30 4F, A/D in 30 4E. Output 00 is
    // Main L&R; the sends only act on Main L&R.
    p("Digital Input Mode", "Inputs", [0x30, 0x4F, 0x00], L),
    p("Digital Input Volume", "Inputs", [0x30, 0x4F, 0x01], PLAIN),
    p("Digital Input Pan", "Inputs", [0x30, 0x4F, 0x02], Kind::Pan),
    p(
        "Digital Input Reverb Send",
        "Inputs",
        [0x30, 0x4F, 0x03],
        PLAIN,
    ),
    p("Digital Input Output", "Inputs", [0x30, 0x4F, 0x16], L),
    p("A/D Input Mode", "Inputs", [0x30, 0x4E, 0x00], L),
    p("A/D Input Volume", "Inputs", [0x30, 0x4E, 0x01], PLAIN),
    p("A/D Input Pan", "Inputs", [0x30, 0x4E, 0x02], Kind::Pan),
    p("A/D Input Reverb Send", "Inputs", [0x30, 0x4E, 0x03], PLAIN),
    p("A/D Input Output", "Inputs", [0x30, 0x4E, 0x16], L),
    p(
        "Digital Input Variation Send",
        "Inputs",
        [0x30, 0x4F, 0x04],
        PLAIN,
    ),
    p(
        "Digital Input Dry Level",
        "Inputs",
        [0x30, 0x4F, 0x07],
        PLAIN,
    ),
    p(
        "A/D Input Variation Send",
        "Inputs",
        [0x30, 0x4E, 0x04],
        PLAIN,
    ),
    p("A/D Input Dry Level", "Inputs", [0x30, 0x4E, 0x07], PLAIN),
    // "Scenes" dialog, Common and Parts tabs: block 30 4C, 16 bytes a Scene from
    // 0x10 * (n - 1). Scenes 1, 2 and 8 moved; 3..7 inferred.
    p("Scene 1 Arp", "Scenes", [0x30, 0x4C, 0x05], SW),
    p("Scene 1 Motion Seq", "Scenes", [0x30, 0x4C, 0x06], SW),
    p("Scene 1 Super Knob", "Scenes", [0x30, 0x4C, 0x07], SW),
    p(
        "Scene 1 Super Knob Value",
        "Scenes",
        [0x30, 0x4C, 0x0B],
        PLAIN,
    ),
    p("Scene 1 Knob Link", "Scenes", [0x30, 0x4C, 0x0C], SW),
    p("Scene 2 Arp", "Scenes", [0x30, 0x4C, 0x15], SW),
    p("Scene 2 Motion Seq", "Scenes", [0x30, 0x4C, 0x16], SW),
    p("Scene 2 Super Knob", "Scenes", [0x30, 0x4C, 0x17], SW),
    p(
        "Scene 2 Super Knob Value",
        "Scenes",
        [0x30, 0x4C, 0x1B],
        PLAIN,
    ),
    p("Scene 2 Knob Link", "Scenes", [0x30, 0x4C, 0x1C], SW),
    p("Scene 3 Arp", "Scenes", [0x30, 0x4C, 0x25], SW),
    p("Scene 3 Motion Seq", "Scenes", [0x30, 0x4C, 0x26], SW),
    p("Scene 3 Super Knob", "Scenes", [0x30, 0x4C, 0x27], SW),
    p(
        "Scene 3 Super Knob Value",
        "Scenes",
        [0x30, 0x4C, 0x2B],
        PLAIN,
    ),
    p("Scene 3 Knob Link", "Scenes", [0x30, 0x4C, 0x2C], SW),
    p("Scene 4 Arp", "Scenes", [0x30, 0x4C, 0x35], SW),
    p("Scene 4 Motion Seq", "Scenes", [0x30, 0x4C, 0x36], SW),
    p("Scene 4 Super Knob", "Scenes", [0x30, 0x4C, 0x37], SW),
    p(
        "Scene 4 Super Knob Value",
        "Scenes",
        [0x30, 0x4C, 0x3B],
        PLAIN,
    ),
    p("Scene 4 Knob Link", "Scenes", [0x30, 0x4C, 0x3C], SW),
    p("Scene 5 Arp", "Scenes", [0x30, 0x4C, 0x45], SW),
    p("Scene 5 Motion Seq", "Scenes", [0x30, 0x4C, 0x46], SW),
    p("Scene 5 Super Knob", "Scenes", [0x30, 0x4C, 0x47], SW),
    p(
        "Scene 5 Super Knob Value",
        "Scenes",
        [0x30, 0x4C, 0x4B],
        PLAIN,
    ),
    p("Scene 5 Knob Link", "Scenes", [0x30, 0x4C, 0x4C], SW),
    p("Scene 6 Arp", "Scenes", [0x30, 0x4C, 0x55], SW),
    p("Scene 6 Motion Seq", "Scenes", [0x30, 0x4C, 0x56], SW),
    p("Scene 6 Super Knob", "Scenes", [0x30, 0x4C, 0x57], SW),
    p(
        "Scene 6 Super Knob Value",
        "Scenes",
        [0x30, 0x4C, 0x5B],
        PLAIN,
    ),
    p("Scene 6 Knob Link", "Scenes", [0x30, 0x4C, 0x5C], SW),
    p("Scene 7 Arp", "Scenes", [0x30, 0x4C, 0x65], SW),
    p("Scene 7 Motion Seq", "Scenes", [0x30, 0x4C, 0x66], SW),
    p("Scene 7 Super Knob", "Scenes", [0x30, 0x4C, 0x67], SW),
    p(
        "Scene 7 Super Knob Value",
        "Scenes",
        [0x30, 0x4C, 0x6B],
        PLAIN,
    ),
    p("Scene 7 Knob Link", "Scenes", [0x30, 0x4C, 0x6C], SW),
    p("Scene 8 Arp", "Scenes", [0x30, 0x4C, 0x75], SW),
    p("Scene 8 Motion Seq", "Scenes", [0x30, 0x4C, 0x76], SW),
    p("Scene 8 Super Knob", "Scenes", [0x30, 0x4C, 0x77], SW),
    p(
        "Scene 8 Super Knob Value",
        "Scenes",
        [0x30, 0x4C, 0x7B],
        PLAIN,
    ),
    p("Scene 8 Knob Link", "Scenes", [0x30, 0x4C, 0x7C], SW),
    p("Scene 1 Mixing Memory", "Scenes", [0x30, 0x4C, 0x08], SW),
    p("Scene 1 AEG Memory", "Scenes", [0x30, 0x4C, 0x09], SW),
    p("Scene 1 Arp/MS FX Memory", "Scenes", [0x30, 0x4C, 0x0A], SW),
    p(
        "Scene 1 Keyboard Control Memory",
        "Scenes",
        [0x30, 0x4C, 0x0F],
        SW,
    ),
    p("Scene 2 Mixing Memory", "Scenes", [0x30, 0x4C, 0x18], SW),
    p("Scene 2 AEG Memory", "Scenes", [0x30, 0x4C, 0x19], SW),
    p("Scene 2 Arp/MS FX Memory", "Scenes", [0x30, 0x4C, 0x1A], SW),
    p(
        "Scene 2 Keyboard Control Memory",
        "Scenes",
        [0x30, 0x4C, 0x1F],
        SW,
    ),
    p("Scene 3 Mixing Memory", "Scenes", [0x30, 0x4C, 0x28], SW),
    p("Scene 3 AEG Memory", "Scenes", [0x30, 0x4C, 0x29], SW),
    p("Scene 3 Arp/MS FX Memory", "Scenes", [0x30, 0x4C, 0x2A], SW),
    p(
        "Scene 3 Keyboard Control Memory",
        "Scenes",
        [0x30, 0x4C, 0x2F],
        SW,
    ),
    p("Scene 4 Mixing Memory", "Scenes", [0x30, 0x4C, 0x38], SW),
    p("Scene 4 AEG Memory", "Scenes", [0x30, 0x4C, 0x39], SW),
    p("Scene 4 Arp/MS FX Memory", "Scenes", [0x30, 0x4C, 0x3A], SW),
    p(
        "Scene 4 Keyboard Control Memory",
        "Scenes",
        [0x30, 0x4C, 0x3F],
        SW,
    ),
    p("Scene 5 Mixing Memory", "Scenes", [0x30, 0x4C, 0x48], SW),
    p("Scene 5 AEG Memory", "Scenes", [0x30, 0x4C, 0x49], SW),
    p("Scene 5 Arp/MS FX Memory", "Scenes", [0x30, 0x4C, 0x4A], SW),
    p(
        "Scene 5 Keyboard Control Memory",
        "Scenes",
        [0x30, 0x4C, 0x4F],
        SW,
    ),
    p("Scene 6 Mixing Memory", "Scenes", [0x30, 0x4C, 0x58], SW),
    p("Scene 6 AEG Memory", "Scenes", [0x30, 0x4C, 0x59], SW),
    p("Scene 6 Arp/MS FX Memory", "Scenes", [0x30, 0x4C, 0x5A], SW),
    p(
        "Scene 6 Keyboard Control Memory",
        "Scenes",
        [0x30, 0x4C, 0x5F],
        SW,
    ),
    p("Scene 7 Mixing Memory", "Scenes", [0x30, 0x4C, 0x68], SW),
    p("Scene 7 AEG Memory", "Scenes", [0x30, 0x4C, 0x69], SW),
    p("Scene 7 Arp/MS FX Memory", "Scenes", [0x30, 0x4C, 0x6A], SW),
    p(
        "Scene 7 Keyboard Control Memory",
        "Scenes",
        [0x30, 0x4C, 0x6F],
        SW,
    ),
    p("Scene 8 Mixing Memory", "Scenes", [0x30, 0x4C, 0x78], SW),
    p("Scene 8 AEG Memory", "Scenes", [0x30, 0x4C, 0x79], SW),
    p("Scene 8 Arp/MS FX Memory", "Scenes", [0x30, 0x4C, 0x7A], SW),
    p(
        "Scene 8 Keyboard Control Memory",
        "Scenes",
        [0x30, 0x4C, 0x7F],
        SW,
    ),
    p("A/D Input Gain", "Inputs", [0x30, 0x4E, 0x15], S),
    p("A/D Input Motion Seq", "Inputs", [0x30, 0x4E, 0x17], SW),
    p(
        "A/D Input Motion Seq Random",
        "Inputs",
        [0x30, 0x4E, 0x1B],
        PLAIN,
    ),
    p(
        "A/D Input Env Follower Gain",
        "Inputs",
        [0x30, 0x4E, 0x08],
        S,
    ),
    p(
        "A/D Input Env Follower Attack",
        "Inputs",
        [0x30, 0x4E, 0x09],
        PLAIN,
    ),
    p(
        "A/D Input Env Follower Release",
        "Inputs",
        [0x30, 0x4E, 0x0A],
        PLAIN,
    ),
    p(
        "A/D Input Motion Seq Lane 1",
        "Inputs",
        [0x30, 0x49, 0x00],
        SW,
    ),
    p(
        "A/D Input Motion Seq Lane 2",
        "Inputs",
        [0x30, 0x49, 0x10],
        SW,
    ),
    p(
        "A/D Input Motion Seq Lane 3",
        "Inputs",
        [0x30, 0x49, 0x20],
        SW,
    ),
    p(
        "A/D Input Motion Seq Lane 4",
        "Inputs",
        [0x30, 0x49, 0x30],
        SW,
    ),
    // "Performance Control" dialog: Control Sets 1..16, nine bytes each,
    // 1..13 from 30 51 00 and 14..16 from 30 52 00. Only Source and
    // Destination were moved; these are the first two.
    p("Control Set 1 Source", "Control", [0x30, 0x51, 0x00], L),
    p(
        "Control Set 1 Destination",
        "Control",
        [0x30, 0x51, 0x01],
        W,
    ),
    p("Control Set 2 Source", "Control", [0x30, 0x51, 0x09], L),
    p(
        "Control Set 2 Destination",
        "Control",
        [0x30, 0x51, 0x0A],
        W,
    ),
];

/// Part parameters, by the editor's "Performance Parts" pages. Knobs 3..7
/// are inferred from 1, 2 and 8 moved; Velocity Limit High from Low.
pub const PART: &[Param] = &[
    // General
    p("Mute", "General", [0x31, 0x00, 0x18], SW),
    p("Volume", "General", [0x31, 0x00, 0x24], PLAIN),
    p("Pan", "General", [0x31, 0x00, 0x25], Kind::Pan),
    p("Reverb Send", "General", [0x31, 0x00, 0x29], PLAIN),
    p("Variation Send", "General", [0x31, 0x00, 0x2A], PLAIN),
    p("Arpeggio", "General", [0x31, 0x60, 0x00], SW),
    // Modes
    p("Keyboard Control", "Modes", [0x31, 0x00, 0x17], SW),
    p("Mono/Poly", "Modes", [0x31, 0x00, 0x36], L),
    p("Key Assign", "Modes", [0x31, 0x00, 0x35], L),
    p("Portamento", "Modes", [0x31, 0x00, 0x31], SW),
    p("Portamento Time", "Modes", [0x31, 0x00, 0x32], PLAIN),
    p("Portamento Mode", "Modes", [0x31, 0x00, 0x33], L),
    p("Portamento Time Mode", "Modes", [0x31, 0x00, 0x34], L),
    p("Legato Slope", "Modes", [0x31, 0x00, 0x3A], PLAIN),
    p("Element Pan", "Modes", [0x31, 0x00, 0x45], SW),
    p("Output", "Modes", [0x31, 0x00, 0x3F], L),
    // Pitch
    p("Note Shift", "Pitch", [0x31, 0x00, 0x2D], S),
    p(
        "Detune",
        "Pitch",
        [0x31, 0x00, 0x27],
        Kind::Wide { zero: 1024 },
    ),
    p("Pitch Bend Upper", "Pitch", [0x31, 0x00, 0x20], S),
    p("Pitch Bend Lower", "Pitch", [0x31, 0x00, 0x21], S),
    p("Micro Tuning", "Pitch", [0x31, 0x00, 0x37], W),
    p("Micro Tuning Root", "Pitch", [0x31, 0x00, 0x39], L),
    // Filter
    p("Cutoff", "Filter", [0x31, 0x00, 0x50], S),
    p("Resonance", "Filter", [0x31, 0x00, 0x51], S),
    p("Filter EG Attack", "Filter", [0x31, 0x00, 0x4A], S),
    p("Filter EG Decay", "Filter", [0x31, 0x00, 0x4B], S),
    p("Filter EG Sustain", "Filter", [0x31, 0x00, 0x4C], S),
    p("Filter EG Release", "Filter", [0x31, 0x00, 0x4D], S),
    p("Filter EG Depth", "Filter", [0x31, 0x00, 0x4E], S),
    // Amp
    p("Dry Level", "Amp", [0x31, 0x00, 0x2C], PLAIN),
    p("Velocity Depth", "Amp", [0x31, 0x00, 0x22], PLAIN),
    p("Velocity Offset", "Amp", [0x31, 0x00, 0x23], PLAIN),
    p("Amp EG Attack", "Amp", [0x31, 0x00, 0x46], S),
    p("Amp EG Decay", "Amp", [0x31, 0x00, 0x47], S),
    p("Amp EG Sustain", "Amp", [0x31, 0x00, 0x48], S),
    p("Amp EG Release", "Amp", [0x31, 0x00, 0x49], S),
    // Ranges
    p("Note Limit Low", "Ranges", [0x31, 0x00, 0x1E], Kind::Note),
    p("Note Limit High", "Ranges", [0x31, 0x00, 0x1F], Kind::Note),
    p("Velocity Limit Low", "Ranges", [0x31, 0x00, 0x1C], PLAIN),
    p("Velocity Limit High", "Ranges", [0x31, 0x00, 0x1D], PLAIN),
    // 3-band EQ
    p("EQ Low Freq", "3-band EQ", [0x31, 0x00, 0x53], W),
    p("EQ Low Gain", "3-band EQ", [0x31, 0x00, 0x55], S),
    p("EQ Mid Freq", "3-band EQ", [0x31, 0x00, 0x57], W),
    p("EQ Mid Gain", "3-band EQ", [0x31, 0x00, 0x59], S),
    p("EQ Mid Q", "3-band EQ", [0x31, 0x00, 0x5A], PLAIN),
    p("EQ High Freq", "3-band EQ", [0x31, 0x00, 0x5B], W),
    p("EQ High Gain", "3-band EQ", [0x31, 0x00, 0x5D], S),
    // InsFX
    p("Insertion Effects", "InsFX", [0x31, 0x00, 0x19], SW),
    p(
        "Insertion A/B",
        "InsFX",
        [0x31, 0x00, 0x26],
        Kind::Bits2 {
            low: "A",
            high: "B",
        },
    ),
    p("Insertion Connect", "InsFX", [0x31, 0x00, 0x3B], L),
    // 2-band EQ
    p("Output Level", "2-band EQ", [0x31, 0x00, 0x69], S),
    // Control
    p("Part Knob 1", "Control", [0x31, 0x00, 0x6A], PLAIN),
    p("Part Knob 2", "Control", [0x31, 0x00, 0x6B], PLAIN),
    p("Part Knob 3", "Control", [0x31, 0x00, 0x6C], PLAIN),
    p("Part Knob 4", "Control", [0x31, 0x00, 0x6D], PLAIN),
    p("Part Knob 5", "Control", [0x31, 0x00, 0x6E], PLAIN),
    p("Part Knob 6", "Control", [0x31, 0x00, 0x6F], PLAIN),
    p("Part Knob 7", "Control", [0x31, 0x00, 0x70], PLAIN),
    p("Part Knob 8", "Control", [0x31, 0x00, 0x71], PLAIN),
    p("Envelope Follower Gain", "Control", [0x31, 0x00, 0x2E], S),
    p(
        "Envelope Follower Attack",
        "Control",
        [0x31, 0x00, 0x2F],
        PLAIN,
    ),
    p(
        "Envelope Follower Release",
        "Control",
        [0x31, 0x00, 0x30],
        PLAIN,
    ),
    // Motion SEQ
    p("Motion Seq", "Motion SEQ", [0x31, 0x00, 0x74], SW),
    p("Motion Seq Lane 1", "Motion SEQ", [0x31, 0x10, 0x00], SW),
    p("Motion Seq Lane 2", "Motion SEQ", [0x31, 0x10, 0x10], SW),
    // Swing, Unit and Quantize are shared with the arpeggio's Groove page.
    p("Swing", "Motion SEQ", [0x31, 0x00, 0x72], W),
    p("Unit Multiply", "Motion SEQ", [0x31, 0x60, 0x08], L),
    p("Quantize", "Motion SEQ", [0x31, 0x60, 0x10], L),
    p("Motion Seq Amplitude", "Motion SEQ", [0x31, 0x00, 0x75], S),
    p("Motion Seq Shape", "Motion SEQ", [0x31, 0x00, 0x76], S),
    p("Motion Seq Smooth", "Motion SEQ", [0x31, 0x00, 0x77], S),
    p("Motion Seq Random", "Motion SEQ", [0x31, 0x00, 0x78], PLAIN),
    // Arpeggio, block 31 6P: the editor's "Arpeggiator Parts" tab.
    p("Arp Play", "Arp Modes", [0x31, 0x60, 0x03], SW),
    p("Arp Change Timing", "Arp Modes", [0x31, 0x60, 0x0F], L),
    p("Arp Hold", "Arp Modes", [0x31, 0x60, 0x07], L),
    p("Arp Loop", "Arp Modes", [0x31, 0x60, 0x06], SW),
    p("Arp Trigger", "Arp Modes", [0x31, 0x60, 0x20], L),
    p("Arp Key Mode", "Arp Modes", [0x31, 0x60, 0x0D], L),
    p("Arp Velocity Mode", "Arp Modes", [0x31, 0x60, 0x0E], L),
    p("Arp Velocity Rate", "Arp Groove", [0x31, 0x60, 0x12], W),
    p("Arp Gate Time Rate", "Arp Groove", [0x31, 0x60, 0x14], W),
    p("Quantize Strength", "Arp Groove", [0x31, 0x60, 0x11], PLAIN),
    p(
        "Arp Note Limit Low",
        "Arp Ranges",
        [0x31, 0x60, 0x09],
        Kind::Note,
    ),
    p(
        "Arp Note Limit High",
        "Arp Ranges",
        [0x31, 0x60, 0x0A],
        Kind::Note,
    ),
    p(
        "Arp Velocity Limit Low",
        "Arp Ranges",
        [0x31, 0x60, 0x0B],
        PLAIN,
    ),
    p(
        "Arp Velocity Limit High",
        "Arp Ranges",
        [0x31, 0x60, 0x0C],
        PLAIN,
    ),
    p("Arp Random SFX", "Arp Effects", [0x31, 0x60, 0x21], SW),
    p(
        "Arp Random SFX Key On Ctrl",
        "Arp Effects",
        [0x31, 0x60, 0x22],
        SW,
    ),
    p(
        "Arp Random SFX Velocity Offset",
        "Arp Effects",
        [0x31, 0x60, 0x23],
        S,
    ),
    p(
        "Arp Accent Velocity Threshold",
        "Arp Effects",
        [0x31, 0x60, 0x1C],
        PLAIN,
    ),
    p(
        "Arp Accent Start Quantize",
        "Arp Effects",
        [0x31, 0x60, 0x1D],
        SW,
    ),
    p("Arp Octave Range", "Arp Output", [0x31, 0x60, 0x1E], S),
    p("Arp Unit Octave", "Arp Output", [0x31, 0x60, 0x1F], S),
    // Per Arp 1..8 slot; 3..8 inferred from 1 and 2 moved.
    p(
        "Arp 1 Velocity Offset",
        "Arp Select",
        [0x31, 0x60, 0x24],
        AW,
    ),
    p(
        "Arp 1 Gate Time Offset",
        "Arp Select",
        [0x31, 0x60, 0x26],
        AW,
    ),
    p(
        "Arp 2 Velocity Offset",
        "Arp Select",
        [0x31, 0x60, 0x28],
        AW,
    ),
    p(
        "Arp 2 Gate Time Offset",
        "Arp Select",
        [0x31, 0x60, 0x2A],
        AW,
    ),
    p(
        "Arp 3 Velocity Offset",
        "Arp Select",
        [0x31, 0x60, 0x2C],
        AW,
    ),
    p(
        "Arp 3 Gate Time Offset",
        "Arp Select",
        [0x31, 0x60, 0x2E],
        AW,
    ),
    p(
        "Arp 4 Velocity Offset",
        "Arp Select",
        [0x31, 0x60, 0x30],
        AW,
    ),
    p(
        "Arp 4 Gate Time Offset",
        "Arp Select",
        [0x31, 0x60, 0x32],
        AW,
    ),
    p(
        "Arp 5 Velocity Offset",
        "Arp Select",
        [0x31, 0x60, 0x34],
        AW,
    ),
    p(
        "Arp 5 Gate Time Offset",
        "Arp Select",
        [0x31, 0x60, 0x36],
        AW,
    ),
    p(
        "Arp 6 Velocity Offset",
        "Arp Select",
        [0x31, 0x60, 0x38],
        AW,
    ),
    p(
        "Arp 6 Gate Time Offset",
        "Arp Select",
        [0x31, 0x60, 0x3A],
        AW,
    ),
    p(
        "Arp 7 Velocity Offset",
        "Arp Select",
        [0x31, 0x60, 0x3C],
        AW,
    ),
    p(
        "Arp 7 Gate Time Offset",
        "Arp Select",
        [0x31, 0x60, 0x3E],
        AW,
    ),
    p(
        "Arp 8 Velocity Offset",
        "Arp Select",
        [0x31, 0x60, 0x40],
        AW,
    ),
    p(
        "Arp 8 Gate Time Offset",
        "Arp Select",
        [0x31, 0x60, 0x42],
        AW,
    ),
    // "Zones" dialog, General tab: block 31 5P, Zone n = Part n. Zones 1
    // and 2 moved; Key High inferred.
    p("Zone Use", "Zones", [0x31, 0x50, 0x00], SW),
    p("Zone Channel", "Zones", [0x31, 0x50, 0x01], L),
    p("Zone Octave", "Zones", [0x31, 0x50, 0x02], S),
    p("Zone Semitone", "Zones", [0x31, 0x50, 0x03], S),
    p("Zone Key Low", "Zones", [0x31, 0x50, 0x04], Kind::Note),
    p("Zone Key High", "Zones", [0x31, 0x50, 0x05], Kind::Note),
    p("Zone Internal", "Zones", [0x31, 0x50, 0x06], SW),
    p("Zone Volume", "Zones", [0x31, 0x50, 0x07], PLAIN),
    p("Zone Pan", "Zones", [0x31, 0x50, 0x08], Kind::Pan),
    p("Zone Bank MSB", "Zones", [0x31, 0x50, 0x09], PLAIN),
    p("Zone Bank LSB", "Zones", [0x31, 0x50, 0x0A], PLAIN),
    p("Zone Program", "Zones", [0x31, 0x50, 0x0B], PLAIN),
    // Part LFO, block 31 4P (the FM-X Editor's "Part LFO" dialog)
    p("Part LFO Wave", "Part LFO", [0x31, 0x40, 0x01], L),
    p("Part LFO Phase", "Part LFO", [0x31, 0x40, 0x00], L),
    p("Part LFO Tempo Sync", "Part LFO", [0x31, 0x40, 0x04], SW),
    p("Part LFO Speed", "Part LFO", [0x31, 0x40, 0x02], PLAIN),
    p("Part LFO Delay Time", "Part LFO", [0x31, 0x40, 0x05], PLAIN),
    p(
        "Part LFO Fade In Time",
        "Part LFO",
        [0x31, 0x40, 0x06],
        PLAIN,
    ),
    p("Part LFO Hold Time", "Part LFO", [0x31, 0x40, 0x07], PLAIN),
    p(
        "Part LFO Fade Out Time",
        "Part LFO",
        [0x31, 0x40, 0x08],
        PLAIN,
    ),
    p("Part LFO Key On Reset", "Part LFO", [0x31, 0x40, 0x09], L),
    p("Part LFO Play Mode", "Part LFO", [0x31, 0x40, 0x0A], L),
    p(
        "Part LFO Random Speed",
        "Part LFO",
        [0x31, 0x40, 0x26],
        PLAIN,
    ),
    p(
        "Part LFO Box 1 Destination",
        "Part LFO",
        [0x31, 0x40, 0x0B],
        L,
    ),
    p(
        "Part LFO Box 1 Depth",
        "Part LFO",
        [0x31, 0x40, 0x0C],
        PLAIN,
    ),
    p(
        "Part LFO Box 2 Destination",
        "Part LFO",
        [0x31, 0x40, 0x0E],
        L,
    ),
    p(
        "Part LFO Box 2 Depth",
        "Part LFO",
        [0x31, 0x40, 0x0F],
        PLAIN,
    ),
    p(
        "Part LFO Box 3 Destination",
        "Part LFO",
        [0x31, 0x40, 0x11],
        L,
    ),
    p(
        "Part LFO Box 3 Depth",
        "Part LFO",
        [0x31, 0x40, 0x12],
        PLAIN,
    ),
    // Zones dialog, Transmit tab: switches in bits of 31 5P 0C..10, laid out
    // like the Part's Receive switches. Knobs 3..7 inferred.
    p(
        "Zone Transmit Control Change",
        "Zones",
        [0x31, 0x50, 0x0C],
        Kind::Bit(2),
    ),
    p(
        "Zone Transmit Bank Select",
        "Zones",
        [0x31, 0x50, 0x0C],
        Kind::Bit(3),
    ),
    p(
        "Zone Transmit Program Change",
        "Zones",
        [0x31, 0x50, 0x0C],
        Kind::Bit(4),
    ),
    p(
        "Zone Transmit Aftertouch",
        "Zones",
        [0x31, 0x50, 0x0C],
        Kind::Bit(5),
    ),
    p(
        "Zone Transmit Pitch Bend",
        "Zones",
        [0x31, 0x50, 0x0C],
        Kind::Bit(6),
    ),
    p(
        "Zone Transmit Knob 2",
        "Zones",
        [0x31, 0x50, 0x0D],
        Kind::Bit(0),
    ),
    p(
        "Zone Transmit Knob 3",
        "Zones",
        [0x31, 0x50, 0x0D],
        Kind::Bit(1),
    ),
    p(
        "Zone Transmit Knob 4",
        "Zones",
        [0x31, 0x50, 0x0D],
        Kind::Bit(2),
    ),
    p(
        "Zone Transmit Knob 5",
        "Zones",
        [0x31, 0x50, 0x0D],
        Kind::Bit(3),
    ),
    p(
        "Zone Transmit Knob 6",
        "Zones",
        [0x31, 0x50, 0x0D],
        Kind::Bit(4),
    ),
    p(
        "Zone Transmit Knob 7",
        "Zones",
        [0x31, 0x50, 0x0D],
        Kind::Bit(5),
    ),
    p(
        "Zone Transmit Knob 8",
        "Zones",
        [0x31, 0x50, 0x0D],
        Kind::Bit(6),
    ),
    p(
        "Zone Transmit Volume",
        "Zones",
        [0x31, 0x50, 0x0E],
        Kind::Bit(0),
    ),
    p(
        "Zone Transmit Pan",
        "Zones",
        [0x31, 0x50, 0x0E],
        Kind::Bit(1),
    ),
    p(
        "Zone Transmit Sustain",
        "Zones",
        [0x31, 0x50, 0x0E],
        Kind::Bit(2),
    ),
    p(
        "Zone Transmit Mod Wheel",
        "Zones",
        [0x31, 0x50, 0x0E],
        Kind::Bit(3),
    ),
    p(
        "Zone Transmit Foot Controller 1",
        "Zones",
        [0x31, 0x50, 0x0E],
        Kind::Bit(4),
    ),
    p(
        "Zone Transmit Foot Controller 2",
        "Zones",
        [0x31, 0x50, 0x0E],
        Kind::Bit(5),
    ),
    p(
        "Zone Transmit Knob 1",
        "Zones",
        [0x31, 0x50, 0x0E],
        Kind::Bit(6),
    ),
    p(
        "Zone Transmit Foot Switch",
        "Zones",
        [0x31, 0x50, 0x0F],
        Kind::Bit(4),
    ),
    p(
        "Zone Transmit Assign Switch 1",
        "Zones",
        [0x31, 0x50, 0x10],
        Kind::Bit(3),
    ),
    p(
        "Zone Transmit Assign Switch 2",
        "Zones",
        [0x31, 0x50, 0x10],
        Kind::Bit(4),
    ),
    p(
        "Zone Transmit Motion Seq Hold",
        "Zones",
        [0x31, 0x50, 0x10],
        Kind::Bit(5),
    ),
    p(
        "Zone Transmit Motion Seq Trigger",
        "Zones",
        [0x31, 0x50, 0x10],
        Kind::Bit(6),
    ),
    // Receive: switches packed in bits of 31 0P 40..44.
    p(
        "Receive Bank Select",
        "Receive",
        [0x31, 0x00, 0x40],
        Kind::Bit(3),
    ),
    p(
        "Receive Program Change",
        "Receive",
        [0x31, 0x00, 0x40],
        Kind::Bit(4),
    ),
    p(
        "Receive Control Change",
        "Receive",
        [0x31, 0x00, 0x40],
        Kind::Bit(2),
    ),
    p(
        "Receive Pitch Bend",
        "Receive",
        [0x31, 0x00, 0x40],
        Kind::Bit(6),
    ),
    p(
        "Receive Aftertouch",
        "Receive",
        [0x31, 0x00, 0x40],
        Kind::Bit(5),
    ),
    p(
        "Receive Volume",
        "Receive",
        [0x31, 0x00, 0x42],
        Kind::Bit(0),
    ),
    p("Receive Pan", "Receive", [0x31, 0x00, 0x42], Kind::Bit(1)),
    p(
        "Receive Sustain",
        "Receive",
        [0x31, 0x00, 0x42],
        Kind::Bit(2),
    ),
    p(
        "Receive Mod Wheel",
        "Receive",
        [0x31, 0x00, 0x42],
        Kind::Bit(3),
    ),
    p(
        "Receive Foot Controller 1",
        "Receive",
        [0x31, 0x00, 0x42],
        Kind::Bit(4),
    ),
    p(
        "Receive Foot Controller 2",
        "Receive",
        [0x31, 0x00, 0x42],
        Kind::Bit(5),
    ),
    p(
        "Receive Knob 1",
        "Receive",
        [0x31, 0x00, 0x42],
        Kind::Bit(6),
    ),
    p(
        "Receive Knob 2",
        "Receive",
        [0x31, 0x00, 0x41],
        Kind::Bit(0),
    ),
    p(
        "Receive Knob 3",
        "Receive",
        [0x31, 0x00, 0x41],
        Kind::Bit(1),
    ),
    p(
        "Receive Knob 4",
        "Receive",
        [0x31, 0x00, 0x41],
        Kind::Bit(2),
    ),
    p(
        "Receive Knob 5",
        "Receive",
        [0x31, 0x00, 0x41],
        Kind::Bit(3),
    ),
    p(
        "Receive Knob 6",
        "Receive",
        [0x31, 0x00, 0x41],
        Kind::Bit(4),
    ),
    p(
        "Receive Knob 7",
        "Receive",
        [0x31, 0x00, 0x41],
        Kind::Bit(5),
    ),
    p(
        "Receive Knob 8",
        "Receive",
        [0x31, 0x00, 0x41],
        Kind::Bit(6),
    ),
    p(
        "Receive Foot Switch",
        "Receive",
        [0x31, 0x00, 0x43],
        Kind::Bit(4),
    ),
    p(
        "Receive Breath",
        "Receive",
        [0x31, 0x00, 0x43],
        Kind::Bit(5),
    ),
    p(
        "Receive Ribbon",
        "Receive",
        [0x31, 0x00, 0x43],
        Kind::Bit(6),
    ),
    p(
        "Receive Assign Switch 1",
        "Receive",
        [0x31, 0x00, 0x44],
        Kind::Bit(3),
    ),
    p(
        "Receive Assign Switch 2",
        "Receive",
        [0x31, 0x00, 0x44],
        Kind::Bit(4),
    ),
    p(
        "Receive Motion Seq Hold",
        "Receive",
        [0x31, 0x00, 0x44],
        Kind::Bit(5),
    ),
    p(
        "Receive Motion Seq Trigger",
        "Receive",
        [0x31, 0x00, 0x44],
        Kind::Bit(6),
    ),
];

/// FM-X Part parameters, in block `48 0P`, by the editor's FM-X tab. Only an
/// FM-X Part has this block. Mapped on Part 5 of a five-Part Performance.
pub const FMX: &[Param] = &[
    // General
    p("FM-X Algorithm", "FM-X General", [0x48, 0x00, 0x4F], L),
    p("FM-X Feedback", "FM-X General", [0x48, 0x00, 0x50], PLAIN),
    p("FM-X Random Pan", "FM-X General", [0x48, 0x00, 0x00], PLAIN),
    p("FM-X Alternate Pan", "FM-X General", [0x48, 0x00, 0x01], S),
    p("FM-X Scaling Pan", "FM-X General", [0x48, 0x00, 0x02], S),
    p("FM-X Delay Time", "FM-X General", [0x48, 0x00, 0x03], PLAIN),
    p("FM-X Tempo Sync", "FM-X General", [0x48, 0x00, 0x04], SW),
    // Pitch
    p("FM-X PEG Depth", "FM-X Pitch", [0x48, 0x00, 0x45], L),
    p("FM-X Pitch Random", "FM-X Pitch", [0x48, 0x00, 0x07], PLAIN),
    // Filter
    p("FM-X Filter Type", "FM-X Filter", [0x48, 0x00, 0x0B], L),
    p("FM-X Cutoff", "FM-X Filter", [0x48, 0x00, 0x0C], W),
    p("FM-X Resonance", "FM-X Filter", [0x48, 0x00, 0x0F], PLAIN),
    p("FM-X HPF Cutoff", "FM-X Filter", [0x48, 0x00, 0x11], W),
    p("FM-X Filter Gain", "FM-X Filter", [0x48, 0x00, 0x15], W),
    p("FM-X FEG Depth", "FM-X Filter", [0x48, 0x00, 0x26], S),
    // 2nd LFO
    p("FM-X LFO Wave", "FM-X 2nd LFO", [0x48, 0x00, 0x47], L),
    p("FM-X LFO Speed", "FM-X 2nd LFO", [0x48, 0x00, 0x48], PLAIN),
    p("FM-X LFO Phase", "FM-X 2nd LFO", [0x48, 0x00, 0x49], L),
    p("FM-X LFO Delay", "FM-X 2nd LFO", [0x48, 0x00, 0x4A], PLAIN),
    p(
        "FM-X LFO Key On Reset",
        "FM-X 2nd LFO",
        [0x48, 0x00, 0x4B],
        SW,
    ),
    p(
        "FM-X LFO Pitch Mod",
        "FM-X 2nd LFO",
        [0x48, 0x00, 0x4C],
        PLAIN,
    ),
    p(
        "FM-X LFO Amp Mod",
        "FM-X 2nd LFO",
        [0x48, 0x00, 0x4D],
        PLAIN,
    ),
    p(
        "FM-X LFO Filter Mod",
        "FM-X 2nd LFO",
        [0x48, 0x00, 0x4E],
        PLAIN,
    ),
    p("FM-X LFO Ext Sync", "FM-X 2nd LFO", [0x48, 0x00, 0x52], SW),
    p("FM-X LFO Ext Speed", "FM-X 2nd LFO", [0x48, 0x00, 0x53], W),
    // Pitch Sensitivity panel. Key Follow: 64 = 0%, one step 3.125%.
    p(
        "FM-X Pitch Velocity Sensitivity",
        "FM-X Pitch",
        [0x48, 0x00, 0x06],
        S,
    ),
    p(
        "FM-X PEG Velocity Sensitivity",
        "FM-X Pitch",
        [0x48, 0x00, 0x44],
        PLAIN,
    ),
    p("FM-X Pitch Key Follow", "FM-X Pitch", [0x48, 0x00, 0x08], S),
    p(
        "FM-X Pitch Key Follow Center",
        "FM-X Pitch",
        [0x48, 0x00, 0x09],
        Kind::Note,
    ),
    p(
        "FM-X PEG Time Key Follow",
        "FM-X Pitch",
        [0x48, 0x00, 0x46],
        PLAIN,
    ),
    // Filter Sensitivity panel
    p(
        "FM-X Cutoff Velocity Sensitivity",
        "FM-X Filter",
        [0x48, 0x00, 0x0E],
        S,
    ),
    p(
        "FM-X Resonance Velocity Sensitivity",
        "FM-X Filter",
        [0x48, 0x00, 0x10],
        S,
    ),
    p(
        "FM-X Filter Velocity Curve",
        "FM-X Filter",
        [0x48, 0x00, 0x2A],
        L,
    ),
    p(
        "FM-X FEG Time Velocity Destination",
        "FM-X Filter",
        [0x48, 0x00, 0x27],
        L,
    ),
    p(
        "FM-X FEG Time Velocity Sensitivity",
        "FM-X Filter",
        [0x48, 0x00, 0x28],
        S,
    ),
    p(
        "FM-X FEG Level Velocity Sensitivity",
        "FM-X Filter",
        [0x48, 0x00, 0x29],
        S,
    ),
    p(
        "FM-X FEG Time Key Follow",
        "FM-X Filter",
        [0x48, 0x00, 0x2B],
        S,
    ),
    p(
        "FM-X FEG Time Key Follow Center",
        "FM-X Filter",
        [0x48, 0x00, 0x2C],
        Kind::Note,
    ),
    p(
        "FM-X LPF Cutoff Key Follow",
        "FM-X Filter",
        [0x48, 0x00, 0x2D],
        S,
    ),
    p(
        "FM-X HPF Cutoff Key Follow",
        "FM-X Filter",
        [0x48, 0x00, 0x3A],
        S,
    ),
    // Filter Cutoff Scaling panel: four points; offsets two bytes, 128 = 0
    p(
        "FM-X Cutoff Scaling Point 1 Note",
        "FM-X Filter",
        [0x48, 0x00, 0x2E],
        Kind::Note,
    ),
    p(
        "FM-X Cutoff Scaling Point 1 Offset",
        "FM-X Filter",
        [0x48, 0x00, 0x32],
        AW,
    ),
    p(
        "FM-X Cutoff Scaling Point 2 Note",
        "FM-X Filter",
        [0x48, 0x00, 0x2F],
        Kind::Note,
    ),
    p(
        "FM-X Cutoff Scaling Point 2 Offset",
        "FM-X Filter",
        [0x48, 0x00, 0x34],
        AW,
    ),
    p(
        "FM-X Cutoff Scaling Point 3 Note",
        "FM-X Filter",
        [0x48, 0x00, 0x30],
        Kind::Note,
    ),
    p(
        "FM-X Cutoff Scaling Point 3 Offset",
        "FM-X Filter",
        [0x48, 0x00, 0x36],
        AW,
    ),
    p(
        "FM-X Cutoff Scaling Point 4 Note",
        "FM-X Filter",
        [0x48, 0x00, 0x31],
        Kind::Note,
    ),
    p(
        "FM-X Cutoff Scaling Point 4 Offset",
        "FM-X Filter",
        [0x48, 0x00, 0x38],
        AW,
    ),
    // Part pitch envelope (FM-X General dialog); levels 50 = 0
    p(
        "FM-X PEG Hold Level",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x3B],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X PEG Attack Time",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x40],
        PLAIN,
    ),
    p(
        "FM-X PEG Attack Level",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x3C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X PEG Decay 1 Time",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x41],
        PLAIN,
    ),
    p(
        "FM-X PEG Decay 1 Level",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x3D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X PEG Decay 2 Time",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x42],
        PLAIN,
    ),
    p(
        "FM-X PEG Decay 2 Level",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x3E],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X PEG Release Time",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x43],
        PLAIN,
    ),
    p(
        "FM-X PEG Release Level",
        "FM-X Pitch EG",
        [0x48, 0x00, 0x3F],
        Kind::Offset { zero: 50 },
    ),
    // Part filter envelope; levels are two bytes, 128 = 0
    p(
        "FM-X FEG Hold Time",
        "FM-X Filter EG",
        [0x48, 0x00, 0x17],
        PLAIN,
    ),
    p(
        "FM-X FEG Hold Level",
        "FM-X Filter EG",
        [0x48, 0x00, 0x1C],
        AW,
    ),
    p(
        "FM-X FEG Attack Time",
        "FM-X Filter EG",
        [0x48, 0x00, 0x18],
        PLAIN,
    ),
    p(
        "FM-X FEG Attack Level",
        "FM-X Filter EG",
        [0x48, 0x00, 0x1E],
        AW,
    ),
    p(
        "FM-X FEG Decay 1 Time",
        "FM-X Filter EG",
        [0x48, 0x00, 0x19],
        PLAIN,
    ),
    p(
        "FM-X FEG Decay 1 Level",
        "FM-X Filter EG",
        [0x48, 0x00, 0x20],
        AW,
    ),
    p(
        "FM-X FEG Decay 2 Time",
        "FM-X Filter EG",
        [0x48, 0x00, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X FEG Decay 2 Level",
        "FM-X Filter EG",
        [0x48, 0x00, 0x22],
        AW,
    ),
    p(
        "FM-X FEG Release Time",
        "FM-X Filter EG",
        [0x48, 0x00, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X FEG Release Level",
        "FM-X Filter EG",
        [0x48, 0x00, 0x24],
        AW,
    ),
    // Operators, block 49 tP: operator t + 1 in the middle byte's high
    // nibble. Moved on operators 1, 2 and 8; 3..7 follow. Break Point counts
    // from A-1. The EG Hold Level the editor shows is the Release Level.
    p(
        "FM-X Op 1 Key On Reset",
        "FM-X Operator",
        [0x49, 0x00, 0x01],
        SW,
    ),
    p(
        "FM-X Op 1 Freq Mode",
        "FM-X Operator",
        [0x49, 0x00, 0x03],
        L,
    ),
    p(
        "FM-X Op 1 Coarse",
        "FM-X Operator",
        [0x49, 0x00, 0x04],
        PLAIN,
    ),
    p("FM-X Op 1 Fine", "FM-X Operator", [0x49, 0x00, 0x05], PLAIN),
    p(
        "FM-X Op 1 Detune",
        "FM-X Operator",
        [0x49, 0x00, 0x06],
        Kind::Offset { zero: 15 },
    ),
    p(
        "FM-X Op 1 Pitch Key Sensitivity",
        "FM-X Operator",
        [0x49, 0x00, 0x07],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Pitch Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x00, 0x08],
        Kind::Offset { zero: 7 },
    ),
    p("FM-X Op 1 Form", "FM-X Operator", [0x49, 0x00, 0x09], L),
    p(
        "FM-X Op 1 Skirt",
        "FM-X Operator",
        [0x49, 0x00, 0x0A],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Resonance",
        "FM-X Operator",
        [0x49, 0x00, 0x0B],
        PLAIN,
    ),
    p(
        "FM-X Op 1 PEG Initial Level",
        "FM-X Operator",
        [0x49, 0x00, 0x0C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 1 PEG Attack Level",
        "FM-X Operator",
        [0x49, 0x00, 0x0D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 1 PEG Attack Time",
        "FM-X Operator",
        [0x49, 0x00, 0x0E],
        PLAIN,
    ),
    p(
        "FM-X Op 1 PEG Decay Time",
        "FM-X Operator",
        [0x49, 0x00, 0x0F],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Attack Level",
        "FM-X Operator",
        [0x49, 0x00, 0x10],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Decay 1 Level",
        "FM-X Operator",
        [0x49, 0x00, 0x11],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Decay 2 Level",
        "FM-X Operator",
        [0x49, 0x00, 0x12],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Release Level",
        "FM-X Operator",
        [0x49, 0x00, 0x13],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Attack Time",
        "FM-X Operator",
        [0x49, 0x00, 0x14],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Decay 1 Time",
        "FM-X Operator",
        [0x49, 0x00, 0x15],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Decay 2 Time",
        "FM-X Operator",
        [0x49, 0x00, 0x16],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Release Time",
        "FM-X Operator",
        [0x49, 0x00, 0x17],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Hold Time",
        "FM-X Operator",
        [0x49, 0x00, 0x18],
        PLAIN,
    ),
    p(
        "FM-X Op 1 EG Time Key Scaling",
        "FM-X Operator",
        [0x49, 0x00, 0x19],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Level",
        "FM-X Operator",
        [0x49, 0x00, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Break Point",
        "FM-X Operator",
        [0x49, 0x00, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Level Scaling Low Depth",
        "FM-X Operator",
        [0x49, 0x00, 0x1C],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Level Scaling High Depth",
        "FM-X Operator",
        [0x49, 0x00, 0x1D],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Level Scaling Low Curve",
        "FM-X Operator",
        [0x49, 0x00, 0x1E],
        L,
    ),
    p(
        "FM-X Op 1 Level Scaling High Curve",
        "FM-X Operator",
        [0x49, 0x00, 0x1F],
        L,
    ),
    p(
        "FM-X Op 1 Level Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x00, 0x20],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 1 Pitch 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x00, 0x21],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Amp 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x00, 0x22],
        PLAIN,
    ),
    p(
        "FM-X Op 1 Pitch Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x00, 0x23],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 1 Amp Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x00, 0x24],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 2 Key On Reset",
        "FM-X Operator",
        [0x49, 0x10, 0x01],
        SW,
    ),
    p(
        "FM-X Op 2 Freq Mode",
        "FM-X Operator",
        [0x49, 0x10, 0x03],
        L,
    ),
    p(
        "FM-X Op 2 Coarse",
        "FM-X Operator",
        [0x49, 0x10, 0x04],
        PLAIN,
    ),
    p("FM-X Op 2 Fine", "FM-X Operator", [0x49, 0x10, 0x05], PLAIN),
    p(
        "FM-X Op 2 Detune",
        "FM-X Operator",
        [0x49, 0x10, 0x06],
        Kind::Offset { zero: 15 },
    ),
    p(
        "FM-X Op 2 Pitch Key Sensitivity",
        "FM-X Operator",
        [0x49, 0x10, 0x07],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Pitch Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x10, 0x08],
        Kind::Offset { zero: 7 },
    ),
    p("FM-X Op 2 Form", "FM-X Operator", [0x49, 0x10, 0x09], L),
    p(
        "FM-X Op 2 Skirt",
        "FM-X Operator",
        [0x49, 0x10, 0x0A],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Resonance",
        "FM-X Operator",
        [0x49, 0x10, 0x0B],
        PLAIN,
    ),
    p(
        "FM-X Op 2 PEG Initial Level",
        "FM-X Operator",
        [0x49, 0x10, 0x0C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 2 PEG Attack Level",
        "FM-X Operator",
        [0x49, 0x10, 0x0D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 2 PEG Attack Time",
        "FM-X Operator",
        [0x49, 0x10, 0x0E],
        PLAIN,
    ),
    p(
        "FM-X Op 2 PEG Decay Time",
        "FM-X Operator",
        [0x49, 0x10, 0x0F],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Attack Level",
        "FM-X Operator",
        [0x49, 0x10, 0x10],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Decay 1 Level",
        "FM-X Operator",
        [0x49, 0x10, 0x11],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Decay 2 Level",
        "FM-X Operator",
        [0x49, 0x10, 0x12],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Release Level",
        "FM-X Operator",
        [0x49, 0x10, 0x13],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Attack Time",
        "FM-X Operator",
        [0x49, 0x10, 0x14],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Decay 1 Time",
        "FM-X Operator",
        [0x49, 0x10, 0x15],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Decay 2 Time",
        "FM-X Operator",
        [0x49, 0x10, 0x16],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Release Time",
        "FM-X Operator",
        [0x49, 0x10, 0x17],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Hold Time",
        "FM-X Operator",
        [0x49, 0x10, 0x18],
        PLAIN,
    ),
    p(
        "FM-X Op 2 EG Time Key Scaling",
        "FM-X Operator",
        [0x49, 0x10, 0x19],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Level",
        "FM-X Operator",
        [0x49, 0x10, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Break Point",
        "FM-X Operator",
        [0x49, 0x10, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Level Scaling Low Depth",
        "FM-X Operator",
        [0x49, 0x10, 0x1C],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Level Scaling High Depth",
        "FM-X Operator",
        [0x49, 0x10, 0x1D],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Level Scaling Low Curve",
        "FM-X Operator",
        [0x49, 0x10, 0x1E],
        L,
    ),
    p(
        "FM-X Op 2 Level Scaling High Curve",
        "FM-X Operator",
        [0x49, 0x10, 0x1F],
        L,
    ),
    p(
        "FM-X Op 2 Level Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x10, 0x20],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 2 Pitch 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x10, 0x21],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Amp 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x10, 0x22],
        PLAIN,
    ),
    p(
        "FM-X Op 2 Pitch Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x10, 0x23],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 2 Amp Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x10, 0x24],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 3 Key On Reset",
        "FM-X Operator",
        [0x49, 0x20, 0x01],
        SW,
    ),
    p(
        "FM-X Op 3 Freq Mode",
        "FM-X Operator",
        [0x49, 0x20, 0x03],
        L,
    ),
    p(
        "FM-X Op 3 Coarse",
        "FM-X Operator",
        [0x49, 0x20, 0x04],
        PLAIN,
    ),
    p("FM-X Op 3 Fine", "FM-X Operator", [0x49, 0x20, 0x05], PLAIN),
    p(
        "FM-X Op 3 Detune",
        "FM-X Operator",
        [0x49, 0x20, 0x06],
        Kind::Offset { zero: 15 },
    ),
    p(
        "FM-X Op 3 Pitch Key Sensitivity",
        "FM-X Operator",
        [0x49, 0x20, 0x07],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Pitch Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x20, 0x08],
        Kind::Offset { zero: 7 },
    ),
    p("FM-X Op 3 Form", "FM-X Operator", [0x49, 0x20, 0x09], L),
    p(
        "FM-X Op 3 Skirt",
        "FM-X Operator",
        [0x49, 0x20, 0x0A],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Resonance",
        "FM-X Operator",
        [0x49, 0x20, 0x0B],
        PLAIN,
    ),
    p(
        "FM-X Op 3 PEG Initial Level",
        "FM-X Operator",
        [0x49, 0x20, 0x0C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 3 PEG Attack Level",
        "FM-X Operator",
        [0x49, 0x20, 0x0D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 3 PEG Attack Time",
        "FM-X Operator",
        [0x49, 0x20, 0x0E],
        PLAIN,
    ),
    p(
        "FM-X Op 3 PEG Decay Time",
        "FM-X Operator",
        [0x49, 0x20, 0x0F],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Attack Level",
        "FM-X Operator",
        [0x49, 0x20, 0x10],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Decay 1 Level",
        "FM-X Operator",
        [0x49, 0x20, 0x11],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Decay 2 Level",
        "FM-X Operator",
        [0x49, 0x20, 0x12],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Release Level",
        "FM-X Operator",
        [0x49, 0x20, 0x13],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Attack Time",
        "FM-X Operator",
        [0x49, 0x20, 0x14],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Decay 1 Time",
        "FM-X Operator",
        [0x49, 0x20, 0x15],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Decay 2 Time",
        "FM-X Operator",
        [0x49, 0x20, 0x16],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Release Time",
        "FM-X Operator",
        [0x49, 0x20, 0x17],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Hold Time",
        "FM-X Operator",
        [0x49, 0x20, 0x18],
        PLAIN,
    ),
    p(
        "FM-X Op 3 EG Time Key Scaling",
        "FM-X Operator",
        [0x49, 0x20, 0x19],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Level",
        "FM-X Operator",
        [0x49, 0x20, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Break Point",
        "FM-X Operator",
        [0x49, 0x20, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Level Scaling Low Depth",
        "FM-X Operator",
        [0x49, 0x20, 0x1C],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Level Scaling High Depth",
        "FM-X Operator",
        [0x49, 0x20, 0x1D],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Level Scaling Low Curve",
        "FM-X Operator",
        [0x49, 0x20, 0x1E],
        L,
    ),
    p(
        "FM-X Op 3 Level Scaling High Curve",
        "FM-X Operator",
        [0x49, 0x20, 0x1F],
        L,
    ),
    p(
        "FM-X Op 3 Level Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x20, 0x20],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 3 Pitch 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x20, 0x21],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Amp 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x20, 0x22],
        PLAIN,
    ),
    p(
        "FM-X Op 3 Pitch Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x20, 0x23],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 3 Amp Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x20, 0x24],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 4 Key On Reset",
        "FM-X Operator",
        [0x49, 0x30, 0x01],
        SW,
    ),
    p(
        "FM-X Op 4 Freq Mode",
        "FM-X Operator",
        [0x49, 0x30, 0x03],
        L,
    ),
    p(
        "FM-X Op 4 Coarse",
        "FM-X Operator",
        [0x49, 0x30, 0x04],
        PLAIN,
    ),
    p("FM-X Op 4 Fine", "FM-X Operator", [0x49, 0x30, 0x05], PLAIN),
    p(
        "FM-X Op 4 Detune",
        "FM-X Operator",
        [0x49, 0x30, 0x06],
        Kind::Offset { zero: 15 },
    ),
    p(
        "FM-X Op 4 Pitch Key Sensitivity",
        "FM-X Operator",
        [0x49, 0x30, 0x07],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Pitch Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x30, 0x08],
        Kind::Offset { zero: 7 },
    ),
    p("FM-X Op 4 Form", "FM-X Operator", [0x49, 0x30, 0x09], L),
    p(
        "FM-X Op 4 Skirt",
        "FM-X Operator",
        [0x49, 0x30, 0x0A],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Resonance",
        "FM-X Operator",
        [0x49, 0x30, 0x0B],
        PLAIN,
    ),
    p(
        "FM-X Op 4 PEG Initial Level",
        "FM-X Operator",
        [0x49, 0x30, 0x0C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 4 PEG Attack Level",
        "FM-X Operator",
        [0x49, 0x30, 0x0D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 4 PEG Attack Time",
        "FM-X Operator",
        [0x49, 0x30, 0x0E],
        PLAIN,
    ),
    p(
        "FM-X Op 4 PEG Decay Time",
        "FM-X Operator",
        [0x49, 0x30, 0x0F],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Attack Level",
        "FM-X Operator",
        [0x49, 0x30, 0x10],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Decay 1 Level",
        "FM-X Operator",
        [0x49, 0x30, 0x11],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Decay 2 Level",
        "FM-X Operator",
        [0x49, 0x30, 0x12],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Release Level",
        "FM-X Operator",
        [0x49, 0x30, 0x13],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Attack Time",
        "FM-X Operator",
        [0x49, 0x30, 0x14],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Decay 1 Time",
        "FM-X Operator",
        [0x49, 0x30, 0x15],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Decay 2 Time",
        "FM-X Operator",
        [0x49, 0x30, 0x16],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Release Time",
        "FM-X Operator",
        [0x49, 0x30, 0x17],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Hold Time",
        "FM-X Operator",
        [0x49, 0x30, 0x18],
        PLAIN,
    ),
    p(
        "FM-X Op 4 EG Time Key Scaling",
        "FM-X Operator",
        [0x49, 0x30, 0x19],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Level",
        "FM-X Operator",
        [0x49, 0x30, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Break Point",
        "FM-X Operator",
        [0x49, 0x30, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Level Scaling Low Depth",
        "FM-X Operator",
        [0x49, 0x30, 0x1C],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Level Scaling High Depth",
        "FM-X Operator",
        [0x49, 0x30, 0x1D],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Level Scaling Low Curve",
        "FM-X Operator",
        [0x49, 0x30, 0x1E],
        L,
    ),
    p(
        "FM-X Op 4 Level Scaling High Curve",
        "FM-X Operator",
        [0x49, 0x30, 0x1F],
        L,
    ),
    p(
        "FM-X Op 4 Level Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x30, 0x20],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 4 Pitch 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x30, 0x21],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Amp 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x30, 0x22],
        PLAIN,
    ),
    p(
        "FM-X Op 4 Pitch Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x30, 0x23],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 4 Amp Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x30, 0x24],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 5 Key On Reset",
        "FM-X Operator",
        [0x49, 0x40, 0x01],
        SW,
    ),
    p(
        "FM-X Op 5 Freq Mode",
        "FM-X Operator",
        [0x49, 0x40, 0x03],
        L,
    ),
    p(
        "FM-X Op 5 Coarse",
        "FM-X Operator",
        [0x49, 0x40, 0x04],
        PLAIN,
    ),
    p("FM-X Op 5 Fine", "FM-X Operator", [0x49, 0x40, 0x05], PLAIN),
    p(
        "FM-X Op 5 Detune",
        "FM-X Operator",
        [0x49, 0x40, 0x06],
        Kind::Offset { zero: 15 },
    ),
    p(
        "FM-X Op 5 Pitch Key Sensitivity",
        "FM-X Operator",
        [0x49, 0x40, 0x07],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Pitch Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x40, 0x08],
        Kind::Offset { zero: 7 },
    ),
    p("FM-X Op 5 Form", "FM-X Operator", [0x49, 0x40, 0x09], L),
    p(
        "FM-X Op 5 Skirt",
        "FM-X Operator",
        [0x49, 0x40, 0x0A],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Resonance",
        "FM-X Operator",
        [0x49, 0x40, 0x0B],
        PLAIN,
    ),
    p(
        "FM-X Op 5 PEG Initial Level",
        "FM-X Operator",
        [0x49, 0x40, 0x0C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 5 PEG Attack Level",
        "FM-X Operator",
        [0x49, 0x40, 0x0D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 5 PEG Attack Time",
        "FM-X Operator",
        [0x49, 0x40, 0x0E],
        PLAIN,
    ),
    p(
        "FM-X Op 5 PEG Decay Time",
        "FM-X Operator",
        [0x49, 0x40, 0x0F],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Attack Level",
        "FM-X Operator",
        [0x49, 0x40, 0x10],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Decay 1 Level",
        "FM-X Operator",
        [0x49, 0x40, 0x11],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Decay 2 Level",
        "FM-X Operator",
        [0x49, 0x40, 0x12],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Release Level",
        "FM-X Operator",
        [0x49, 0x40, 0x13],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Attack Time",
        "FM-X Operator",
        [0x49, 0x40, 0x14],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Decay 1 Time",
        "FM-X Operator",
        [0x49, 0x40, 0x15],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Decay 2 Time",
        "FM-X Operator",
        [0x49, 0x40, 0x16],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Release Time",
        "FM-X Operator",
        [0x49, 0x40, 0x17],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Hold Time",
        "FM-X Operator",
        [0x49, 0x40, 0x18],
        PLAIN,
    ),
    p(
        "FM-X Op 5 EG Time Key Scaling",
        "FM-X Operator",
        [0x49, 0x40, 0x19],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Level",
        "FM-X Operator",
        [0x49, 0x40, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Break Point",
        "FM-X Operator",
        [0x49, 0x40, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Level Scaling Low Depth",
        "FM-X Operator",
        [0x49, 0x40, 0x1C],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Level Scaling High Depth",
        "FM-X Operator",
        [0x49, 0x40, 0x1D],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Level Scaling Low Curve",
        "FM-X Operator",
        [0x49, 0x40, 0x1E],
        L,
    ),
    p(
        "FM-X Op 5 Level Scaling High Curve",
        "FM-X Operator",
        [0x49, 0x40, 0x1F],
        L,
    ),
    p(
        "FM-X Op 5 Level Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x40, 0x20],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 5 Pitch 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x40, 0x21],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Amp 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x40, 0x22],
        PLAIN,
    ),
    p(
        "FM-X Op 5 Pitch Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x40, 0x23],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 5 Amp Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x40, 0x24],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 6 Key On Reset",
        "FM-X Operator",
        [0x49, 0x50, 0x01],
        SW,
    ),
    p(
        "FM-X Op 6 Freq Mode",
        "FM-X Operator",
        [0x49, 0x50, 0x03],
        L,
    ),
    p(
        "FM-X Op 6 Coarse",
        "FM-X Operator",
        [0x49, 0x50, 0x04],
        PLAIN,
    ),
    p("FM-X Op 6 Fine", "FM-X Operator", [0x49, 0x50, 0x05], PLAIN),
    p(
        "FM-X Op 6 Detune",
        "FM-X Operator",
        [0x49, 0x50, 0x06],
        Kind::Offset { zero: 15 },
    ),
    p(
        "FM-X Op 6 Pitch Key Sensitivity",
        "FM-X Operator",
        [0x49, 0x50, 0x07],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Pitch Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x50, 0x08],
        Kind::Offset { zero: 7 },
    ),
    p("FM-X Op 6 Form", "FM-X Operator", [0x49, 0x50, 0x09], L),
    p(
        "FM-X Op 6 Skirt",
        "FM-X Operator",
        [0x49, 0x50, 0x0A],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Resonance",
        "FM-X Operator",
        [0x49, 0x50, 0x0B],
        PLAIN,
    ),
    p(
        "FM-X Op 6 PEG Initial Level",
        "FM-X Operator",
        [0x49, 0x50, 0x0C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 6 PEG Attack Level",
        "FM-X Operator",
        [0x49, 0x50, 0x0D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 6 PEG Attack Time",
        "FM-X Operator",
        [0x49, 0x50, 0x0E],
        PLAIN,
    ),
    p(
        "FM-X Op 6 PEG Decay Time",
        "FM-X Operator",
        [0x49, 0x50, 0x0F],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Attack Level",
        "FM-X Operator",
        [0x49, 0x50, 0x10],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Decay 1 Level",
        "FM-X Operator",
        [0x49, 0x50, 0x11],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Decay 2 Level",
        "FM-X Operator",
        [0x49, 0x50, 0x12],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Release Level",
        "FM-X Operator",
        [0x49, 0x50, 0x13],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Attack Time",
        "FM-X Operator",
        [0x49, 0x50, 0x14],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Decay 1 Time",
        "FM-X Operator",
        [0x49, 0x50, 0x15],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Decay 2 Time",
        "FM-X Operator",
        [0x49, 0x50, 0x16],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Release Time",
        "FM-X Operator",
        [0x49, 0x50, 0x17],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Hold Time",
        "FM-X Operator",
        [0x49, 0x50, 0x18],
        PLAIN,
    ),
    p(
        "FM-X Op 6 EG Time Key Scaling",
        "FM-X Operator",
        [0x49, 0x50, 0x19],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Level",
        "FM-X Operator",
        [0x49, 0x50, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Break Point",
        "FM-X Operator",
        [0x49, 0x50, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Level Scaling Low Depth",
        "FM-X Operator",
        [0x49, 0x50, 0x1C],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Level Scaling High Depth",
        "FM-X Operator",
        [0x49, 0x50, 0x1D],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Level Scaling Low Curve",
        "FM-X Operator",
        [0x49, 0x50, 0x1E],
        L,
    ),
    p(
        "FM-X Op 6 Level Scaling High Curve",
        "FM-X Operator",
        [0x49, 0x50, 0x1F],
        L,
    ),
    p(
        "FM-X Op 6 Level Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x50, 0x20],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 6 Pitch 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x50, 0x21],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Amp 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x50, 0x22],
        PLAIN,
    ),
    p(
        "FM-X Op 6 Pitch Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x50, 0x23],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 6 Amp Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x50, 0x24],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 7 Key On Reset",
        "FM-X Operator",
        [0x49, 0x60, 0x01],
        SW,
    ),
    p(
        "FM-X Op 7 Freq Mode",
        "FM-X Operator",
        [0x49, 0x60, 0x03],
        L,
    ),
    p(
        "FM-X Op 7 Coarse",
        "FM-X Operator",
        [0x49, 0x60, 0x04],
        PLAIN,
    ),
    p("FM-X Op 7 Fine", "FM-X Operator", [0x49, 0x60, 0x05], PLAIN),
    p(
        "FM-X Op 7 Detune",
        "FM-X Operator",
        [0x49, 0x60, 0x06],
        Kind::Offset { zero: 15 },
    ),
    p(
        "FM-X Op 7 Pitch Key Sensitivity",
        "FM-X Operator",
        [0x49, 0x60, 0x07],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Pitch Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x60, 0x08],
        Kind::Offset { zero: 7 },
    ),
    p("FM-X Op 7 Form", "FM-X Operator", [0x49, 0x60, 0x09], L),
    p(
        "FM-X Op 7 Skirt",
        "FM-X Operator",
        [0x49, 0x60, 0x0A],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Resonance",
        "FM-X Operator",
        [0x49, 0x60, 0x0B],
        PLAIN,
    ),
    p(
        "FM-X Op 7 PEG Initial Level",
        "FM-X Operator",
        [0x49, 0x60, 0x0C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 7 PEG Attack Level",
        "FM-X Operator",
        [0x49, 0x60, 0x0D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 7 PEG Attack Time",
        "FM-X Operator",
        [0x49, 0x60, 0x0E],
        PLAIN,
    ),
    p(
        "FM-X Op 7 PEG Decay Time",
        "FM-X Operator",
        [0x49, 0x60, 0x0F],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Attack Level",
        "FM-X Operator",
        [0x49, 0x60, 0x10],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Decay 1 Level",
        "FM-X Operator",
        [0x49, 0x60, 0x11],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Decay 2 Level",
        "FM-X Operator",
        [0x49, 0x60, 0x12],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Release Level",
        "FM-X Operator",
        [0x49, 0x60, 0x13],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Attack Time",
        "FM-X Operator",
        [0x49, 0x60, 0x14],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Decay 1 Time",
        "FM-X Operator",
        [0x49, 0x60, 0x15],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Decay 2 Time",
        "FM-X Operator",
        [0x49, 0x60, 0x16],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Release Time",
        "FM-X Operator",
        [0x49, 0x60, 0x17],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Hold Time",
        "FM-X Operator",
        [0x49, 0x60, 0x18],
        PLAIN,
    ),
    p(
        "FM-X Op 7 EG Time Key Scaling",
        "FM-X Operator",
        [0x49, 0x60, 0x19],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Level",
        "FM-X Operator",
        [0x49, 0x60, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Break Point",
        "FM-X Operator",
        [0x49, 0x60, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Level Scaling Low Depth",
        "FM-X Operator",
        [0x49, 0x60, 0x1C],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Level Scaling High Depth",
        "FM-X Operator",
        [0x49, 0x60, 0x1D],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Level Scaling Low Curve",
        "FM-X Operator",
        [0x49, 0x60, 0x1E],
        L,
    ),
    p(
        "FM-X Op 7 Level Scaling High Curve",
        "FM-X Operator",
        [0x49, 0x60, 0x1F],
        L,
    ),
    p(
        "FM-X Op 7 Level Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x60, 0x20],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 7 Pitch 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x60, 0x21],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Amp 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x60, 0x22],
        PLAIN,
    ),
    p(
        "FM-X Op 7 Pitch Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x60, 0x23],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 7 Amp Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x60, 0x24],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 8 Key On Reset",
        "FM-X Operator",
        [0x49, 0x70, 0x01],
        SW,
    ),
    p(
        "FM-X Op 8 Freq Mode",
        "FM-X Operator",
        [0x49, 0x70, 0x03],
        L,
    ),
    p(
        "FM-X Op 8 Coarse",
        "FM-X Operator",
        [0x49, 0x70, 0x04],
        PLAIN,
    ),
    p("FM-X Op 8 Fine", "FM-X Operator", [0x49, 0x70, 0x05], PLAIN),
    p(
        "FM-X Op 8 Detune",
        "FM-X Operator",
        [0x49, 0x70, 0x06],
        Kind::Offset { zero: 15 },
    ),
    p(
        "FM-X Op 8 Pitch Key Sensitivity",
        "FM-X Operator",
        [0x49, 0x70, 0x07],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Pitch Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x70, 0x08],
        Kind::Offset { zero: 7 },
    ),
    p("FM-X Op 8 Form", "FM-X Operator", [0x49, 0x70, 0x09], L),
    p(
        "FM-X Op 8 Skirt",
        "FM-X Operator",
        [0x49, 0x70, 0x0A],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Resonance",
        "FM-X Operator",
        [0x49, 0x70, 0x0B],
        PLAIN,
    ),
    p(
        "FM-X Op 8 PEG Initial Level",
        "FM-X Operator",
        [0x49, 0x70, 0x0C],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 8 PEG Attack Level",
        "FM-X Operator",
        [0x49, 0x70, 0x0D],
        Kind::Offset { zero: 50 },
    ),
    p(
        "FM-X Op 8 PEG Attack Time",
        "FM-X Operator",
        [0x49, 0x70, 0x0E],
        PLAIN,
    ),
    p(
        "FM-X Op 8 PEG Decay Time",
        "FM-X Operator",
        [0x49, 0x70, 0x0F],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Attack Level",
        "FM-X Operator",
        [0x49, 0x70, 0x10],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Decay 1 Level",
        "FM-X Operator",
        [0x49, 0x70, 0x11],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Decay 2 Level",
        "FM-X Operator",
        [0x49, 0x70, 0x12],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Release Level",
        "FM-X Operator",
        [0x49, 0x70, 0x13],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Attack Time",
        "FM-X Operator",
        [0x49, 0x70, 0x14],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Decay 1 Time",
        "FM-X Operator",
        [0x49, 0x70, 0x15],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Decay 2 Time",
        "FM-X Operator",
        [0x49, 0x70, 0x16],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Release Time",
        "FM-X Operator",
        [0x49, 0x70, 0x17],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Hold Time",
        "FM-X Operator",
        [0x49, 0x70, 0x18],
        PLAIN,
    ),
    p(
        "FM-X Op 8 EG Time Key Scaling",
        "FM-X Operator",
        [0x49, 0x70, 0x19],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Level",
        "FM-X Operator",
        [0x49, 0x70, 0x1A],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Break Point",
        "FM-X Operator",
        [0x49, 0x70, 0x1B],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Level Scaling Low Depth",
        "FM-X Operator",
        [0x49, 0x70, 0x1C],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Level Scaling High Depth",
        "FM-X Operator",
        [0x49, 0x70, 0x1D],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Level Scaling Low Curve",
        "FM-X Operator",
        [0x49, 0x70, 0x1E],
        L,
    ),
    p(
        "FM-X Op 8 Level Scaling High Curve",
        "FM-X Operator",
        [0x49, 0x70, 0x1F],
        L,
    ),
    p(
        "FM-X Op 8 Level Velocity Sensitivity",
        "FM-X Operator",
        [0x49, 0x70, 0x20],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 8 Pitch 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x70, 0x21],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Amp 2nd LFO Depth",
        "FM-X Operator",
        [0x49, 0x70, 0x22],
        PLAIN,
    ),
    p(
        "FM-X Op 8 Pitch Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x70, 0x23],
        Kind::Offset { zero: 7 },
    ),
    p(
        "FM-X Op 8 Amp Controller Sensitivity",
        "FM-X Operator",
        [0x49, 0x70, 0x24],
        Kind::Offset { zero: 7 },
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn part(n: &str) -> &'static Param {
        PART.iter().find(|p| p.name == n).unwrap()
    }

    #[test]
    fn shows_values_as_the_editor_does() {
        assert_eq!(part("Cutoff").show(104), "+40");
        assert_eq!(part("Pan").show(0x43), "R3");
        assert_eq!(part("Pan").show(64), "C");
        assert_eq!(part("Note Limit Low").show(8), "G#-2");
        assert_eq!(part("Note Limit High").show(127), "G8");
        assert_eq!(part("Note Limit High").show(99), "D#6");
        assert_eq!(part("Insertion A/B").show(2), "A off B on");
        assert_eq!(part("Receive Bank Select").show(0x7C), "on");
        assert_eq!(part("Receive Bank Select").show(0x74), "off");
    }

    #[test]
    fn wide_values() {
        let detune = part("Detune");
        assert_eq!(detune.value(&[0x08, 0x00]), Some(1024));
        assert_eq!(detune.show(1024), "0");
        assert_eq!(detune.show(1025), "+1");
    }

    #[test]
    fn addresses() {
        assert_eq!(
            part("Amp EG Release").address(3),
            Address::new(0x31, 0x03, 0x49)
        );
        assert_eq!(part("Arpeggio").address(4), Address::new(0x31, 0x64, 0x00));
        let volume = PERFORMANCE.iter().find(|p| p.name == "Volume").unwrap();
        assert_eq!(volume.address(5), Address::new(0x30, 0x40, 0x38));
        let level = FMX.iter().find(|p| p.name == "FM-X Op 8 Level").unwrap();
        assert_eq!(level.address(4), Address::new(0x49, 0x74, 0x1A));
        assert_eq!(level.show(85), "85");
        let detune = FMX.iter().find(|p| p.name == "FM-X Op 8 Detune").unwrap();
        assert_eq!(detune.show(21), "+6");
        let algorithm = FMX.iter().find(|p| p.name == "FM-X Algorithm").unwrap();
        assert_eq!(algorithm.address(4), Address::new(0x48, 0x04, 0x4F));
    }

    #[test]
    fn no_two_parameters_share_a_byte_unless_they_are_bits() {
        let mut seen = std::collections::HashSet::new();
        for p in PERFORMANCE.iter().chain(PART).chain(FMX) {
            let key = (p.address, if let Kind::Bit(b) = p.kind { b } else { 99 });
            assert!(seen.insert(key), "{} repeats {}", p.name, p.address);
        }
    }
}
