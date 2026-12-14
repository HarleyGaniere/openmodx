//! Effect types and what each of their parameter slots means.
//!
//! An effect block holds a Type (two bytes, category then type) and 24
//! parameter slots. What a slot means depends on the Type, and for the
//! Reverb block also on the block: the reverb types use their own layout there.
//! The tables come from the Effect Type List and Effect Parameter List of the
//! MODX Data List (firmware 2.50); the slot meanings we moved in the editor
//! match them.
//!
//! `range` is the Data List's text for the shown range and `min`..`max` the
//! raw values it covers. `table` names an Effect Data Assign Table when the
//! raw value is looked up in one (for example Hz or ms), empty when not.

use crate::Address;

/// The effect blocks a Type can be chosen in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Reverb,
    Variation,
    /// A Part's Insertion Effect A or B.
    Insertion,
    /// An A/D Input Insertion Effect.
    AdInsertion,
    Master,
}

impl Block {
    /// The effect block that holds an address, if any.
    pub fn of(a: Address) -> Option<Block> {
        match (a.high(), a.mid()) {
            (0x30, 0x41) => Some(Block::Reverb),
            (0x30, 0x42) => Some(Block::Variation),
            (0x30, 0x43) | (0x30, 0x44) => Some(Block::AdInsertion),
            (0x30, 0x46) => Some(Block::Master),
            (0x31, m) if (0x20..0x40).contains(&m) => Some(Block::Insertion),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Block::Reverb => 0,
            Block::Variation => 1,
            Block::Insertion => 2,
            Block::AdInsertion => 3,
            Block::Master => 4,
        }
    }
}

/// Offset of the Type in an effect block.
pub const TYPE_OFFSET: u8 = 0x00;

/// The slot (1..=24) a parameter offset in an effect block holds.
pub fn slot_number(offset: u8) -> Option<u8> {
    (0x03..=0x31)
        .contains(&offset)
        .then_some(offset)
        .filter(|o| o % 2 == 1)
        .map(|o| (o - 0x03) / 2 + 1)
}

#[derive(Debug)]
pub struct Slot {
    pub n: u8,
    pub name: &'static str,
    pub range: &'static str,
    pub min: u16,
    pub max: u16,
    pub table: &'static str,
}

#[derive(Debug)]
pub struct EffectType {
    pub msb: u8,
    pub lsb: u8,
    /// Short category name, as on the instrument (REV, DLY, ...).
    pub category: &'static str,
    pub name: &'static str,
    /// Takes a side chain or modulator input.
    pub side_chain: bool,
    /// Its number in each block's list, or `None` when the block can't use it.
    pub order: [Option<u8>; 5],
    reverb: &'static [Slot],
    other: &'static [Slot],
}

impl EffectType {
    /// The Type as the two bytes fold into a `Wide` value.
    pub fn value(&self) -> u16 {
        (self.msb as u16) << 7 | self.lsb as u16
    }

    pub fn allowed_in(&self, block: Block) -> bool {
        self.order[block.index()].is_some()
    }

    pub fn slots(&self, block: Block) -> &'static [Slot] {
        match block {
            Block::Reverb if !self.reverb.is_empty() => self.reverb,
            _ => self.other,
        }
    }

    pub fn slot(&self, block: Block, n: u8) -> Option<&'static Slot> {
        self.slots(block).iter().find(|s| s.n == n)
    }
}

/// The Type in a block. Type 00 00 is No Effect in the Reverb and Variation
/// blocks and Thru in the others.
pub fn find(block: Block, value: u16) -> Option<&'static EffectType> {
    let mut found = TYPES.iter().filter(|t| t.value() == value);
    let first = found.next()?;
    Some(match found.find(|t| t.allowed_in(block)) {
        Some(t) if !first.allowed_in(block) => t,
        _ => first,
    })
}

/// What the parameter at an address means, given its block's Type value.
pub fn slot_at(a: Address, type_value: u16) -> Option<&'static Slot> {
    let block = Block::of(a)?;
    find(block, type_value)?.slot(block, slot_number(a.low())?)
}

const fn s(
    n: u8,
    name: &'static str,
    range: &'static str,
    min: u16,
    max: u16,
    table: &'static str,
) -> Slot {
    Slot {
        n,
        name,
        range,
        min,
        max,
        table,
    }
}

#[allow(clippy::too_many_arguments)]
const fn t(
    msb: u8,
    lsb: u8,
    category: &'static str,
    name: &'static str,
    side_chain: bool,
    order: [Option<u8>; 5],
    reverb: &'static [Slot],
    other: &'static [Slot],
) -> EffectType {
    EffectType {
        msb,
        lsb,
        category,
        name,
        side_chain,
        order,
        reverb,
        other,
    }
}

