//! MIDI takes and the lanes they're placed on: what's recorded from the
//! MODX and played back into it, kept with the DAW project.
//!
//! A take is a MIDI file. It's written to the project's folder and, as a
//! copy, to the MIDI folder in the OpenMODX folder, where any project can
//! use it again:
//!
//! ```text
//! ~/OpenMODX/MIDI/                     every take, for any project
//! ~/OpenMODX/Projects/<project>/MIDI/  the project's takes
//! ```
//!
//! or, once a folder is chosen for the project (the DAW project's own),
//! `<that folder>/OpenMODX MIDI/` for the project's takes.

use std::path::{Path, PathBuf};

use midly::num::{u15, u24, u28, u4, u7};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use serde::{Deserialize, Serialize};

use crate::library::Folders;
use crate::song::Song;

pub type TakeId = u64;
pub type BlockId = u64;

/// Ticks a quarter note in the files written.
const PPQ: u16 = 960;

/// A take's details, kept with the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TakeInfo {
    pub id: TakeId,
    pub name: String,
    /// The file in the project's folder.
    pub file: PathBuf,
    /// Its length in beats (quarter notes).
    pub beats: f64,
    /// The tempo it was recorded at.
    pub bpm: f64,
    /// When it was made, as `2026-12-15 14:03`.
    pub date: String,
    pub notes: usize,
    /// The channels it plays on, 0..15.
    pub channels: Vec<u8>,
    /// The Performance the MODX was playing when it was recorded.
    #[serde(default)]
    pub performance: String,
}

/// A take placed on a lane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub id: BlockId,
    pub take: TakeId,
    pub lane: usize,
    /// Where it starts, in beats from the project's start.
    pub start: f64,
    /// How far into the take it starts playing, in beats: trimmed off its
    /// front.
    #[serde(default)]
    pub offset: f64,
    /// How much of the take it plays, in beats; `None` plays to its end.
    #[serde(default)]
    pub length: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub name: String,
    pub mute: bool,
    /// Armed: recordings are placed on it.
    pub rec: bool,
    /// The channel it plays on and records, 0..15; `None` keeps each
    /// event's own and records every channel.
    pub channel: Option<u8>,
    /// A colour chosen for it; none takes the next of the usual ones.
    #[serde(default)]
    pub color: Option<[u8; 3]>,
}

impl Lane {
    pub fn new(name: &str) -> Self {
        Lane {
            name: name.into(),
            mute: false,
            rec: false,
            channel: None,
            color: None,
        }
    }

    /// Whether a message on `channel` is recorded on this lane.
    pub fn takes(&self, channel: u8) -> bool {
        self.channel.is_none_or(|c| c == channel)
    }
}

/// The project's takes and lanes; saved with the DAW project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Arrangement {
    /// The project's name: its folder in `~/OpenMODX/Projects`. Empty
    /// until it's needed.
    #[serde(default)]
    pub project: String,
    /// A folder chosen for the project's takes, such as the DAW
    /// project's.
    #[serde(default)]
    pub folder: Option<PathBuf>,
    pub takes: Vec<TakeInfo>,
    pub lanes: Vec<Lane>,
    pub blocks: Vec<Block>,
    pub next_id: u64,
    /// Loop range in beats.
    pub loop_range: (f64, f64),
    pub looping: bool,
    /// Play along with the DAW's transport.
    pub follow_host: bool,
    /// The tempo and time signature when not following the DAW.
    pub bpm: f64,
    pub sig: (u32, u32),
    /// Snap placing and moving takes to beats.
    #[serde(default = "yes")]
    pub snap: bool,
    /// How much later the MODX is heard than the DAW's own audio, in
    /// milliseconds: the lanes play that much early to make up for it.
    #[serde(default)]
    pub delay_ms: f64,
}

fn yes() -> bool {
    true
}

impl Default for Arrangement {
    fn default() -> Self {
        let mut first = Lane::new("Lane 1");
        first.rec = true;
        Arrangement {
            project: String::new(),
            folder: None,
            takes: Vec::new(),
            lanes: vec![first, Lane::new("Lane 2")],
            blocks: Vec::new(),
            next_id: 1,
            loop_range: (0.0, 16.0),
            looping: false,
            follow_host: true,
            bpm: 120.0,
            sig: (4, 4),
            snap: true,
            delay_ms: 0.0,
        }
    }
}

