//! The sampler: plays notes into the MODX one at a time, records what
//! comes back over its USB audio, and makes an instrument of it. Each note
//! is cut out of the recording (silence trimmed, a loop found for held
//! sounds if asked), written as a 24-bit WAV carrying its root key and
//! loop, and mapped in an SFZ file; a MODX Library file with the samples
//! as one waveform can be made too.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::song::Song;

/// How the samples' level is raised before they're written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Normalize {
    Off,
    /// One gain for every note, the loudest peaking at [`TOP`]: the
    /// layers keep their difference.
    Together,
    /// Each note peaking at [`TOP`] on its own.
    Each,
}

/// Where normalizing puts the loudest peak: -1 dB.
pub const TOP: f32 = 0.891;

/// What to sample.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub name: String,
    /// The channel played, 0..15: the Part to sample.
    pub channel: u8,
    /// The lowest and highest keys sampled, and the keys between samples.
    pub low: u8,
    pub high: u8,
    pub step: u8,
    /// The velocity of each layer, softest first.
    pub velocities: Vec<u8>,
    /// How long a note is held, and how long its release is kept, in
    /// seconds.
    pub hold: f64,
    pub release: f64,
    /// Find a loop in held notes.
    pub loops: bool,
    /// Make a MODX Library file too.
    pub modx: bool,
    /// The MIDI port the notes go to: another synth's; `None` for the
    /// MODX.
    pub midi_port: Option<String>,
    /// The audio ports recorded; `None` for the MODX's Main L&R (which
    /// carry its A/D Input too).
    pub audio: Option<(String, String)>,
    pub normalize: Normalize,
    /// How many times each note is sampled, played in turn by the SFZ.
    pub round_robins: u8,
    /// Keep what sounds after each key is let go as a sample of its own,
    /// played on key up by the SFZ.
    pub releases: bool,
}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            name: "Sampled".into(),
            channel: 0,
            low: 24,
            high: 108,
            step: 3,
            velocities: vec![64, 127],
            hold: 3.0,
            release: 2.0,
            loops: false,
            modx: true,
            midi_port: None,
            audio: None,
            normalize: Normalize::Together,
            round_robins: 1,
            releases: false,
        }
    }
}

/// One note played: its key, velocity and when it starts, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub key: u8,
    pub vel: u8,
    /// Which round robin, from 1.
    pub rr: u8,
    pub at: f64,
}

/// Seconds of quiet before the first note and between notes.
const GAP: f64 = 0.6;
/// Louder than this starts a note: about -60 dB.
const ONSET: f32 = 0.001;
/// Quieter than this, to the end, is silence: about -70 dB.
const SILENT: f32 = 0.000_3;

impl Plan {
    /// A short plan for checking the level: the lowest, middle and
    /// highest keys at the loudest velocity.
    pub fn level_check(&self) -> Plan {
        let (lo, hi) = (self.low.min(self.high), self.high.max(self.low));
        Plan {
            low: lo,
            high: hi,
            step: ((hi - lo) / 2).max(1),
            velocities: vec![self.layers().last().copied().unwrap_or(127)],
            hold: self.hold.min(2.0),
            release: self.release.min(1.0),
            loops: false,
            modx: false,
            round_robins: 1,
            releases: false,
            ..self.clone()
        }
    }

    pub fn keys(&self) -> Vec<u8> {
        let step = self.step.max(1) as usize;
        let mut k: Vec<u8> = (self.low..=self.high.max(self.low)).step_by(step).collect();
        if k.last() != Some(&self.high.max(self.low)) {
            k.push(self.high.max(self.low));
        }
        k
    }

    fn layers(&self) -> Vec<u8> {
        let mut v: Vec<u8> = self.velocities.iter().map(|v| (*v).clamp(1, 127)).collect();
        v.sort_unstable();
        v.dedup();
        if v.is_empty() {
            v.push(100);
        }
        v
    }

    /// Every note, in the order played.
    pub fn shots(&self) -> Vec<Shot> {
        let each = self.hold + self.release + GAP;
        let mut out = Vec::new();
        for key in self.keys() {
            for vel in self.layers() {
                for rr in 1..=self.round_robins.max(1) {
                    out.push(Shot {
                        key,
                        vel,
                        rr,
                        at: GAP + out.len() as f64 * each,
                    });
                }
            }
        }
        out
    }

