//! Changes to a zone's sound itself: trimming it to what's played,
//! normalising it and fading it in and out. A zone is one keybank, or two
//! for stereo, which share their settings and are changed alike.

use crate::wave::{Keybank, Loop};

/// Cuts the sound down to what's played, from its start to its end, and
/// moves the loop to match. `false` if there was nothing to cut.
pub fn trim(keybanks: &mut [Keybank], channels: &mut [Vec<i16>]) -> bool {
    let (Some(&k), Some(len)) = (keybanks.first(), channels.iter().map(Vec::len).min()) else {
        return false;
    };
    if len == 0 {
        return false;
    }
    let end = (k.end() as usize).min(len - 1);
    let start = (k.start() as usize).min(end);
    if start == 0 && end == len - 1 && channels.iter().all(|c| c.len() == len) {
        return false;
    }
    for c in channels.iter_mut() {
        *c = c[start..=end].to_vec();
    }
    let n = (end - start + 1) as u32;
    for kb in keybanks.iter_mut() {
        kb.set_start(0);
        kb.set_loop_start((kb.loop_start().saturating_sub(start as u32)).min(n - 1));
        kb.set_end(n - 1);
        kb.set_length(n);
    }
    true
}

/// Turns the sound up or down so its loudest sample is at `to_db` (0 is
/// full scale); the change in dB, or `None` if it's silent.
pub fn normalise(channels: &mut [Vec<i16>], to_db: f32) -> Option<f32> {
    let peak = channels
        .iter()
        .flatten()
        .map(|&s| (s as i32).unsigned_abs())
        .max()
        .filter(|&p| p > 0)?;
    let gain = 10f32.powf(to_db / 20.0) * 32767.0 / peak as f32;
    for s in channels.iter_mut().flatten() {
        *s = (*s as f32 * gain).round().clamp(-32768.0, 32767.0) as i16;
    }
    Some(20.0 * gain.log10())
}

/// A smooth rise from 0 to 1 as `t` goes from 0 to 1.
fn curve(t: f32) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * t.clamp(0.0, 1.0)).cos()
}

/// Fades the sound in over `n` samples from where it starts.
pub fn fade_in(k: Keybank, channels: &mut [Vec<i16>], n: usize) {
    let start = k.start() as usize;
    for c in channels.iter_mut() {
        let len = c.len();
        for (i, s) in c[start.min(len)..(start + n).min(len)]
            .iter_mut()
            .enumerate()
        {
            *s = (*s as f32 * curve(i as f32 / n as f32)).round() as i16;
        }
    }
}

/// Fades the sound out over the `n` samples up to its end. Not for a
/// looping sound, whose loop it would spoil.
pub fn fade_out(k: Keybank, channels: &mut [Vec<i16>], n: usize) -> bool {
    if k.looping() != Loop::Off {
        return false;
    }
    let end = k.end() as usize;
    for c in channels.iter_mut() {
        if c.is_empty() {
            continue;
        }
        let end = end.min(c.len() - 1);
        let from = (end + 1).saturating_sub(n).max(k.start() as usize);
        let span = (end + 1 - from) as f32;
        for (i, s) in c[from..=end].iter_mut().enumerate() {
            *s = (*s as f32 * curve(1.0 - (i as f32 + 1.0) / span)).round() as i16;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_to_what_is_played() {
        let mut k = Keybank::new(44100, 100, 60, 1);
        k.set_start(10);
        k.set_looping(Loop::Forward);
        k.set_loop_start(40);
        k.set_end(79);
        let mut ks = [k];
        let mut ch = vec![(0..100).collect::<Vec<i16>>()];
        assert!(trim(&mut ks, &mut ch));
        assert_eq!(ch[0].len(), 70);
        assert_eq!(ch[0][0], 10);
        assert_eq!(*ch[0].last().unwrap(), 79);
        let k = ks[0];
        assert_eq!(
            (k.start(), k.loop_start(), k.end(), k.length()),
            (0, 30, 69, 70)
        );
        assert!(!trim(&mut ks, &mut ch));
    }

    #[test]
    fn normalises_to_the_peak() {
        let mut ch = vec![vec![0, 1000, -8000], vec![4000]];
        let db = normalise(&mut ch, 0.0).unwrap();
        assert!((db - 12.24).abs() < 0.05, "{db}");
        assert_eq!(ch[0][2], -32767);
        assert_eq!(normalise(&mut [vec![0i16; 4]], 0.0), None);
    }

    #[test]
    fn fades() {
        let k = Keybank::new(44100, 100, 60, 1);
        let mut ch = vec![vec![10000i16; 100]];
        fade_in(k, &mut ch, 10);
        assert_eq!(ch[0][0], 0);
        assert!(ch[0][5] > 0 && ch[0][5] < 10000);
        assert_eq!(ch[0][10], 10000);
        assert!(fade_out(k, &mut ch, 10));
        assert_eq!(ch[0][99], 0);
        assert_eq!(ch[0][89], 10000);
        let mut l = k;
        l.set_looping(Loop::Forward);
        assert!(!fade_out(l, &mut ch, 10));
    }
}
