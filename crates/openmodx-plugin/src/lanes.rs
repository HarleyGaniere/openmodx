//! The lanes' engine: plays the arrangement into the MODX in time with the
//! DAW's transport (or its own), and records what's played on the MODX
//! into takes.
//!
//! The audio thread tells it where the DAW is ([`Clock`]); the MODX's MIDI
//! input hands it what's played ([`Tap`]). It runs on a thread of its own
//! and sends on a MIDI connection of its own, so neither waits on the
//! other.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::library::{self, Folders};
use crate::song::{Out, Song};
use crate::takes::{self, Arrangement, Events, Recording, TakeId, TakeInfo};

/// How long the DAW's position is trusted without a new one.
const STALE: Duration = Duration::from_millis(300);

fn epoch() -> Instant {
    static E: OnceLock<Instant> = OnceLock::new();
    *E.get_or_init(Instant::now)
}

fn nanos(t: Instant) -> u64 {
    t.saturating_duration_since(epoch()).as_nanos() as u64
}

/// Where the DAW is, as the audio thread last saw it.
#[derive(Default)]
pub struct Clock {
    tempo: AtomicU64,
    num: AtomicU32,
    den: AtomicU32,
    pos: AtomicU64,
    playing: AtomicBool,
    /// When it was written, in nanoseconds from [`epoch`]; 0 never.
    at: AtomicU64,
}

/// The DAW's transport, as of now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Host {
    pub tempo: f64,
    pub sig: (u32, u32),
    /// In beats, moved on to now while playing.
    pub pos: f64,
    pub playing: bool,
}

impl Clock {
    /// From the audio thread: no allocation, no locks.
    pub fn store(&self, tempo: f64, sig: (u32, u32), pos: f64, playing: bool) {
        self.tempo.store(tempo.to_bits(), Ordering::Relaxed);
        self.num.store(sig.0, Ordering::Relaxed);
        self.den.store(sig.1, Ordering::Relaxed);
        self.pos.store(pos.to_bits(), Ordering::Relaxed);
        self.playing.store(playing, Ordering::Relaxed);
        self.at
            .store(nanos(Instant::now()).max(1), Ordering::Release);
    }

    /// What the DAW is doing, if it has said lately.
    pub fn load(&self) -> Option<Host> {
        let at = self.at.load(Ordering::Acquire);
        if at == 0 {
            return None;
        }
        let since = Duration::from_nanos(nanos(Instant::now()).saturating_sub(at));
        if since > STALE {
            return None;
        }
        let tempo = f64::from_bits(self.tempo.load(Ordering::Relaxed));
        let playing = self.playing.load(Ordering::Relaxed);
        let mut pos = f64::from_bits(self.pos.load(Ordering::Relaxed));
        if playing {
            pos += since.as_secs_f64() * tempo / 60.0;
        }
        Some(Host {
            tempo,
            sig: (
                self.num.load(Ordering::Relaxed),
                self.den.load(Ordering::Relaxed),
            ),
            pos,
            playing,
        })
    }
}

/// What's played on the MODX, while recording.
#[derive(Default)]
pub struct Tap {
    armed: AtomicBool,
    events: Mutex<Vec<(Instant, Vec<u8>)>>,
}

impl Tap {
    /// From the MIDI input: keeps channel messages while recording.
    pub fn push(&self, bytes: &[u8]) {
        if !self.armed.load(Ordering::Relaxed) {
            return;
        }
        if bytes.first().is_some_and(|s| (0x80..0xF0).contains(s)) {
            self.events
                .lock()
                .unwrap()
                .push((Instant::now(), bytes.to_vec()));
        }
    }

    fn arm(&self, on: bool) {
        self.events.lock().unwrap().clear();
        self.armed.store(on, Ordering::Relaxed);
    }

    fn take(&self) -> Vec<(Instant, Vec<u8>)> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

/// What the lanes are doing, for the editor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// The play position in beats.
    pub pos: f64,
    pub playing: bool,
    /// Following the DAW's transport right now.
    pub host: bool,
    pub tempo: f64,
    pub sig: (u32, u32),
    /// Recording asked for.
    pub armed: bool,
    /// Recording since this beat.
    pub recording: Option<f64>,
    pub message: Option<String>,
}