    /// How long sampling takes, in seconds.
    pub fn seconds(&self) -> f64 {
        GAP + self.shots().len() as f64 * (self.hold + self.release + GAP)
    }

    /// The notes as a song to play into the MODX.
    pub fn song(&self) -> Song {
        let ch = self.channel & 0x0F;
        let mut events = Vec::new();
        for s in self.shots() {
            events.push((s.at, vec![0x90 | ch, s.key, s.vel]));
            events.push((s.at + self.hold, vec![0x80 | ch, s.key, 0]));
        }
        let length = events.last().map_or(0.0, |e| e.0) + self.release;
        Song {
            name: self.name.clone(),
            tracks: Vec::new(),
            events,
            bpm: 120.0,
            beats: 4,
            length,
        }
    }

    /// The keys each sampled key plays: halfway to its neighbours, the
    /// lowest down to 0 and the highest up to 127.
    pub fn key_ranges(&self) -> Vec<(u8, u8, u8)> {
        let keys = self.keys();
        keys.iter()
            .enumerate()
            .map(|(i, &k)| {
                let lo = if i == 0 {
                    0
                } else {
                    (keys[i - 1] as u16 + k as u16) / 2 + 1
                };
                let hi = keys
                    .get(i + 1)
                    .map_or(127, |&n| ((k as u16 + n as u16) / 2) as u8);
                (lo as u8, hi, k)
            })
            .collect()
    }

    /// The velocities each layer plays: from just above the softer layer's
    /// up to its own, the loudest up to 127.
    pub fn velocity_ranges(&self) -> Vec<(u8, u8, u8)> {
        let v = self.layers();
        v.iter()
            .enumerate()
            .map(|(i, &x)| {
                let lo = if i == 0 { 1 } else { v[i - 1] + 1 };
                let hi = if i + 1 == v.len() { 127 } else { x };
                (lo, hi, x)
            })
            .collect()
    }
}

/// A note cut out of the recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub shot: Shot,
    pub frames: Vec<[f32; 2]>,
    /// The loop's first and last frame.
    pub looped: Option<(u32, u32)>,
    /// What sounded from the key's release on.
    pub release: Option<Vec<[f32; 2]>>,
}

fn level(f: &[f32; 2]) -> f32 {
    f[0].abs().max(f[1].abs())
}

/// Cuts each note out of `frames`, a recording of [`Plan::song`] that
/// started a little before it (by however long the MODX and the audio
/// took): the first sound found sets that delay for every note. Notes
/// that made no sound are left out.
pub fn cut(plan: &Plan, frames: &[[f32; 2]], rate: u32) -> Vec<Cut> {
    let shots = plan.shots();
    let Some(first) = shots.first() else {
        return Vec::new();
    };
    let r = rate as f64;
    let at = |t: f64| (t * r).round() as isize;
    // The noise before the first note (an analog synth's hiss, an input's
    // hum) raises where sound starts and ends.
    let quiet = &frames[..((first.at * 0.5 * r) as usize).min(frames.len())];
    let floor = quiet.iter().map(level).fold(0.0f32, f32::max);
    let (onset, silent) = (ONSET.max(floor * 4.0), SILENT.max(floor * 2.0));
    // The delay: where the first note starts sounding, against when it was
    // played.
    let search = at(first.at + plan.hold + plan.release).clamp(0, frames.len() as isize) as usize;
    let Some(heard) = frames[..search].iter().position(|f| level(f) > onset) else {
        return Vec::new();
    };
    let delay = heard as isize - at(first.at);
    let each = plan.hold + plan.release + GAP;
    let pre = (0.002 * r) as usize;
    let mut out = Vec::new();
    for s in &shots {
        let from = (at(s.at - 0.05) + delay).max(0) as usize;
        let to = ((at(s.at + each - 0.1) + delay).max(0) as usize).min(frames.len());
        if from >= to {
            continue;
        }
        let w = &frames[from..to];
        let Some(start) = w.iter().position(|f| level(f) > onset) else {
            continue;
        };
        // Just past the last frame that sounds.
        let end = w.iter().rposition(|f| level(f) > silent).unwrap_or(start) + 1;
        let start = start.saturating_sub(pre);
        let end = (end + (0.05 * r) as usize).min(w.len());
        let mut v = w[start..end].to_vec();
        fade_out(&mut v, (0.01 * r) as usize);
        // From the note off, faded in over 5 ms.
        let release = plan
            .releases
            .then(|| at(s.at + plan.hold) + delay - (from + start) as isize)
            .filter(|&off| off > 0 && (off as usize) + (0.02 * r) as usize <= v.len())
            .map(|off| {
                let mut t = v[off as usize..].to_vec();
                let n = ((0.005 * r) as usize).min(t.len());
                for (i, f) in t.iter_mut().take(n).enumerate() {
                    let g = i as f32 / n as f32;
                    f[0] *= g;
                    f[1] *= g;
                }
                t
            });
        let looped = if plan.loops {
            let held = ((plan.hold * r) as usize).min(v.len());
            find_loop(&v[..held], rate)
        } else {
            None
        };
        out.push(Cut {
            shot: *s,
            frames: v,
            looped,
            release,
        });
    }
    out
}

