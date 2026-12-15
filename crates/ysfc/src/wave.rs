//! Waveforms: a list of keybanks (`DWFM`) and the sound each one plays
//! (`DWIM`).
//!
//! A `DWFM` item is a u16 little-endian keybank count, two more bytes, then
//! 64 bytes a keybank. A `DWIM` item is a u32 big-endian count, then for
//! each keybank a u32 big-endian size and that many bytes of 16-bit
//! little-endian mono sound. A stereo zone is two keybanks with the same
//! ranges, left then right, each saying 2 channels.

use crate::{text, Entry};

/// The bytes of one keybank.
///
/// ```text
/// 0  key low        1  key high       2  velocity low   3  velocity high
/// 4  level          5  pan (64 = centre)
/// 7  (1 mostly)     8  root key       9  coarse (64 = 0) 10 fine (64 = 0)
/// 11 channels       12 loop tune      13 play form       14 format (5 = 16 bit)
/// 15 loop mode (0 forward, 1 off, 2 backward)            16 encrypted
/// 18 loop start % 16
/// 36 sample rate    40 play start     44 loop start / 16 48 loop end
/// 56 sample number  60 length in samples   (u32s little-endian)
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keybank(pub [u8; 64]);

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// How a keybank loops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loop {
    Forward,
    Off,
    Backward,
    Other(u8),
}

impl Keybank {
    /// A new 16-bit keybank that plays `length` samples once, at `rate`,
    /// over every key and velocity, with `root` as its own pitch.
    pub fn new(rate: u32, length: u32, root: u8, channels: u8) -> Keybank {
        let mut b = [0u8; 64];
        b[..4].copy_from_slice(&[0, 127, 1, 127]);
        b[4] = 255;
        b[5] = 64;
        b[7] = 1;
        b[8] = root;
        b[9] = 64;
        b[10] = 64;
        b[11] = channels;
        b[13] = 2;
        b[14] = 5;
        b[15] = 1;
        b[19] = 1;
        b[34] = 0xFF;
        b[35] = 0xFF;
        let mut k = Keybank(b);
        k.set32(36, rate);
        k.set32(48, length.saturating_sub(1));
        k.set32(60, length);
        k
    }

    fn get32(&self, at: usize) -> u32 {
        le32(&self.0[at..])
    }