/// The lanes' own transport, when not following the DAW.
#[derive(Clone, Copy, Debug)]
struct Own {
    playing: bool,
    /// Where it started, and when.
    from: f64,
    since: Instant,
    /// Where Play was pressed, where Stop goes back to.
    started: f64,
    /// Stopped by Pause, to go on from where it is.
    paused: bool,
}

struct Shared {
    arr: Arc<RwLock<Arrangement>>,
    /// Bumped on every change to `arr`.
    gen: AtomicU64,
    clock: Arc<Clock>,
    tap: Arc<Tap>,
    own: Mutex<Own>,
    armed: AtomicBool,
    status: Mutex<Status>,
    quit: AtomicBool,
    /// The Performance being played, noted with each take.
    performance: Mutex<String>,
    /// Where the lanes are playing, for the audio thread.
    play: Clock,
    /// The audio takes playing on the lanes, for the audio thread.
    audio: Mutex<Arc<Vec<AudioItem>>>,
}

/// An audio take placed on a lane, ready for the audio thread.
pub struct AudioItem {
    /// Where it starts and how long it plays, in beats.
    start: f64,
    len: f64,
    /// Seconds into its audio at its start.
    from: f64,
    frames: Arc<Vec<[f32; 2]>>,
    rate: f64,
}

/// Audio takes' frames, by file.
type Wavs = HashMap<PathBuf, Option<(Arc<Vec<[f32; 2]>>, u32)>>;

/// Plays the lanes' audio takes into the plugin's output, following where
/// the lanes play: owned by the audio thread.
#[derive(Default)]
pub struct AudioOut {
    /// Where it is, in beats, while playing.
    pos: Option<f64>,
}

impl AudioOut {
    /// Adds the audio takes playing now to `out` (left and right), at
    /// `rate` frames a second. No allocation; no lock is waited for.
    pub fn mix(&mut self, lanes: &Lanes, out: &mut [&mut [f32]], rate: f32) {
        let Some(h) = lanes.shared.play.load().filter(|h| h.playing) else {
            self.pos = None;
            return;
        };
        let Ok(items) = lanes.shared.audio.try_lock().map(|a| a.clone()) else {
            return;
        };
        let n = out.first().map_or(0, |c| c.len());
        let per = h.tempo.max(1.0) / 60.0 / rate as f64;
        // Follow the lanes' clock; small differences are eased out, a jump
        // (a locate, a loop) is followed at once.
        let pos = match self.pos {
            Some(p) if (p - h.pos).abs() < 0.05 * h.tempo / 60.0 => p + (h.pos - p) * 0.02,
            _ => h.pos,
        };
        let end = pos + per * n as f64;
        let bps = h.tempo.max(1.0) / 60.0;
        for it in items.iter() {
            if it.start >= end || it.start + it.len <= pos {
                continue;
            }
            for i in 0..n {
                let beat = pos + per * i as f64;
                if beat < it.start || beat >= it.start + it.len {
                    continue;
                }
                let f = ((beat - it.start) / bps + it.from) * it.rate;
                if f < 0.0 {
                    continue;
                }
                let k = f as usize;
                let (Some(a), b) = (it.frames.get(k), it.frames.get(k + 1)) else {
                    continue;
                };
                let b = b.unwrap_or(a);
                let t = (f - k as f64) as f32;
                for (c, ch) in out.iter_mut().enumerate().take(2) {
                    ch[i] += a[c] + (b[c] - a[c]) * t;
                }
            }
        }
        self.pos = Some(end);
    }
}

/// The audio takes on unmuted lanes, read from their files (once each).
fn audio_items(arr: &Arrangement, wavs: &mut Wavs) -> Vec<AudioItem> {
    let used: Vec<PathBuf> = arr
        .takes
        .iter()
        .filter(|t| t.audio)
        .map(|t| t.file.clone())
        .collect();
    wavs.retain(|k, _| used.contains(k));
    let mut out = Vec::new();
    for b in &arr.blocks {
        if arr.lanes.get(b.lane).is_none_or(|l| l.mute) {
            continue;
        }
        let Some(t) = arr.take(b.take).filter(|t| t.audio) else {
            continue;
        };
        let wav = wavs
            .entry(t.file.clone())
            .or_insert_with(|| {
                crate::render::read_frames(&t.file)
                    .ok()
                    .map(|(f, r)| (Arc::new(f), r))
            })
            .clone();
        let Some(wav) = wav else { continue };
        let frames = wav.0.clone();
        out.push(AudioItem {
            start: b.start,
            len: arr.len(b),
            from: b.offset * 60.0 / t.bpm.max(1.0) + t.lead,
            frames,
            rate: wav.1 as f64,
        });
    }
    out
}