fn fade_out(v: &mut [[f32; 2]], n: usize) {
    let n = n.min(v.len());
    let len = v.len();
    for i in 0..n {
        let g = i as f32 / n as f32;
        let f = &mut v[len - 1 - i];
        f[0] *= g;
        f[1] *= g;
    }
}

/// A loop in a held sound: its start and end, both where the sound
/// rises through zero, chosen so the sound just after each is as alike as
/// can be found. Searched between 35% and 90% of the way through; `None`
/// when that's under half a second.
pub fn find_loop(v: &[[f32; 2]], rate: u32) -> Option<(u32, u32)> {
    let mono: Vec<f32> = v.iter().map(|f| (f[0] + f[1]) * 0.5).collect();
    let (a, b) = (mono.len() * 35 / 100, mono.len() * 90 / 100);
    let shortest = rate as usize / 2;
    if b <= a + shortest {
        return None;
    }
    const W: usize = 256;
    let rising = |i: usize| mono[i - 1] <= 0.0 && mono[i] > 0.0;
    let ups: Vec<usize> = (a.max(1)..b.saturating_sub(W))
        .filter(|&i| rising(i))
        .collect();
    if ups.len() < 2 {
        return None;
    }
    // Ends near the end of the range, starts anywhere before them.
    let ends: Vec<usize> = ups.iter().rev().take(40).copied().collect();
    let stride = (ups.len() / 300).max(1);
    let mut best: Option<(f32, usize, usize)> = None;
    for &e in &ends {
        for &s in ups.iter().step_by(stride) {
            if e < s + shortest {
                break;
            }
            let d: f32 = (0..W).map(|k| (mono[s + k] - mono[e + k]).powi(2)).sum();
            if best.is_none_or(|(bd, ..)| d < bd) {
                best = Some((d, s, e));
            }
        }
    }
    best.map(|(_, s, e)| (s as u32, e as u32 - 1))
}

/// How loud the notes came in.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    /// The loudest sample, 0..1 (1 = full scale).
    pub peak: f32,
    /// The notes that clipped.
    pub clipped: Vec<Shot>,
}

/// Whether a note clipped: a sample at full scale, or the wave held flat
/// at the same loud value for several samples, as a clipped input does
/// before it reaches the computer.
pub fn clips(frames: &[[f32; 2]]) -> bool {
    for ch in 0..2 {
        let mut run = 0;
        let mut last = f32::NAN;
        for f in frames {
            let x = f[ch];
            if x.abs() >= 0.999 {
                return true;
            }
            if x.abs() > 0.5 && x == last {
                run += 1;
                if run >= 3 {
                    return true;
                }
            } else {
                run = 0;
            }
            last = x;
        }
    }
    false
}

pub fn level_of(cuts: &[Cut]) -> Level {
    Level {
        peak: cuts
            .iter()
            .flat_map(|c| c.frames.iter())
            .map(level)
            .fold(0.0, f32::max),
        clipped: cuts
            .iter()
            .filter(|c| clips(&c.frames))
            .map(|c| c.shot)
            .collect(),
    }
}

pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// What to do about the level: turn it down if it clipped, up if it's
/// quiet.
pub fn advice(l: &Level) -> String {
    if !l.clipped.is_empty() {
        let mut names: Vec<String> = l
            .clipped
            .iter()
            .take(4)
            .map(|s| format!("{} v{}", crate::song::note_name(s.key), s.vel))
            .collect();
        if l.clipped.len() > 4 {
            names.push("…".into());
        }
        return format!(
            "Clipping: {} note{} ({}). Turn the gain down (the synth's volume, or the A/D \
             Input's Gain knob on the MODX) and try again.",
            l.clipped.len(),
            if l.clipped.len() == 1 { "" } else { "s" },
            names.join(", ")
        );
    }
    let p = db(l.peak);
    if p < -18.0 {
        format!(
            "Quiet: the loudest note peaks at {p:.1} dB. Turn the gain up for less noise, \
             to peak around -6 dB."
        )
    } else if p > -1.0 {
        format!("Close to clipping: the loudest note peaks at {p:.1} dB. A little lower is safer.")
    } else {
        format!("The level is good: the loudest note peaks at {p:.1} dB.")
    }
}

/// The cuts made louder as `how` says; the gain, in dB, for one gain.
pub fn normalized(cuts: &[Cut], how: Normalize) -> (Vec<Cut>, Option<f32>) {
    let gain = |peak: f32| (TOP / peak.max(1e-6)).min(100.0);
    let scale = |c: &Cut, g: f32| {
        let s = |v: &Vec<[f32; 2]>| v.iter().map(|f| [f[0] * g, f[1] * g]).collect();
        Cut {
            frames: s(&c.frames),
            release: c.release.as_ref().map(s),
            ..c.clone()
        }
    };
    match how {
        Normalize::Off => (cuts.to_vec(), None),
        Normalize::Together => {
            let g = gain(level_of(cuts).peak);
            (cuts.iter().map(|c| scale(c, g)).collect(), Some(db(g)))
        }
        Normalize::Each => (
            cuts.iter()
                .map(|c| scale(c, gain(c.frames.iter().map(level).fold(0.0, f32::max))))
                .collect(),
            None,
        ),
    }
}

/// What the level meter says about the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing coming in.
    Silent,
    TooLow,
    Ok,
    TooHot,
}

/// A level meter for setting the input's gain before sampling: the level
/// now, the loudest of the last few seconds, and whether it clipped since
/// it was reset.
#[derive(Clone, Debug, Default)]
pub struct Meter {
    /// The loudest sample in each block fed, newest last, with its length.
    blocks: std::collections::VecDeque<(f32, usize)>,
    /// The level now, falling back slowly.
    pub now: f32,
    pub clipped: bool,
}

/// How long the meter holds its loudest peak, in seconds.
pub const HOLD: f64 = 3.0;

impl Meter {
    pub fn feed(&mut self, frames: &[[f32; 2]], rate: u32) {
        if frames.is_empty() {
            return;
        }
        let peak = frames.iter().map(level).fold(0.0, f32::max);
        if clips(frames) {
            self.clipped = true;
        }
        // Falls 20 dB a second.
        let fall = 10f32.powf(-20.0 / 20.0 * frames.len() as f32 / rate.max(1) as f32);
        self.now = peak.max(self.now * fall);
        self.blocks.push_back((peak, frames.len()));
        let keep = (HOLD * rate as f64) as usize;
        let mut total: usize = self.blocks.iter().map(|b| b.1).sum();
        while total > keep && self.blocks.len() > 1 {
            total -= self.blocks.pop_front().map_or(0, |b| b.1);
        }
    }

    /// The loudest peak of the last [`HOLD`] seconds.
    pub fn held(&self) -> f32 {
        self.blocks.iter().map(|b| b.0).fold(0.0, f32::max)
    }

    pub fn reset(&mut self) {
        *self = Meter::default();
    }

    /// Too hot once it's clipped or peaked over -1 dB, too low under
    /// -18 dB, silent under -60 dB.
    pub fn verdict(&self) -> Verdict {
        let p = db(self.held());
        if self.clipped || p > -1.0 {
            Verdict::TooHot
        } else if p < -60.0 {
            Verdict::Silent
        } else if p < -18.0 {
            Verdict::TooLow
        } else {
            Verdict::Ok
        }
    }
}

