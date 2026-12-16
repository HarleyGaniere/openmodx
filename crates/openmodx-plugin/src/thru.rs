//! MIDI In: MIDI from the DAW's track and from MIDI devices plugged into
//! the computer (a KeyStep, an organ) plays the MODX, each source routed
//! channel by channel, overlapping as wished.
//!
//! The audio thread only copies the track's messages into a ring buffer,
//! and each device's messages arrive on its own MIDI thread; one thread of
//! its own routes them all and sends them, over its own connection to the
//! MODX's port, as the song player does. Routings are kept with the
//! project and as named presets, files in the OpenMODX folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use midir::{MidiInput, MidiInputConnection};
use serde::{Deserialize, Serialize};

/// Where one input channel's messages go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Route {
    /// Nowhere.
    Off,
    /// On the channel they came on.
    AsPlayed,
    /// On one channel, 0..16.
    Channel(u8),
    /// To these Parts, bit p for Part p + 1: a copy on each one's channel.
    Parts(u16),
}

impl Route {
    pub const ALL_PARTS: Route = Route::Parts(0xFFFF);
}

/// Where MIDI comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Device {
    /// The DAW's track this plugin is on.
    Track,
    /// A MIDI input port, by its name without the numbers the system gives
    /// it (see [`port_name`]).
    Port(String),
}

impl Device {
    pub fn name(&self) -> &str {
        match self {
            Device::Track => "This track (from the DAW)",
            Device::Port(p) => p,
        }
    }
}

/// One source's routing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub device: Device,
    pub on: bool,
    /// By input channel.
    pub channels: [Route; 16],
}

impl Source {
    pub fn new(device: Device) -> Source {
        Source {
            device,
            on: true,
            channels: [Route::AsPlayed; 16],
        }
    }
}

/// The routing, kept with the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routing {
    /// Whether anything is sent at all.
    pub on: bool,
    pub sources: Vec<Source>,
}

impl Default for Routing {
    fn default() -> Self {
        Routing {
            on: true,
            sources: vec![Source::new(Device::Track)],
        }
    }
}

impl Routing {
    fn source(&self, d: &Device) -> Option<&Source> {
        self.sources.iter().find(|s| &s.device == d)
    }
}

/// A port's name as kept: without the client and port numbers ALSA puts
/// at its end ("KeyStep Pro:KeyStep Pro MIDI 1 24:0"), which change when
/// it's plugged in again.
pub fn port_name(raw: &str) -> String {
    let t = raw.trim_end();
    if let Some((head, tail)) = t.rsplit_once(' ') {
        let digits = |p: Option<&str>| {
            p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        };
        let mut parts = tail.split(':');
        if digits(parts.next()) && digits(parts.next()) && parts.next().is_none() {
            return head.trim_end().to_string();
        }
    }
    t.to_string()
}

/// The length of a channel message with status byte `s`; 0 for any other.
fn length(s: u8) -> usize {
    match s & 0xF0 {
        0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => 3,
        0xC0 | 0xD0 => 2,
        _ => 0,
    }
}

/// Sends `m`, a channel message from `src`, where it's routed.
pub fn route(src: &Source, m: &[u8], out: &mut dyn FnMut(&[u8])) {
    let Some(&s) = m.first() else { return };
    let n = length(s);
    if !src.on || n == 0 || m.len() < n {
        return;
    }
    let mut on = |c: u8| {
        let mut b = [0u8; 3];
        b[..n].copy_from_slice(&m[..n]);
        b[0] = (s & 0xF0) | (c & 0x0F);
        out(&b[..n]);
    };
    match src.channels[(s & 0x0F) as usize] {
        Route::Off => {}
        Route::AsPlayed => on(s & 0x0F),
        Route::Channel(c) => on(c),
        Route::Parts(mask) => {
            for p in 0..16u8 {
                if mask & (1 << p) != 0 {
                    on(p);
                }
            }
        }
    }
}

/// What ends every sounding note: Sustain off and All Notes Off on every
/// channel.
fn silence(out: &mut dyn FnMut(&[u8])) {
    for c in 0..16u8 {
        out(&[0xB0 | c, 64, 0]);
        out(&[0xB0 | c, 123, 0]);
    }
}

/// Opens a connection of its own to a port.
pub type Open = Box<dyn Fn(&str) -> Result<crate::song::Out, String> + Send>;

/// The messages the audio thread hands on.
pub type Sender = rtrb::Producer<[u8; 3]>;

/// What the MIDI In thread sees, for the dialog.
#[derive(Debug, Default)]
pub struct Status {
    /// The devices that can be added, by name, the MODX's own port left
    /// out.
    pub ports: Mutex<Vec<String>>,
    /// The devices being listened to.
    pub open: Mutex<Vec<String>>,
}

/// The thread that sends on to the MODX; stops when dropped.
pub struct Thru {
    stop: Arc<AtomicBool>,
}

const CLIENT: &str = "OpenMODX In";

