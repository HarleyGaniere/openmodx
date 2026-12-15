//! What the numbers of list settings mean, from the parameter change tables
//! of the MODX Data List (firmware 2.50). Where the Data List gives a range
//! with gaps (Side Chain, Output Select) the entries are written out with
//! their numbers.

pub const KNOB_FUNCTION: &[&str] = &["Tone", "EG/FX", "EQ", "ARP/MS", "Assign"];
pub const SLIDER_FUNCTION: &[&str] = &["Part", "Element"];
pub const SWITCH_MODE: &[&str] = &["Momentary", "Latch"];

pub const PARTS: &[&str] = &[
    "Part 1", "Part 2", "Part 3", "Part 4", "Part 5", "Part 6", "Part 7", "Part 8", "Part 9",
    "Part 10", "Part 11", "Part 12", "Part 13", "Part 14", "Part 15", "Part 16",
];

/// Side Chain / Modulator Part of an effect.
pub const SIDE_CHAIN: &[(u8, &str)] = &[
    (0, "Part 1"),
    (1, "Part 2"),
    (2, "Part 3"),
    (3, "Part 4"),
    (4, "Part 5"),
    (5, "Part 6"),
    (6, "Part 7"),
    (7, "Part 8"),
    (8, "Part 9"),
    (9, "Part 10"),
    (10, "Part 11"),
    (11, "Part 12"),
    (12, "Part 13"),
    (13, "Part 14"),
    (14, "Part 15"),
    (15, "Part 16"),
    (16, "A/D"),
    (17, "Master"),
    (127, "Off"),
];

/// Output Select of the A/D and Digital inputs.
pub const INPUT_OUTPUT: &[(u8, &str)] = &[
    (0, "MainL&R"),
    (9, "USB1&2"),
    (10, "USB3&4"),
    (11, "USB5&6"),
    (12, "USB7&8"),
    (66, "USB1"),
    (67, "USB2"),
    (68, "USB3"),
    (69, "USB4"),
    (70, "USB5"),
    (71, "USB6"),
    (72, "USB7"),
    (73, "USB8"),
    (125, "Off"),
];

/// Output Select of a Part: as the inputs', and Drum (by Drum Key).
pub const PART_OUTPUT: &[(u8, &str)] = &[
    (0, "MainL&R"),
    (9, "USB1&2"),
    (10, "USB3&4"),
    (11, "USB5&6"),
    (12, "USB7&8"),
    (66, "USB1"),
    (67, "USB2"),
    (68, "USB3"),
    (69, "USB4"),
    (70, "USB5"),
    (71, "USB6"),
    (72, "USB7"),
    (73, "USB8"),
    (125, "Off"),
    (127, "Drum"),
];

pub const EQ_SHAPE: &[&str] = &["Shelf", "Peak"];
pub const EQ_2BAND_TYPE: &[&str] = &["Thru", "LPF", "HPF", "Low Shelf", "Hi Shelf", "Peak/Dip"];

pub const LED_PATTERN: &[&str] = &[
    "Type 1", "Type 2-1", "Type 2-2", "Type 3-1", "Type 3-2", "Type 4-1", "Type 4-2", "Type 5-1",
    "Type 5-2", "Type 6", "Type 7-1", "Type 7-2", "Type 8-1", "Type 8-2", "Type 9", "Type 10",
    "Type 11", "Off",
];

/// Motion Sequence Sync.
pub const SYNC: &[&str] = &["Off", "Tempo", "Beat", "Arp"];
/// Motion Sequence and LFO Key On Reset.
pub const KEY_ON_RESET: &[&str] = &["Off", "Each-On", "1st-On"];

