//! Turning WAV files into a waveform's zones.

use crate::wav::Sound;
use crate::wave::{Keybank, Loop};

/// Sample rates the MODX and Montage's own files use; others are
/// converted to 44100 Hz.
pub const RATES: [u32; 3] = [44100, 48000, 22050];

/// One WAV file brought in, as a zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Take {
    pub name: String,
    pub sound: Sound,
    pub root: u8,
    pub keys: (u8, u8),
    pub velocities: (u8, u8),
}

impl Take {
    /// A WAV file's sound as a zone over every key, its root from the
    /// file's own `smpl` chunk, else from a note in its name (C3 = 60),
    /// else C3. Rates the MODX doesn't use become 44100 Hz; more than two
    /// channels become the first two.
    pub fn new(name: &str, mut sound: Sound) -> Take {
        sound.channels.truncate(2);
        if !RATES.contains(&sound.rate) {
            sound = sound.resample(44100);
        }
        let root = sound.root.or_else(|| root_from_name(name)).unwrap_or(60);
        Take {
            name: name.to_string(),
            sound,
            root,
            keys: (0, 127),
            velocities: (1, 127),
        }
    }

    /// The keybanks for this zone, one a channel, numbered from `number`.
    pub fn keybanks(&self, number: u32) -> Vec<Keybank> {
        let channels = self.sound.channels.len() as u8;
        let length = self.sound.frames() as u32;
        (0..channels)
            .map(|c| {
                let mut k = Keybank::new(self.sound.rate, length, self.root, channels);
                k.set_keys(self.keys.0, self.keys.1);
                k.set_velocities(self.velocities.0, self.velocities.1);
                k.set_sample_number(number + c as u32);
                if let Some((a, b)) = self.sound.looped {
                    if a < b && b < length {
                        k.set_looping(Loop::Forward);
                        k.set_loop_start(a);
                        k.set_end(b);
                    }
                }
                k
            })
            .collect()
    }
}

/// Lays zones out by their roots: each root gets the keys up to halfway
/// to the next, the lowest down to C-2 and the highest up to G8. Zones on
/// the same root share its keys and split the velocities, in the order
/// given.
pub fn spread(takes: &mut [Take]) {
    let roots: Vec<u8> = takes.iter().map(|t| t.root).collect();
    for (t, (keys, velocities)) in takes.iter_mut().zip(ranges(&roots)) {
        t.keys = keys;
        t.velocities = velocities;
    }
}

/// The keys and velocities [`spread`] gives zones with these roots.
pub fn ranges(roots: &[u8]) -> Vec<((u8, u8), (u8, u8))> {
    let mut distinct: Vec<u8> = roots.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    let mut out = vec![((0, 127), (1, 127)); roots.len()];
    for (i, &r) in distinct.iter().enumerate() {
        let lo = if i == 0 {
            0
        } else {
            (distinct[i - 1] as u16 + r as u16) / 2 + 1
        };
        let hi = match distinct.get(i + 1) {
            Some(&n) => (r as u16 + n as u16) / 2,
            None => 127,
        };
        let layer: Vec<usize> = (0..roots.len()).filter(|&j| roots[j] == r).collect();
        let n = layer.len() as u16;
        for (l, &j) in layer.iter().enumerate() {
            let l = l as u16;
            out[j] = (
                (lo as u8, hi as u8),
                ((1 + l * 127 / n) as u8, ((l + 1) * 127 / n) as u8),
            );
        }
    }
    out
}

/// A note in a file name: "Piano C3.wav", "pad_F#2", "Bass-Eb1", "kick
/// 036". C3 is 60, as the MODX names them.
pub fn root_from_name(name: &str) -> Option<u8> {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let tokens: Vec<&str> = stem
        .split([' ', '_', '(', ')', '[', ']'])
        .filter(|t| !t.is_empty())
        .collect();
    tokens.iter().rev().find_map(|t| note(t))
}

fn note(t: &str) -> Option<u8> {
    if t.len() == 3 && t.chars().all(|c| c.is_ascii_digit()) {
        return t.parse::<u8>().ok().filter(|n| *n < 128);
    }
    let mut c = t.chars();
    let base = match c.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = c.collect();
    let (shift, octave) = if let Some(r) = rest.strip_prefix('#') {
        (1, r)
    } else if let Some(r) = rest.strip_prefix('b') {
        (-1, r)
    } else {
        (0, rest.as_str())
    };
    let octave: i32 = octave.trim_start_matches('-').parse().ok()?;
    let octave = if octave_negative(&rest) {
        -octave
    } else {
        octave
    };
    let n = (octave + 2) * 12 + base + shift;
    (0..128).contains(&n).then_some(n as u8)
}

fn octave_negative(rest: &str) -> bool {
    rest.trim_start_matches(['#', 'b']).starts_with('-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(name: &str, root: u8) -> Take {
        Take {
            name: name.into(),
            sound: Sound::default(),
            root,
            keys: (0, 127),
            velocities: (1, 127),
        }
    }

    #[test]
    fn names() {
        assert_eq!(root_from_name("Piano C3.wav"), Some(60));
        assert_eq!(root_from_name("pad_F#2.wav"), Some(54));
        assert_eq!(root_from_name("Bass Eb1.wav"), Some(39));
        assert_eq!(root_from_name("low C-2.wav"), Some(0));
        assert_eq!(root_from_name("kick 036.wav"), Some(36));
        assert_eq!(root_from_name("Gong_long.wav"), None);
        assert_eq!(root_from_name("Big Room.wav"), None);
    }

    #[test]
    fn spreads() {
        let mut t = vec![take("a", 60), take("b", 48), take("c", 72), take("d", 60)];
        spread(&mut t);
        assert_eq!(t[1].keys, (0, 54));
        assert_eq!((t[0].keys, t[0].velocities), ((55, 66), (1, 63)));
        assert_eq!((t[3].keys, t[3].velocities), ((55, 66), (64, 127)));
        assert_eq!(t[2].keys, (67, 127));
    }

    #[test]
    fn keybanks() {
        let s = Sound {
            rate: 32000,
            channels: vec![vec![0; 3200], vec![0; 3200], vec![0; 3200]],
            root: None,
            looped: Some((100, 3000)),
        };
        let t = Take::new("Pad A2.wav", s);
        assert_eq!(t.sound.rate, 44100);
        assert_eq!(t.sound.channels.len(), 2);
        assert_eq!(t.sound.frames(), 4410);
        assert_eq!(t.root, 57);
        let k = t.keybanks(7);
        assert_eq!(k.len(), 2);
        assert_eq!((k[0].sample_number(), k[1].sample_number()), (7, 8));
        assert_eq!(k[0].looping(), Loop::Forward);
        assert_eq!((k[0].loop_start(), k[0].end()), (138, 4134));
    }
}
