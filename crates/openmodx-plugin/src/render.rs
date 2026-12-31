//! Rendering: a MIDI file played into the MODX while what the MODX plays
//! comes back over its USB audio and is written to a WAV file, a take for
//! the lanes. The audio comes straight from JACK or PipeWire, as the
//! monitor's does.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::song::{Out, Player, Song};

/// How long to keep recording after the last event, for tails.
pub const TAIL: f64 = 2.0;

/// How a render is going, for the editor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// 0..1 while rendering.
    pub done: Option<f32>,
    pub message: Option<String>,
}

#[derive(Default)]
pub struct Renderer {
    cancel: Arc<AtomicBool>,
    /// The fraction done, as f32 bits; NaN when not rendering.
    done: Arc<AtomicU32>,
    message: Arc<Mutex<Option<String>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Renderer {
    pub fn new() -> Self {
        let r = Renderer::default();
        r.done.store(f32::NAN.to_bits(), Ordering::Relaxed);
        r
    }

    pub fn progress(&self) -> Progress {
        let d = f32::from_bits(self.done.load(Ordering::Relaxed));
        Progress {
            done: (!d.is_nan()).then_some(d),
            message: self.message.lock().unwrap().clone(),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Renders `song` into `dir`, from the MODX's outputs `source` (or its
    /// first two), playing it through `out`. `then` runs when it's done.
    pub fn start(
        &self,
        song: Arc<Song>,
        source: Option<(String, String)>,
        out: Out,
        dir: PathBuf,
        then: Box<dyn FnOnce(Option<PathBuf>) + Send>,
    ) {
        if self.progress().done.is_some() {
            return;
        }
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.done.store(0f32.to_bits(), Ordering::Relaxed);
        *self.message.lock().unwrap() = Some(format!("Rendering \"{}\"…", song.name));
        let (cancel, done, message) =
            (self.cancel.clone(), self.done.clone(), self.message.clone());
        let handle = std::thread::Builder::new()
            .name("openmodx-render".into())
            .spawn(move || {
                let result = render(&song, source, out, &dir, &cancel, &|f| {
                    done.store(f.to_bits(), Ordering::Relaxed)
                });
                let said = match &result {
                    Ok(path) => format!(
                        "Rendered \"{}\" to {}.",
                        song.name,
                        crate::library::short(path)
                    ),
                    Err(e) => e.clone(),
                };
                *message.lock().unwrap() = Some(said);
                done.store(f32::NAN.to_bits(), Ordering::Relaxed);
                then(result.ok());
            })
            .expect("start the render");
        *self.thread.lock().unwrap() = Some(handle);
    }
}

impl Renderer {
    /// Samples `plan` from the MODX through `out` into a new folder in
    /// `dir`, as [`Renderer::start`] renders. `then` runs when it's done.
    pub fn sample(
        &self,
        plan: crate::sampler::Plan,
        check: bool,
        out: Out,
        dir: PathBuf,
        then: Box<dyn FnOnce() + Send>,
    ) {
        let plan = if check { plan.level_check() } else { plan };
        if self.progress().done.is_some() {
            return;
        }
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.done.store(0f32.to_bits(), Ordering::Relaxed);
        *self.message.lock().unwrap() = Some(if check {
            "Checking the level…".to_string()
        } else {
            format!("Sampling \"{}\"…", plan.name)
        });
        let (cancel, done, message) =
            (self.cancel.clone(), self.done.clone(), self.message.clone());
        let handle = std::thread::Builder::new()
            .name("openmodx-sample".into())
            .spawn(move || {
                let song = Arc::new(plan.song());
                let result = record_song(&song, plan.audio.clone(), out, &cancel, &|f| {
                    done.store((f * 0.95).to_bits(), Ordering::Relaxed)
                })
                .and_then(|(frames, rate)| {
                    let cuts = crate::sampler::cut(&plan, &frames, rate);
                    if check {
                        if cuts.is_empty() {
                            return Err("Nothing sounded: check the synth plays on that channel \
                                        and port, and where it's recorded from."
                                .into());
                        }
                        let l = crate::sampler::level_of(&cuts);
                        return Ok((dir.clone(), crate::sampler::advice(&l)));
                    }
                    crate::sampler::write(&plan, &cuts, rate, &dir)
                });
                *message.lock().unwrap() = Some(match result {
                    Ok((_, said)) => said,
                    Err(e) => e,
                });
                done.store(f32::NAN.to_bits(), Ordering::Relaxed);
                then();
            })
            .expect("start sampling");
        *self.thread.lock().unwrap() = Some(handle);
    }
}

/// Plays and records; the take's path.
pub fn render(
    song: &Arc<Song>,
    source: Option<(String, String)>,
    out: Out,
    dir: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(f32),
) -> Result<PathBuf, String> {
    let (frames, rate) = record_song(song, source, out, cancel, progress)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = crate::library::Folders::new_file(dir, &song.name, "wav");
    write_wav(&path, rate, &frames).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Plays `song` into the MODX and records what comes back, from its start
/// to [`TAIL`] seconds after its end: the frames and their rate.
pub fn record_song(
    song: &Arc<Song>,
    source: Option<(String, String)>,
    out: Out,
    cancel: &AtomicBool,
    progress: &dyn Fn(f32),
) -> Result<(Vec<[f32; 2]>, u32), String> {
    let (mut rec, rate) = direct::record(source)?;
    let player = Player::new();
    player.play(song.clone(), 0.0, out);
    let total = song.length + TAIL;
    let mut frames: Vec<[f32; 2]> = Vec::new();
    let mut started = None;
    loop {
        std::thread::sleep(Duration::from_millis(20));
        rec.drain(&mut frames);
        if cancel.load(Ordering::Relaxed) {
            player.stop();
            return Err("Cancelled.".into());
        }
        let at = player.position();
        if at.is_some() && started.is_none() {
            started = Some(std::time::Instant::now());
        }
        let elapsed = started.map_or(0.0, |s| s.elapsed().as_secs_f64());
        progress((elapsed / total).min(1.0) as f32);
        if at.is_none() && elapsed >= total {
            break;
        }
        if started.is_none() && frames.len() > rate as usize * 5 {
            return Err("The player never started.".into());
        }
    }
    rec.stop();
    let want = (total * rate as f64) as usize;
    frames.truncate(want);
    Ok((frames, rate))
}

/// A 32-bit float stereo WAV file.
pub fn write_wav(path: &Path, rate: u32, frames: &[[f32; 2]]) -> std::io::Result<()> {
    let data = (frames.len() * 8) as u32;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&3u16.to_le_bytes())?; // IEEE float
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&rate.to_le_bytes())?;
    f.write_all(&(rate * 8).to_le_bytes())?;
    f.write_all(&8u16.to_le_bytes())?;
    f.write_all(&32u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data.to_le_bytes())?;
    for [l, r] in frames {
        f.write_all(&l.to_le_bytes())?;
        f.write_all(&r.to_le_bytes())?;
    }
    f.flush()
}

/// A take, as the lanes draw it.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub path: PathBuf,
    pub seconds: f64,
    /// The loudest sample in each of up to 2000 slices, both channels.
    pub peaks: Vec<f32>,
}

/// Reads a WAV file written by [`write_wav`], or any 16-bit or 32-bit
/// float PCM WAV, into a take.
pub fn read_take(path: &Path) -> Result<Take, String> {
    let (samples, channels, rate) = read_samples(path)?;
    let frames = samples.len() / channels;
    let slices = frames.clamp(1, 2000);
    let per = frames.div_ceil(slices).max(1);
    let peaks = samples
        .chunks(per * channels)
        .map(|c| c.iter().fold(0f32, |m, s| m.max(s.abs())))
        .collect();
    Ok(Take {
        path: path.to_path_buf(),
        seconds: frames as f64 / rate as f64,
        peaks,
    })
}

/// A WAV file's audio as stereo frames (a mono file in both), and its rate.
pub fn read_frames(path: &Path) -> Result<(Vec<[f32; 2]>, u32), String> {
    let (samples, channels, rate) = read_samples(path)?;
    let frames = samples
        .chunks_exact(channels)
        .map(|c| [c[0], c[if channels > 1 { 1 } else { 0 }]])
        .collect();
    Ok((frames, rate))
}

/// A WAV file's samples, interleaved, with its channels and rate.
fn read_samples(path: &Path) -> Result<(Vec<f32>, usize, u32), String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|mut f| f.read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let bad = || format!("{}: not a WAV file this reads", path.display());
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(bad());
    }
    let (mut fmt, mut data) = (None, None);
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let len = u32::from_le_bytes(bytes[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &bytes[i + 8..(i + 8 + len).min(bytes.len())];
        match id {
            b"fmt " => fmt = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        i += 8 + len + len % 2;
    }
    let (fmt, data) = (fmt.ok_or_else(bad)?, data.ok_or_else(bad)?);
    if fmt.len() < 16 {
        return Err(bad());
    }
    let u16_at = |o: usize| u16::from_le_bytes([fmt[o], fmt[o + 1]]);
    let (format, channels, bits) = (u16_at(0), u16_at(2).max(1) as usize, u16_at(14));
    let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap()).max(1);
    let samples: Vec<f32> = match (format, bits) {
        (3, 32) => data
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect(),
        (1, 16) => data
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
            .collect(),
        _ => return Err(bad()),
    };
    Ok((samples, channels, rate))
}

