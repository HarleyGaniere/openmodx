//! Hearing a waveform's zones in the plugin, before it goes to the MODX.
//!
//! The window hands a [`Voice`] over, and the audio thread mixes it into
//! the plugin's output. The audio thread only ever tries the lock, so it
//! never waits on the window, and it never frees the sound: a new voice
//! replaces the old one on the window's side.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use ysfc::wave::Loop;
use ysfc::Keybank;

/// How long a voice takes to fade in and out, in seconds, so it doesn't
/// click.
const FADE: f32 = 0.004;

/// A zone's sound, played at one key.
pub struct Voice {
    channels: Vec<Vec<f32>>,
    /// Source samples per output sample.
    step: f64,
    /// Where it is in the source, in samples.
    pos: f64,
    first: f64,
    last: f64,
    /// Where a forward loop goes back to.
    looping: Option<f64>,
    backward: bool,
    gains: [f32; 2],
    /// 0 to 1, the fade in and out.
    envelope: f32,
    stopping: bool,
    done: bool,
}

impl Voice {
    /// The sound of a zone's keybanks (one, or two for stereo) as `key`
    /// plays it, or `None` when there's nothing to play.
    pub fn new(k: Keybank, samples: Vec<Vec<i16>>, key: u8) -> Option<Voice> {
        let len = samples.iter().map(Vec::len).min()?;
        if len < 2 || k.rate() == 0 {
            return None;
        }
        let last = (k.end() as usize).clamp(1, len - 1) as f64;
        let first = (k.start() as f64).min(last - 1.0);
        let cents = (key as f64 - k.root() as f64 + k.coarse() as f64) * 100.0 + k.fine() as f64;
        let level = 10f32.powf(k.level_db() / 20.0);
        let pan = (k.pan() as f32 / 63.0).clamp(-1.0, 1.0);
        let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
        let gains = if samples.len() == 1 {
            [level * angle.cos(), level * angle.sin()]
        } else {
            // A stereo pair is panned by its balance.
            [level * (1.0 - pan).min(1.0), level * (1.0 + pan).min(1.0)]
        };
        let looping = (k.looping() == Loop::Forward)
            .then(|| (k.loop_start() as f64).clamp(first, last - 1.0));
        let backward = k.looping() == Loop::Backward;
        Some(Voice {
            channels: samples
                .into_iter()
                .take(2)
                .map(|c| c.into_iter().map(|s| s as f32 / 32768.0).collect())
                .collect(),
            step: k.rate() as f64 * 2f64.powf(cents / 1200.0),
            pos: if backward { last } else { first },
            first,
            last,
            looping,
            backward,
            gains,
            envelope: 0.0,
            stopping: false,
            done: false,
        })
    }

    /// Moves the start, loop and end to `k`'s while it plays.
    fn set_points(&mut self, k: Keybank) {
        let len = self.channels.iter().map(Vec::len).min().unwrap_or(0);
        if len < 2 {
            return;
        }
        self.last = (k.end() as usize).clamp(1, len - 1) as f64;
        self.first = (k.start() as f64).min(self.last - 1.0);
        self.looping = (k.looping() == Loop::Forward)
            .then(|| (k.loop_start() as f64).clamp(self.first, self.last - 1.0));
        self.backward = k.looping() == Loop::Backward;
        if self.pos > self.last {
            match self.looping {
                Some(back) => self.pos = back,
                None => self.stopping = true,
            }
        }
    }

    fn sample(&self, c: usize) -> f32 {
        let ch = &self.channels[c.min(self.channels.len() - 1)];
        let i = self.pos.floor() as usize;
        let t = (self.pos - i as f64) as f32;
        let a = ch[i.min(ch.len() - 1)];
        let b = ch[(i + 1).min(ch.len() - 1)];
        a + (b - a) * t
    }

    /// Adds the next samples into `out`, at `rate` samples a second.
    fn mix(&mut self, out: &mut [&mut [f32]], rate: f32) {
        let frames = out.first().map_or(0, |c| c.len());
        let step = self.step / rate as f64;
        let fade = 1.0 / (FADE * rate);
        for f in 0..frames {
            if self.done {
                return;
            }
            self.envelope = if self.stopping {
                (self.envelope - fade).max(0.0)
            } else {
                (self.envelope + fade).min(1.0)
            };
            let (l, r) = if self.channels.len() == 1 {
                let s = self.sample(0);
                (s, s)
            } else {
                (self.sample(0), self.sample(1))
            };
            for (c, s) in [l, r].into_iter().enumerate() {
                if let Some(o) = out.get_mut(c) {
                    o[f] += s * self.gains[c] * self.envelope;
                }
            }
            if self.backward {
                self.pos -= step;
                if self.pos < self.first {
                    self.done = true;
                }
            } else {
                self.pos += step;
                if self.pos > self.last {
                    match self.looping {
                        Some(back) => self.pos = back + (self.pos - self.last - 1.0).max(0.0),
                        None => self.done = true,
                    }
                }
            }
            // A sound that ends fades out just before, rather than
            // stopping mid-wave.
            let left = if self.backward {
                self.pos - self.first
            } else if self.looping.is_none() {
                self.last - self.pos
            } else {
                f64::MAX
            };
            if left / step < (FADE * rate) as f64 {
                self.stopping = true;
            }
            if self.stopping && self.envelope == 0.0 {
                self.done = true;
            }
        }
    }
}

/// The voice playing, and the one before it while it fades out, so
/// moving from key to key doesn't cut a sound off mid-wave.
#[derive(Default)]
struct Voices {
    current: Option<Voice>,
    fading: Option<Voice>,
}