impl Arrangement {
    pub fn next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn take(&self, id: TakeId) -> Option<&TakeInfo> {
        self.takes.iter().find(|t| t.id == id)
    }

    /// Places `take` on `lane` at `start` beats.
    pub fn place(&mut self, take: TakeId, lane: usize, start: f64) -> BlockId {
        let id = self.next_id();
        self.blocks.push(Block {
            id,
            take,
            lane,
            start: start.max(0.0),
            offset: 0.0,
            length: None,
        });
        id
    }

    /// How many beats of its take a block plays.
    pub fn len(&self, b: &Block) -> f64 {
        let beats = self.take(b.take).map_or(0.0, |t| t.beats);
        let rest = (beats - b.offset).max(0.0);
        b.length.map_or(rest, |l| l.min(rest)).max(0.0)
    }

    /// Where a block ends, in beats.
    pub fn end(&self, b: &Block) -> f64 {
        b.start + self.len(b)
    }

    /// Splits block `id` at beat `at`: it keeps what's before, and a new
    /// block on the same lane plays the rest. `None` when `at` isn't inside
    /// it.
    pub fn split(&mut self, id: BlockId, at: f64) -> Option<BlockId> {
        let b = self.blocks.iter().find(|b| b.id == id)?.clone();
        let len = self.len(&b);
        let into = at - b.start;
        if into <= 1e-6 || into >= len - 1e-6 {
            return None;
        }
        let new = self.next_id();
        self.blocks.push(Block {
            id: new,
            take: b.take,
            lane: b.lane,
            start: at,
            offset: b.offset + into,
            length: Some(len - into),
        });
        if let Some(first) = self.blocks.iter_mut().find(|x| x.id == id) {
            first.length = Some(into);
        }
        Some(new)
    }

    /// The beat after the last block on `lane`.
    pub fn lane_end(&self, lane: usize) -> f64 {
        self.blocks
            .iter()
            .filter(|b| b.lane == lane)
            .map(|b| self.end(b))
            .fold(0.0, f64::max)
    }

    /// The beat after the last block on any lane.
    pub fn length(&self) -> f64 {
        self.blocks.iter().map(|b| self.end(b)).fold(0.0, f64::max)
    }

    pub fn add_lane(&mut self) -> usize {
        let n = self.lanes.len() + 1;
        self.lanes.push(Lane::new(&format!("Lane {n}")));
        self.lanes.len() - 1
    }

    /// Removes a lane and its blocks; blocks on later lanes move up.
    pub fn remove_lane(&mut self, lane: usize) {
        if lane >= self.lanes.len() {
            return;
        }
        self.lanes.remove(lane);
        self.blocks.retain(|b| b.lane != lane);
        for b in &mut self.blocks {
            if b.lane > lane {
                b.lane -= 1;
            }
        }
    }

    /// Forgets a take and takes it off the lanes; its file stays.
    pub fn forget(&mut self, take: TakeId) {
        self.takes.retain(|t| t.id != take);
        self.blocks.retain(|b| b.take != take);
    }

    /// Beats in a bar at the arrangement's own time signature.
    pub fn bar_beats(&self) -> f64 {
        bar_beats(self.sig)
    }

    /// The project's name, made up from the date if it has none yet.
    pub fn project_name(&mut self) -> String {
        if self.project.trim().is_empty() {
            self.project = format!("Project {}", crate::library::now());
        }
        self.project.clone()
    }

    /// Where the project's MIDI takes are written.
    pub fn dir(&mut self, folders: &Folders) -> PathBuf {
        match &self.folder {
            Some(f) => f.join("OpenMODX MIDI"),
            None => {
                let name = self.project_name();
                folders.project(&name).join("MIDI")
            }
        }
    }

