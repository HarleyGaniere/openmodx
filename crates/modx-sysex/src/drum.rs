//! Drum Part keys.
//!
//! A Drum Part has a 47-byte block per key, `5p kk 00`: `p` the Part (0..F),
//! `kk` the key, 0 for C0 up to 0x48 for C6. From the Data List; not moved in
//! the editor.

use crate::params::{f, Field, Kind, L, PLAIN, S, SW, W};
use crate::Address;

/// The highest key, C6.
pub const LAST_KEY: u8 = 0x48;

/// The address of `field` for `key` of Part `part` (0..=15).
pub fn address(part: u8, key: u8, field: &Field) -> Option<Address> {
    (part < 16 && key <= LAST_KEY).then(|| Address::new(0x50 | part, key, field.offset))
}

/// The fields of a key.
pub const FIELDS: &[Field] = &[
    f("Key Switch", 0x00, SW),
    f("Wave Bank", 0x01, L),
    f("Receive Note Off", 0x03, SW),
    f("Key Assign Mode", 0x04, L),
    f("Alternate Group", 0x05, PLAIN),
    f("Waveform", 0x06, W),
    f("Pan", 0x08, Kind::Pan),
    f("Random Pan", 0x09, PLAIN),
    f("Alternate Pan", 0x0A, Kind::Pan),
    f("Reverb Send", 0x0B, PLAIN),
    f("Variation Send", 0x0C, PLAIN),
    f("Connection", 0x0E, L),
    f("Output", 0x0F, L),
    f("Level", 0x10, PLAIN),
    f("Level Velocity Sensitivity", 0x11, S),
    f("AEG Attack", 0x13, PLAIN),
    f("AEG Decay 1", 0x14, PLAIN),
    f("AEG Decay 2", 0x15, PLAIN),
    f("AEG Decay 1 Level", 0x19, PLAIN),
    f("Coarse Tune", 0x1C, S),
    f("Fine Tune", 0x1D, S),
    f("Pitch Velocity Sensitivity", 0x1E, S),
    f("LPF Cutoff", 0x20, W),
    f("LPF Cutoff Velocity Sensitivity", 0x22, S),
    f("LPF Resonance", 0x23, PLAIN),
    f("HPF Cutoff", 0x25, W),
    f("EQ Type", 0x27, L),
    f("EQ Q", 0x28, L),
    f("EQ 1 Freq", 0x29, W),
    f("EQ 1 Gain", 0x2B, S),
    f("EQ 2 Freq", 0x2C, W),
    f("EQ 2 Gain", 0x2E, S),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let pan = FIELDS.iter().find(|f| f.name == "Pan").unwrap();
        assert_eq!(address(3, 0x24, pan), Some(Address::new(0x53, 0x24, 0x08)));
        assert_eq!(address(3, 0x49, pan), None);
        assert_eq!(address(16, 0, pan), None);
    }

    #[test]
    fn fields_fit_the_block() {
        let mut used = [false; 47];
        for f in FIELDS {
            for b in f.offset..f.offset + f.kind.size() {
                assert!(!used[b as usize], "{} overlaps", f.name);
                used[b as usize] = true;
            }
        }
    }
}