/// What the window and the audio thread share.
#[derive(Default)]
pub struct Audition {
    voices: Mutex<Voices>,
    rate: AtomicU32,
    playing: AtomicBool,
}

impl Audition {
    /// The output's sample rate, from the host.
    pub fn set_rate(&self, rate: f32) {
        self.rate.store(rate.to_bits(), Ordering::Relaxed);
    }

    /// Whether the host has started the plugin's audio, so anything can be
    /// heard.
    pub fn ready(&self) -> bool {
        self.rate.load(Ordering::Relaxed) != 0
    }

    /// Plays `voice`, in place of whatever was playing.
    pub fn play(&self, voice: Voice) {
        let gone = {
            let mut v = self.voices.lock().unwrap();
            let mut old = v.current.replace(voice);
            if let Some(o) = old.as_mut() {
                o.stopping = true;
            }
            std::mem::replace(&mut v.fading, old)
        };
        self.playing.store(true, Ordering::Relaxed);
        // Freed here, not on the audio thread.
        drop(gone);
    }

    /// Fades out what's playing.
    pub fn stop(&self) {
        if let Some(v) = self.voices.lock().unwrap().current.as_mut() {
            v.stopping = true;
        }
    }

    /// Moves the playing sound's start, loop and end, so a loop can be
    /// heard as it's moved.
    pub fn set_points(&self, k: Keybank) {
        if let Some(v) = self.voices.lock().unwrap().current.as_mut() {
            v.set_points(k);
        }
    }

    pub fn playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    /// Adds what's playing into the host's buffer. Called on the audio
    /// thread.
    pub fn mix(&self, out: &mut [&mut [f32]]) {
        if !self.playing.load(Ordering::Relaxed) {
            return;
        }
        let rate = f32::from_bits(self.rate.load(Ordering::Relaxed));
        let Ok(mut v) = self.voices.try_lock() else {
            return;
        };
        let v = &mut *v;
        if rate > 0.0 {
            for voice in [&mut v.fading, &mut v.current].into_iter().flatten() {
                voice.mix(out, rate);
            }
        }
        let done = |v: &Option<Voice>| v.as_ref().is_none_or(|v| v.done);
        if done(&v.current) && done(&v.fading) {
            self.playing.store(false, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keybank(len: u32) -> Keybank {
        Keybank::new(44100, len, 60, 1)
    }

    fn render(a: &Audition, frames: usize) -> Vec<f32> {
        let mut l = vec![0.0; frames];
        let mut r = vec![0.0; frames];
        a.mix(&mut [&mut l[..], &mut r[..]]);
        l
    }

    #[test]
    fn plays_to_the_end_then_stops() {
        let a = Audition::default();
        a.set_rate(44100.0);
        let v = Voice::new(keybank(1000), vec![vec![16384; 1000]], 60).unwrap();
        a.play(v);
        let out = render(&a, 2000);
        assert!(out[500] > 0.3, "{}", out[500]);
        assert_eq!(out[1500], 0.0);
        assert!(!a.playing());
    }

    #[test]
    fn an_octave_up_is_twice_as_fast() {
        let a = Audition::default();
        a.set_rate(44100.0);
        a.play(Voice::new(keybank(1000), vec![vec![16384; 1000]], 72).unwrap());
        let out = render(&a, 1000);
        assert!(out[250] > 0.3);
        assert_eq!(out[600], 0.0);
    }

    #[test]
    fn moving_key_fades_the_old_one_out() {
        let a = Audition::default();
        a.set_rate(44100.0);
        let mut k = keybank(10000);
        k.set_looping(Loop::Forward);
        a.play(Voice::new(k, vec![vec![16384; 10000]], 60).unwrap());
        let before = render(&a, 1000);
        a.play(Voice::new(k, vec![vec![16384; 10000]], 62).unwrap());
        let after = render(&a, 1000);
        // No jump where one hands over to the other.
        assert!(
            (after[0] - before[999]).abs() < 0.05,
            "{} {}",
            before[999],
            after[0]
        );
        assert!((after[999] - before[999]).abs() < 0.05);
    }

    #[test]
    fn ends_without_a_step() {
        let a = Audition::default();
        a.set_rate(44100.0);
        a.play(Voice::new(keybank(1000), vec![vec![16384; 1000]], 60).unwrap());
        let out = render(&a, 1200);
        let steps = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(steps < 0.05, "{steps}");
    }

    #[test]
    fn a_moved_loop_is_heard() {
        let a = Audition::default();
        a.set_rate(44100.0);
        let mut k = keybank(1000);
        k.set_looping(Loop::Forward);
        let mut s = vec![16384i16; 1000];
        s[100..200].fill(-16384);
        a.play(Voice::new(k, vec![s], 60).unwrap());
        render(&a, 300);
        k.set_loop_start(100);
        k.set_end(199);
        a.set_points(k);
        let out = render(&a, 2000);
        assert!(out[1999] < -0.3, "{}", out[1999]);
    }

    #[test]
    fn loops_until_stopped() {
        let a = Audition::default();
        a.set_rate(44100.0);
        let mut k = keybank(1000);
        k.set_looping(Loop::Forward);
        k.set_loop_start(500);
        a.play(Voice::new(k, vec![vec![16384; 1000]], 60).unwrap());
        let out = render(&a, 5000);
        assert!(out[4900] > 0.3);
        a.stop();
        render(&a, 1000);
        assert!(!a.playing());
    }
}
