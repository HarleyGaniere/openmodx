//! MIDI files: read into notes for the piano roll and into timed events
//! for playing into the MODX, and played on a thread of their own.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// In seconds from the start.
    pub start: f64,
    pub length: f64,
    pub key: u8,
    pub velocity: u8,
    /// 0..15.
    pub channel: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub name: String,
    pub notes: Vec<Note>,
    /// The channels its notes are on.
    pub channels: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub name: String,
    pub tracks: Vec<Track>,
    /// Every channel message, in order: when, in seconds, and its bytes.
    pub events: Vec<(f64, Vec<u8>)>,
    /// The first tempo, in beats a minute.
    pub bpm: f64,
    /// The first time signature's beats a bar.
    pub beats: u8,
    /// Seconds from the start to the last event.
    pub length: f64,
}

impl Song {
    pub fn load(path: &Path) -> Result<Song, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Song::parse(&bytes, &name)
    }

    pub fn parse(bytes: &[u8], name: &str) -> Result<Song, String> {
        let smf = Smf::parse(bytes).map_err(|e| format!("{name}: not a MIDI file ({e})"))?;
        let ppq = match smf.header.timing {
            Timing::Metrical(t) => t.as_int() as f64,
            Timing::Timecode(..) => {
                return Err(format!("{name}: SMPTE timed MIDI files aren't read yet"))
            }
        };

        // The tempo map, from every track (type 1 files keep it in the first).
        let mut tempos: Vec<(u64, u32)> = Vec::new();
        let mut beats = 4u8;
        let mut first_sig = true;
        for track in &smf.tracks {
            let mut tick = 0u64;
            for e in track {
                tick += e.delta.as_int() as u64;
                match e.kind {
                    TrackEventKind::Meta(MetaMessage::Tempo(t)) => tempos.push((tick, t.as_int())),
                    TrackEventKind::Meta(MetaMessage::TimeSignature(n, ..)) if first_sig => {
                        beats = n.max(1);
                        first_sig = false;
                    }
                    _ => {}
                }
            }
        }
        tempos.sort_by_key(|t| t.0);
        if tempos.first().is_none_or(|t| t.0 > 0) {
            tempos.insert(0, (0, 500_000));
        }
        let secs = |tick: u64| -> f64 {
            let mut s = 0.0;
            let mut last = (0u64, 500_000u32);
            for &(t, us) in &tempos {
                if t > tick {
                    break;
                }
                s += (t - last.0) as f64 * last.1 as f64 / ppq / 1e6;
                last = (t, us);
            }
            s + (tick - last.0) as f64 * last.1 as f64 / ppq / 1e6
        };

        let mut song = Song {
            name: name.to_string(),
            bpm: 60e6 / tempos[0].1 as f64,
            beats,
            ..Song::default()
        };
        for (i, track) in smf.tracks.iter().enumerate() {
            let mut t = Track {
                name: format!("Track {}", i + 1),
                ..Track::default()
            };
            let mut tick = 0u64;
            // Notes sounding: (channel, key) -> (start, velocity).
            let mut on: std::collections::HashMap<(u8, u8), (f64, u8)> = Default::default();
            for e in track {
                tick += e.delta.as_int() as u64;
                let at = secs(tick);
                match e.kind {
                    TrackEventKind::Meta(MetaMessage::TrackName(n)) => {
                        let n = String::from_utf8_lossy(n).trim().to_string();
                        if !n.is_empty() {
                            t.name = n;
                        }
                    }
                    TrackEventKind::Midi { channel, message } => {
                        let ch = channel.as_int();
                        let mut raw = Vec::new();
                        let live = TrackEventKind::Midi { channel, message };
                        if live
                            .as_live_event()
                            .map(|l| l.write_std(&mut raw))
                            .is_some()
                            && !raw.is_empty()
                        {
                            song.events.push((at, raw));
                        }
                        let (key, vel, start) = match message {
                            MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                                (key.as_int(), vel.as_int(), true)
                            }
                            MidiMessage::NoteOn { key, .. } | MidiMessage::NoteOff { key, .. } => {
                                (key.as_int(), 0, false)
                            }
                            _ => continue,
                        };
                        if let Some((s, v)) = on.remove(&(ch, key)) {
                            t.notes.push(Note {
                                start: s,
                                length: at - s,
                                key,
                                velocity: v,
                                channel: ch,
                            });
                        }
                        if start {
                            on.insert((ch, key), (at, vel));
                        }
                        if !t.channels.contains(&ch) {
                            t.channels.push(ch);
                        }
                    }
                    _ => {}
                }
            }
            // Notes never let go end where the track does.
            let end = secs(tick);
            for ((ch, key), (s, v)) in on {
                t.notes.push(Note {
                    start: s,
                    length: end - s,
                    key,
                    velocity: v,
                    channel: ch,
                });
            }
            t.notes.sort_by(|a, b| a.start.total_cmp(&b.start));
            t.channels.sort();
            if !t.notes.is_empty() || t.name != format!("Track {}", i + 1) || !t.channels.is_empty()
            {
                song.tracks.push(t);
            }
        }
        // Keep the order of events at the same time as they were written.
        song.events.sort_by(|a, b| a.0.total_cmp(&b.0));
        song.length = song.events.last().map_or(0.0, |e| e.0);
        song.tracks
            .retain(|t| !t.notes.is_empty() || !t.channels.is_empty());
        Ok(song)
    }

    /// Seconds a bar takes at the first tempo.
    pub fn bar(&self) -> f64 {
        60.0 / self.bpm * self.beats as f64
    }
}

/// A key's name, C3 for 60, as the MODX names them.
pub fn note_name(k: u8) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", N[k as usize % 12], k as i32 / 12 - 2)
}