/// A sample's file name: the plan's name, its note and velocity.
pub fn file_name(plan: &Plan, s: &Shot) -> String {
    let safe: String = plan
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let rr = if plan.round_robins > 1 {
        format!("_rr{}", s.rr)
    } else {
        String::new()
    };
    format!(
        "{safe}_{}_v{:03}{rr}.wav",
        crate::song::note_name(s.key).replace('#', "s"),
        s.vel
    )
}

/// A release sample's file name: its note's, ending "_rel".
pub fn release_name(plan: &Plan, s: &Shot) -> String {
    file_name(plan, s).replace(".wav", "_rel.wav")
}

/// A 24-bit stereo WAV, with a `smpl` chunk giving its root key and loop.
pub fn wav24(rate: u32, frames: &[[f32; 2]], root: u8, looped: Option<(u32, u32)>) -> Vec<u8> {
    let data = frames.len() * 6;
    let smpl = 36 + if looped.is_some() { 24 } else { 0 };
    let mut b = Vec::with_capacity(data + 120);
    b.extend(b"RIFF");
    b.extend(((4 + 24 + 8 + smpl + 8 + data) as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 6).to_le_bytes());
    b.extend(6u16.to_le_bytes());
    b.extend(24u16.to_le_bytes());
    b.extend(b"smpl");
    b.extend((smpl as u32).to_le_bytes());
    let period = 1_000_000_000u32 / rate.max(1);
    for v in [0, 0, period, root as u32, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    b.extend(u32::from(looped.is_some()).to_le_bytes());
    b.extend(0u32.to_le_bytes());
    if let Some((s, e)) = looped {
        for v in [0, 0, s, e, 0, 0] {
            b.extend(v.to_le_bytes());
        }
    }
    b.extend(b"data");
    b.extend((data as u32).to_le_bytes());
    for f in frames {
        for x in f {
            let v = (x.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
            b.extend(&v.to_le_bytes()[..3]);
        }
    }
    b
}

/// The SFZ file mapping the samples.
pub fn sfz(plan: &Plan, cuts: &[Cut]) -> String {
    let keys = plan.key_ranges();
    let vels = plan.velocity_ranges();
    let mut s = format!(
        "// {}: sampled by OpenMODX.\n\n<control>\ndefault_path=samples/\n\n<global>\nampeg_release={:.2}\n\n",
        plan.name,
        // With release samples the note itself stops quickly: its release
        // plays the rest.
        if plan.releases {
            0.03
        } else {
            (plan.release * 0.5).max(0.05)
        }
    );
    let rrs = plan.round_robins.max(1);
    for c in cuts {
        let Some(&(lokey, hikey, _)) = keys.iter().find(|k| k.2 == c.shot.key) else {
            continue;
        };
        let Some(&(lovel, hivel, _)) = vels.iter().find(|v| v.2 == c.shot.vel) else {
            continue;
        };
        s.push_str(&format!(
            "<region> sample={} pitch_keycenter={} lokey={lokey} hikey={hikey} lovel={lovel} hivel={hivel}",
            file_name(plan, &c.shot),
            c.shot.key
        ));
        if rrs > 1 {
            s.push_str(&format!(" seq_length={rrs} seq_position={}", c.shot.rr));
        }
        if let Some((a, b)) = c.looped {
            s.push_str(&format!(
                " loop_mode=loop_continuous loop_start={a} loop_end={b}"
            ));
        }
        s.push('\n');
        // The first round robin's release, for every one.
        if c.release.is_some() && c.shot.rr == 1 {
            s.push_str(&format!(
                "<region> sample={} trigger=release pitch_keycenter={} lokey={lokey} \
                 hikey={hikey} lovel={lovel} hivel={hivel} ampeg_release={:.2}\n",
                release_name(plan, &c.shot),
                c.shot.key,
                plan.release.max(0.05)
            ));
        }
    }
    s
}

/// A MODX Library file holding the samples as one waveform, with a
/// Performance that plays it.
pub fn modx_file(plan: &Plan, cuts: &[Cut], rate: u32) -> Result<ysfc::File, String> {
    use ysfc::import::Take;
    let keys = plan.key_ranges();
    let vels = plan.velocity_ranges();
    let mut takes = Vec::new();
    // A waveform can't take turns: the first round robin only.
    for c in cuts.iter().filter(|c| c.shot.rr == 1) {
        let (Some(k), Some(v)) = (
            keys.iter().find(|k| k.2 == c.shot.key),
            vels.iter().find(|v| v.2 == c.shot.vel),
        ) else {
            continue;
        };
        let pcm = |ch: usize| -> Vec<i16> {
            c.frames
                .iter()
                .map(|f| (f[ch].clamp(-1.0, 1.0) * 32767.0).round() as i16)
                .collect()
        };
        let sound = ysfc::wav::Sound {
            rate,
            channels: vec![pcm(0), pcm(1)],
            root: Some(c.shot.key),
            looped: c.looped,
        };
        let mut t = Take::new(&file_name(plan, &c.shot), sound);
        t.keys = (k.0, k.1);
        t.velocities = (v.0, v.1);
        takes.push(t);
    }
    let mut file = ysfc::File::new(ysfc::build::MODX_VERSION);
    let first = file.next_sample_number();
    let mut keybanks = Vec::new();
    let mut sounds = Vec::new();
    for t in &takes {
        keybanks.extend(t.keybanks(first + keybanks.len() as u32));
        sounds.extend(t.sound.channels.iter().cloned());
    }
    if keybanks.len() > ysfc::build::MAX_KEYBANKS {
        return Err(format!(
            "{} samples make {} keybanks, more than the {} a MODX waveform holds: sample \
             fewer keys or layers for the MODX file",
            takes.len(),
            keybanks.len(),
            ysfc::build::MAX_KEYBANKS
        ));
    }
    let name: String = plan.name.chars().take(ysfc::build::NAME_LENGTH).collect();
    let n = file.add_waveform(&name, ysfc::build::NO_CATEGORY, &keybanks, &sounds);
    file.add_performance(&name, n);
    Ok(file)
}

/// Writes the instrument into a new folder in `dir`: the WAVs in
/// `samples`, the SFZ beside them, and the MODX file if asked. Nothing
/// already there is written over.
pub fn write(
    plan: &Plan,
    cuts: &[Cut],
    rate: u32,
    dir: &Path,
) -> Result<(PathBuf, String), String> {
    if cuts.is_empty() {
        return Err("Nothing sounded: check the synth plays on that channel and port.".into());
    }
    let heard = advice(&level_of(cuts));
    let (cuts, gain) = normalized(cuts, plan.normalize);
    let cuts = &cuts[..];
    // A folder of its own: "Name", else "Name 2" and so on.
    let folder = (1..)
        .map(|n| {
            if n == 1 {
                dir.join(&plan.name)
            } else {
                dir.join(format!("{} {n}", plan.name))
            }
        })
        .find(|f| !f.exists())
        .expect("a free name");
    let samples = folder.join("samples");
    std::fs::create_dir_all(&samples).map_err(|e| format!("{}: {e}", samples.display()))?;
    let new = |path: &Path, bytes: &[u8]| -> Result<(), String> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        f.write_all(bytes)
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    for c in cuts {
        new(
            &samples.join(file_name(plan, &c.shot)),
            &wav24(rate, &c.frames, c.shot.key, c.looped),
        )?;
        if let Some(r) = &c.release {
            new(
                &samples.join(release_name(plan, &c.shot)),
                &wav24(rate, r, c.shot.key, None),
            )?;
        }
    }
    new(
        &folder.join(format!("{}.sfz", plan.name)),
        sfz(plan, cuts).as_bytes(),
    )?;
    let mut said = format!(
        "Sampled {} notes into {}.",
        cuts.len(),
        crate::library::short(&folder)
    );
    if plan.modx {
        match modx_file(plan, cuts, rate) {
            Ok(f) => {
                new(&folder.join(format!("{}.X8L", plan.name)), &f.write())?;
                said.push_str(" The MODX file is beside it.");
            }
            Err(e) => said.push_str(&format!(" No MODX file: {e}.")),
        }
    }
    match (plan.normalize, gain) {
        (Normalize::Together, Some(g)) => said.push_str(&format!(" Normalized by {g:+.1} dB.")),
        (Normalize::Each, _) => said.push_str(" Each note normalized."),
        _ => {}
    }
    said.push(' ');
    said.push_str(&heard);
    Ok((folder, said))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Plan {
        Plan {
            name: "Test".into(),
            low: 48,
            high: 60,
            step: 6,
            velocities: vec![127, 64],
            hold: 0.5,
            release: 0.2,
            ..Plan::default()
        }
    }

    #[test]
    fn maps_keys_and_layers() {
        let p = plan();
        assert_eq!(p.keys(), vec![48, 54, 60]);
        assert_eq!(
            p.key_ranges(),
            vec![(0, 51, 48), (52, 57, 54), (58, 127, 60)]
        );
        assert_eq!(p.velocity_ranges(), vec![(1, 64, 64), (65, 127, 127)]);
        assert_eq!(p.shots().len(), 6);
        let song = p.song();
        assert_eq!(song.events.len(), 12);
        assert_eq!(song.events[0].1, vec![0x90, 48, 64]);
    }

    #[test]
    fn cuts_notes_out_of_a_late_recording() {
        let p = plan();
        let rate = 1000;
        let late = 0.25;
        let mut frames = vec![[0.0f32; 2]; (p.seconds() * rate as f64) as usize + 500];
        for s in p.shots() {
            let from = ((s.at + late) * rate as f64) as usize;
            for f in &mut frames[from..from + 400] {
                *f = [0.5, -0.5];
            }
        }
        let cuts = cut(&p, &frames, rate);
        assert_eq!(cuts.len(), 6);
        for c in &cuts {
            // 400 frames of sound, 2 before it, 50 after.
            assert_eq!(c.frames.len(), 402 + 50);
        }
        let text = sfz(&p, &cuts);
        assert!(text.contains("sample=Test_C2_v064.wav pitch_keycenter=48 lokey=0 hikey=51"));
    }

    #[test]
    fn hiss_before_the_notes_is_not_a_note() {
        let p = plan();
        let rate = 1000;
        let mut frames = vec![[0.0f32; 2]; (p.seconds() * rate as f64) as usize + 500];
        for (i, f) in frames.iter_mut().enumerate() {
            let n = if i % 2 == 0 { 0.003 } else { -0.003 };
            *f = [n, n];
        }
        for s in p.shots() {
            let from = ((s.at + 0.1) * rate as f64) as usize;
            for f in &mut frames[from..from + 400] {
                *f = [0.5, -0.5];
            }
        }
        let cuts = cut(&p, &frames, rate);
        assert_eq!(cuts.len(), 6);
        assert!(cuts.iter().all(|c| c.frames.len() == 452));
    }

    #[test]
    fn tells_clipping_and_quiet_apart() {
        let cut = |x: f32| Cut {
            shot: Shot {
                key: 60,
                vel: 127,
                rr: 1,
                at: 0.0,
            },
            frames: (0..100)
                .map(|i| if i % 2 == 0 { [x, x] } else { [-x, -x] })
                .collect(),
            looped: None,
            release: None,
        };
        let mut flat = cut(0.6);
        for f in &mut flat.frames[10..16] {
            *f = [0.7, 0.7];
        }
        assert!(advice(&level_of(&[cut(1.0)])).starts_with("Clipping: 1 note (C3 v127)"));
        assert!(advice(&level_of(&[flat])).starts_with("Clipping"));
        assert!(advice(&level_of(&[cut(0.05)])).starts_with("Quiet"));
        assert!(advice(&level_of(&[cut(0.5)])).starts_with("The level is good"));
        let (n, g) = normalized(&[cut(0.5), cut(0.25)], Normalize::Together);
        assert!((n[0].frames[0][0] - TOP).abs() < 1e-4);
        assert!((n[1].frames[0][0] - TOP / 2.0).abs() < 1e-4);
        assert!((g.unwrap() - db(TOP / 0.5)).abs() < 1e-3);
        let (n, _) = normalized(&[cut(0.5), cut(0.25)], Normalize::Each);
        assert!((n[1].frames[0][0] - TOP).abs() < 1e-4);
        let p = plan().level_check();
        assert_eq!(p.keys(), vec![48, 54, 60]);
        assert_eq!(p.velocities, vec![127]);
    }

    #[test]
    fn round_robins_and_releases() {
        let p = Plan {
            round_robins: 2,
            releases: true,
            ..plan()
        };
        assert_eq!(p.shots().len(), 12);
        let rate = 1000;
        let mut frames = vec![[0.0f32; 2]; (p.seconds() * rate as f64) as usize + 500];
        // Each note sounds through its hold and 100 ms past it.
        for s in p.shots() {
            let from = (s.at * rate as f64) as usize;
            for f in &mut frames[from..from + 600] {
                *f = [0.5, -0.5];
            }
        }
        let cuts = cut(&p, &frames, rate);
        assert_eq!(cuts.len(), 12);
        // Hold is 500 ms: the release starts 2 ms of lead-in later.
        assert_eq!(cuts[0].release.as_ref().map(Vec::len), Some(652 - 502));
        let text = sfz(&p, &cuts);
        assert!(text.contains("Test_C2_v064_rr2.wav"));
        assert!(text.contains("seq_length=2 seq_position=2"));
        assert_eq!(text.matches("trigger=release").count(), 6);
        assert!(text.contains("ampeg_release=0.03"));
        let f = modx_file(&p, &cuts, 1000).unwrap();
        assert_eq!(
            ysfc::File::read(&f.write()).unwrap().waveforms()[0]
                .keybanks
                .len(),
            12
        );
    }

    #[test]
    fn the_meter_says_too_low_ok_and_too_hot() {
        let rate = 1000;
        let tone = |x: f32| -> Vec<[f32; 2]> {
            (0..100)
                .map(|i| if i % 2 == 0 { [x, x] } else { [-x, -x] })
                .collect()
        };
        let mut m = Meter::default();
        assert_eq!(m.verdict(), Verdict::Silent);
        m.feed(&tone(0.05), rate);
        assert_eq!(m.verdict(), Verdict::TooLow);
        m.feed(&tone(0.5), rate);
        assert_eq!(m.verdict(), Verdict::Ok);
        // Held for three seconds, then let go.
        for _ in 0..40 {
            m.feed(&tone(0.05), rate);
        }
        assert_eq!(m.verdict(), Verdict::TooLow);
        m.feed(&tone(1.0), rate);
        assert_eq!(m.verdict(), Verdict::TooHot);
        for _ in 0..40 {
            m.feed(&tone(0.5), rate);
        }
        // Clipping stays until reset.
        assert_eq!(m.verdict(), Verdict::TooHot);
        m.reset();
        m.feed(&tone(0.5), rate);
        assert_eq!(m.verdict(), Verdict::Ok);
    }

    #[test]
    fn finds_a_loop_in_a_steady_tone() {
        let rate = 8000;
        let v: Vec<[f32; 2]> = (0..rate * 3)
            .map(|i| {
                let x = (i as f32 * 2.0 * std::f32::consts::PI * 100.0 / rate as f32).sin();
                [x, x]
            })
            .collect();
        let (s, e) = find_loop(&v, rate).expect("a loop");
        // A whole number of cycles of 80 frames.
        assert_eq!((e + 1 - s) % 80, 0);
        assert!(e - s >= rate / 2);
    }

    #[test]
    fn writes_a_wav_with_its_root_and_loop() {
        let w = wav24(44100, &[[0.5, -0.5]; 10], 60, Some((2, 8)));
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize,
            w.len() - 8
        );
        let s = ysfc::wav::Sound::read(&w).unwrap();
        assert_eq!(s.root, Some(60));
        assert_eq!(s.looped, Some((2, 8)));
        assert_eq!(s.frames(), 10);
    }

    #[test]
    fn makes_a_modx_file() {
        let p = plan();
        let cuts: Vec<Cut> = p
            .shots()
            .into_iter()
            .map(|shot| Cut {
                shot,
                frames: vec![[0.1, 0.1]; 100],
                looped: None,
                release: None,
            })
            .collect();
        let f = modx_file(&p, &cuts, 44100).unwrap();
        let back = ysfc::File::read(&f.write()).unwrap();
        assert_eq!(back.waveforms().len(), 1);
        assert_eq!(back.waveforms()[0].keybanks.len(), 12);
    }
}