/// Unit Multiply of the Performance (Common).
pub const UNIT_MULTIPLY: &[&str] = &[
    "50%", "66%", "75%", "100%", "133%", "150%", "200%", "266%", "300%", "400%",
];
/// Unit Multiply stored in a Scene.
pub const SCENE_UNIT_MULTIPLY: &[&str] = &[
    "50%", "66%", "75%", "100%", "133%", "150%", "200%", "266%", "300%", "400%", "Common",
];
/// Unit Multiply of a Super Knob or A/D Part Motion Sequence lane.
pub const LANE_UNIT_MULTIPLY: &[&str] = &[
    "50%", "66%", "75%", "100%", "133%", "150%", "200%", "266%", "300%", "400%", "600%", "800%",
    "1200%", "1600%", "2400%", "3200%", "6400%", "Common",
];
/// Unit Multiply of a Part Motion Sequence lane.
pub const PART_LANE_UNIT_MULTIPLY: &[&str] = &[
    "50%", "66%", "75%", "100%", "133%", "150%", "200%", "266%", "300%", "400%", "600%", "800%",
    "1200%", "1600%", "2400%", "3200%", "6400%", "Common", "Arp",
];

pub const INPUT_MODE: &[&str] = &["L Mono", "R Mono", "L+R Mono", "Stereo"];

/// Preset, User and the eight Libraries (Wave and Curve Bank).
pub const BANK: &[&str] = &[
    "Preset", "User", "Library1", "Library2", "Library3", "Library4", "Library5", "Library6",
    "Library7", "Library8",
];

pub const POLARITY: &[&str] = &["Uni", "Bi"];

pub const ARP_QUANTIZE: &[&str] = &["Off", "60", "80", "120", "160", "240", "320", "480"];
/// Arp / Motion Seq Grid, from 1.
pub const GRID: &[&str] = &["60", "80", "120", "160", "240", "320", "480"];