#[rustfmt::skip]
pub const TYPES: &[EffectType] = &[
    t(0x00, 0x00, "---", "NO EFFECT", false, [Some(0), Some(0), None, None, None], &[], &[]),
    t(0x00, 0x00, "---", "THRU", false, [None, None, Some(0), Some(0), Some(0)], &[], &[]),
    t(0x01, 0x03, "REV", "HD HALL", false, [Some(1), None, None, None, None], REV_HD_HALL, &[]),
    t(0x01, 0x00, "REV", "REV-X HALL", false, [Some(2), None, None, None, None], REV_REV_X_HALL, &[]),
    t(0x01, 0x01, "REV", "R3 HALL", false, [Some(3), None, None, None, None], REV_R3_HALL, &[]),
    t(0x01, 0x02, "REV", "SPX HALL", false, [Some(4), Some(1), Some(1), Some(1), None], REV_R3_HALL, FX_SPX_HALL),
    t(0x01, 0x13, "REV", "HD ROOM", false, [Some(5), None, None, None, None], REV_HD_HALL, &[]),
    t(0x01, 0x10, "REV", "REV-X ROOM", false, [Some(6), None, None, None, None], REV_REV_X_HALL, &[]),
    t(0x01, 0x11, "REV", "R3 ROOM", false, [Some(7), None, None, None, None], REV_R3_HALL, &[]),
    t(0x01, 0x12, "REV", "SPX ROOM", false, [Some(8), Some(2), Some(2), Some(2), None], REV_R3_HALL, FX_SPX_HALL),
    t(0x01, 0x21, "REV", "HD PLATE", false, [Some(9), None, None, None, None], REV_HD_PLATE, &[]),
    t(0x01, 0x20, "REV", "R3 PLATE", false, [Some(10), None, None, None, None], REV_R3_HALL, &[]),
    t(0x01, 0x30, "REV", "SPX STAGE", false, [Some(11), Some(3), Some(3), Some(3), None], REV_R3_HALL, FX_SPX_HALL),
    t(0x01, 0x40, "REV", "SPACE SIMULATOR", false, [Some(12), None, None, None, None], REV_SPACE_SIMULATOR, &[]),
    t(0x01, 0x50, "REV", "GATED REVERB", false, [None, Some(4), Some(4), Some(4), None], &[], FX_GATED_REVERB),
    t(0x01, 0x58, "REV", "REVERSE REVERB", false, [None, Some(5), Some(5), Some(5), None], &[], FX_GATED_REVERB),
    t(0x02, 0x00, "DLY", "CROSS DELAY", false, [None, Some(6), Some(6), Some(6), None], &[], FX_CROSS_DELAY),
    t(0x02, 0x10, "DLY", "TEMPO CROSS DELAY", false, [None, Some(7), Some(7), Some(7), None], &[], FX_TEMPO_CROSS_DELAY),
    t(0x02, 0x20, "DLY", "TEMPO DELAY MONO", false, [None, Some(8), Some(8), Some(8), None], &[], FX_TEMPO_DELAY_MONO),
    t(0x02, 0x28, "DLY", "TEMPO DELAY STEREO", false, [None, Some(9), Some(9), Some(9), None], &[], FX_TEMPO_DELAY_STEREO),
    t(0x02, 0x30, "DLY", "CONTROL DELAY", false, [None, Some(10), Some(10), Some(10), None], &[], FX_CONTROL_DELAY),
    t(0x02, 0x40, "DLY", "DELAY LR", false, [None, Some(11), Some(11), Some(11), Some(0)], &[], FX_DELAY_LR),
    t(0x02, 0x50, "DLY", "DELAY LCR", false, [None, Some(12), Some(12), Some(12), None], &[], FX_DELAY_LCR),
    t(0x02, 0x60, "DLY", "ANALOG DELAY RETRO", false, [None, Some(13), Some(13), Some(13), None], &[], FX_ANALOG_DELAY_RETRO),
    t(0x02, 0x68, "DLY", "ANALOG DELAY MODERN", false, [None, Some(14), Some(14), Some(14), None], &[], FX_ANALOG_DELAY_MODERN),
    t(0x03, 0x00, "CHO", "G CHORUS", false, [None, Some(15), Some(15), Some(15), None], &[], FX_G_CHORUS),
    t(0x03, 0x10, "CHO", "2 MODULATOR", false, [None, Some(16), Some(16), Some(16), None], &[], FX_2_MODULATOR),
    t(0x03, 0x20, "CHO", "SPX CHORUS", false, [None, Some(17), Some(17), Some(17), None], &[], FX_SPX_CHORUS),
    t(0x03, 0x30, "CHO", "SYMPHONIC", false, [None, Some(18), Some(18), Some(18), None], &[], FX_SYMPHONIC),
    t(0x03, 0x40, "CHO", "ENSEMBLE DETUNE", false, [None, Some(19), Some(19), Some(19), None], &[], FX_ENSEMBLE_DETUNE),
    t(0x04, 0x00, "FLG", "VCM FLANGER", false, [None, Some(20), Some(20), Some(20), None], &[], FX_VCM_FLANGER),
    t(0x04, 0x10, "FLG", "CLASSIC FLANGER", false, [None, Some(21), Some(21), Some(21), None], &[], FX_CLASSIC_FLANGER),
    t(0x04, 0x20, "FLG", "TEMPO FLANGER", false, [None, Some(22), Some(22), Some(22), None], &[], FX_TEMPO_FLANGER),
    t(0x04, 0x30, "FLG", "DYNAMIC FLANGER", true, [None, Some(23), Some(23), Some(23), None], &[], FX_DYNAMIC_FLANGER),
    t(0x04, 0x08, "FLG", "CONTROL FLANGER", false, [None, Some(24), Some(24), Some(24), None], &[], FX_CONTROL_FLANGER),
    t(0x05, 0x00, "PHA", "VCM PHASER MONO", false, [None, Some(25), Some(25), Some(25), None], &[], FX_VCM_PHASER_MONO),
    t(0x05, 0x10, "PHA", "VCM PHASER STEREO", false, [None, Some(26), Some(26), Some(26), None], &[], FX_VCM_PHASER_STEREO),
    t(0x05, 0x20, "PHA", "TEMPO PHASER", false, [None, Some(27), Some(27), Some(27), None], &[], FX_TEMPO_PHASER),
    t(0x05, 0x30, "PHA", "DYNAMIC PHASER", true, [None, Some(28), Some(28), Some(28), None], &[], FX_DYNAMIC_PHASER),
    t(0x05, 0x18, "PHA", "CONTROL PHASER", false, [None, Some(29), Some(29), Some(29), None], &[], FX_CONTROL_PHASER),
    t(0x06, 0x00, "T&R", "AUTO PAN", false, [None, Some(30), Some(30), Some(30), None], &[], FX_AUTO_PAN),
    t(0x06, 0x10, "T&R", "TREMOLO", false, [None, Some(31), Some(31), Some(31), None], &[], FX_TREMOLO),
    t(0x06, 0x20, "T&R", "ROTARY SPEAKER 1", false, [None, Some(32), Some(32), Some(32), None], &[], FX_ROTARY_SPEAKER_1),
    t(0x06, 0x30, "T&R", "ROTARY SPEAKER 2", false, [None, Some(33), Some(33), Some(33), None], &[], FX_ROTARY_SPEAKER_2),
    t(0x07, 0x00, "DST", "AMP SIMULATOR 1", false, [None, Some(34), Some(34), Some(34), None], &[], FX_AMP_SIMULATOR_1),
    t(0x07, 0x10, "DST", "AMP SIMULATOR 2", false, [None, Some(35), Some(35), Some(35), None], &[], FX_AMP_SIMULATOR_2),
    t(0x07, 0x20, "DST", "COMP DISTORTION", false, [None, Some(36), Some(36), Some(36), None], &[], FX_COMP_DISTORTION),
    t(0x07, 0x30, "DST", "COMP DISTORTION DELAY", false, [None, Some(37), Some(37), Some(37), Some(1)], &[], FX_COMP_DISTORTION_DELAY),
    t(0x07, 0x40, "DST", "US COMBO", false, [None, Some(38), Some(38), Some(38), None], &[], FX_US_COMBO),
    t(0x07, 0x41, "DST", "JAZZ COMBO", false, [None, Some(39), Some(39), Some(39), None], &[], FX_JAZZ_COMBO),
    t(0x07, 0x42, "DST", "US HIGH GAIN", false, [None, Some(40), Some(40), Some(40), None], &[], FX_US_HIGH_GAIN),
    t(0x07, 0x43, "DST", "BRITISH LEAD", false, [None, Some(41), Some(41), Some(41), None], &[], FX_BRITISH_LEAD),
    t(0x07, 0x44, "DST", "MULTI FX", false, [None, Some(42), Some(42), Some(42), None], &[], FX_MULTI_FX),
    t(0x07, 0x45, "DST", "SMALL STEREO", false, [None, Some(43), Some(43), Some(43), None], &[], FX_SMALL_STEREO),
    t(0x07, 0x46, "DST", "BRITISH COMBO", false, [None, Some(44), Some(44), Some(44), None], &[], FX_BRITISH_COMBO),
    t(0x07, 0x47, "DST", "BRITISH LEGEND", false, [None, Some(45), Some(45), Some(45), None], &[], FX_BRITISH_LEGEND),
    t(0x08, 0x00, "CMP", "VCM COMPRESSOR 376", true, [None, Some(46), Some(46), Some(46), Some(2)], &[], FX_VCM_COMPRESSOR_376),
    t(0x08, 0x10, "CMP", "CLASSIC COMPRESSOR", true, [None, Some(47), Some(47), Some(47), None], &[], FX_CLASSIC_COMPRESSOR),
    t(0x08, 0x20, "CMP", "MULTI BAND COMP", true, [None, Some(48), Some(48), Some(48), Some(3)], &[], FX_MULTI_BAND_COMP),
    t(0x08, 0x30, "CMP", "UNI COMP DOWN", true, [None, Some(49), Some(49), Some(49), Some(4)], &[], FX_UNI_COMP_DOWN),
    t(0x08, 0x38, "CMP", "UNI COMP UP", true, [None, Some(50), Some(50), Some(50), Some(5)], &[], FX_UNI_COMP_UP),
    t(0x08, 0x40, "CMP", "PARALLEL COMP", false, [None, Some(51), Some(51), Some(51), Some(6)], &[], FX_PARALLEL_COMP),
    t(0x0A, 0x00, "WAH", "VCM AUTO WAH", false, [None, Some(52), Some(52), Some(52), None], &[], FX_VCM_AUTO_WAH),
    t(0x0A, 0x10, "WAH", "VCM TOUCH WAH", false, [None, Some(53), Some(53), Some(53), None], &[], FX_VCM_TOUCH_WAH),
    t(0x0A, 0x20, "WAH", "VCM PEDAL WAH", false, [None, Some(54), Some(54), Some(54), None], &[], FX_VCM_PEDAL_WAH),
    t(0x0B, 0x00, "L-F", "LO-FI", false, [None, Some(55), Some(55), Some(55), Some(7)], &[], FX_LO_FI),
    t(0x0B, 0x10, "L-F", "NOISY", false, [None, Some(56), Some(56), Some(56), None], &[], FX_NOISY),
    t(0x0B, 0x20, "L-F", "DIGITAL TURNTABLE", false, [None, Some(57), Some(57), Some(57), None], &[], FX_DIGITAL_TURNTABLE),
    t(0x0B, 0x30, "L-F", "BIT CRUSHER", false, [None, Some(58), Some(58), Some(58), Some(8)], &[], FX_BIT_CRUSHER),
    t(0x0C, 0x00, "TEC", "RING MODULATOR", true, [None, Some(59), Some(59), Some(59), Some(9)], &[], FX_RING_MODULATOR),
    t(0x0C, 0x10, "TEC", "DYNAMIC RING MODULATOR", true, [None, Some(60), Some(60), Some(60), None], &[], FX_DYNAMIC_RING_MODULATOR),
    t(0x0C, 0x20, "TEC", "DYNAMIC FILTER", true, [None, Some(61), Some(61), Some(61), Some(10)], &[], FX_DYNAMIC_FILTER),
    t(0x0C, 0x30, "TEC", "AUTO SYNTH", false, [None, Some(62), Some(62), Some(62), None], &[], FX_AUTO_SYNTH),
    t(0x0C, 0x38, "TEC", "SPIRALIZER P", false, [None, Some(63), Some(63), Some(63), Some(11)], &[], FX_SPIRALIZER_P),
    t(0x0C, 0x39, "TEC", "TEMPO SPIRALIZER P", false, [None, Some(64), Some(64), Some(64), Some(12)], &[], FX_TEMPO_SPIRALIZER_P),
    t(0x0C, 0x3A, "TEC", "SPIRALIZER F", false, [None, Some(65), Some(65), Some(65), Some(13)], &[], FX_SPIRALIZER_P),
    t(0x0C, 0x3B, "TEC", "TEMPO SPIRALIZER F", false, [None, Some(66), Some(66), Some(66), Some(14)], &[], FX_TEMPO_SPIRALIZER_P),
    t(0x0C, 0x40, "TEC", "ISOLATOR", false, [None, Some(67), Some(67), Some(67), Some(15)], &[], FX_ISOLATOR),
    t(0x0C, 0x50, "TEC", "SLICE", false, [None, Some(68), Some(68), Some(68), Some(16)], &[], FX_SLICE),
    t(0x0C, 0x60, "TEC", "TECH MODULATION", false, [None, Some(69), Some(69), Some(69), None], &[], FX_TECH_MODULATION),
    t(0x0C, 0x28, "TEC", "CONTROL FILTER", false, [None, Some(70), Some(70), Some(70), None], &[], FX_CONTROL_FILTER),
    t(0x0C, 0x70, "TEC", "VINYL BREAK", false, [None, Some(71), Some(71), None, Some(17)], &[], FX_VINYL_BREAK),
    t(0x0C, 0x78, "TEC", "BEAT REPEAT EVEN", false, [None, Some(72), Some(72), None, Some(18)], &[], FX_BEAT_REPEAT_EVEN),
    t(0x0C, 0x79, "TEC", "BEAT REPEAT TRIPLET", false, [None, Some(73), Some(73), None, Some(19)], &[], FX_BEAT_REPEAT_EVEN),
    t(0x0C, 0x7A, "TEC", "BEAT REPEAT EVEN+TRIPLET", false, [None, Some(74), Some(74), None, Some(20)], &[], FX_BEAT_REPEAT_EVEN),
    t(0x0C, 0x7B, "TEC", "BEAT REPEAT FREE", false, [None, Some(75), Some(75), None, Some(21)], &[], FX_BEAT_REPEAT_EVEN),
    t(0x0D, 0x00, "MSC", "VCM EQ 501", false, [None, Some(76), Some(76), Some(71), None], &[], FX_VCM_EQ_501),
    t(0x0D, 0x08, "MSC", "PRESENCE", false, [None, Some(77), Some(77), Some(72), Some(22)], &[], FX_PRESENCE),
    t(0x0D, 0x10, "MSC", "HARMONIC ENHANCER", false, [None, Some(78), Some(78), Some(73), None], &[], FX_HARMONIC_ENHANCER),
    t(0x0D, 0x18, "MSC", "STEREOPHONIC OPTIMIZER", false, [None, Some(79), Some(79), Some(74), None], &[], FX_STEREOPHONIC_OPTIMIZER),
    t(0x0D, 0x20, "MSC", "TALKING MODULATOR", false, [None, Some(80), Some(80), Some(75), None], &[], FX_TALKING_MODULATOR),
    t(0x0D, 0x28, "MSC", "WAVE FOLDER", false, [None, Some(81), Some(81), Some(76), Some(23)], &[], FX_WAVE_FOLDER),
    t(0x0D, 0x29, "MSC", "VCM MINI FILTER", false, [None, Some(82), Some(82), Some(77), Some(24)], &[], FX_VCM_MINI_FILTER),
    t(0x0D, 0x2A, "MSC", "VCM MINI BOOSTER", false, [None, Some(83), Some(83), Some(78), Some(25)], &[], FX_VCM_MINI_BOOSTER),
    t(0x0D, 0x30, "MSC", "DAMPER RESONANCE", false, [None, Some(84), Some(84), Some(79), None], &[], FX_DAMPER_RESONANCE),
    t(0x0D, 0x40, "MSC", "PITCH CHANGE", false, [None, Some(85), Some(85), Some(80), None], &[], FX_PITCH_CHANGE),
    t(0x0D, 0x50, "MSC", "EARLY REFLECTION", false, [None, Some(86), Some(86), Some(81), None], &[], FX_EARLY_REFLECTION),
    t(0x0D, 0x60, "MSC", "VOCODER", true, [None, Some(87), Some(87), Some(82), None], &[], FX_VOCODER),
    t(0x0D, 0x70, "MSC", "NOISE GATE+COMP+EQ", false, [None, Some(88), Some(88), Some(83), None], &[], FX_NOISE_GATE_COMP_EQ),
];

