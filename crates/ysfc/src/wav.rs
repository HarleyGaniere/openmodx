//! Just enough of WAV to bring sounds in and out: 8, 16, 24 and 32-bit
//! PCM and 32 and 64-bit float in, 16-bit PCM out, with the `smpl`
//! chunk's root key and first loop both ways.

use crate::{err, Error, Result};

/// A sound: its frames as 16-bit samples, channel by channel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sound {
    pub rate: u32,
    pub channels: Vec<Vec<i16>>,
    /// The root key from a `smpl` chunk.
    pub root: Option<u8>,
    /// The first loop from a `smpl` chunk: its first and last frame.
    pub looped: Option<(u32, u32)>,
}

impl Sound {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    /// The sound at another sample rate, through a windowed sinc filter;
    /// the root stays, the loop moves with it.
    pub fn resample(&self, to: u32) -> Sound {
        if self.rate == to || self.rate == 0 || to == 0 {
            return self.clone();
        }
        let ratio = to as f64 / self.rate as f64;
        let frames = self.frames();
        let out_frames = ((frames as f64) * ratio).round() as usize;
        // Below the lower Nyquist frequency when going down.
        let cutoff = ratio.min(1.0) * 0.97;
        const HALF: isize = 24;
        let scale = |p: u32| ((p as f64) * ratio).round() as u32;
        let channels = self
            .channels
            .iter()
            .map(|c| {
                (0..out_frames)
                    .map(|i| {
                        let x = i as f64 / ratio;
                        let centre = x.floor() as isize;
                        let mut sum = 0.0;
                        for n in centre - HALF + 1..=centre + HALF {
                            if n < 0 || n as usize >= c.len() {
                                continue;
                            }
                            let t = x - n as f64;
                            let w = 0.5 + 0.5 * (std::f64::consts::PI * t / HALF as f64).cos();
                            let s = if t.abs() < 1e-9 {
                                cutoff
                            } else {
                                (std::f64::consts::PI * t * cutoff).sin()
                                    / (std::f64::consts::PI * t)
                            };
                            sum += c[n as usize] as f64 * s * w;
                        }
                        sum.round().clamp(-32768.0, 32767.0) as i16
                    })
                    .collect()
            })
            .collect();
        Sound {
            rate: to,
            channels,
            root: self.root,
            looped: self
                .looped
                .map(|(a, b)| (scale(a), scale(b).min(out_frames.saturating_sub(1) as u32))),
        }
    }

    pub fn write(&self) -> Vec<u8> {
        let ch = self.channels.len().max(1) as u16;
        let frames = self.frames();
        let mut data = Vec::with_capacity(frames * ch as usize * 2);
        for f in 0..frames {
            for c in &self.channels {
                data.extend(c[f].to_le_bytes());
            }
        }
        let mut fmt = Vec::new();
        fmt.extend(1u16.to_le_bytes());
        fmt.extend(ch.to_le_bytes());
        fmt.extend(self.rate.to_le_bytes());
        fmt.extend((self.rate * ch as u32 * 2).to_le_bytes());
        fmt.extend((ch * 2).to_le_bytes());
        fmt.extend(16u16.to_le_bytes());
        let mut body = b"WAVE".to_vec();
        chunk(&mut body, b"fmt ", &fmt);
        chunk(&mut body, b"data", &data);
        if self.root.is_some() || self.looped.is_some() {
            let mut s = Vec::new();
            let period = 1_000_000_000u32.checked_div(self.rate).unwrap_or(0);
            for v in [0, 0, period, self.root.unwrap_or(60) as u32, 0, 0, 0] {
                s.extend(v.to_le_bytes());
            }
            s.extend((self.looped.is_some() as u32).to_le_bytes());
            s.extend(0u32.to_le_bytes());
            if let Some((a, b)) = self.looped {
                for v in [0, 0, a, b, 0, 0] {
                    s.extend(v.to_le_bytes());
                }
            }
            chunk(&mut body, b"smpl", &s);
        }
        let mut out = b"RIFF".to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    pub fn read(b: &[u8]) -> Result<Sound> {
        if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
            return err("not a WAV file");
        }
        let mut p = 12;
        let mut format = None;
        let mut data = None;
        let mut sound = Sound::default();
        while p + 8 <= b.len() {
            let id = &b[p..p + 4];
            let n = u32::from_le_bytes(b[p + 4..p + 8].try_into().unwrap()) as usize;
            let body = &b[p + 8..(p + 8 + n).min(b.len())];
            match id {
                b"fmt " if body.len() >= 16 => {
                    let mut tag = u16::from_le_bytes([body[0], body[1]]);
                    if tag == 0xFFFE && body.len() >= 26 {
                        tag = u16::from_le_bytes([body[24], body[25]]);
                    }
                    let ch = u16::from_le_bytes([body[2], body[3]]);
                    let rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                    let bits = u16::from_le_bytes([body[14], body[15]]);
                    format = Some((tag, ch, rate, bits));
                }
                b"data" => data = Some(body),
                b"smpl" if body.len() >= 36 => {
                    let w = |i: usize| u32::from_le_bytes(body[i..i + 4].try_into().unwrap());
                    sound.root = Some(w(12).min(127) as u8);
                    if w(28) > 0 && body.len() >= 60 {
                        sound.looped = Some((w(44), w(48)));
                    }
                }
                _ => {}
            }
            p += 8 + n + (n & 1);
        }
        let (tag, ch, rate, bits) =
            format.ok_or_else(|| Error("the WAV file has no format".into()))?;
        let data = data.ok_or_else(|| Error("the WAV file has no sound".into()))?;
        if ch == 0 {
            return err("the WAV file has no channels");
        }
        let width = (bits as usize).div_ceil(8);
        let sample = |c: &[u8]| -> Option<i16> {
            Some(match (tag, width) {
                (1, 1) => ((c[0] as i16) - 128) << 8,
                (1, 2) => i16::from_le_bytes([c[0], c[1]]),
                (1, 3) => i16::from_le_bytes([c[1], c[2]]),
                (1, 4) => i16::from_le_bytes([c[2], c[3]]),
                (3, 4) => to16(f32::from_le_bytes(c.try_into().ok()?) as f64),
                (3, 8) => to16(f64::from_le_bytes(c.try_into().ok()?)),
                _ => return None,
            })
        };
        let frame = width * ch as usize;
        let mut channels = vec![Vec::with_capacity(data.len() / frame.max(1)); ch as usize];
        for f in data.chunks_exact(frame) {
            for (c, s) in f.chunks_exact(width).enumerate() {
                channels[c].push(sample(s).ok_or_else(|| {
                    Error(format!("{bits}-bit WAV files (format {tag}) can't be read"))
                })?);
            }
        }
        sound.rate = rate;
        sound.channels = channels;
        Ok(sound)
    }
}

fn to16(v: f64) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    out.extend(id);
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
}