type Inputs = Vec<(Device, MidiInputConnection<()>)>;

impl Thru {
    /// Starts the thread. `port` gives the MODX's port while it's
    /// connected, `open` a connection of its own to it.
    pub fn start(
        routing: Arc<RwLock<Routing>>,
        status: Arc<Status>,
        port: Box<dyn Fn() -> Option<String> + Send>,
        open: Open,
    ) -> (Thru, Sender) {
        let (tx, mut track) = rtrb::RingBuffer::<[u8; 3]>::new(4096);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let _ = std::thread::Builder::new()
            .name("openmodx-midi-in".into())
            .spawn(move || {
                let (dev_tx, dev_rx) = mpsc::channel::<(Device, [u8; 3])>();
                let mut inputs: Inputs = Vec::new();
                let mut current: Option<String> = None;
                let mut out: Option<crate::song::Out> = None;
                let mut looked: Option<Instant> = None;
                let mut last = routing.read().unwrap().clone();
                while !stopped.load(Ordering::Relaxed) {
                    let now = routing.read().unwrap().clone();
                    let changed = now != last;
                    if changed {
                        // Notes held through the change would hang.
                        if let Some(o) = out.as_mut() {
                            silence(&mut |m| o(m));
                        }
                        last = now;
                    }
                    if changed || looked.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                        looked = Some(Instant::now());
                        let p = port();
                        if p != current || out.is_none() {
                            out = p.as_deref().and_then(|p| open(p).ok());
                            current = p;
                        }
                        listen(&last, current.as_deref(), &mut inputs, &dev_tx, &status);
                    }
                    let mut send = |d: &Device, m: &[u8]| {
                        if let (true, Some(o), Some(s)) = (last.on, out.as_mut(), last.source(d)) {
                            route(s, m, &mut |b| o(b));
                        }
                    };
                    while let Ok(m) = track.pop() {
                        send(&Device::Track, &m);
                    }
                    if let Ok((d, m)) = dev_rx.recv_timeout(Duration::from_millis(1)) {
                        send(&d, &m);
                        while let Ok((d, m)) = dev_rx.try_recv() {
                            send(&d, &m);
                        }
                    }
                }
                if let Some(o) = out.as_mut() {
                    silence(&mut |m| o(m));
                }
            });
        (Thru { stop }, tx)
    }
}

/// Opens the devices `r` listens to and closes the others; lists what
/// can be added.
fn listen(
    r: &Routing,
    modx: Option<&str>,
    inputs: &mut Inputs,
    tx: &mpsc::Sender<(Device, [u8; 3])>,
    status: &Status,
) {
    let Ok(probe) = MidiInput::new(CLIENT) else {
        return;
    };
    let named: Vec<(String, midir::MidiInputPort)> = probe
        .ports()
        .into_iter()
        .filter_map(|p| Some((probe.port_name(&p).ok()?, p)))
        .filter(|(n, _)| Some(n.as_str()) != modx && !n.contains("OpenMODX"))
        .collect();
    let names: Vec<String> = named.iter().map(|(n, _)| port_name(n)).collect();
    let wanted = |d: &Device| r.on && r.sources.iter().any(|s| s.on && &s.device == d);
    // Gone from the system, or not wanted any more.
    inputs.retain(|(d, _)| wanted(d) && matches!(d, Device::Port(n) if names.contains(n)));
    for s in &r.sources {
        let Device::Port(name) = &s.device else {
            continue;
        };
        if !wanted(&s.device) || inputs.iter().any(|(d, _)| d == &s.device) {
            continue;
        }
        let Some((_, p)) = named.iter().find(|(n, _)| &port_name(n) == name) else {
            continue;
        };
        let Ok(input) = MidiInput::new(CLIENT) else {
            continue;
        };
        let tx = tx.clone();
        let device = s.device.clone();
        let from = device.clone();
        if let Ok(c) = input.connect(
            p,
            "in",
            move |_, bytes, _| {
                let n = bytes.first().map_or(0, |&s| length(s));
                if n > 0 && bytes.len() >= n {
                    let mut m = [0u8; 3];
                    m[..n].copy_from_slice(&bytes[..n]);
                    let _ = tx.send((from.clone(), m));
                }
            },
            (),
        ) {
            inputs.push((device, c));
        }
    }
    *status.ports.lock().unwrap() = names;
    *status.open.lock().unwrap() = inputs.iter().map(|(d, _)| d.name().to_string()).collect();
}

impl Drop for Thru {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The folder presets are kept in.
pub fn preset_folder(root: &Path) -> PathBuf {
    root.join("MIDI In")
}

/// The presets there, by name.
pub fn presets(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(preset_folder(root))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "json" {
                return None;
            }
            Some(p.file_stem()?.to_str()?.to_string())
        })
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// Whether `name` can name a preset file.
pub fn valid_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n.chars().count() <= 64
        && !n.starts_with('.')
        && !n.chars().any(|c| matches!(c, '/' | '\\') || c.is_control())
}