pub struct Lanes {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// The MODX's port, when connected.
pub type Port = Box<dyn Fn() -> Option<String> + Send>;
/// A MIDI connection of its own to a port.
pub type Connect = Box<dyn Fn(&str) -> Result<Out, String> + Send>;

impl Lanes {
    pub fn new(arr: Arc<RwLock<Arrangement>>, clock: Arc<Clock>, tap: Arc<Tap>) -> Self {
        let a = arr.read().unwrap();
        let status = Status {
            tempo: a.bpm,
            sig: a.sig,
            ..Status::default()
        };
        drop(a);
        Lanes {
            shared: Arc::new(Shared {
                arr,
                gen: AtomicU64::new(1),
                clock,
                tap,
                own: Mutex::new(Own {
                    playing: false,
                    from: 0.0,
                    since: Instant::now(),
                    started: 0.0,
                    paused: false,
                }),
                armed: AtomicBool::new(false),
                status: Mutex::new(status),
                quit: AtomicBool::new(false),
                performance: Mutex::new(String::new()),
                play: Clock::default(),
                audio: Mutex::new(Arc::new(Vec::new())),
            }),
            thread: Mutex::new(None),
        }
    }

    /// Starts the engine's thread, if it isn't running.
    pub fn start(&self, folders: Folders, port: Port, connect: Connect) {
        let mut t = self.thread.lock().unwrap();
        if t.is_some() {
            return;
        }
        let shared = self.shared.clone();
        *t = Some(
            std::thread::Builder::new()
                .name("openmodx-lanes".into())
                .spawn(move || Engine::new(shared, folders, port, connect).run())
                .expect("start the lanes"),
        );
    }

    pub fn status(&self) -> Status {
        self.shared.status.lock().unwrap().clone()
    }

    /// The arrangement, to draw.
    pub fn arrangement(&self) -> Arrangement {
        self.shared.arr.read().unwrap().clone()
    }

    /// Changes the arrangement.
    pub fn edit<R>(&self, f: impl FnOnce(&mut Arrangement) -> R) -> R {
        let r = f(&mut self.shared.arr.write().unwrap());
        self.shared.gen.fetch_add(1, Ordering::Relaxed);
        r
    }

    /// The bump the editor waits on to redraw a changed arrangement.
    pub fn generation(&self) -> u64 {
        self.shared.gen.load(Ordering::Relaxed)
    }

    /// Plays the lanes' own transport from where it is.
    pub fn play(&self) {
        let mut own = self.shared.own.lock().unwrap();
        if !own.playing {
            let from = self.shared.status.lock().unwrap().pos;
            *own = Own {
                playing: true,
                from,
                since: Instant::now(),
                // Going on after a pause keeps where Play was first pressed.
                started: if own.paused { own.started } else { from },
                paused: false,
            };
        }
    }

    /// Stops as REAPER does: back to where Play was pressed. Stopped
    /// already, a second stop goes back to the start.
    pub fn stop(&self) {
        let mut own = self.shared.own.lock().unwrap();
        let back = if own.playing || own.paused {
            own.started
        } else {
            0.0
        };
        *own = Own {
            playing: false,
            from: back,
            since: Instant::now(),
            started: back,
            paused: false,
        };
        self.shared.status.lock().unwrap().pos = back;
    }

    /// Pauses where it is, or goes on from there.
    pub fn pause(&self) {
        let playing = self.shared.own.lock().unwrap().playing;
        if playing {
            let mut own = self.shared.own.lock().unwrap();
            let pos = self.shared.status.lock().unwrap().pos;
            *own = Own {
                playing: false,
                from: pos,
                since: Instant::now(),
                paused: true,
                ..*own
            };
        } else {
            self.play();
        }
    }