pub use direct::{record as listen, Recording};

#[cfg(target_os = "linux")]
mod direct {
    use jack::{AudioIn, Client, ClientOptions};

    type Process = Box<dyn FnMut(&Client, &jack::ProcessScope) -> jack::Control + Send>;

    pub struct Recording {
        client: jack::AsyncClient<(), jack::ClosureProcessHandler<Process>>,
        rx: rtrb::Consumer<[f32; 2]>,
    }

    impl Recording {
        pub fn drain(&mut self, into: &mut Vec<[f32; 2]>) {
            while let Ok(f) = self.rx.pop() {
                into.push(f);
            }
        }

        pub fn stop(self) {
            let _ = self.client.deactivate();
        }
    }

    pub fn record(source: Option<(String, String)>) -> Result<(Recording, u32), String> {
        let source = match source {
            Some(s) => s,
            None => crate::monitor::ports()?.modx().ok_or(
                "The MODX's USB audio isn't among the system's inputs: is it plugged in by USB?",
            )?,
        };
        let (c, _) = Client::new("OpenMODX render", ClientOptions::NO_START_SERVER)
            .map_err(|e| format!("Can't reach JACK or PipeWire ({e})."))?;
        let reg = |e: jack::Error| format!("Couldn't make the render's ports ({e}).");
        let l = c.register_port("in_l", AudioIn).map_err(reg)?;
        let r = c.register_port("in_r", AudioIn).map_err(reg)?;
        let names = [l.name().unwrap_or_default(), r.name().unwrap_or_default()];
        let rate = c.sample_rate() as u32;
        // A few seconds of room; drained every 20 ms.
        let (mut tx, rx) = rtrb::RingBuffer::new(rate as usize * 4);
        let process: Process = Box::new(move |_: &Client, ps: &jack::ProcessScope| {
            for (a, b) in l.as_slice(ps).iter().zip(r.as_slice(ps)) {
                let _ = tx.push([*a, *b]);
            }
            jack::Control::Continue
        });
        let client = c
            .activate_async((), jack::ClosureProcessHandler::new(process))
            .map_err(|e| format!("Couldn't start recording ({e})."))?;
        for (from, to) in [(&source.0, &names[0]), (&source.1, &names[1])] {
            if let Err(e) = client.as_client().connect_ports_by_name(from, to) {
                let _ = client.deactivate();
                return Err(format!("Couldn't connect {from} ({e})."));
            }
        }
        Ok((Recording { client, rx }, rate))
    }
}