#[rustfmt::skip]
const REV_HD_HALL: &[Slot] = &[
    s(1, "Reverb Time", "0.3s – 30.0s", 0, 69, "4"),
    s(2, "Room Size", "0–4", 0, 4, ""),
    s(3, "Initial Delay", "0.1ms – 200.0ms", 0, 127, "5"),
    s(4, "High Damp Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(6, "High Ratio", "0.0 – 1.0", 0, 10, ""),
    s(13, "EQ Low Frequency", "22Hz – 1.0kHz", 1, 34, "3"),
    s(14, "EQ Low Gain", "-12dB – 0dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 18.0kHz", 28, 59, "3"),
    s(16, "EQ High Gain", "-12dB – 0dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const REV_REV_X_HALL: &[Slot] = &[
    s(1, "Reverb Time", "0.3s – xy.zs", 0, 69, "23/24"),
    s(2, "Diffusion", "0 – 10", 0, 10, ""),
    s(3, "Initial Delay", "0.1ms – 200.0ms", 0, 127, "5"),
    s(4, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(5, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(6, "Room Size", "0 – 31", 0, 31, ""),
    s(7, "High Ratio", "0.1 – 1.0", 1, 10, ""),
    s(8, "Low Ratio", "0.1 – 1.4", 1, 14, ""),
    s(9, "Decay", "0 – 63", 0, 63, ""),
];

#[rustfmt::skip]
const REV_R3_HALL: &[Slot] = &[
    s(1, "Reverb Time", "0.3s – 30.0s", 0, 69, "4"),
    s(2, "Diffusion", "0 – 10", 0, 10, ""),
    s(3, "Initial Delay", "0.1ms – 200.0ms", 0, 127, "5"),
    s(4, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(5, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(11, "Reverb Delay", "0.1ms – 200.0ms", 0, 127, "5"),
    s(12, "Density", "0–4", 0, 4, ""),
    s(13, "ER/Rev Balance", "E63>R – E=R – E<R63", 1, 127, ""),
    s(14, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(15, "Feedback Level", "-63 – +63", 1, 127, ""),
];

#[rustfmt::skip]
const FX_SPX_HALL: &[Slot] = &[
    s(1, "Reverb Time", "0.3s – 30.0s", 0, 69, "4"),
    s(2, "Diffusion", "0 – 10", 0, 10, ""),
    s(3, "Initial Delay", "0.1ms – 99.3ms", 0, 63, "5"),
    s(4, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(5, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Reverb Delay", "0.1ms – 99.3ms", 0, 63, "5"),
    s(12, "Density", "0–4", 0, 4, ""),
    s(13, "ER/Rev Balance", "E63>R – E=R – E<R63", 1, 127, ""),
    s(14, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(15, "Feedback Level", "-63 – +63", 1, 127, ""),
];

#[rustfmt::skip]
const REV_HD_PLATE: &[Slot] = &[
    s(1, "Reverb Time", "0.3s – 30.0s", 0, 69, "4"),
    s(2, "Plate Type", "0–2", 0, 2, ""),
    s(3, "Initial Delay", "0.1ms – 200.0ms", 0, 127, "5"),
    s(4, "High Damp Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(6, "High Ratio", "0.0 – 1.0", 0, 10, ""),
    s(13, "EQ Low Frequency", "22Hz – 1.0kHz", 1, 34, "3"),
    s(14, "EQ Low Gain", "-12dB – 0dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 18.0kHz", 28, 59, "3"),
    s(16, "EQ High Gain", "-12dB – 0dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const REV_SPACE_SIMULATOR: &[Slot] = &[
    s(1, "Reverb Time", "0.3s – 30.0s", 0, 69, "4"),
    s(2, "Diffusion", "0 – 10", 0, 10, ""),
    s(3, "Initial Delay", "0.1ms – 200.0ms", 0, 127, "5"),
    s(4, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(5, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(6, "Width", "0.5m – 30.2m", 0, 104, "11"),
    s(7, "Height", "0.5m – 30.2m", 0, 104, "11"),
    s(8, "Depth", "0.5m – 30.2m", 0, 104, "11"),
    s(9, "Wall Vary", "0 – 30", 0, 30, ""),
    s(11, "Reverb Delay", "0.1ms – 200.0ms", 0, 127, "5"),
    s(12, "Density", "0–4", 0, 4, ""),
    s(13, "ER/Rev Balance", "E63>R – E=R – E<R63", 1, 127, ""),
    s(14, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(15, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(16, "Space Type", "0–1", 0, 1, ""),
];

#[rustfmt::skip]
const FX_GATED_REVERB: &[Slot] = &[
    s(1, "Type", "Type A, Type B", 0, 1, ""),
    s(2, "Room Size", "0.1 – 20.0", 0, 127, "6"),
    s(3, "Diffusion", "0 – 10", 0, 10, ""),
    s(4, "Initial Delay", "0.1ms – 200ms", 0, 127, "5"),
    s(5, "Feedback Level", "-63 – 0 – +63", 1, 127, ""),
    s(6, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(7, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(10, "Dry/Wet", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Liveness", "0 – 10", 0, 10, ""),
    s(12, "Density", "0–3", 0, 3, ""),
    s(13, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
];

#[rustfmt::skip]
const FX_CROSS_DELAY: &[Slot] = &[
    s(1, "Delay Time L>R", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(2, "Delay Time R>L", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(3, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(4, "Input Select", "L, R, L&R, L-MODE2, R-MODE2", 0, 4, ""),
    s(5, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_TEMPO_CROSS_DELAY: &[Slot] = &[
    s(1, "Delay Time L>R", "32nd/3 – 4thx6", 0, 19, "13"),
    s(2, "Delay Time R>L", "32nd/3 – 4thx6", 0, 19, "13"),
    s(3, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(4, "Input Select", "L, R, L&R, L-MODE2, R-MODE2", 0, 4, ""),
    s(5, "Feedback High Dump", "0.1 – 1.0", 1, 10, ""),
    s(6, "Lag", "-63ms – +63ms", 1, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_TEMPO_DELAY_MONO: &[Slot] = &[
    s(1, "Delay Time", "32nd/3 – 4thx6", 0, 19, "13"),
    s(2, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(3, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(4, "L/R Diffusion", "-63ms – +63ms", 1, 127, ""),
    s(5, "Lag", "-63ms – +63ms", 1, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_TEMPO_DELAY_STEREO: &[Slot] = &[
    s(1, "Delay Time", "32nd/3 – 4thx6", 0, 19, "13"),
    s(2, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(3, "Feedback High Dump", "0.1 – 1.0", 1, 10, ""),
    s(4, "L/R Diffusion", "-63ms – +63ms", 1, 127, ""),
    s(5, "Lag", "-63ms – +63ms", 1, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_CONTROL_DELAY: &[Slot] = &[
    s(1, "Delay Time", "0.1ms – 1486.0ms", 1, 14860, ""),
    s(2, "Delay transition rate", "1 – 48", 1, 48, ""),
    s(3, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(4, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Control Type", "Normal, Scratch", 0, 1, ""),
];

#[rustfmt::skip]
const FX_DELAY_LR: &[Slot] = &[
    s(1, "Delay Time L", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(2, "Delay Time R", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(3, "Feedback Time 1", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(4, "Feedback Time 2", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(5, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(6, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_DELAY_LCR: &[Slot] = &[
    s(1, "Delay Time L", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(2, "Delay Time R", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(3, "Delay Time C", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(4, "Feedback Time", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(5, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(6, "Delay Level C", "0 – 127", 0, 127, ""),
    s(7, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_ANALOG_DELAY_RETRO: &[Slot] = &[
    s(1, "Delay Time", "25ms – 800ms", 0, 127, "41"),
    s(2, "Feedback Level", "0 – 127", 0, 127, ""),
    s(3, "Delay Input Level", "0 – 127", 0, 127, ""),
    s(4, "Type", "Mellow, Dub, Narrow, Soft, Dark", 0, 4, "43"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
];

#[rustfmt::skip]
const FX_ANALOG_DELAY_MODERN: &[Slot] = &[
    s(1, "Delay Time", "50ms – 1.0ms", 0, 127, "42"),
    s(2, "Feedback Level", "0 – 127", 0, 127, ""),
    s(3, "Delay Input Level", "0 – 127", 0, 127, ""),
    s(4, "Type", "Mellow, Dub, Narrow, Soft, Dark", 0, 4, "44"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
];

#[rustfmt::skip]
const FX_G_CHORUS: &[Slot] = &[
    s(1, "LFO Speed", "0.0Hz – 39.70Hz", 0, 127, "1"),
    s(3, "PM Depth", "0 – 127", 0, 127, ""),
    s(4, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(5, "Delay Offset", "0.0ms – 50.0ms", 0, 127, "2"),
    s(10, "Dry / Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(13, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
    s(15, "Input Mode", "Mono, Stereo", 0, 1, ""),
];

#[rustfmt::skip]
const FX_2_MODULATOR: &[Slot] = &[
    s(1, "LFO Speed", "0.0Hz – 39.70Hz", 0, 127, "1"),
    s(2, "AM Depth", "0 – 127", 0, 127, ""),
    s(3, "PM Depth", "0 – 127", 0, 127, ""),
    s(4, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(5, "Delay Offset", "0.0ms – 50.0ms", 0, 127, "2"),
    s(10, "Dry / Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(13, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
    s(15, "Input Mode", "Mono, Stereo", 0, 1, ""),
];

#[rustfmt::skip]
const FX_SPX_CHORUS: &[Slot] = &[
    s(1, "LFO Speed", "0.0Hz – 39.70Hz", 0, 127, "1"),
    s(2, "LFO Depth", "0 – 127", 0, 127, ""),
    s(3, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(4, "Delay Offset", "0.0ms – 50.0ms", 0, 127, "2"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(13, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
    s(15, "Input Mode", "Mono, Stereo", 0, 1, ""),
];

#[rustfmt::skip]
const FX_SYMPHONIC: &[Slot] = &[
    s(1, "LFO Speed", "0.0Hz – 39.70Hz", 0, 127, "1"),
    s(2, "LFO Depth", "0 – 127", 0, 127, ""),
    s(3, "Delay Offset", "0.0ms – 50.0ms", 0, 127, "2"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(13, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
];

#[rustfmt::skip]
const FX_ENSEMBLE_DETUNE: &[Slot] = &[
    s(1, "Detune", "-50cent – +50cent", 14, 114, ""),
    s(2, "Initial Delay Lch", "0.0ms – 50.0ms", 0, 127, "2"),
    s(3, "Initial Delay Rch", "0.0ms – 50.0ms", 0, 127, "2"),
    s(4, "Spread", "0 – 63", 0, 63, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_VCM_FLANGER: &[Slot] = &[
    s(1, "Speed", "0.040Hz – 10.00Hz", 0, 235, "20"),
    s(2, "Manual", "0 – 127", 0, 127, ""),
    s(3, "Depth", "0 – 127", 0, 127, ""),
    s(4, "Feedback", "0 – 127", 0, 127, ""),
    s(5, "Type", "1–3", 0, 2, ""),
    s(6, "Spread", "0 – 127", 0, 127, ""),
    s(7, "Mix", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_CLASSIC_FLANGER: &[Slot] = &[
    s(1, "LFO Speed", "0.0Hz – 39.70Hz", 0, 127, "1"),
    s(2, "LFO Depth", "0 – 127", 0, 127, ""),
    s(3, "LFO Wave", "Triangle, Sine, Random", 0, 2, ""),
    s(4, "Delay Offset", "0.09 – 36.21ms", 0, 139, "18"),
    s(5, "Feedback Level", "-100 – +100%", 0, 200, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(13, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
    s(14, "Modulation Phase", "-180 – +180", 0, 16, "19"),
    s(15, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(16, "Analog Feel", "0 – 10", 0, 10, ""),
];

#[rustfmt::skip]
const FX_TEMPO_FLANGER: &[Slot] = &[
    s(1, "LFO Speed", "16th – 4thx16", 5, 29, "13"),
    s(2, "LFO Depth", "0 – 127", 0, 127, ""),
    s(3, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(4, "Delay Offset", "0.0ms – 50.0ms", 0, 127, "2"),
    s(5, "LFO Phase Reset", "Off (free run), Key On Reset, SEQ Start Reset", 0, 2, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(13, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
    s(14, "LFO Phase Difference", "-180deg – +180deg", 4, 124, ""),
];

#[rustfmt::skip]
const FX_DYNAMIC_FLANGER: &[Slot] = &[
    s(1, "Sensitivity", "0 – 127", 0, 127, ""),
    s(2, "Delay Offset", "0 – 127", 0, 127, ""),
    s(3, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(4, "Attack Time", "0.3ms – 227ms", 0, 127, "15"),
    s(5, "Release Time", "2.6ms – 2171ms", 0, 127, "16"),
    s(6, "Release Curve", "0 – 127", 0, 127, ""),
    s(7, "Direction", "Up, Down", 0, 1, ""),
    s(8, "Dyna Threshold Level", "0 – 127", 0, 127, ""),
    s(9, "Dyna Level Offset", "0 – 127", 0, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(12, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_CONTROL_FLANGER: &[Slot] = &[
    s(1, "Flanger Control", "0 – 127", 0, 127, ""),
    s(2, "Bottom", "0 – 127", 0, 127, ""),
    s(3, "Top", "0 – 127", 0, 127, ""),
    s(4, "Feedback", "0 – 127", 0, 127, ""),
    s(5, "Type", "1–3", 0, 2, ""),
    s(6, "Spread", "0 – 127", 0, 127, ""),
    s(7, "Mix", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_VCM_PHASER_MONO: &[Slot] = &[
    s(1, "Speed", "0.100Hz – 10.00Hz", 0, 252, "21"),
    s(2, "Manual", "0 – 127", 0, 127, ""),
    s(3, "Depth", "0 – 127", 0, 127, ""),
    s(4, "Feedback", "0 – 127", 0, 127, ""),
    s(5, "Stage", "4, 6, 8, 10, 12, 16", 0, 5, ""),
    s(6, "Mode", "1, 2, 3", 0, 2, ""),
    s(7, "Color", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_VCM_PHASER_STEREO: &[Slot] = &[
    s(1, "Speed", "0.100Hz – 10.00Hz", 0, 252, "21"),
    s(2, "Manual", "0 – 127", 0, 127, ""),
    s(3, "Depth", "0 – 127", 0, 127, ""),
    s(4, "Feedback", "0 – 127", 0, 127, ""),
    s(5, "Stage", "4, 6, 8, 10", 0, 3, ""),
    s(6, "Mode", "1, 2", 0, 1, ""),
    s(7, "Color", "0 – 127", 0, 127, ""),
    s(8, "Spread", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_TEMPO_PHASER: &[Slot] = &[
    s(1, "LFO Speed", "16th – 4thx16", 5, 29, "13"),
    s(2, "LFO Depth", "0 – 127", 0, 127, ""),
    s(3, "Phase Shift Offset", "0 – 127", 0, 127, ""),
    s(4, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(5, "LFO Phase Reset", "Off (free run), Key On Reset, SEQ Start Reset", 0, 2, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Stage", "4 – 22", 4, 22, ""),
    s(12, "Diffusion", "Mono, Stereo", 0, 1, ""),
];

#[rustfmt::skip]
const FX_DYNAMIC_PHASER: &[Slot] = &[
    s(1, "Sensitivity", "0 – 127", 0, 127, ""),
    s(2, "Dyna Level Offset", "0 – 127", 0, 127, ""),
    s(3, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(4, "Attack Time", "0.3ms – 227ms", 0, 127, "15"),
    s(5, "Release Time", "2.6ms – 2171ms", 0, 127, "16"),
    s(6, "Release Curve", "0 – 127", 0, 127, ""),
    s(7, "Direction", "up, down", 0, 1, ""),
    s(8, "Dyna Threshold Level", "0 – 127", 0, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Stage", "4, 5, 6", 4, 6, ""),
    s(12, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_CONTROL_PHASER: &[Slot] = &[
    s(1, "Phase Control", "0 – 127", 0, 127, ""),
    s(2, "Bottom", "0 – 127", 0, 127, ""),
    s(3, "Top", "0 – 127", 0, 127, ""),
    s(4, "Feedback", "0 – 127", 0, 127, ""),
    s(5, "Stage", "4, 6, 8, 10", 0, 3, ""),
    s(6, "Mode", "1, 2", 0, 1, ""),
    s(7, "Color", "0 – 127", 0, 127, ""),
    s(8, "Spread", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_AUTO_PAN: &[Slot] = &[
    s(1, "LFO Speed", "0.0Hz – 39.70Hz", 0, 127, "1"),
    s(2, "L/R Depth", "0 – 127", 0, 127, ""),
    s(3, "F/R Depth", "0 – 127", 0, 127, ""),
    s(4, "Pan Direction", "L<>R, L>>R, L<<R, L turn, R turn, L/R", 0, 5, ""),
    s(5, "LFO Wave", "0 – 28", 0, 28, ""),
    s(11, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(13, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
    s(15, "Input Mode", "Mono, Stereo", 0, 1, ""),
];

#[rustfmt::skip]
const FX_TREMOLO: &[Slot] = &[
    s(1, "LFO Speed", "0.0Hz – 39.70Hz", 0, 127, "1"),
    s(2, "AM Depth", "0 – 127", 0, 127, ""),
    s(3, "PM Depth", "0 – 127", 0, 127, ""),
    s(11, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(13, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
    s(14, "LFO Phase difference", "-180deg – +180deg", 4, 124, ""),
    s(15, "Input Mode", "Mono, Stereo", 0, 1, ""),
];

#[rustfmt::skip]
const FX_ROTARY_SPEAKER_1: &[Slot] = &[
    s(1, "Rotor Speed Slow", "0.0Hz – 2.65Hz", 0, 63, "1"),
    s(2, "Horn Speed Slow", "0.0Hz – 2.65Hz", 0, 63, "1"),
    s(3, "Rotor Speed Fast", "0.0Hz – 39.70Hz", 64, 127, "1"),
    s(4, "Horn Speed Fast", "0.0Hz – 39.70Hz", 64, 127, "1"),
    s(5, "Slow-Fast Time of Rotor", "0 – 127", 0, 127, ""),
    s(6, "Slow-Fast Time of Horn", "0 – 127", 0, 127, ""),
    s(7, "Drive Rotor", "0 – 127", 0, 127, ""),
    s(8, "Drive Horn", "0 – 127", 0, 127, ""),
    s(9, "Rotor/Horn Balance", "R63>H – R=H – R<H63", 1, 127, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "Mic L-R Angle", "0deg – 180deg", 0, 60, ""),
    s(16, "Speed Control", "Slow, Fast", 0, 1, ""),
];

#[rustfmt::skip]
const FX_ROTARY_SPEAKER_2: &[Slot] = &[
    s(1, "Speed Control", "Slow, Fast", 0, 1, ""),
    s(2, "Drive", "0.0 – 10.0", 0, 100, ""),
    s(3, "Tone", "0.0 – 10.0", 0, 100, ""),
    s(4, "Rotor/Horn Balance", "R63>H – R=H– R<H63", 1, 127, ""),
    s(5, "Output Level", "0 – 127", 0, 127, ""),
    s(6, "Mic L-R Angle", "0deg, 90deg, 120deg,", 0, 3, ""),
    s(7, "Input Level", "-6dB – 0dB – +6dB", 52, 76, ""),
    s(8, "Modulation Depth", "0 – 63", 0, 63, ""),
    s(11, "Slow-Fast Time of Horn", "x0.21 – x1.00 – x2.00", 14, 127, "49"),
    s(12, "Fast-Slow Time of Horn", "x0.21 – x1.00 – x2.00", 14, 127, "49"),
    s(13, "Rotor Speed Slow", "0.0rpm – 88.3rpm", 0, 127, "56"),
    s(14, "Horn Speed Slow", "0.0rpm – 89.6rpm", 0, 127, "57"),
    s(15, "Rotor Speed Fast", "189.3rpm – 736.8rpm", 1, 127, "58"),
    s(16, "Horn Speed Fast", "209.4rpm – 817.6rpm", 1, 127, "59"),
    s(17, "Slow-Fast Time of Rotor", "x0.21 – x1.00 – x2.00", 14, 127, "49"),
    s(18, "Fast-Slow Time of Rotor", "x0.21 – x1.00 – x2.00", 14, 127, "49"),
];

#[rustfmt::skip]
const FX_AMP_SIMULATOR_1: &[Slot] = &[
    s(1, "Overdrive", "0 – 100%", 0, 100, ""),
    s(2, "Device", "Transistor, Vintage Tube, Distortion1, Distortion2, Fuzz", 0, 4, ""),
    s(3, "Speaker Type", "Flat, Stack, Combo, Twin, Radio, Megaphone", 0, 5, ""),
    s(4, "Presence", "-10 – 10", 0, 20, ""),
    s(5, "Output Level", "0 – 100%", 0, 100, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
];

#[rustfmt::skip]
const FX_AMP_SIMULATOR_2: &[Slot] = &[
    s(1, "Overdrive", "0 – 127", 0, 127, ""),
    s(2, "AMP Type", "Off, Stack, Combo, Tube, Crunch, Hi Gain, British", 0, 6, ""),
    s(3, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(4, "Output Level", "0 – 127", 0, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
];

#[rustfmt::skip]
const FX_COMP_DISTORTION: &[Slot] = &[
    s(1, "Overdrive", "0 – 127", 0, 127, ""),
    s(2, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(3, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(4, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(5, "Output Level", "0 – 127", 0, 127, ""),
    s(7, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(8, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(9, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
    s(10, "Dry / Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Edge", "0 – 127", 0, 127, ""),
    s(12, "Attack", "1ms – 40ms", 0, 19, "8"),
    s(13, "Release", "10ms – 680ms", 0, 15, "9"),
    s(14, "Threshold", "-48dB – -6dB", 79, 121, ""),
    s(15, "Ratio", "1.0 – 20.0", 0, 7, "10"),
];

#[rustfmt::skip]
const FX_COMP_DISTORTION_DELAY: &[Slot] = &[
    s(1, "Overdrive", "0 – 100%", 0, 100, ""),
    s(2, "Device", "Transistor, Vintage Tube, Distortion1, Distortion2, Fuzz", 0, 4, ""),
    s(3, "Speaker Type", "Flat, Stack, Combo, Twin, Radio, Megaphone", 0, 5, ""),
    s(4, "Presence", "-10 – 10", 0, 20, ""),
    s(5, "Output Level", "0 – 100%", 0, 100, ""),
    s(6, "Delay Time L", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(7, "Delay Time R", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(8, "Feedback Time", "0.1ms – 1638.3ms", 1, 16383, ""),
    s(9, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Delay Mix", "0 – 127", 0, 127, ""),
    s(12, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
    s(13, "Compress", "-48dB – -6dB", 79, 121, ""),
];

#[rustfmt::skip]
const FX_US_COMBO: &[Slot] = &[
    s(1, "Gain Boost", "Low, High", 0, 1, ""),
    s(2, "Volume", "0.0 – 10.0", 0, 100, ""),
    s(3, "Low Cut", "0.0 – 10.0", 0, 100, ""),
    s(4, "Mid Cut", "0.0 – 10.0", 0, 100, ""),
    s(5, "Mid Width", "0.0 – 10.0", 0, 100, ""),
    s(6, "Mid Sweep", "0.0 – 10.0", 0, 100, ""),
    s(7, "High Cut", "0.0 – 10.0", 0, 100, ""),
    s(8, "Balance", "0.0 – 10.0", 0, 100, ""),
    s(9, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Speaker Type", "Off, BS 4x12, AC 2x12, AC 1x12, AC JC 2x12, OC 2x12, OC 1x8", 0, 10, "30"),
    s(12, "Speaker Air", "0–2", 0, 2, ""),
    s(13, "Mic Position", "Center, Edge", 0, 1, ""),
    s(14, "Presence", "0.0 – 10.0", 0, 100, ""),
];

#[rustfmt::skip]
const FX_JAZZ_COMBO: &[Slot] = &[
    s(1, "Panning", "0.0 – 10.0", 0, 100, ""),
    s(2, "Volume", "0.0 – 10.0", 0, 100, ""),
    s(3, "Distortion", "Off, 0.1 – 10.0", 0, 100, ""),
    s(4, "Bass", "0.0 – 10.0", 0, 100, ""),
    s(5, "Middle", "0.0 – 10.0", 0, 100, ""),
    s(6, "Treble", "0.0 – 10.0", 0, 100, ""),
    s(7, "High Treble", "0.0 – 10.0", 0, 100, ""),
    s(9, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Speaker Type", "Off, BS 4x12, AC 2x12, AC 1x12, AC JC 2x12, OC 2x12, OC 1x8", 0, 10, "30"),
    s(12, "Speaker Air", "0–2", 0, 2, ""),
    s(13, "Mic Position", "Center, Edge", 0, 1, ""),
    s(14, "Chorus", "Off, Chorus, Vib", 0, 2, ""),
    s(15, "Vib Speed", "0.0 – 10.0", 0, 100, ""),
    s(16, "Depth", "0.0 – 10.0", 0, 100, ""),
];

#[rustfmt::skip]
const FX_US_HIGH_GAIN: &[Slot] = &[
    s(1, "Type", "Raw1, Vintage1, Modern1, Raw2, Vintage2, Modern2", 0, 5, "35"),
    s(2, "Gain", "0.0 – 10.0", 0, 100, ""),
    s(4, "Bass", "0.0 – 10.0", 0, 100, ""),
    s(5, "Middle", "0.0 – 10.0", 0, 100, ""),
    s(6, "Treble", "0.0 – 10.0", 0, 100, ""),
    s(7, "Presence", "0.0 – 10.0", 0, 100, ""),
    s(8, "Master Volume", "0.0 – 10.0", 0, 100, ""),
    s(9, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Speaker Type", "Off, BS 4x12, AC 2x12, AC 1x12, AC JC 2x12, OC 2x12, OC 1x8", 0, 10, "30"),
    s(12, "Speaker Air", "0–2", 0, 2, ""),
    s(13, "Mic Position", "Center, Edge", 0, 1, ""),
];

#[rustfmt::skip]
const FX_BRITISH_LEAD: &[Slot] = &[
    s(1, "Type", "Crunch, Hi-Gain, Lead", 0, 2, ""),
    s(2, "Preamp", "0.0 – 10.0", 0, 100, ""),
    s(3, "Tone Shift", "Normal, Loose, Tight", 0, 2, ""),
    s(4, "Bass", "0.0 – 10.0", 0, 100, ""),
    s(5, "Middle", "0.0 – 10.0", 0, 100, ""),
    s(6, "Treble", "0.0 – 10.0", 0, 100, ""),
    s(7, "Presence", "0.0 – 10.0", 0, 100, ""),
    s(8, "Master Volume", "0.0 – 10.0", 0, 100, ""),
    s(9, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Speaker Type", "Off, BS 4x12, AC 2x12, AC 1x12, AC JC 2x12, OC 2x12, OC 1x8", 0, 10, "30"),
    s(12, "Speaker Air", "0–2", 0, 2, ""),
    s(13, "Mic Position", "Center, Edge", 0, 1, ""),
];

#[rustfmt::skip]
const FX_MULTI_FX: &[Slot] = &[
    s(1, "Comp. Sustain", "Off, 0.1 – 10.0", 0, 100, ""),
    s(2, "Wah SW", "Off, Wah Pedal, Auto+ Full, Auto+ Mid, Auto+ Light, Auto- Full, Auto- Mid, Auto- Light", 0, 7, "33"),
    s(3, "Wah Pedal", "0 – 127", 0, 127, ""),
    s(4, "Dist SW", "Off, Overdrive, Distortion1, Distortion2, Clean, Crunch, Hi-Gain, Modern", 0, 7, "34"),
    s(5, "Dist Drive", "0.0 – 10.0", 0, 100, ""),
    s(6, "Dist EQ", "High Boost, Mid Boost, Mid Cut 1, Mid Cut 2, Mid Cut 3, Low Cut 1, Low Cut 2, High Cut, High/Low", 0, 8, "35"),
    s(7, "Dist Tone", "0.0 – 10.0", 0, 100, ""),
    s(8, "Dist Presence", "0.0 – 10.0", 0, 100, ""),
    s(9, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Speaker Type", "Off, Stack, Twin, Tweed, Oldies, Modern, Mean, Soft, Small, Dip1, Dip2, Metal, Light", 0, 12, "31"),
    s(12, "LFO Speed", "0.1Hz – 9.925Hz", 0, 127, "36"),
    s(13, "Phaser SW", "Off, Standard, Wide, Vibe, Tremolo", 0, 4, "37"),
    s(14, "Delay SW", "Off, Delay M, Echo1 M, Echo2 M, Chorus M, Dly Chorus M, Flanger1 M, Flanger2 M, Flanger3 M, Delay St, Echo1 St, Echo2 St, Chorus St, Dl Chorus St, Flanger1 St, Flanger2 St, Flanger3 St", 0, 16, "38"),
    s(15, "Delay Ctrl", "0 – 127", 0, 127, ""),
    s(16, "Delay Time", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_SMALL_STEREO: &[Slot] = &[
    s(1, "Comp. SW", "Off, On", 0, 1, ""),
    s(2, "Comp. Sustain", "0.0 – 10.0", 0, 100, ""),
    s(3, "Comp. Level", "0.0 – 10.0", 0, 100, ""),
    s(4, "Dist Type", "Overdrive, Distortion1, Distortion2, Clean, Crunch, Hi-Gain, Modern", 1, 7, "34"),
    s(5, "Dist Drive", "0.0 – 10.0", 0, 100, ""),
    s(6, "Dist EQ", "High Boost, Mid Boost, Mid Cut 1, Mid Cut 2, Mid Cut 3, Low Cut 1, Low Cut 2, High Cut, High/Low", 0, 8, "35"),
    s(7, "Dist Tone", "0.0 – 10.0", 0, 100, ""),
    s(8, "Dist Presence", "0.0 – 10.0", 0, 100, ""),
    s(9, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Speaker Type", "Off, Stack, Twin, Tweed, Oldies, Modern, Mean, Soft, Small, Dip1, Dip2, Metal, Light", 0, 12, "31"),
];

#[rustfmt::skip]
const FX_BRITISH_COMBO: &[Slot] = &[
    s(1, "Mode", "Bright, Top Boost", 0, 1, ""),
    s(2, "Normal", "0.0 – 10.0", 0, 100, ""),
    s(3, "Brilliant", "0.0 – 10.0", 0, 100, ""),
    s(4, "Bass", "0.0 – 10.0", 0, 100, ""),
    s(6, "Treble", "0.0 – 10.0", 0, 100, ""),
    s(7, "Cut", "0.0 – 10.0", 0, 100, ""),
    s(9, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Speaker Type", "Off, BS 4x12, AC 2x12, AC 1x12, AC JC 2x12, OC 2x12, OC 1x8", 0, 10, "30"),
    s(12, "Speaker Air", "0–2", 0, 2, ""),
    s(13, "Mic Position", "Center, Edge", 0, 1, ""),
];

#[rustfmt::skip]
const FX_BRITISH_LEGEND: &[Slot] = &[
    s(1, "Sensitivity", "High, Low", 0, 1, ""),
    s(2, "Preamp", "0.0 – 10.0", 0, 100, ""),
    s(4, "Bass", "0.0 – 10.0", 0, 100, ""),
    s(5, "Middle", "0.0 – 10.0", 0, 100, ""),
    s(6, "Treble", "0.0 – 10.0", 0, 100, ""),
    s(7, "Presence", "0.0 – 10.0", 0, 100, ""),
    s(8, "Master Volume", "0.0 – 10.0", 0, 100, ""),
    s(9, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Speaker Type", "Off, BS 4x12, AC 2x12, AC 1x12, AC JC 2x12, OC 2x12, OC 1x8", 0, 10, "30"),
    s(12, "Speaker Air", "0–2", 0, 2, ""),
    s(13, "Mic Position", "Center, Edge", 0, 1, ""),
];

#[rustfmt::skip]
const FX_VCM_COMPRESSOR_376: &[Slot] = &[
    s(1, "Input Level", "-∞ – 0.00dB", 0, 200, "25"),
    s(2, "Output Level", "-∞ – 0.00dB", 0, 200, "25"),
    s(3, "Ratio", "2, 4, 8, 12, 20", 0, 4, ""),
    s(4, "Attack", "0.022ms – 50.40ms", 0, 200, "26"),
    s(5, "Release", "10.88ms – 544.22ms", 0, 200, "27"),
    s(6, "Meter", "OUT, GR", 0, 1, ""),
    s(11, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
];

#[rustfmt::skip]
const FX_CLASSIC_COMPRESSOR: &[Slot] = &[
    s(1, "Attack", "1ms – 40ms", 0, 19, "8"),
    s(2, "Release", "10ms – 680ms", 0, 15, "9"),
    s(3, "Threshold", "-48dB – -6dB", 79, 121, ""),
    s(4, "Ratio", "1.0 – 20.0", 0, 7, "10"),
    s(5, "Output Level", "0 – 127", 0, 127, ""),
    s(11, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
];

#[rustfmt::skip]
const FX_MULTI_BAND_COMP: &[Slot] = &[
    s(1, "Low Attack", "1ms – 200ms", 0, 29, "8"),
    s(2, "Low Threshold", "-54dB – -6dB", 73, 121, ""),
    s(3, "Low Ratio", "1.0 – 20.0", 0, 7, "10"),
    s(4, "Low Gain", "-∞ – +18dB", 0, 55, "14"),
    s(5, "Mid Attack", "1ms – 200ms", 0, 29, "8"),
    s(6, "Mid Threshold", "-54dB – -6dB", 73, 121, ""),
    s(7, "Mid Ratio", "1.0 – 20.0", 0, 7, "10"),
    s(8, "Mid Gain", "-∞ – +18dB", 0, 55, "14"),
    s(9, "High Attack", "1ms – 200ms", 0, 29, "8"),
    s(10, "High Threshold", "-54dB – -6dB", 73, 121, ""),
    s(11, "High Ratio", "1.0 – 20.0", 0, 7, "10"),
    s(12, "High Gain", "-∞ – +18dB", 0, 55, "14"),
    s(13, "Divide Freq Low", "16Hz – 20kHz", 0, 124, "28"),
    s(14, "Divide Freq High", "16Hz – 20kHz", 0, 124, "28"),
    s(15, "Common Release", "10ms – 3000ms", 0, 23, "9"),
    s(16, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
];

#[rustfmt::skip]
const FX_UNI_COMP_DOWN: &[Slot] = &[
    s(1, "Threshold", "-60dB – 0dB", 0, 120, ""),
    s(2, "Knee", "0–8", 0, 8, ""),
    s(3, "Attack", "0.01ms – 80ms", 0, 127, "50"),
    s(4, "Release", "6.25ms – 999.0ms", 0, 127, "51"),
    s(5, "Ratio", "1.00 – ∞", 0, 127, "52"),
    s(6, "Side Chain EQ Switch", "Off, On", 0, 1, ""),
    s(7, "Side Chain EQ Q", "0.1 – 10.0", 0, 126, "53"),
    s(8, "Side Chain EQ Frequency", "11.89Hz – 17.78kHz", 0, 127, "54"),
    s(9, "Side Chain EQ Gain", "-30 – +30 dB", 0, 120, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Output Level", "-20 – +40 dB", 0, 120, ""),
    s(12, "Make Up Gain", "-20 – +40 dB", 0, 120, ""),
    s(13, "Post-comp HPF", "Off, 1.035Hz – 80.35Hz", 0, 127, "55"),
    s(14, "Clipper", "Off, 1 – 100", 0, 100, ""),
    s(15, "Clipper Source", "Dry+Wet, Wet", 0, 1, ""),
    s(17, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
];

#[rustfmt::skip]
const FX_UNI_COMP_UP: &[Slot] = &[
    s(1, "Threshold", "-60dB – 0dB", 0, 120, ""),
    s(2, "Knee", "0–8", 0, 8, ""),
    s(3, "Attack", "0.01ms – 80ms", 0, 127, "50"),
    s(4, "Release", "6.25ms – 999.0ms", 0, 127, "51"),
    s(5, "Ratio", "1–∞", 0, 127, "52"),
    s(6, "Side Chain EQ Switch", "Off, On", 0, 1, ""),
    s(7, "Side Chain EQ Q", "0.1 – 10.0", 0, 126, "53"),
    s(8, "Side Chain EQ Frequency", "11.89Hz – 17.78kHz", 0, 127, "54"),
    s(9, "Side Chain EQ Gain", "-30 – +30 dB", 0, 120, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Output Level", "-20 – +40 dB", 0, 120, ""),
    s(12, "Make Up Gain", "-20 – +20 dB", 0, 80, ""),
    s(13, "Post-comp HPF", "Off, 1.035Hz – 80.35Hz", 0, 127, "55"),
    s(14, "Clipper", "Off, 1 – 100", 0, 100, ""),
    s(15, "Clipper Source", "Dry+Wet, Wet", 0, 1, ""),
    s(16, "Gain Limit", "0 – +12dB", 0, 120, ""),
    s(17, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
];

#[rustfmt::skip]
const FX_PARALLEL_COMP: &[Slot] = &[
    s(1, "Type", "Natural, Rich, Punchy, Electronic, Loud", 0, 4, ""),
    s(2, "Compression", "0 – 100", 0, 100, ""),
    s(3, "Texture", "0 – 100", 0, 100, ""),
    s(4, "Output Level", "-18dB – +18dB", 0, 120, ""),
    s(5, "Input Level", "-18dB – +18dB", 0, 120, ""),
];

#[rustfmt::skip]
const FX_VCM_AUTO_WAH: &[Slot] = &[
    s(1, "Speed", "0.100Hz – 20.00Hz", 0, 254, "22"),
    s(2, "Bottom", "0 – 127", 0, 127, ""),
    s(3, "Top", "0 – 127", 0, 127, ""),
    s(4, "Resonance Offset", "-12.0 – +12.0", 40, 88, ""),
    s(5, "LFO Wave", "Sin, Trp", 0, 1, ""),
    s(6, "Type", "High, Mid, Low Bass", 0, 3, ""),
    s(7, "Overdrive", "0.0dB – +40.0dB", 0, 80, ""),
    s(8, "Output", "-20.0dB – +10.0dB", 24, 84, ""),
];

#[rustfmt::skip]
const FX_VCM_TOUCH_WAH: &[Slot] = &[
    s(1, "Sensitivity", "0 – 127", 0, 127, ""),
    s(2, "Bottom", "0 – 127", 0, 127, ""),
    s(3, "Top", "0 – 127", 0, 127, ""),
    s(4, "Resonance Offset", "-12.0 – +12.0", 40, 88, ""),
    s(5, "Direction", "Up, Down", 0, 1, ""),
    s(6, "Type", "High, Mid, Low, Bass", 0, 3, ""),
    s(7, "Overdrive", "0.0dB – +40.0dB", 0, 80, ""),
    s(8, "Output", "-20.0dB – +10.0dB", 24, 84, ""),
    s(11, "Attack Offset", "-5 – +5", 59, 69, ""),
];

#[rustfmt::skip]
const FX_VCM_PEDAL_WAH: &[Slot] = &[
    s(1, "Pedal Control", "0 – 127", 0, 127, ""),
    s(2, "Bottom", "0 – 127", 0, 127, ""),
    s(3, "Top", "0 – 127", 0, 127, ""),
    s(4, "Resonance Offset", "-12.0 – +12.0", 40, 88, ""),
    s(5, "Direction", "Up, Down", 0, 1, ""),
    s(6, "Type", "High, Mid, Low, Bass", 0, 3, ""),
    s(7, "Overdrive", "0.0dB – +40.0dB", 0, 80, ""),
    s(8, "Output", "-20.0dB – +10.0dB", 24, 84, ""),
];

#[rustfmt::skip]
const FX_LO_FI: &[Slot] = &[
    s(1, "Sampling Frequency Control", "44.1 – 344Hz", 0, 127, "12"),
    s(2, "Word Length", "1 – 127", 1, 127, ""),
    s(3, "Output Level", "-6dB – +36dB", 0, 42, ""),
    s(4, "Pre-LPF Cutoff Frequency", "63Hz – 20.0kHz", 10, 60, "3"),
    s(5, "Filter Type", "Thru, PowerBass, Radio, Telephone, Clean, Low", 0, 5, ""),
    s(6, "Pre-LPF Resonance", "1.0 – 12.0", 10, 120, ""),
    s(7, "Bit Assign", "0–6", 0, 6, ""),
    s(8, "Emphasis", "Off, On", 0, 1, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(15, "Input Mode", "Mono, Stereo", 0, 1, ""),
];

#[rustfmt::skip]
const FX_NOISY: &[Slot] = &[
    s(1, "Mod Depth", "0 – 10", 0, 10, ""),
    s(2, "Mod Speed", "0 – 127", 0, 127, ""),
    s(3, "Mod Feedback", "-63 – +63", 1, 127, ""),
    s(4, "Mod Mix Balance", "1 – 127", 1, 127, ""),
    s(5, "Drive", "0 – 127", 0, 127, ""),
    s(6, "AM Speed", "0.00Hz – 39.7Hz", 0, 127, "1"),
    s(7, "AM Depth", "0 – 127", 0, 127, ""),
    s(8, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(9, "LPF Resonance", "1.0 – 12.0", 10, 120, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "EQ Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(12, "EQ Gain", "-12 – +12dB", 52, 76, ""),
    s(13, "EQ Width", "1.0 – 12.0", 10, 120, ""),
];

#[rustfmt::skip]
const FX_DIGITAL_TURNTABLE: &[Slot] = &[
    s(1, "Click Density", "0–5", 0, 5, ""),
    s(2, "Click Level", "0 – 127", 0, 127, ""),
    s(3, "Noise Tone", "0–6", 0, 6, ""),
    s(4, "Noise Mod Speed", "0.00Hz – 39.7Hz", 0, 127, "1"),
    s(5, "Noise Mod Depth", "0 – 127", 0, 127, ""),
    s(6, "Dry Send to Noise", "0 – 127", 0, 127, ""),
    s(7, "Noise LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(8, "Noise LPF Q", "1.0 – 12.0", 10, 120, ""),
    s(9, "Noise Level", "0 – 127", 0, 127, ""),
    s(11, "Dry Level", "0 – 127", 0, 127, ""),
    s(12, "Dry LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
];

#[rustfmt::skip]
const FX_BIT_CRUSHER: &[Slot] = &[
    s(1, "Sample Rate", "0 – 100.00", 0, 16383, ""),
    s(2, "Bit", "1 – 16", 1, 16, ""),
    s(3, "Crush Type", "Soft, Hard", 0, 1, ""),
    s(4, "Input Level", "-19.5dB – +12dB", 1, 127, "47"),
    s(5, "M/S", "Off, On", 0, 1, ""),
    s(6, "Side Sample Rate", "0 – 100.00", 0, 16383, ""),
    s(7, "Side Bit", "1 – 16", 1, 16, ""),
    s(8, "Sample Rate Link", "-1.0 – +1.0", 0, 100, ""),
    s(9, "Bit Link", "-1.0 – +1.0", 0, 100, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Output Level", "-19.5dB – +12dB", 1, 127, "47"),
];

#[rustfmt::skip]
const FX_RING_MODULATOR: &[Slot] = &[
    s(1, "OSC Frequency Coarse", "0.5 – 5kHz", 0, 127, "17"),
    s(2, "OSC Frequency Fine", "0 – 127", 0, 127, ""),
    s(3, "LFO Wave", "Tri, Sine", 0, 1, ""),
    s(4, "LFO Depth", "0 – 127", 0, 127, ""),
    s(5, "LFO Speed", "0.0Hz – 39.70Hz", 0, 127, "1"),
    s(6, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(7, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(12, "Modulator Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_DYNAMIC_RING_MODULATOR: &[Slot] = &[
    s(1, "Sensitivity", "0 – 127", 0, 127, ""),
    s(2, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(3, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(4, "Attack Time", "0.3ms – 227ms", 0, 127, "15"),
    s(5, "Release Time", "2.6ms – 2171ms", 0, 127, "16"),
    s(6, "Release Curve", "0 – 127", 0, 127, ""),
    s(7, "Direction", "Up, Down", 0, 1, ""),
    s(8, "Dyna Threshold Level", "0 – 127", 0, 127, ""),
    s(9, "Dyna Level Offset", "0 – 127", 0, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(12, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_DYNAMIC_FILTER: &[Slot] = &[
    s(1, "Filter Type", "LPF (12dB), LPF (18dB), LPF", 0, 5, ""),
    s(2, "Sensitivity", "0 – 127", 0, 127, ""),
    s(3, "Dyna Level Offset", "0 – 127", 0, 127, ""),
    s(4, "Resonance", "-16 – +111", 0, 127, ""),
    s(5, "Attack Time", "0.3ms – 227ms", 0, 127, "15"),
    s(6, "Release Time", "2.6ms – 2171ms", 0, 127, "16"),
    s(7, "Release Curve", "0 – 127", 0, 127, ""),
    s(8, "Direction", "up, down", 0, 1, ""),
    s(9, "Dyna Threshold Level", "0 – 127", 0, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(12, "Side Chain Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_AUTO_SYNTH: &[Slot] = &[
    s(1, "Mod Speed", "0 – 127", 0, 127, ""),
    s(2, "Mod Wave Type", "TypeA, TypeB, TypeC, TypeD", 0, 3, ""),
    s(3, "Mod Depth", "0 – 127", 0, 127, ""),
    s(4, "Mod Depth Offset R", "-63 – +63", 1, 127, ""),
    s(5, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(6, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(7, "Delay Time", "0.1ms – 370.0ms", 1, 3700, ""),
    s(8, "Delay Time Offset R", "0 – 884", 0, 884, ""),
    s(9, "Delay Level", "0 – 127", 0, 127, ""),
    s(10, "Dry Mix Level", "0 – 127", 0, 127, ""),
    s(11, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(12, "FB Level Offset R", "-63 – +63", 1, 127, ""),
    s(13, "AM Speed", "0.00Hz – 39.7Hz", 0, 127, "1"),
    s(14, "AM Wave", "Tri, Sine, Saw Up, Saw Down", 0, 3, ""),
    s(15, "AM Depth", "0 – 127", 0, 127, ""),
    s(16, "AM Inverse R", "Normal, Inverse", 0, 1, ""),
];

#[rustfmt::skip]
const FX_SPIRALIZER_P: &[Slot] = &[
    s(1, "Spiral Speed", "-39.7Hz – 0.00Hz – +39.7Hz", 1, 255, "60"),
    s(2, "Filter Offset", "C-2 – G8", 0, 127, ""),
    s(3, "Feedback", "0 – 127", 0, 127, ""),
    s(4, "Spiral Step Mode", "Continuous, Semitone, Scale", 0, 2, ""),
    s(5, "Spiral Step Semitones", "1 semitones – 12 semitones", 0, 11, ""),
    s(6, "Spiral Step Scale Type", "Maj, Min (Natural), Min (Harmonic)", 0, 2, ""),
    s(7, "Spiral Sync", "Step, Octave", 0, 1, ""),
    s(8, "Offset Transition Rate", "1 – 62", 1, 62, ""),
    s(9, "Spiral Step Transition Rate", "1/48 – 1/2", 0, 14, "61"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(16, "Spiral Switch", "Off, On", 0, 1, ""),
];

#[rustfmt::skip]
const FX_TEMPO_SPIRALIZER_P: &[Slot] = &[
    s(1, "Spiral Speed", "32nd/3 – 4thx6", 0, 19, "13"),
    s(2, "Filter Offset", "C-2 – G8", 0, 127, ""),
    s(3, "Feedback", "0 – 127", 0, 127, ""),
    s(4, "Spiral Step Mode", "Continuous, Semitone, Scale", 0, 2, ""),
    s(5, "Spiral Step Semitones", "1 semitones – 12 semitones", 0, 11, ""),
    s(6, "Spiral Step Scale Type", "Maj, Min (Natural), Min (Harmonic)", 0, 2, ""),
    s(7, "Spiral Sync", "Step, Octave", 0, 1, ""),
    s(8, "Offset Transition Rate", "1 – 62", 1, 62, ""),
    s(9, "Spiral Step Transition Rate", "1/48 – 1/2", 0, 14, "61"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(15, "Direction", "Up, Down", 0, 1, ""),
    s(16, "Spiral Switch", "Off, On", 0, 1, ""),
];

#[rustfmt::skip]
const FX_ISOLATOR: &[Slot] = &[
    s(1, "On/Off Switch", "On, Off", 0, 1, ""),
    s(2, "Low Level", "-64 – +63", 0, 127, ""),
    s(3, "Mid Level", "-64 – +63", 0, 127, ""),
    s(4, "High Level", "-64 – +63", 0, 127, ""),
    s(5, "Low Mute", "Off, On", 0, 1, ""),
    s(6, "Mid Mute", "Off, On", 0, 1, ""),
    s(7, "High Mute", "Off, On", 0, 1, ""),
];

#[rustfmt::skip]
const FX_SLICE: &[Slot] = &[
    s(1, "Divide Type", "16th – 4th", 5, 11, "13"),
    s(2, "Gate Time", "0 – 100%", 0, 100, ""),
    s(3, "Pan AEG Type", "A–E", 0, 4, ""),
    s(4, "Pan AEG Min Level", "0 – 127", 0, 127, ""),
    s(5, "Pan Depth", "-63 –+63", 1, 127, ""),
    s(6, "Divide Min Level", "0 – 127", 0, 127, ""),
    s(7, "Pan Type", "A–J", 0, 9, ""),
    s(8, "Drive", "0 – 127", 0, 127, ""),
    s(9, "AEG Phase", "0 – 15 (x 16th note)", 0, 15, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Phase Reset", "Off (free run), Key On Reset, SEQ Start Reset", 0, 2, ""),
    s(13, "EQ Low Frequency", "32Hz – 2.0kHz", 4, 40, "3"),
    s(14, "EQ Low Gain", "-12dB – +12dB", 52, 76, ""),
    s(15, "EQ High Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(16, "EQ High Gain", "-12dB – +12dB", 52, 76, ""),
];

#[rustfmt::skip]
const FX_TECH_MODULATION: &[Slot] = &[
    s(1, "Mod Speed", "0 – 127", 0, 127, ""),
    s(2, "Mod Depth", "0 – 127", 0, 127, ""),
    s(3, "Mod Gain", "-12 – +12dB", 52, 76, ""),
    s(4, "Mod Mix Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(5, "Pre Mod HPF Cutoff", "20Hz – 8.0kHz", 0, 52, "3"),
    s(6, "Mod LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(7, "Mod LPF Resonance", "1.0 – 12.0", 10, 120, ""),
    s(8, "Delay Time", "0.1 – 740.0ms", 1, 7400, ""),
    s(9, "Delay Time Offset R", "0 – 884", 0, 884, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(12, "FB Level Offset R", "-63 – +63", 1, 127, ""),
    s(13, "Feedback Hi Damp", "0.1 – 1.0", 1, 10, ""),
    s(14, "FB Hi Damp Offset R", "-0.9 – +0.9", 1, 19, ""),
];

#[rustfmt::skip]
const FX_CONTROL_FILTER: &[Slot] = &[
    s(1, "Filter Type", "LPF (12dB), LPF (18dB), LPF", 0, 4, ""),
    s(2, "Cutoff Frequency Control", "0 – 127", 0, 127, ""),
    s(3, "Resonance", "0 – 127", 0, 127, ""),
    s(4, "Filter Output Level", "-12dB – +12dB", 52, 76, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
];

#[rustfmt::skip]
const FX_VINYL_BREAK: &[Slot] = &[
    s(1, "Break", "Off, On", 0, 1, ""),
    s(2, "Speed", "Fast, Middle, Slow, Vinyl Stop, Power Off", 0, 4, ""),
    s(3, "Speed Adjust", "+30% – -30%", 0, 120, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Output Level", "-19.5dB – +12dB", 1, 127, "47"),
];

#[rustfmt::skip]
const FX_BEAT_REPEAT_EVEN: &[Slot] = &[
    s(1, "Repeat", "Off, On Free: (0 – 127)", 0, 1, ""),
    s(3, "Freeze", "Off, On", 0, 1, ""),
    s(4, "Gate Time", "0 – 100%", 0, 100, ""),
    s(5, "Attack Time", "0 – 100%", 0, 100, ""),
    s(6, "Release Time", "0 – 100%", 0, 100, ""),
    s(7, "Play Speed", "-1.0 – +1.0", 1, 127, ""),
    s(8, "Pitch Sweep", "-63 – +63", 1, 127, ""),
    s(9, "Time Sweep", "-63 – +63", 1, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Filter Type", "Thru, LPF, HPF", 0, 2, ""),
    s(12, "Cutoff", "14.1Hz – 21.1kHz", 0, 127, "46"),
    s(13, "Resonance", "0.0 – 12.7", 0, 127, ""),
    s(14, "Output Level", "-19.5dB – +12dB", 1, 127, "47"),
    s(15, "Random", "Off, On", 0, 1, ""),
    s(16, "Retrigger Cycle", "1Beat, 1/2Beat, 1/4Beat", 0, 2, ""),
    s(17, "Retrigger Gate Time", "0 – 100%", 0, 100, ""),
    s(18, "Retrigger Attack Time", "0 – 100%", 0, 100, ""),
    s(19, "Retrigger Release Time", "0 – 100%", 0, 100, ""),
    s(20, "Retrigger Quantize", "Off, On", 0, 1, ""),
    s(21, "Length Change Quantize", "1Beat, 1/2Beat, 1/4Beat,", 0, 4, ""),
];

#[rustfmt::skip]
const FX_VCM_EQ_501: &[Slot] = &[
    s(1, "EQ1 (LSH) Frequency", "31.5Hz – 2.0kHz", 12, 84, "28"),
    s(2, "EQ1 (LSH) Gain", "-12.0dB – +12.0dB", 60, 300, ""),
    s(3, "EQ2 Q", "0.50 – 16.00", 0, 60, "29"),
    s(4, "EQ2 Frequency", "50.0 Hz – 20.0kHz", 20, 124, "28"),
    s(5, "EQ2 Gain", "-18.0dB – +18.0dB", 0, 360, ""),
    s(6, "EQ3 Q", "0.50 – 16.00", 0, 60, "29"),
    s(7, "EQ3 Frequency", "50.0Hz – 20.0kHz", 20, 124, "28"),
    s(8, "EQ3 Gain", "-18.0dB – +18.0dB", 0, 360, ""),
    s(9, "EQ4 Q", "0.50 – 16.00", 0, 60, "29"),
    s(10, "EQ4 Frequency", "50.0Hz – 20.0kHz", 20, 124, "28"),
    s(11, "EQ4 Gain", "-18.0dB – +18.0dB", 0, 360, ""),
    s(12, "EQ5 (HSH) Frequency", "500Hz – 20.0kHz", 60, 124, "28"),
    s(13, "EQ5 (HSH) Gain", "-12.0dB – +12.0dB", 60, 300, ""),
    s(14, "Output Level", "-12.0dB – +12.0dB", 60, 300, ""),
];

#[rustfmt::skip]
const FX_PRESENCE: &[Slot] = &[
    s(1, "Presence", "0 – 100", 0, 100, ""),
    s(2, "Texture", "0 – 100", 0, 100, ""),
    s(3, "Output Level", "-6dB – +6dB", 0, 120, ""),
];

#[rustfmt::skip]
const FX_HARMONIC_ENHANCER: &[Slot] = &[
    s(1, "HPF Cutoff Frequency", "500Hz – 16.0kHz", 28, 58, "3"),
    s(2, "Drive", "0 – 127", 0, 127, ""),
    s(3, "Mix Level", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_STEREOPHONIC_OPTIMIZER: &[Slot] = &[
    s(1, "Low Subband Gain Lch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(2, "Low Subband Gain Rch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(3, "Mid1 Subband Gain Lch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(4, "Mid1 Subband Gain Rch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(5, "Mid2 Subband Gain Lch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(6, "Mid2 Subband Gain Rch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(7, "Mid3 Subband Gain Lch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(8, "Mid3 Subband Gain Rch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(9, "High Subband Gain Lch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(10, "High Subband Gain Rch", "-14.00dB – 6.00dB", 5801, 7801, ""),
    s(11, "Width Low", "0.00 – 1.00", 0, 100, ""),
    s(12, "Width Mid1", "0.00 – 1.00", 0, 100, ""),
    s(13, "Width Mid2", "0.00 – 1.00", 0, 100, ""),
    s(14, "Width Mid3", "0.00 – 1.00", 0, 100, ""),
    s(15, "Width High", "0.00 – 1.00", 0, 100, ""),
    s(16, "On/Off Switch", "Off, On", 0, 1, ""),
];

#[rustfmt::skip]
const FX_TALKING_MODULATOR: &[Slot] = &[
    s(1, "Vowel", "a, i, u, e, o", 0, 4, ""),
    s(2, "Move Speed", "1 – 62", 1, 62, ""),
    s(3, "Drive", "0 – 127", 0, 127, ""),
    s(4, "Output Level", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_WAVE_FOLDER: &[Slot] = &[
    s(1, "Fold", "0.000 – 1.000", 0, 1000, ""),
    s(2, "Fold Type", "Soft, Hard", 0, 1, ""),
    s(3, "LFO Depth", "0 – 127", 0, 127, ""),
    s(4, "LFO Speed", "0.01Hz – 1400Hz", 0, 1023, "62"),
    s(5, "LFO Shape", "-50 – +50", 0, 100, ""),
    s(9, "Input Level", "-40 – +20 dB", 0, 120, ""),
    s(10, "Dry/Wet", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Output Level", "-40 – +20 dB", 0, 120, ""),
    s(12, "SEQ Depth", "0 – 127", 0, 127, ""),
    s(13, "SEQ Clock", "0.5x – 10.0x", 0, 15, "63"),
    s(14, "SEQ Pattern", "A–J", 0, 9, "64"),
    s(15, "SEQ Variation", "0 - 100", 0, 100, ""),
    s(16, "SEQ Phase Reset", "OFF, Key On, Seq Start, Seq Start + Bar", 0, 3, ""),
];

#[rustfmt::skip]
const FX_VCM_MINI_FILTER: &[Slot] = &[
    s(2, "Resonance", "0.0 – 1.0", 0, 500, ""),
    s(4, "Type", "LPF, HPF", 0, 1, ""),
    s(5, "Texture", "Retro, Standard, Modern", 0, 2, ""),
    s(9, "Input Level", "-36 – +24 dB", 0, 120, ""),
    s(10, "Dry/Wet", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Output Level", "-40 – +20 dB", 0, 120, ""),
];

#[rustfmt::skip]
const FX_VCM_MINI_BOOSTER: &[Slot] = &[
    s(2, "Resonance", "0.0 - 1.0", 0, 500, ""),
    s(3, "Gain", "0.0 - 20.0dB", 0, 100, ""),
    s(4, "Type", "Low Shelf, High Shelf", 0, 1, ""),
    s(5, "Texture", "Retro, Standard, Modern", 0, 2, ""),
    s(9, "Input Level", "-36 – +24 dB", 0, 120, ""),
    s(11, "Output Level", "-40 – +20 dB", 0, 120, ""),
];

#[rustfmt::skip]
const FX_DAMPER_RESONANCE: &[Slot] = &[
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(16, "Damper Control", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_PITCH_CHANGE: &[Slot] = &[
    s(1, "Pitch 1", "-24 – +24", 40, 88, ""),
    s(2, "Fine 1", "-50 – +50", 14, 114, ""),
    s(3, "Initial Delay 1", "0.1ms – 400.0ms", 0, 127, "7"),
    s(4, "Feedback Level 1", "-63 – +63", 1, 127, ""),
    s(5, "Pitch 2", "-24 – +24", 40, 88, ""),
    s(6, "Fine 2", "-50 – +50", 14, 114, ""),
    s(7, "Initial Delay 2", "0.1ms – 400.0ms", 0, 127, "7"),
    s(8, "Feedback Level 2", "-63 – +63", 1, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Pan 1", "L63 – C – R63", 1, 127, ""),
    s(12, "Output Level 1", "0 – 127", 0, 127, ""),
    s(13, "Pan 2", "L63 – C – R63", 1, 127, ""),
    s(14, "Output Level 2", "0 – 127", 0, 127, ""),
];

#[rustfmt::skip]
const FX_EARLY_REFLECTION: &[Slot] = &[
    s(1, "Type", "S-hall, L-hall, Random, Reverse, Plate, Spring", 0, 5, ""),
    s(2, "Room Size", "0.1 – 20.0", 0, 127, "6"),
    s(3, "Diffusion", "0 – 10", 0, 10, ""),
    s(4, "Initial Delay", "0.1ms – 200.0ms", 0, 127, "5"),
    s(5, "Feedback Level", "-63 – +63", 1, 127, ""),
    s(6, "HPF Cutoff Frequency", "20Hz – 8.0kHz", 0, 52, "3"),
    s(7, "LPF Cutoff Frequency", "1.0kHz – 20.0kHz", 34, 60, "3"),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Liveness", "0 – 10", 0, 10, ""),
    s(12, "Density", "0–3", 0, 3, ""),
    s(13, "Feedback High Damp", "0.1 – 1.0", 1, 10, ""),
];

#[rustfmt::skip]
const FX_VOCODER: &[Slot] = &[
    s(1, "Formant Shift", "-2, -1, 0, +1, +2", 62, 66, ""),
    s(2, "Formant Offset", "-63 – +63", 1, 127, ""),
    s(3, "Vocoder Attack", "1ms – 200ms", 0, 29, ""),
    s(4, "Vocoder Release", "10ms – 3000ms", 0, 23, ""),
    s(5, "Mic Output Gate Switch", "Off, On", 0, 1, ""),
    s(7, "HPF Cutoff Frequency", "Thru, 500Hz – 16.0kHz", 27, 58, ""),
    s(8, "HPF Output Level", "0 – 127", 0, 127, ""),
    s(10, "Dry/Wet Balance", "D63>W – D=W – D<W63", 1, 127, ""),
    s(11, "Mic Input Level", "-∞dB – 0dB – +24dB", 0, 127, "45"),
    s(12, "Inst Level", "0 – 127", 0, 127, ""),
    s(13, "Noise Level", "0 – 127", 0, 127, ""),
    s(14, "Output Level", "0 – 127", 0, 127, ""),
    s(15, "BPF1 Gain", "-18dB – +18dB", 46, 82, ""),
    s(16, "BPF2 Gain", "-18dB – +18dB", 46, 82, ""),
    s(17, "BPF3 Gain", "-18dB – +18dB", 46, 82, ""),
    s(18, "BPF4 Gain", "-18dB – +18dB", 46, 82, ""),
    s(19, "BPF5 Gain", "-18dB – +18dB", 46, 82, ""),
    s(20, "BPF6 Gain", "-18dB – +18dB", 46, 82, ""),
    s(21, "BPF7 Gain", "-18dB – +18dB", 46, 82, ""),
    s(22, "BPF8 Gain", "-18dB – +18dB", 46, 82, ""),
    s(23, "BPF9 Gain", "-18dB – +18dB", 46, 82, ""),
    s(24, "BPF10 Gain", "-18dB – +18dB", 46, 82, ""),
];

#[rustfmt::skip]
const FX_NOISE_GATE_COMP_EQ: &[Slot] = &[
    s(1, "Comp Attack", "1ms – 40ms", 0, 19, "8"),
    s(2, "Comp Release", "10ms – 680ms", 0, 15, "9"),
    s(3, "Comp Threshold", "-48dB – -6dB", 79, 121, ""),
    s(4, "Comp Ratio", "1.0 – 20.0", 0, 7, "10"),
    s(5, "Comp Output Level", "0 – 127", 0, 127, ""),
    s(11, "Noise Gate Attack", "1ms – 40ms", 0, 19, ""),
    s(12, "Noise Gate Release", "10ms – 680ms", 0, 15, ""),
    s(13, "Noise Gate Threshold", "-73dB – -30dB", 54, 97, ""),
    s(14, "EQ Mid Frequency", "100Hz – 10.0kHz", 14, 54, "3"),
    s(15, "EQ Mid Gain", "-12dB – +12dB", 52, 76, ""),
    s(16, "EQ Mid Width", "0.1 – 12.0", 1, 120, ""),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> &'static EffectType {
        TYPES.iter().find(|t| t.name == name).unwrap()
    }

    #[test]
    fn zero_is_no_effect_or_thru() {
        assert_eq!(find(Block::Reverb, 0).unwrap().name, "NO EFFECT");
        assert_eq!(find(Block::Variation, 0).unwrap().name, "NO EFFECT");
        assert_eq!(find(Block::Insertion, 0).unwrap().name, "THRU");
        assert_eq!(find(Block::Master, 0).unwrap().name, "THRU");
    }

    #[test]
    fn slots_follow_the_block() {
        let hall = named("SPX HALL");
        assert!(hall.allowed_in(Block::Reverb) && hall.allowed_in(Block::Insertion));
        assert!(!named("HD HALL").allowed_in(Block::Variation));
        assert_eq!(slot_number(0x03), Some(1));
        assert_eq!(slot_number(0x31), Some(24));
        assert_eq!(slot_number(0x04), None);
    }

    #[test]
    fn matches_what_we_moved_in_the_editor() {
        let eq = named("VCM EQ 501");
        let a = Address::new(0x31, 0x20, 0x03);
        assert_eq!(
            slot_at(a, eq.value()).unwrap().name,
            eq.slots(Block::Insertion)[0].name
        );
        assert_eq!(named("DAMPER RESONANCE").slots(Block::Insertion).len(), 2);
        let ring = named("RING MODULATOR");
        assert_eq!(
            ring.slot(Block::Variation, 1).unwrap().name,
            "OSC Frequency Coarse"
        );
        assert_eq!(
            ring.slot(Block::Variation, 16).unwrap().name,
            "EQ High Gain"
        );
    }

    #[test]
    fn every_slot_is_sane() {
        for t in TYPES {
            for b in [Block::Reverb, Block::Variation] {
                for s in t.slots(b) {
                    assert!(
                        (1..=24).contains(&s.n) && s.min <= s.max,
                        "{} {s:?}",
                        t.name
                    );
                }
            }
        }
    }
}