    /// Paused, to go on from where it is.
    pub fn paused(&self) -> bool {
        self.shared.own.lock().unwrap().paused
    }

    /// Moves the lanes' own transport to `beat`.
    pub fn locate(&self, beat: f64) {
        let mut own = self.shared.own.lock().unwrap();
        own.from = beat.max(0.0);
        own.since = Instant::now();
        own.started = own.from;
        if !own.playing {
            self.shared.status.lock().unwrap().pos = own.from;
        }
    }

    /// Notes the Performance being played, for the takes recorded.
    pub fn set_performance(&self, name: &str) {
        let mut p = self.shared.performance.lock().unwrap();
        if *p != name {
            *p = name.to_string();
        }
    }

    /// Shows a line under the transport.
    pub fn say(&self, m: Option<String>) {
        if m.is_some() {
            self.shared.status.lock().unwrap().message = m;
        }
    }

    /// Asks for recording, or stops it.
    pub fn arm(&self, on: bool) {
        self.shared.armed.store(on, Ordering::Relaxed);
    }
}

impl Drop for Lanes {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
    }
}

struct Engine {
    sh: Arc<Shared>,
    folders: Folders,
    port: Port,
    connect: Connect,
    out: Option<(String, Out)>,
    gen: u64,
    schedule: Events,
    /// Takes' events, by file, as last read.
    cache: HashMap<PathBuf, Events>,
    wavs: Wavs,
    /// The next event of `schedule` to send.
    next: usize,
    last: Option<f64>,
    sounding: Vec<(u8, u8)>,
    recording: Option<(f64, Recording)>,
    seen: Option<Arrangement>,
}

impl Engine {
    fn new(sh: Arc<Shared>, folders: Folders, port: Port, connect: Connect) -> Self {
        Engine {
            sh,
            folders,
            port,
            connect,
            out: None,
            gen: 0,
            schedule: Vec::new(),
            cache: HashMap::new(),
            wavs: HashMap::new(),
            next: 0,
            last: None,
            sounding: Vec::new(),
            recording: None,
            seen: None,
        }
    }