    fn set32(&mut self, at: usize, v: u32) {
        self.0[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    pub fn keys(&self) -> (u8, u8) {
        (self.0[0], self.0[1])
    }

    pub fn set_keys(&mut self, lo: u8, hi: u8) {
        self.0[0] = lo.min(127);
        self.0[1] = hi.min(127);
    }

    pub fn velocities(&self) -> (u8, u8) {
        (self.0[2], self.0[3])
    }

    pub fn set_velocities(&mut self, lo: u8, hi: u8) {
        self.0[2] = lo.clamp(1, 127);
        self.0[3] = hi.clamp(1, 127);
    }

    /// The level in dB, 0 at most, in 0.375 dB steps.
    pub fn level_db(&self) -> f32 {
        (self.0[4].max(1) as f32 - 1.0) * 0.375 - 95.25
    }

    pub fn set_level_db(&mut self, db: f32) {
        let v = ((db.clamp(-95.25, 0.0) + 95.25) / 0.375).round() + 1.0;
        self.0[4] = v.clamp(1.0, 255.0) as u8;
    }

    /// Pan, -63 (left) .. 63 (right).
    pub fn pan(&self) -> i8 {
        (self.0[5] & 0x7F) as i8 - 64
    }

    pub fn set_pan(&mut self, p: i8) {
        self.0[5] = (p.clamp(-63, 63) + 64) as u8;
    }

    pub fn root(&self) -> u8 {
        self.0[8]
    }

    pub fn set_root(&mut self, n: u8) {
        self.0[8] = n.min(127);
    }

    /// Coarse tune in semitones.
    pub fn coarse(&self) -> i8 {
        self.0[9] as i8 - 64
    }

    pub fn set_coarse(&mut self, v: i8) {
        self.0[9] = (v.clamp(-64, 63) + 64) as u8;
    }

    /// Fine tune.
    pub fn fine(&self) -> i8 {
        self.0[10] as i8 - 64
    }

    pub fn set_fine(&mut self, v: i8) {
        self.0[10] = (v.clamp(-64, 63) + 64) as u8;
    }

    pub fn channels(&self) -> u8 {
        self.0[11]
    }

    /// Whether the sound is plain 16-bit samples.
    pub fn plain(&self) -> bool {
        matches!(self.0[14], 0 | 5) && self.0[16] == 0
    }

    pub fn looping(&self) -> Loop {
        match self.0[15] {
            0 => Loop::Forward,
            1 => Loop::Off,
            2 => Loop::Backward,
            o => Loop::Other(o),
        }
    }

    pub fn set_looping(&mut self, l: Loop) {
        self.0[15] = match l {
            Loop::Forward => 0,
            Loop::Off => 1,
            Loop::Backward => 2,
            Loop::Other(o) => o,
        };
    }

    pub fn rate(&self) -> u32 {
        self.get32(36)
    }

    pub fn start(&self) -> u32 {
        self.get32(40)
    }

    pub fn set_start(&mut self, v: u32) {
        self.set32(40, v);
    }

    pub fn loop_start(&self) -> u32 {
        self.get32(44) * 16 + self.0[18] as u32
    }

    pub fn set_loop_start(&mut self, v: u32) {
        self.set32(44, v / 16);
        self.0[18] = (v % 16) as u8;
    }

    /// The last sample played, the loop's end.
    pub fn end(&self) -> u32 {
        self.get32(48)
    }

    pub fn set_end(&mut self, v: u32) {
        self.set32(48, v);
    }

    /// The keybank's sample number, unique in the file.
    pub fn sample_number(&self) -> u32 {
        self.get32(56)
    }

    pub fn set_sample_number(&mut self, v: u32) {
        self.set32(56, v);
    }

    pub fn length(&self) -> u32 {
        self.get32(60)
    }

    pub fn set_length(&mut self, v: u32) {
        self.set32(60, v);
    }
}

/// A key name, C-2 .. G8 as the MODX shows them (60 = C3).
pub fn key_name(k: u8) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", N[k as usize % 12], k as i32 / 12 - 2)
}

/// One waveform of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waveform {
    pub name: String,
    pub category: Option<u32>,
    pub program: u32,
    /// The two bytes after the keybank count.
    pub head: [u8; 2],
    pub keybanks: Vec<Keybank>,
    /// Where each keybank's sound is in the `DWIM` item, or `None` if the
    /// item is missing or damaged.
    pub sounds: Option<Vec<(usize, usize)>>,
}

/// Keybanks that play together: one, or two for stereo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    pub keybanks: Vec<usize>,
}

impl Waveform {
    pub fn read(entry: &Entry, map: Option<&[u8]>, sound: Option<&[u8]>) -> Waveform {
        let mut keybanks = Vec::new();
        let mut head = [0; 2];
        if let Some(m) = map.filter(|m| m.len() >= 4) {
            let n = u16::from_le_bytes([m[0], m[1]]) as usize;
            head = [m[2], m[3]];
            keybanks = m[4..]
                .chunks_exact(64)
                .take(n)
                .map(|c| Keybank(c.try_into().unwrap()))
                .collect();
        }
        Waveform {
            name: {
                let s = text(&entry.name);
                s.split_once(':').map_or(s.clone(), |(_, n)| n.to_string())
            },
            category: entry.category(),
            program: entry.program,
            head,
            sounds: sound.and_then(|s| places(s, keybanks.len())),
            keybanks,
        }
    }

    /// The bank: 1 User, 2..9 Library 1..8.
    pub fn bank(&self) -> u32 {
        self.program >> 16
    }

    pub fn number(&self) -> u32 {
        self.program & 0xFFFF
    }