    /// Where the project's audio takes (renders) are written.
    pub fn audio_dir(&mut self, folders: &Folders) -> PathBuf {
        match &self.folder {
            Some(f) => f.join("OpenMODX Audio"),
            None => {
                let name = self.project_name();
                folders.project(&name).join("Audio")
            }
        }
    }
}

/// Beats (quarter notes) in a bar of `sig`.
pub fn bar_beats(sig: (u32, u32)) -> f64 {
    sig.0.max(1) as f64 * 4.0 / sig.1.max(1) as f64
}

/// What one lane plays: its events in beats from the project's start.
pub type Events = Vec<(f64, Vec<u8>)>;

/// A take's events, in beats from its start, read from its file.
pub fn events(path: &Path) -> Result<Events, String> {
    let song = Song::load(path)?;
    let per_sec = song.bpm / 60.0;
    Ok(song
        .events
        .iter()
        .map(|(t, e)| (t * per_sec, e.clone()))
        .collect())
}

/// Every message the arrangement plays, in order, with its lane's
/// channel applied: muted lanes left out. `load` gives a take's events.
pub fn schedule(arr: &Arrangement, mut load: impl FnMut(&TakeInfo) -> Option<Events>) -> Events {
    let mut out = Vec::new();
    for b in &arr.blocks {
        let Some(lane) = arr.lanes.get(b.lane) else {
            continue;
        };
        if lane.mute {
            continue;
        }
        let Some(info) = arr.take(b.take) else {
            continue;
        };
        let Some(events) = load(info) else {
            continue;
        };
        // Only what's between its trimmed ends; notes still held at its
        // end are let go there.
        let (from, to) = (b.offset, b.offset + arr.len(b));
        let mut held: Vec<(u8, u8)> = Vec::new();
        for (t, e) in events {
            let t = t.min(info.beats);
            // An untrimmed end keeps what's right at it (a last note-off).
            let past = if b.length.is_none() {
                t > to + 1e-9
            } else {
                t >= to - 1e-9
            };
            if t < from - 1e-9 || past {
                continue;
            }
            let mut e = e.clone();
            if let (Some(ch), Some(s)) = (lane.channel, e.first_mut()) {
                if (0x80..0xF0).contains(s) {
                    *s = (*s & 0xF0) | ch;
                }
            }
            if let [s, key, v] = e[..] {
                match s & 0xF0 {
                    0x90 if v > 0 => held.push((s & 0x0F, key)),
                    0x80 | 0x90 => held.retain(|h| *h != (s & 0x0F, key)),
                    _ => {}
                }
            }
            out.push((b.start + t - from, e));
        }
        let end = b.start + to - from;
        for (ch, key) in held {
            out.push((end - 1e-6, vec![0x80 | ch, key, 0]));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// A recording: messages in beats from where it started.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    pub bpm: f64,
    pub events: Events,
}

impl Recording {
    /// The messages on `lane`'s channel, or all of them.
    pub fn for_lane(&self, lane: &Lane) -> Recording {
        Recording {
            bpm: self.bpm,
            events: self
                .events
                .iter()
                .filter(|(_, e)| lane.takes(e[0] & 0x0F))
                .cloned()
                .collect(),
        }
    }

    pub fn notes(&self) -> usize {
        self.events
            .iter()
            .filter(|(_, e)| e.len() == 3 && e[0] & 0xF0 == 0x90 && e[2] > 0)
            .count()
    }

    pub fn channels(&self) -> Vec<u8> {
        let mut c: Vec<u8> = self.events.iter().map(|(_, e)| e[0] & 0x0F).collect();
        c.sort();
        c.dedup();
        c
    }

    /// Note-offs for notes still held at `end` beats, so none hang.
    pub fn close(&mut self, end: f64) {
        let mut held: Vec<(u8, u8)> = Vec::new();
        for (_, e) in &self.events {
            if e.len() == 3 && (e[0] & 0xF0 == 0x90 || e[0] & 0xF0 == 0x80) {
                let k = (e[0] & 0x0F, e[1]);
                held.retain(|h| *h != k);
                if e[0] & 0xF0 == 0x90 && e[2] > 0 {
                    held.push(k);
                }
            }
        }
        for (ch, key) in held {
            self.events.push((end, vec![0x80 | ch, key, 0]));
        }
    }

    /// The recording as a standard MIDI file (type 0), with its tempo.
    pub fn to_smf(&self, name: &str) -> Vec<u8> {
        let tick = |beats: f64| (beats.max(0.0) * PPQ as f64).round() as u64;
        let mut track: Vec<TrackEvent> = Vec::new();
        let mut last = 0u64;
        let mut push = |at: u64, kind: TrackEventKind<'static>| {
            track.push(TrackEvent {
                delta: u28::new((at.saturating_sub(last)).min(0x0FFF_FFFF) as u32),
                kind,
            });
            last = last.max(at);
        };
        let name: &'static [u8] = Box::leak(name.as_bytes().to_vec().into_boxed_slice());
        push(0, TrackEventKind::Meta(MetaMessage::TrackName(name)));
        let us = (60e6 / self.bpm.clamp(10.0, 999.0)).round() as u32;
        push(0, TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us))));
        let mut end = 0;
        for (t, e) in &self.events {
            if let Some(kind) = channel_event(e) {
                let at = tick(*t);
                end = end.max(at);
                push(at, kind);
            }
        }
        push(end, TrackEventKind::Meta(MetaMessage::EndOfTrack));
        let smf = Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(u15::new(PPQ))),
            tracks: vec![track],
        };
        let mut out = Vec::new();
        smf.write_std(&mut out).expect("write to memory");
        out
    }
}