    fn run(mut self) {
        let mut tick = 0u32;
        while !self.sh.quit.load(Ordering::Relaxed) {
            #[allow(clippy::manual_is_multiple_of)]
            if tick % 250 == 0 {
                self.reconnect();
                // The DAW may load a project's arrangement into it.
                let a = self.sh.arr.read().unwrap().clone();
                if self.seen.as_ref() != Some(&a) {
                    self.seen = Some(a);
                    self.gen = u64::MAX;
                }
            }
            tick = tick.wrapping_add(1);
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        self.silence();
    }

    /// Opens a connection to the MODX when its port changes.
    fn reconnect(&mut self) {
        let port = (self.port)();
        if port.as_deref() == self.out.as_ref().map(|o| o.0.as_str()) {
            return;
        }
        self.out = port.and_then(|p| (self.connect)(&p).ok().map(|o| (p, o)));
    }

    fn send(&mut self, m: &[u8]) {
        if let Some((_, out)) = &mut self.out {
            out(m);
        }
    }

    fn rebuild(&mut self) {
        let arr = self.sh.arr.read().unwrap().clone();
        let cache = &mut self.cache;
        // Read each take's file once; forget files no longer used.
        let used: Vec<PathBuf> = arr.takes.iter().map(|t| t.file.clone()).collect();
        cache.retain(|k, _| used.contains(k));
        self.schedule = takes::schedule(&arr, |t| {
            if !cache.contains_key(&t.file) {
                let e = takes::events(&t.file).ok()?;
                cache.insert(t.file.clone(), e);
            }
            cache.get(&t.file).cloned()
        });
        *self.sh.audio.lock().unwrap() = Arc::new(audio_items(&arr, &mut self.wavs));
        // Carry on from where it is.
        let pos = self.last.unwrap_or(0.0);
        self.next = self.schedule.partition_point(|e| e.0 < pos);
    }

    fn step(&mut self) {
        let gen = self.sh.gen.load(Ordering::Relaxed);
        if gen != self.gen {
            self.gen = gen;
            self.rebuild();
        }
        let (follow, bpm, sig, looping, range, delay_ms) = {
            let a = self.sh.arr.read().unwrap();
            (
                a.follow_host,
                a.bpm,
                a.sig,
                a.looping,
                a.loop_range,
                a.delay_ms,
            )
        };
        let host = self.sh.clock.load().filter(|_| follow);
        let mut own = *self.sh.own.lock().unwrap();
        let now = Instant::now();
        let (pos, playing, from_host, tempo, sig) = match host {
            Some(h) if h.playing => (h.pos, true, true, h.tempo, h.sig),
            _ => {
                let mut pos = own.from;
                if own.playing {
                    pos += now.duration_since(own.since).as_secs_f64() * bpm / 60.0;
                    if looping && range.1 > range.0 && pos >= range.1 && own.from < range.1 {
                        own.from = range.0 + (pos - range.1) % (range.1 - range.0);
                        own.since = now;
                        pos = own.from;
                        *self.sh.own.lock().unwrap() = own;
                    }
                }
                let (tempo, sig) = host.map_or((bpm, sig), |h| (h.tempo, h.sig));
                (pos, own.playing, false, tempo, sig)
            }
        };

        if playing {
            let jumped = self.last.is_none_or(|l| pos < l - 1e-6 || pos > l + 1.0);
            // Played early by the MODX's delay, to be heard in time.
            let ahead = pos + delay_ms.max(0.0) / 1000.0 * tempo / 60.0;
            if jumped {
                self.silence();
                self.next = self.schedule.partition_point(|e| e.0 < ahead);
            }
            while self.next < self.schedule.len() && self.schedule[self.next].0 <= ahead {
                let e = self.schedule[self.next].1.clone();
                self.track(&e);
                self.send(&e);
                self.next += 1;
            }
            self.last = Some(pos);
        } else if self.last.take().is_some() {
            self.silence();
        }

        self.record(pos, playing, tempo, now);

        self.sh.play.store(tempo, sig, pos, playing);
        let mut s = self.sh.status.lock().unwrap();
        s.pos = pos;
        s.playing = playing;
        s.host = from_host;
        s.tempo = tempo;
        s.sig = sig;
        s.armed = self.sh.armed.load(Ordering::Relaxed);
        s.recording = self.recording.as_ref().map(|r| r.0);
    }

    /// Keeps note of which notes are sounding, to let them go on a stop.
    fn track(&mut self, e: &[u8]) {
        if e.len() == 3 && matches!(e[0] & 0xF0, 0x80 | 0x90) {
            let k = (e[0] & 0x0F, e[1]);
            self.sounding.retain(|s| *s != k);
            if e[0] & 0xF0 == 0x90 && e[2] > 0 {
                self.sounding.push(k);
            }
        }
    }

    fn silence(&mut self) {
        let sounding = std::mem::take(&mut self.sounding);
        for (ch, key) in sounding {
            self.send(&[0x80 | ch, key, 0]);
        }
        for ch in 0..16u8 {
            self.send(&[0xB0 | ch, 64, 0]);
        }
    }

    fn record(&mut self, pos: f64, playing: bool, tempo: f64, now: Instant) {
        let armed = self.sh.armed.load(Ordering::Relaxed);
        if armed && playing && self.recording.is_none() {
            self.sh.tap.arm(true);
            self.recording = Some((
                pos,
                Recording {
                    bpm: tempo,
                    events: Vec::new(),
                },
            ));
            self.message(None);
        }
        let Some((start, rec)) = &mut self.recording else {
            return;
        };
        for (at, e) in self.sh.tap.take() {
            let ago = now.saturating_duration_since(at).as_secs_f64();
            let beat = pos - ago * tempo / 60.0 - *start;
            rec.events.push((beat.max(0.0), e));
        }
        if !(armed && playing) {
            let (start, mut rec) = self.recording.take().unwrap();
            self.sh.tap.arm(false);
            rec.close(pos - start);
            let msg = self.keep(start, pos - start, &rec);
            self.message(Some(msg));
        }
    }

    fn message(&self, m: Option<String>) {
        self.sh.status.lock().unwrap().message = m;
    }

    /// Writes a finished recording as takes on the armed lanes.
    fn keep(&mut self, start: f64, len: f64, rec: &Recording) -> String {
        if rec.events.is_empty() {
            return "Nothing was played on the MODX while recording.".into();
        }
        let performance = self.sh.performance.lock().unwrap().clone();
        let result = keep(&self.sh.arr, &self.folders, start, len, rec, &performance);
        self.sh.gen.fetch_add(1, Ordering::Relaxed);
        result.unwrap_or_else(|e| format!("Couldn't keep the take: {e}"))
    }
}

/// Writes `rec` as a take for each armed lane (the first lane if none is),
/// and places it at `start`.
pub fn keep(
    arr: &RwLock<Arrangement>,
    folders: &Folders,
    start: f64,
    len: f64,
    rec: &Recording,
    performance: &str,
) -> Result<String, String> {
    let mut a = arr.write().unwrap();
    if a.lanes.is_empty() {
        a.add_lane();
    }
    let mut lanes: Vec<usize> = (0..a.lanes.len()).filter(|&i| a.lanes[i].rec).collect();
    if lanes.is_empty() {
        lanes.push(0);
    }
    let dir = a.dir(folders);
    let master = folders.midi();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::create_dir_all(&master).map_err(|e| format!("{}: {e}", master.display()))?;
    let project = a.project_name();
    let mut kept = Vec::new();
    for lane in lanes {
        let r = rec.for_lane(&a.lanes[lane]);
        if r.events.is_empty() {
            continue;
        }
        let n = a.takes.len() + 1;
        let name = format!("{} take {n}", a.lanes[lane].name);
        let bytes = r.to_smf(&name);
        let path = Folders::new_file(&dir, &name, "mid");
        std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let copy = Folders::new_file(&master, &format!("{project} - {name}"), "mid");
        std::fs::write(&copy, &bytes).map_err(|e| format!("{}: {e}", copy.display()))?;
        let id: TakeId = a.next_id();
        a.takes.push(TakeInfo {
            audio: false,
            lead: 0.0,
            id,
            name: name.clone(),
            file: path,
            beats: len.max(r.events.last().map_or(0.0, |e| e.0)),
            bpm: r.bpm,
            date: library::now(),
            notes: r.notes(),
            channels: r.channels(),
            performance: performance.to_string(),
        });
        a.place(id, lane, start);
        kept.push(format!("{name} ({} notes)", r.notes()));
    }
    if kept.is_empty() {
        return Ok("Nothing was played on the armed lanes' channels.".into());
    }
    Ok(format!(
        "Kept {} in {}, and a copy in {}.",
        kept.join(", "),
        library::short(&dir),
        library::short(&master)
    ))
}

/// Adds a MIDI file to the project as a take: copied into the project's
/// folder unless it's there already.
/// Lists an audio file (a render, say) as one of the arrangement's takes,
/// its length in beats at `tempo`. The file stays where it is.
pub fn import_audio(
    a: &mut Arrangement,
    file: &std::path::Path,
    tempo: f64,
) -> Result<TakeId, String> {
    if let Some(t) = a.takes.iter().find(|t| t.file == file) {
        return Ok(t.id);
    }
    let take = crate::render::read_take(file)?;
    let id = a.next_id();
    a.takes.push(TakeInfo {
        audio: true,
        lead: 0.0,
        id,
        name: file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Audio".into()),
        file: file.to_path_buf(),
        beats: take.seconds * tempo.max(1.0) / 60.0,
        bpm: tempo.max(1.0),
        date: library::now(),
        notes: 0,
        channels: Vec::new(),
        performance: String::new(),
    });
    Ok(id)
}

pub fn import(
    a: &mut Arrangement,
    folders: &Folders,
    file: &std::path::Path,
) -> Result<TakeId, String> {
    let song = Song::load(file)?;
    let dir = a.dir(folders);
    let name = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Take".into());
    let path = if file.parent() == Some(dir.as_path()) {
        file.to_path_buf()
    } else {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = Folders::new_file(&dir, &name, "mid");
        std::fs::copy(file, &path).map_err(|e| format!("{}: {e}", path.display()))?;
        path
    };
    if let Some(t) = a.takes.iter().find(|t| t.file == path) {
        return Ok(t.id);
    }
    let id = a.next_id();
    let mut channels: Vec<u8> = song
        .tracks
        .iter()
        .flat_map(|t| t.channels.clone())
        .collect();
    channels.sort();
    channels.dedup();
    a.takes.push(TakeInfo {
        audio: false,
        lead: 0.0,
        id,
        name,
        file: path,
        beats: song.length * song.bpm / 60.0,
        bpm: song.bpm,
        date: library::now(),
        notes: song.tracks.iter().map(|t| t.notes.len()).sum(),
        channels,
        performance: String::new(),
    });
    Ok(id)
}

/// The arrangement as a song at `tempo`, to render through the MODX.
pub fn song(arr: &Arrangement, tempo: f64) -> Song {
    let events = takes::schedule(arr, |t| takes::events(&t.file).ok());
    let secs = 60.0 / tempo.max(1.0);
    let events: Vec<(f64, Vec<u8>)> = events.into_iter().map(|(b, e)| (b * secs, e)).collect();
    Song {
        name: if arr.project.is_empty() {
            "Lanes".into()
        } else {
            arr.project.clone()
        },
        length: events.last().map_or(0.0, |e| e.0),
        events,
        bpm: tempo,
        beats: arr.sig.0 as u8,
        ..Song::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_takes_play_into_the_output_where_they_sit() {
        let dir = std::env::temp_dir().join(format!("openmodx-laneaudio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("a.wav");
        // One second at 1000 frames a second: 0.5 throughout.
        crate::render::write_wav(&wav, 1000, &vec![[0.5, 0.25]; 1000]).unwrap();
        let mut arr = Arrangement {
            lanes: vec![takes::Lane::new("A")],
            ..Default::default()
        };
        let id = import_audio(&mut arr, &wav, 120.0).unwrap();
        assert_eq!(arr.take(id).unwrap().beats, 2.0);
        arr.place(id, 0, 4.0);
        let lanes = Lanes::new(
            Arc::new(RwLock::new(arr.clone())),
            Arc::new(Clock::default()),
            Arc::new(Tap::default()),
        );
        *lanes.shared.audio.lock().unwrap() = Arc::new(audio_items(&arr, &mut HashMap::new()));
        let mut out = AudioOut::default();
        let (mut l, mut r) = (vec![0.0f32; 100], vec![0.0f32; 100]);
        // Before it: nothing.
        lanes.shared.play.store(120.0, (4, 4), 3.0, true);
        out.mix(&lanes, &mut [&mut l, &mut r], 1000.0);
        assert!(l.iter().all(|x| *x == 0.0));
        // Inside it: its sound, both channels.
        lanes.shared.play.store(120.0, (4, 4), 4.5, true);
        out.mix(&lanes, &mut [&mut l, &mut r], 1000.0);
        assert!((l[50] - 0.5).abs() < 1e-6 && (r[50] - 0.25).abs() < 1e-6);
        // Stopped: nothing more.
        let mut l2 = vec![0.0f32; 100];
        let mut r2 = vec![0.0f32; 100];
        lanes.shared.play.store(120.0, (4, 4), 4.5, false);
        out.mix(&lanes, &mut [&mut l2, &mut r2], 1000.0);
        assert!(l2.iter().all(|x| *x == 0.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_clock_moves_on_while_playing() {
        let c = Clock::default();
        assert!(c.load().is_none());
        c.store(120.0, (3, 4), 8.0, true);
        std::thread::sleep(Duration::from_millis(50));
        let h = c.load().unwrap();
        assert_eq!(h.sig, (3, 4));
        // 50 ms at 2 beats a second.
        assert!(h.pos > 8.09 && h.pos < 8.2, "{}", h.pos);
        c.store(120.0, (4, 4), 8.0, false);
        assert_eq!(c.load().unwrap().pos, 8.0);
    }

    #[test]
    fn the_tap_keeps_channel_messages_while_armed() {
        let t = Tap::default();
        t.push(&[0x90, 60, 100]);
        assert!(t.take().is_empty());
        t.arm(true);
        t.push(&[0x90, 60, 100]);
        t.push(&[0xF0, 0x43, 0xF7]);
        t.push(&[0xF8]);
        assert_eq!(t.take().len(), 1);
    }

    #[test]
    fn pause_goes_on_and_stop_goes_back_to_where_play_was_pressed() {
        let arr = Arc::new(RwLock::new(Arrangement::default()));
        let lanes = Lanes::new(arr, Arc::new(Clock::default()), Arc::new(Tap::default()));
        // The worker thread isn't running: the position is moved by hand,
        // as it would move it.
        let at = |b: f64| lanes.shared.status.lock().unwrap().pos = b;
        let pos = || lanes.shared.status.lock().unwrap().pos;
        lanes.locate(4.0);
        lanes.play();
        at(6.0);
        lanes.pause();
        assert!(lanes.paused());
        assert_eq!(lanes.shared.own.lock().unwrap().from, 6.0);
        lanes.pause();
        assert!(!lanes.paused() && lanes.shared.own.lock().unwrap().playing);
        at(8.0);
        lanes.stop();
        assert_eq!(pos(), 4.0);
        lanes.stop();
        assert_eq!(pos(), 0.0);
    }

    /// Plays its own transport into a made-up MODX, records what's
    /// "played" on it, and keeps it as a take.
    #[test]
    fn plays_and_records() {
        let root = std::env::temp_dir().join(format!("openmodx-lanes-{}", std::process::id()));
        let folders = Folders { root: root.clone() };
        let arr = Arc::new(RwLock::new(Arrangement {
            follow_host: false,
            bpm: 600.0,
            ..Arrangement::default()
        }));
        // A take to play: one note on channel 1.
        let dir = root.join("in");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("one.mid");
        let mut r = Recording {
            bpm: 600.0,
            events: vec![(0.5, vec![0x90, 60, 100]), (1.0, vec![0x80, 60, 0])],
        };
        r.close(2.0);
        std::fs::write(&file, r.to_smf("one")).unwrap();
        let id = import(&mut arr.write().unwrap(), &folders, &file).unwrap();
        arr.write().unwrap().place(id, 1, 0.0);

        let sent: Arc<Mutex<Vec<Vec<u8>>>> = Default::default();
        let s2 = sent.clone();
        let tap = Arc::new(Tap::default());
        let lanes = Lanes::new(arr.clone(), Arc::new(Clock::default()), tap.clone());
        lanes.start(
            folders.clone(),
            Box::new(|| Some("MODX".into())),
            Box::new(move |_| {
                let s = s2.clone();
                Ok(Box::new(move |m: &[u8]| s.lock().unwrap().push(m.to_vec())) as Out)
            }),
        );
        std::thread::sleep(Duration::from_millis(20));
        lanes.arm(true);
        lanes.play();
        std::thread::sleep(Duration::from_millis(60));
        tap.push(&[0x92, 64, 90]);
        std::thread::sleep(Duration::from_millis(60));
        tap.push(&[0x82, 64, 0]);
        std::thread::sleep(Duration::from_millis(250));
        lanes.stop();
        lanes.arm(false);
        std::thread::sleep(Duration::from_millis(30));

        let sent = sent.lock().unwrap().clone();
        assert!(sent.contains(&vec![0x90, 60, 100]), "{sent:?}");
        assert!(sent.contains(&vec![0x80, 60, 0]), "{sent:?}");
        let a = lanes.arrangement();
        let st = lanes.status();
        assert!(
            st.message.as_deref().unwrap_or("").starts_with("Kept"),
            "{st:?}"
        );
        assert_eq!(a.takes.len(), 2);
        let take = &a.takes[1];
        assert_eq!(take.notes, 1);
        assert_eq!(take.channels, vec![2]);
        assert!(take.file.starts_with(root.join("Projects")));
        assert_eq!(a.blocks.iter().filter(|b| b.take == take.id).count(), 1);
        let ev = takes::events(&take.file).unwrap();
        // 60 ms in at 10 beats a second is about 0.6 beats in.
        assert!(ev[0].0 > 0.3 && ev[0].0 < 1.2, "{ev:?}");
        let copies = std::fs::read_dir(folders.midi()).unwrap().count();
        assert_eq!(copies, 1);
        drop(lanes);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