pub const MONO_POLY: &[&str] = &["Mono", "Poly"];
pub const KEY_ASSIGN: &[&str] = &["Single", "Multi"];
pub const PORTAMENTO_MODE: &[&str] = &["Fingered", "Full-time"];
pub const PORTAMENTO_TIME_MODE: &[&str] = &["Rate 1", "Time 1", "Rate 2", "Time 2"];
pub const ROOT: &[&str] = &[
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
pub const INSERTION_CONNECT: &[&str] = &["Parallel", "Ins A->B", "Ins B->A"];

pub const ARP_CHANGE_TIMING: &[&str] = &["Real-time", "Measure"];
pub const ARP_HOLD: &[&str] = &["Sync-Off", "Off", "On"];
pub const ARP_TRIGGER: &[&str] = &["Gate", "Toggle"];
pub const ARP_KEY_MODE: &[&str] = &["Sort", "Thru", "Direct", "Sort+Drct", "Thru+Drct"];
pub const ARP_VELOCITY_MODE: &[&str] = &["Original", "Thru"];

/// Zone MIDI Transmit Channel: 7F is Off.
pub const CHANNEL: &[(u8, &str)] = &[
    (0, "Ch1"),
    (1, "Ch2"),
    (2, "Ch3"),
    (3, "Ch4"),
    (4, "Ch5"),
    (5, "Ch6"),
    (6, "Ch7"),
    (7, "Ch8"),
    (8, "Ch9"),
    (9, "Ch10"),
    (10, "Ch11"),
    (11, "Ch12"),
    (12, "Ch13"),
    (13, "Ch14"),
    (14, "Ch15"),
    (15, "Ch16"),
    (127, "Off"),
];

pub const PART_LFO_WAVE: &[&str] = &[
    "Triangle",
    "Triangle+",
    "Saw Up",
    "Saw Down",
    "Squ1/4",
    "Squ1/3",
    "Square",
    "Squ2/3",
    "Squ3/4",
    "Trapezoid",
    "S/H1",
    "S/H2",
    "User",
];
pub const PART_LFO_PHASE: &[&str] = &["0", "90", "120", "180", "240", "270"];
/// Part LFO Play Mode, which the Data List calls LFO Loop Switch.
pub const LOOP: &[&str] = &["Loop", "One Shot"];
pub const USER_LFO_CYCLE: &[&str] = &[
    "2 steps", "3 steps", "4 steps", "6 steps", "8 steps", "12 steps", "16 steps",
];
pub const USER_LFO_SLOPE: &[&str] = &["Off", "Up", "Down", "Up&Down"];

/// Note lengths, from 5 (LFO Tempo Speed, Key On Delay).
pub const NOTE_LENGTH: &[&str] = &[
    "16th", "8th/3", "16th.", "8th", "4th/3", "8th.", "4th", "2nd/3", "4th.", "2nd", "Whole/3",
    "2nd.", "4thX4", "4thX5", "4thX6", "4thX7", "4thX8", "4thX16", "4thX32", "4thX64",
];

/// What the EG Time Velocity Sensitivity acts on.
pub const TIME_VELOCITY_SEGMENT: &[&str] = &["Attack", "Atk+Dcy", "Decay", "Atk+Rls", "All"];

pub const FM_PEG_DEPTH: &[&str] = &["8 oct", "2 oct", "1 oct", "0.5 oct"];
pub const FM_LFO_WAVE: &[&str] = &["Triangle", "Saw Down", "Saw Up", "Square", "Sine", "S/H"];
pub const FM_LFO_PHASE: &[&str] = &["0", "90", "180", "270"];
pub const FREQUENCY_MODE: &[&str] = &["Ratio", "Fixed"];
pub const SPECTRAL_FORM: &[&str] = &["Sine", "All 1", "All 2", "Odd 1", "Odd 2", "Res 1", "Res 2"];
pub const SCALING_CURVE: &[&str] = &["-Linear", "-Exp", "+Exp", "+Linear"];

pub const XA_CONTROL: &[&str] = &[
    "Normal", "Legato", "Key Off", "Cycle", "Random", "A.SW Off", "A.SW1 On", "A.SW2 On",
];
pub const ELEMENT_CONNECT: &[&str] = &["Thru", "InsA", "InsB"];
pub const ELEMENT_EQ_TYPE: &[&str] = &["2-band", "P.EQ", "Boost6", "Boost12", "Boost18", "Thru"];
pub const ELEMENT_LFO_WAVE: &[&str] = &["Saw", "Triangle", "Square"];
pub const PHASE_OFFSET: &[&str] = &["+0", "+90", "+120", "+180", "+240", "+270"];

/// The Preset curves of a Control Set's Curve Type, as the MODX lists them
/// (checked on the screen). User curves are User 1 .. User 32.
pub const CURVE_TYPE: &[&str] = &[
    "Standard",
    "Sigmoid",
    "Threshold",
    "Bell",
    "Dogleg",
    "FM",
    "AM",
    "M",
    "Discrete Saw",
    "Smooth Saw",
    "Triangle",
    "Square",
    "Trapezoid",
    "Tilt Sine",
    "Bounce",
    "Resonance",
    "Sequence",
    "Hold",
];

/// A Curve Type's name: `bank` is the Curve Bank byte before it (0 Preset,
/// 1 User, 2.. Library1..).
pub fn curve_type(bank: u8, v: u16) -> String {
    match bank {
        0 => CURVE_TYPE
            .get(v as usize)
            .map_or_else(|| format!("#{v}"), |n| n.to_string()),
        1 => format!("User {}", v + 1),
        b => format!("Library{} {}", b - 1, v + 1),
    }
}

/// AWM2 and FM-X Filter Type, in the MODX's own list order (checked on the
/// screen; the Data List misses one type, so from BPF6 on it is one behind).
/// 18 and 20 are ignored by the MODX. 9 and 10 are not checked yet: one is
/// BPFw and one is the type the Data List lacks, so both show as numbers.
pub const FILTER_TYPE: &[(u8, &str)] = &[
    (0, "LPF24D"),
    (1, "LPF24A"),
    (2, "LPF18"),
    (3, "LPF18s"),
    (4, "LPF12+HPF12"),
    (5, "LPF6+HPF12"),
    (6, "HPF24D"),
    (7, "HPF12"),
    (8, "BPF12D"),
    (11, "BPF6"),
    (12, "BEF12"),
    (13, "BEF6"),
    (14, "DualLPF"),
    (15, "DualHPF"),
    (16, "DualBPF"),
    (17, "DualBEF"),
    (19, "LPF12+BPF6"),
    (21, "Thru"),
];

/// Part Main Category (Performance Category List); 16 is No Assign.
pub const MAIN_CATEGORY: &[&str] = &[
    "Piano",
    "Keyboard",
    "Organ",
    "Guitar",
    "Bass",
    "Strings",
    "Brass",
    "Woodwind",
    "Syn Lead",
    "Pad/Choir",
    "Syn Comp",
    "Chromatic Perc",
    "Drum/Perc",
    "Sound FX",
    "Musical FX",
    "Ethnic",
    "No Assign",
];

/// Sub Categories of each Main Category. Bass and Drum/Perc have seven, so
/// their 7 is unused; No Assign is 8 throughout, as the MODX shows (the Data
/// List gives the range as 0..7, which leaves no room for it).
const SUB_CATEGORY: [[&str; 8]; 16] = [
    [
        "Acoustic",
        "Layer",
        "Modern",
        "Vintage",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Electric Piano",
        "FM Piano",
        "Clavi",
        "Synth",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Tone Wheel",
        "Combo",
        "Pipe",
        "Synth",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Acoustic",
        "Electric Clean",
        "Distortion",
        "Synth",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Acoustic",
        "Electric",
        "Synth",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
        "",
    ],
    [
        "Solo",
        "Ensemble",
        "Pizzicato",
        "Synth",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Solo",
        "Ensemble",
        "Orchestra",
        "Synth",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Saxophone",
        "Flute",
        "Woodwind",
        "Reed/Pipe",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Analog",
        "Digital",
        "Hip Hop",
        "Dance",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Analog",
        "Warm",
        "Bright",
        "Choir",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Analog",
        "Digital",
        "Decay",
        "Hook",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Mallet",
        "Bell",
        "Synth Bell",
        "Pitched Drum",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Drums",
        "Percussion",
        "Synth",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
        "",
    ],
    [
        "Moving",
        "Ambient",
        "Nature",
        "Sci-Fi",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Moving",
        "Ambient",
        "Sweep",
        "Hit",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
    [
        "Bowed",
        "Plucked",
        "Struck",
        "Blown",
        "Rock/Pop",
        "R&B/Hip Hop",
        "Electronic",
        "Jazz/World",
    ],
];

/// The name of Sub Category `sub` under Main Category `main`.
pub fn sub_category(main: u16, sub: u16) -> Option<&'static str> {
    if sub == 8 {
        return Some("No Assign");
    }
    let name = *SUB_CATEGORY.get(main as usize)?.get(sub as usize)?;
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    #[test]
    fn curve_types() {
        assert_eq!(super::curve_type(0, 0), "Standard");
        assert_eq!(super::curve_type(0, 5), "FM");
        assert_eq!(super::curve_type(0, 17), "Hold");
        assert_eq!(super::curve_type(1, 0), "User 1");
        assert_eq!(super::curve_type(2, 3), "Library1 4");
    }

    use super::*;

    #[test]
    fn gapped_lists_are_in_order() {
        for list in [SIDE_CHAIN, INPUT_OUTPUT, PART_OUTPUT, CHANNEL, FILTER_TYPE] {
            assert!(list.windows(2).all(|w| w[0].0 < w[1].0));
        }
    }

    #[test]
    fn sub_categories_follow_the_main_one() {
        assert_eq!(sub_category(0, 1), Some("Layer"));
        assert_eq!(sub_category(4, 3), Some("Rock/Pop"));
        assert_eq!(sub_category(4, 7), None);
        assert_eq!(sub_category(9, 3), Some("Choir"));
        assert_eq!(sub_category(16, 0), None);
        assert_eq!(sub_category(3, 8), Some("No Assign"));
    }
}