    /// The keybanks grouped into zones: a stereo pair is two keybanks in a
    /// row with 2 channels and the same ranges.
    pub fn zones(&self) -> Vec<Zone> {
        let k = &self.keybanks;
        let mut zones = Vec::new();
        let mut i = 0;
        while i < k.len() {
            let pair = k[i].channels() == 2
                && i + 1 < k.len()
                && k[i + 1].channels() == 2
                && k[i].keys() == k[i + 1].keys()
                && k[i].velocities() == k[i + 1].velocities();
            if pair {
                zones.push(Zone {
                    keybanks: vec![i, i + 1],
                });
                i += 2;
            } else {
                zones.push(Zone { keybanks: vec![i] });
                i += 1;
            }
        }
        zones
    }

    /// The samples of one keybank, from the waveform's `DWIM` item.
    pub fn samples(&self, sound: &[u8], keybank: usize) -> Option<Vec<i16>> {
        let (at, len) = *self.sounds.as_ref()?.get(keybank)?;
        let b = sound.get(at..at + len)?;
        Some(
            b.chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]))
                .collect(),
        )
    }

    /// A zone's sound, with its root key and loop, ready to save as WAV.
    /// `None` when the sound is compressed, damaged or missing.
    pub fn zone_sound(&self, sound: &[u8], zone: &Zone) -> Option<crate::wav::Sound> {
        let k = *self.keybanks.get(*zone.keybanks.first()?)?;
        if !k.plain() {
            return None;
        }
        let channels = zone
            .keybanks
            .iter()
            .map(|&i| self.samples(sound, i))
            .collect::<Option<Vec<_>>>()?;
        Some(crate::wav::Sound {
            rate: k.rate(),
            channels,
            root: Some(k.root()),
            looped: (k.looping() != Loop::Off).then(|| (k.loop_start(), k.end())),
        })
    }

    /// A file name for a zone's WAV: the waveform's name and its ranges.
    pub fn zone_file_name(&self, zone: &Zone) -> String {
        let name: String = self
            .name
            .trim()
            .trim_end_matches(".wav")
            .trim_end_matches(".WAV")
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || " -_.()".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let k = zone.keybanks.first().and_then(|&i| self.keybanks.get(i));
        match k {
            Some(k) => format!(
                "{} {}-{} v{}-{}.wav",
                name.trim(),
                key_name(k.keys().0),
                key_name(k.keys().1),
                k.velocities().0,
                k.velocities().1
            ),
            None => format!("{}.wav", name.trim()),
        }
    }

    /// The `DWFM` item.
    pub fn map(&self) -> Vec<u8> {
        let mut out = (self.keybanks.len() as u16).to_le_bytes().to_vec();
        out.extend(self.head);
        for k in &self.keybanks {
            out.extend(k.0);
        }
        out
    }

    /// The whole length in seconds of its first zone.
    pub fn seconds(&self) -> f32 {
        self.keybanks
            .first()
            .filter(|k| k.rate() > 0)
            .map_or(0.0, |k| k.length() as f32 / k.rate() as f32)
    }
}

/// Where each sound starts in a `DWIM` item and how long it is, if the
/// sizes add up.
fn places(s: &[u8], keybanks: usize) -> Option<Vec<(usize, usize)>> {
    let n = u32::from_be_bytes(s.get(..4)?.try_into().ok()?) as usize;
    let mut p = 4;
    let mut out = Vec::new();
    for _ in 0..n {
        let len = u32::from_be_bytes(s.get(p..p + 4)?.try_into().ok()?) as usize;
        p += 4;
        s.get(p..p + len)?;
        out.push((p, len));
        p += len;
    }
    (p == s.len() && n == keybanks).then_some(out)
}

/// A `DWIM` item from each keybank's samples.
pub fn sound_item(samples: &[Vec<i16>]) -> Vec<u8> {
    let mut out = (samples.len() as u32).to_be_bytes().to_vec();
    for s in samples {
        out.extend(((s.len() * 2) as u32).to_be_bytes());
        for v in s {
            out.extend(v.to_le_bytes());
        }
    }
    out
}