/// Plays a song into a MIDI output on a thread of its own.
#[derive(Default)]
pub struct Player {
    stop: Arc<AtomicBool>,
    /// Where it's got to, in microseconds; u64::MAX when stopped.
    at: Arc<AtomicU64>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// Sends one MIDI message.
pub type Out = Box<dyn FnMut(&[u8]) + Send>;

impl Player {
    pub fn new() -> Self {
        let p = Player::default();
        p.at.store(u64::MAX, Ordering::Relaxed);
        p
    }

    /// Plays `song` from `from` seconds, through `out`.
    pub fn play(&self, song: Arc<Song>, from: f64, mut out: Out) {
        self.stop();
        self.stop.store(false, Ordering::Relaxed);
        let stop = self.stop.clone();
        let at = self.at.clone();
        at.store((from * 1e6) as u64, Ordering::Relaxed);
        let handle = std::thread::Builder::new()
            .name("openmodx-player".into())
            .spawn(move || {
                let start = Instant::now() - Duration::from_secs_f64(from);
                // Programs and controllers before `from` still apply.
                for (_, e) in song.events.iter().filter(|(t, _)| *t < from) {
                    if e[0] & 0xF0 != 0x90 && e[0] & 0xF0 != 0x80 {
                        out(e);
                    }
                }
                for (t, e) in song.events.iter().filter(|(t, _)| *t >= from) {
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            silence(&mut out);
                            at.store(u64::MAX, Ordering::Relaxed);
                            return;
                        }
                        let now = start.elapsed().as_secs_f64();
                        at.store((now * 1e6) as u64, Ordering::Relaxed);
                        let wait = t - now;
                        if wait <= 0.0 {
                            break;
                        }
                        std::thread::sleep(Duration::from_secs_f64(wait.min(0.005)));
                    }
                    out(e);
                }
                silence(&mut out);
                at.store(u64::MAX, Ordering::Relaxed);
            })
            .expect("start the player");
        *self.thread.lock().unwrap() = Some(handle);
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
    }

    /// Seconds played, while playing.
    pub fn position(&self) -> Option<f64> {
        match self.at.load(Ordering::Relaxed) {
            u64::MAX => None,
            us => Some(us as f64 / 1e6),
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// All Sound Off and All Notes Off on every channel, and the sustain
/// pedal up.
fn silence(out: &mut Out) {
    for ch in 0..16u8 {
        out(&[0xB0 | ch, 64, 0]);
        out(&[0xB0 | ch, 120, 0]);
        out(&[0xB0 | ch, 123, 0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type 1 file: a tempo track at 120 bpm, then a track on channel 2
    /// with two quarter notes, the second a note-on of velocity 0 for off.
    fn file() -> Vec<u8> {
        let mut f = b"MThd\x00\x00\x00\x06\x00\x01\x00\x02\x01\xE0".to_vec();
        let tempo: &[u8] = &[
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0xFF, 0x2F, 0x00,
        ];
        f.extend(b"MTrk");
        f.extend((tempo.len() as u32).to_be_bytes());
        f.extend(tempo);
        let notes: &[u8] = &[
            0x00, 0xFF, 0x03, 0x04, b'B', b'a', b's', b's', // name
            0x00, 0xC1, 0x05, // program 6
            0x00, 0x91, 0x3C, 0x64, // C3 on
            0x83, 0x60, 0x81, 0x3C, 0x00, // off after 480
            0x00, 0x91, 0x3E, 0x50, // D3 on
            0x83, 0x60, 0x91, 0x3E, 0x00, // off (vel 0) after 480
            0x00, 0xFF, 0x2F, 0x00,
        ];
        f.extend(b"MTrk");
        f.extend((notes.len() as u32).to_be_bytes());
        f.extend(notes);
        f
    }

    #[test]
    fn reads_notes_and_times() {
        let s = Song::parse(&file(), "test").unwrap();
        assert_eq!(s.bpm, 120.0);
        assert_eq!(s.tracks.len(), 1);
        let t = &s.tracks[0];
        assert_eq!(t.name, "Bass");
        assert_eq!(t.channels, vec![1]);
        assert_eq!(t.notes.len(), 2);
        assert_eq!(
            (t.notes[0].key, t.notes[0].start, t.notes[0].length),
            (60, 0.0, 0.5)
        );
        assert_eq!(
            (t.notes[1].key, t.notes[1].start, t.notes[1].velocity),
            (62, 0.5, 0x50)
        );
        assert_eq!(s.events.first().unwrap().1, vec![0xC1, 0x05]);
        assert_eq!(s.length, 1.0);
        assert_eq!(s.bar(), 2.0);
    }

    #[test]
    fn plays_in_time_and_lets_go() {
        let s = Arc::new(Song::parse(&file(), "test").unwrap());
        type Log = Arc<Mutex<Vec<(f64, Vec<u8>)>>>;
        let sent: Log = Default::default();
        let log = sent.clone();
        let t0 = Instant::now();
        let p = Player::new();
        p.play(
            s,
            0.0,
            Box::new(move |m| {
                log.lock()
                    .unwrap()
                    .push((t0.elapsed().as_secs_f64(), m.to_vec()))
            }),
        );
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(p.position(), None);
        let got = sent.lock().unwrap();
        let d3 = got
            .iter()
            .find(|(_, m)| m == &vec![0x91, 0x3E, 0x50])
            .unwrap();
        assert!((d3.0 - 0.5).abs() < 0.05, "{}", d3.0);
        // Ends with every channel silenced.
        assert_eq!(got.last().unwrap().1, vec![0xBF, 123, 0]);
    }
}