fn preset_path(root: &Path, name: &str) -> PathBuf {
    preset_folder(root).join(format!("{}.json", name.trim()))
}

pub fn preset_exists(root: &Path, name: &str) -> bool {
    preset_path(root, name).exists()
}

/// Saves `sources` as the preset `name`. One there already is replaced
/// only with `replace`, by a new file put in its place.
pub fn save_preset(
    root: &Path,
    name: &str,
    sources: &[Source],
    replace: bool,
) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!("\"{name}\" can't name a preset"));
    }
    let dir = preset_folder(root);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = preset_path(root, name);
    let json = serde_json::to_vec_pretty(sources).map_err(|e| e.to_string())?;
    let write_new = |p: &Path| -> Result<(), String> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => {
                    format!("a preset named \"{}\" is there already", name.trim())
                }
                _ => format!("{}: {e}", p.display()),
            })?;
        f.write_all(&json)
            .map_err(|e| format!("{}: {e}", p.display()))
    };
    if !replace {
        return write_new(&path);
    }
    let tmp = dir.join(format!(".{}.{}.tmp", name.trim(), std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    write_new(&tmp)?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

pub fn load_preset(root: &Path, name: &str) -> Result<Vec<Source>, String> {
    let path = preset_path(root, name);
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn delete_preset(root: &Path, name: &str) -> Result<(), String> {
    let path = preset_path(root, name);
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(s: &Source, m: &[u8]) -> Vec<Vec<u8>> {
        let mut v = Vec::new();
        route(s, m, &mut |b| v.push(b.to_vec()));
        v
    }

    #[test]
    fn notes_go_where_their_channel_is_routed() {
        let mut s = Source::new(Device::Track);
        assert_eq!(sent(&s, &[0x93, 60, 100]), vec![vec![0x93, 60, 100]]);
        s.channels[3] = Route::Channel(0);
        assert_eq!(sent(&s, &[0x83, 60, 0]), vec![vec![0x80, 60, 0]]);
        s.channels[3] = Route::Off;
        assert!(sent(&s, &[0x93, 60, 100]).is_empty());
        s.on = false;
        s.channels[3] = Route::AsPlayed;
        assert!(sent(&s, &[0x93, 60, 100]).is_empty());
    }

    #[test]
    fn parts_get_a_copy_each() {
        let mut s = Source::new(Device::Track);
        s.channels[0] = Route::ALL_PARTS;
        let v = sent(&s, &[0xE0, 0, 64]);
        assert_eq!(v.len(), 16);
        assert_eq!(v[15], vec![0xEF, 0, 64]);
        // An organ's lower manual on 13 playing Parts 1 and 2.
        s.channels[12] = Route::Parts(0b11);
        assert_eq!(
            sent(&s, &[0x9C, 48, 90]),
            vec![vec![0x90, 48, 90], vec![0x91, 48, 90]]
        );
        s.channels[0] = Route::Parts(0b101);
        assert_eq!(sent(&s, &[0xC0, 5, 0]), vec![vec![0xC0, 5], vec![0xC2, 5]]);
    }

    #[test]
    fn only_channel_messages_are_sent() {
        let s = Source::new(Device::Track);
        assert!(sent(&s, &[0xF8, 0, 0]).is_empty());
        assert!(sent(&s, &[0x90, 60]).is_empty());
        assert!(sent(&s, &[]).is_empty());
    }

    #[test]
    fn silence_ends_every_channel() {
        let mut v = Vec::new();
        silence(&mut |b| v.push(b.to_vec()));
        assert_eq!(v.len(), 32);
        assert!(v.contains(&vec![0xBF, 123, 0]));
    }

    #[test]
    fn port_names_lose_their_numbers() {
        assert_eq!(
            port_name("KeyStep Pro:KeyStep Pro MIDI 1 24:0"),
            "KeyStep Pro:KeyStep Pro MIDI 1"
        );
        assert_eq!(port_name("Atelier"), "Atelier");
        assert_eq!(port_name("Thing 5"), "Thing 5");
    }

    #[test]
    fn presets_save_load_and_are_not_overwritten_unasked() {
        let root = std::env::temp_dir().join(format!("openmodx-presets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut atelier = Source::new(Device::Port("Atelier".into()));
        atelier.channels[12] = Route::Parts(0b11);
        let sources = vec![Source::new(Device::Track), atelier];
        save_preset(&root, "Organ", &sources, false).unwrap();
        assert_eq!(load_preset(&root, "Organ").unwrap(), sources);
        assert!(save_preset(&root, "Organ", &[], false).is_err());
        assert_eq!(load_preset(&root, "Organ").unwrap(), sources);
        save_preset(&root, "Organ", &[], true).unwrap();
        assert!(load_preset(&root, "Organ").unwrap().is_empty());
        assert_eq!(presets(&root), vec!["Organ".to_string()]);
        assert!(save_preset(&root, "../x", &[], false).is_err());
        delete_preset(&root, "Organ").unwrap();
        assert!(presets(&root).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