#[cfg(not(target_os = "linux"))]
mod direct {
    pub struct Recording;

    impl Recording {
        pub fn drain(&mut self, _: &mut Vec<[f32; 2]>) {}
        pub fn stop(self) {}
    }

    pub fn record(_: Option<(String, String)>) -> Result<(Recording, u32), String> {
        Err("Rendering works through JACK or PipeWire, on Linux.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip() {
        let dir = std::env::temp_dir().join(format!("openmodx-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.wav");
        let frames: Vec<[f32; 2]> = (0..48_000)
            .map(|i| [if i < 24_000 { 0.5 } else { 0.0 }, -0.25])
            .collect();
        write_wav(&path, 48_000, &frames).unwrap();
        let t = read_take(&path).unwrap();
        assert_eq!(t.seconds, 1.0);
        assert_eq!(t.peaks.len(), 2000);
        assert_eq!(t.peaks[0], 0.5);
        assert_eq!(t.peaks[1999], 0.25);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Needs `jackd -d dummy` running: a stand-in MODX plays 0.5 while
    /// any note is held, and the take should hold that sound.
    #[test]
    #[ignore]
    #[cfg(target_os = "linux")]
    fn renders_through_jack() {
        use jack::{AudioOut, Client, ClientOptions};
        use std::sync::atomic::AtomicU8;
        let held = Arc::new(AtomicU8::new(0));
        let h = held.clone();
        let (c, _) = Client::new("MODX", ClientOptions::NO_START_SERVER).unwrap();
        let mut l = c.register_port("main_l", AudioOut).unwrap();
        let mut r = c.register_port("main_r", AudioOut).unwrap();
        let fake = c
            .activate_async(
                (),
                jack::ClosureProcessHandler::new(move |_: &Client, ps: &jack::ProcessScope| {
                    let v = if h.load(Ordering::Relaxed) > 0 {
                        0.5
                    } else {
                        0.0
                    };
                    l.as_mut_slice(ps).fill(v);
                    r.as_mut_slice(ps).fill(v);
                    jack::Control::Continue
                }),
            )
            .unwrap();
        let song = Arc::new(Song {
            name: "test".into(),
            events: vec![(0.2, vec![0x90, 60, 100]), (0.6, vec![0x80, 60, 0])],
            length: 0.6,
            bpm: 120.0,
            beats: 4,
            tracks: vec![],
        });
        let out: Out = Box::new(move |m: &[u8]| match m[0] & 0xF0 {
            0x90 => held.store(1, Ordering::Relaxed),
            0x80 => held.store(0, Ordering::Relaxed),
            _ => {}
        });
        let dir = std::env::temp_dir().join(format!("openmodx-render-{}", std::process::id()));
        let path = render(&song, None, out, &dir, &AtomicBool::new(false), &|_| {}).unwrap();
        let t = read_take(&path).unwrap();
        assert!((t.seconds - (0.6 + TAIL)).abs() < 0.05, "{}", t.seconds);
        let at = |s: f64| t.peaks[((s / t.seconds) * t.peaks.len() as f64) as usize];
        assert_eq!(at(0.05), 0.0);
        assert_eq!(at(0.4), 0.5);
        assert_eq!(at(1.5), 0.0);
        std::fs::remove_dir_all(&dir).unwrap();
        let _ = fake.deactivate();
    }
}