/// A channel message's bytes as a file event.
fn channel_event(e: &[u8]) -> Option<TrackEventKind<'static>> {
    let s = *e.first()?;
    let ch = u4::new(s & 0x0F);
    let d = |i: usize| e.get(i).map(|b| u7::new(b & 0x7F));
    let message = match s & 0xF0 {
        0x80 => MidiMessage::NoteOff {
            key: d(1)?,
            vel: d(2)?,
        },
        0x90 => MidiMessage::NoteOn {
            key: d(1)?,
            vel: d(2)?,
        },
        0xA0 => MidiMessage::Aftertouch {
            key: d(1)?,
            vel: d(2)?,
        },
        0xB0 => MidiMessage::Controller {
            controller: d(1)?,
            value: d(2)?,
        },
        0xC0 => MidiMessage::ProgramChange { program: d(1)? },
        0xD0 => MidiMessage::ChannelAftertouch { vel: d(1)? },
        0xE0 => MidiMessage::PitchBend {
            bend: midly::PitchBend(midly::num::u14::new(
                (*e.get(1)? as u16 & 0x7F) | ((*e.get(2)? as u16 & 0x7F) << 7),
            )),
        },
        _ => return None,
    };
    Some(TrackEventKind::Midi {
        channel: ch,
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec() -> Recording {
        Recording {
            bpm: 90.0,
            events: vec![
                (0.0, vec![0x91, 60, 100]),
                (0.5, vec![0xB1, 64, 127]),
                (1.0, vec![0x81, 60, 0]),
                (2.0, vec![0x93, 64, 80]),
                (3.0, vec![0xE1, 0x00, 0x50]),
            ],
        }
    }

    #[test]
    fn writes_and_reads_a_take() {
        let mut r = rec();
        r.close(4.0);
        assert_eq!(r.notes(), 2);
        assert_eq!(r.channels(), vec![1, 3]);
        let bytes = r.to_smf("Take 1");
        let song = Song::parse(&bytes, "Take 1").unwrap();
        assert!((song.bpm - 90.0).abs() < 0.01);
        let dir = std::env::temp_dir().join(format!("openmodx-take-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.mid");
        std::fs::write(&path, &bytes).unwrap();
        let ev = events(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(ev.len(), 6);
        assert_eq!(ev[0], (0.0, vec![0x91, 60, 100]));
        assert!((ev[3].0 - 2.0).abs() < 1e-6);
        assert_eq!(ev[4].1, vec![0xE1, 0x00, 0x50]);
        // The held note is let go at the end.
        assert_eq!(ev[5], (4.0, vec![0x83, 64, 0]));
    }

    #[test]
    fn a_lane_records_its_channel() {
        let mut lane = Lane::new("Bass");
        assert_eq!(rec().for_lane(&lane).events.len(), 5);
        lane.channel = Some(3);
        assert_eq!(
            rec().for_lane(&lane).events,
            vec![(2.0, vec![0x93, 64, 80])]
        );
    }

    #[test]
    fn schedules_lanes_with_their_channels() {
        let mut arr = Arrangement::default();
        arr.takes.push(TakeInfo {
            id: 7,
            name: "a".into(),
            file: "a.mid".into(),
            beats: 4.0,
            bpm: 120.0,
            date: String::new(),
            notes: 1,
            channels: vec![1],
            performance: String::new(),
        });
        arr.place(7, 0, 4.0);
        arr.place(7, 1, 0.0);
        arr.lanes[1].channel = Some(9);
        let s = schedule(&arr, |_| {
            Some(vec![(0.0, vec![0x91, 60, 100]), (1.0, vec![0x81, 60, 0])])
        });
        assert_eq!(
            s,
            vec![
                (0.0, vec![0x99, 60, 100]),
                (1.0, vec![0x89, 60, 0]),
                (4.0, vec![0x91, 60, 100]),
                (5.0, vec![0x81, 60, 0]),
            ]
        );
        arr.lanes[0].mute = true;
        // A note left held is let go at the take's end.
        assert_eq!(
            schedule(&arr, |_| Some(vec![(0.0, vec![0x91, 60, 100])])).len(),
            2
        );
        assert_eq!(arr.length(), 8.0);
        arr.remove_lane(0);
        assert_eq!(arr.blocks.len(), 1);
        assert_eq!(arr.blocks[0].lane, 0);
    }

    fn one_take() -> Arrangement {
        let mut arr = Arrangement::default();
        arr.takes.push(TakeInfo {
            id: 100,
            name: "t".into(),
            file: PathBuf::from("t.mid"),
            beats: 8.0,
            bpm: 120.0,
            date: String::new(),
            notes: 2,
            channels: vec![0],
            performance: String::new(),
        });
        arr
    }

    fn notes() -> Events {
        vec![
            (0.0, vec![0x90, 60, 100]),
            (2.0, vec![0x80, 60, 0]),
            (3.0, vec![0x90, 62, 100]),
            (6.0, vec![0x80, 62, 0]),
        ]
    }

    #[test]
    fn a_split_take_plays_as_it_did() {
        let mut arr = one_take();
        let a = arr.place(100, 0, 4.0);
        let whole = schedule(&arr, |_| Some(notes()));
        let b = arr.split(a, 9.0).expect("inside it");
        assert_eq!(arr.end(arr.blocks.iter().find(|x| x.id == a).unwrap()), 9.0);
        let second = arr.blocks.iter().find(|x| x.id == b).unwrap();
        assert_eq!(
            (second.start, second.offset, arr.end(second)),
            (9.0, 5.0, 12.0)
        );
        let after = schedule(&arr, |_| Some(notes()));
        // The note held over the split is let go there; the rest is the same.
        let kept: Events = after.into_iter().filter(|e| e.0 < 8.999).collect();
        assert_eq!(
            kept,
            whole
                .into_iter()
                .filter(|e| e.0 < 8.999)
                .collect::<Events>()
        );
        assert!(arr.split(a, 4.0).is_none());
    }

    #[test]
    fn a_trimmed_take_plays_its_middle() {
        let mut arr = one_take();
        let a = arr.place(100, 0, 0.0);
        let b = arr.blocks.iter_mut().find(|x| x.id == a).unwrap();
        b.offset = 1.0;
        b.start = 1.0;
        b.length = Some(3.0);
        let out = schedule(&arr, |_| Some(notes()));
        // 60 starts before the trim and is only let go; 62 starts at 3 and
        // is let go at the end, 4.
        assert_eq!(out[0], (2.0, vec![0x80, 60, 0]));
        assert_eq!(out[1], (3.0, vec![0x90, 62, 100]));
        assert_eq!(out[2].1, vec![0x80, 62, 0]);
        assert!((out[2].0 - 4.0).abs() < 1e-3);
        assert_eq!(out.len(), 3);
    }
}
