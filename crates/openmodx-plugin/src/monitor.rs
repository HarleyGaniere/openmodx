//! Hearing the MODX directly: a JACK client (PipeWire answers as JACK
//! too) that takes the MODX's USB audio, Main L&R, straight to a pair of
//! the system's outputs, with a level and a mute. It doesn't go through
//! the DAW, so it's heard with no more delay than the sound server's own.
//!
//! Under PipeWire, its sinks and sources are offered as well as the
//! hardware: a loopback sink such as "AES Out - RME RayDAT" can be chosen
//! to play on, and PipeWire converts the rate between them (the MODX's
//! USB audio is 44.1 kHz only).
//!
//! The client is opened only when the monitor is switched on, and never
//! starts a sound server.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

/// What the monitor does. Kept for every project alike, in
/// `~/.config/openmodx/monitor.json`, and on until switched off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub on: bool,
    /// Level in dB, -60..+6.
    pub level_db: f32,
    pub mute: bool,
    /// The MODX's outputs to hear, by port name; empty for the first two
    /// the MODX has.
    pub source: Option<(String, String)>,
    /// The system's outputs to play them on; empty for the first two.
    pub sink: Option<(String, String)>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            on: true,
            level_db: 0.0,
            mute: false,
            source: None,
            sink: None,
        }
    }
}

impl Settings {
    /// What was last chosen, in any project; on, by itself, at first.
    pub fn load() -> Self {
        Self::load_from(file())
    }

    fn load_from(file: Option<std::path::PathBuf>) -> Self {
        file.and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(f) = file() {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(f, serde_json::to_string_pretty(self).unwrap_or_default());
        }
    }
}

fn file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    Some(base.join("openmodx").join("monitor.json"))
}

/// An audio port of the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// The full name, "client:port".
    pub name: String,
    /// The client it belongs to: the device, or the PipeWire sink or
    /// source by its description.
    pub device: String,
    /// A port of the hardware itself, not of a PipeWire sink or source.
    pub physical: bool,
}

impl Port {
    /// The port's own name, after the device's.
    pub fn short(&self) -> &str {
        self.name
            .strip_prefix(&self.device)
            .and_then(|s| s.strip_prefix(':'))
            .unwrap_or(&self.name)
    }
}

/// Splits "client:port" at the last colon: a device's description can
/// hold a colon, a port's name can't.
pub fn split(name: &str) -> (&str, &str) {
    name.rsplit_once(':').unwrap_or(("", name))
}

/// Whether a port should be offered: the hardware's, the MODX's however
/// it's offered, and PipeWire's sinks (inputs called playback_…) and
/// sources (outputs called capture_…). Programs' own ports and the sinks'
/// monitor ports aren't.
pub fn offered(name: &str, physical: bool, input: bool) -> bool {
    let short = split(name).1;
    if short.starts_with("monitor_") {
        return false;
    }
    physical
        || (!input && name.to_uppercase().contains("MODX"))
        || if input {
            short.starts_with("playback_")
        } else {
            short.starts_with("capture_")
        }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ports {
    /// Ports audio comes from (capture).
    pub sources: Vec<Port>,
    /// Ports audio goes to (playback).
    pub sinks: Vec<Port>,
}

impl Ports {
    /// The MODX's first two outputs, by name: ALSA calls its USB audio
    /// device "MODX" (PipeWire, "MODX..." too). Its own USB ports first,
    /// then a PipeWire source made of them.
    pub fn modx(&self) -> Option<(String, String)> {
        let is = |p: &&Port| p.name.to_uppercase().contains("MODX");
        let first = |physical: bool| {
            let mine: Vec<&Port> = self
                .sources
                .iter()
                .filter(is)
                .filter(|p| p.physical == physical)
                .collect();
            (mine.len() >= 2).then(|| (mine[0].name.clone(), mine[1].name.clone()))
        };
        first(true).or_else(|| first(false))
    }

    /// The first two outputs that aren't the MODX's.
    pub fn speakers(&self) -> Option<(String, String)> {
        let other: Vec<&Port> = self
            .sinks
            .iter()
            .filter(|p| !p.name.to_uppercase().contains("MODX"))
            .collect();
        (other.len() >= 2).then(|| (other[0].name.clone(), other[1].name.clone()))
    }

    /// Ports in pairs, by device, for choosing from: PipeWire's sinks and
    /// sources first, then the hardware's.
    pub fn pairs(ports: &[Port]) -> Vec<(String, String)> {
        let mut ports: Vec<&Port> = ports.iter().collect();
        ports.sort_by_key(|p| p.physical);
        let mut out = Vec::new();
        let mut i = 0;
        while i + 1 < ports.len() {
            if ports[i].device == ports[i + 1].device {
                out.push((ports[i].name.clone(), ports[i + 1].name.clone()));
                i += 2;
            } else {
                i += 1;
            }
        }
        out
    }
}

/// The level as a gain: -60 dB and under is silence.
pub fn gain(db: f32) -> f32 {
    if db <= -60.0 {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

/// What the editor shows of the monitor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub running: bool,
    /// Where it's heard from and on, or why it isn't.
    pub message: Option<String>,
    /// The loudest sample since last looked at, left and right.
    pub peak: [f32; 2],
}

/// The MODX's ports and the system's, as a monitor was started with.
type Route = (Option<(String, String)>, Option<(String, String)>);

/// The level and mute the audio callback reads, and the peaks it writes.
#[derive(Default)]
struct Shared {
    gain: AtomicU32,
    peak: [AtomicU32; 2],
}

pub struct Monitor {
    shared: Arc<Shared>,
    running: Mutex<Option<direct::Running>>,
    message: Mutex<Option<String>>,
    /// What the client was started with, to know when to restart it.
    started: Mutex<Option<Route>>,
    pub failed: AtomicBool,
}

impl Default for Monitor {
    fn default() -> Self {
        Monitor {
            shared: Arc::new(Shared::default()),
            running: Mutex::new(None),
            message: Mutex::new(None),
            started: Mutex::new(None),
            failed: AtomicBool::new(false),
        }
    }
}

impl Monitor {
    /// Starts, stops or adjusts the monitor to match `settings`.
    pub fn apply(&self, settings: &Settings) {
        let g = if settings.mute {
            0.0
        } else {
            gain(settings.level_db)
        };
        self.shared.gain.store(g.to_bits(), Ordering::Relaxed);
        let mut running = self.running.lock().unwrap();
        let wanted = (settings.source.clone(), settings.sink.clone());
        let mut started = self.started.lock().unwrap();
        if !settings.on {
            if let Some(r) = running.take() {
                r.stop();
            }
            *started = None;
            *self.message.lock().unwrap() = None;
            self.failed.store(false, Ordering::Relaxed);
            return;
        }
        if running.is_some() && started.as_ref() == Some(&wanted) {
            return;
        }
        // A failed start isn't tried again until the settings change.
        if self.failed.load(Ordering::Relaxed) && started.as_ref() == Some(&wanted) {
            return;
        }
        if let Some(r) = running.take() {
            r.stop();
        }
        *started = Some(wanted);
        match direct::start(settings, self.shared.clone()) {
            Ok((r, said)) => {
                *running = Some(r);
                *self.message.lock().unwrap() = Some(said);
                self.failed.store(false, Ordering::Relaxed);
            }
            Err(e) => {
                *self.message.lock().unwrap() = Some(e);
                self.failed.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn status(&self) -> Status {
        let take = |a: &AtomicU32| f32::from_bits(a.swap(0, Ordering::Relaxed));
        Status {
            running: self.running.lock().unwrap().is_some(),
            message: self.message.lock().unwrap().clone(),
            peak: [take(&self.shared.peak[0]), take(&self.shared.peak[1])],
        }
    }
}

/// The system's audio ports, or why they can't be listed.
pub fn ports() -> Result<Ports, String> {
    direct::ports()
}

#[cfg(target_os = "linux")]
mod direct {
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    use jack::{AudioIn, AudioOut, Client, ClientOptions, PortFlags};

    use super::{Port, Ports, Settings, Shared};

    const CLIENT: &str = "OpenMODX monitor";
    const AUDIO: &str = "32 bit float mono audio";

    type Process = Box<dyn FnMut(&Client, &jack::ProcessScope) -> jack::Control + Send>;

    pub struct Running(jack::AsyncClient<(), jack::ClosureProcessHandler<Process>>);

    impl Running {
        pub fn stop(self) {
            let _ = self.0.deactivate();
        }
    }

    fn open(name: &str) -> Result<Client, String> {
        Client::new(name, ClientOptions::NO_START_SERVER)
            .map(|(c, _)| c)
            .map_err(|e| format!("Can't reach JACK or PipeWire ({e})."))
    }

    fn list(c: &Client, flag: PortFlags) -> Vec<Port> {
        let mine = format!("{}:", c.name());
        // The hardware's ports, and the MODX's however the server offers
        // them.
        let input = flag.contains(PortFlags::IS_INPUT);
        let all = c.ports(None, Some(AUDIO), flag);
        let physical = c.ports(None, Some(AUDIO), flag | PortFlags::IS_PHYSICAL);
        let mut names: Vec<(String, bool)> = all
            .iter()
            .map(|n| (n.clone(), physical.contains(n)))
            .filter(|(n, p)| super::offered(n, *p, input))
            .collect();
        if names.is_empty() {
            names = all
                .into_iter()
                .filter(|n| !super::split(n).1.starts_with("monitor_"))
                .map(|n| (n, false))
                .collect();
        }
        names
            .into_iter()
            .filter(|(n, _)| !n.starts_with(&mine))
            .map(|(n, physical)| Port {
                device: super::split(&n).0.to_string(),
                name: n,
                physical,
            })
            .collect()
    }

    fn ports_of(c: &Client) -> Ports {
        Ports {
            sources: list(c, PortFlags::IS_OUTPUT),
            sinks: list(c, PortFlags::IS_INPUT),
        }
    }

    pub fn ports() -> Result<Ports, String> {
        Ok(ports_of(&open("OpenMODX ports")?))
    }

    pub fn start(settings: &Settings, shared: Arc<Shared>) -> Result<(Running, String), String> {
        let c = open(CLIENT)?;
        let ports = ports_of(&c);
        let source = settings.source.clone().or_else(|| ports.modx()).ok_or(
            "The MODX's USB audio isn't among the system's inputs: is it plugged in by USB?",
        )?;
        let sink = settings
            .sink
            .clone()
            .or_else(|| ports.speakers())
            .ok_or("No outputs to play it on.")?;
        let reg = |e: jack::Error| format!("Couldn't make the monitor's ports ({e}).");
        let ins = [
            c.register_port("in_l", AudioIn).map_err(reg)?,
            c.register_port("in_r", AudioIn).map_err(reg)?,
        ];
        let mut outs = [
            c.register_port("out_l", AudioOut).map_err(reg)?,
            c.register_port("out_r", AudioOut).map_err(reg)?,
        ];
        let in_names: Vec<String> = ins.iter().map(|p| p.name().unwrap_or_default()).collect();
        let out_names: Vec<String> = outs.iter().map(|p| p.name().unwrap_or_default()).collect();
        let process: Process = Box::new(move |_: &Client, ps: &jack::ProcessScope| {
            let g = f32::from_bits(shared.gain.load(Ordering::Relaxed));
            for k in 0..2 {
                let input = ins[k].as_slice(ps);
                let out = outs[k].as_mut_slice(ps);
                let mut peak = 0f32;
                for (o, i) in out.iter_mut().zip(input) {
                    *o = i * g;
                    peak = peak.max(o.abs());
                }
                let was = f32::from_bits(shared.peak[k].load(Ordering::Relaxed));
                if peak > was {
                    shared.peak[k].store(peak.to_bits(), Ordering::Relaxed);
                }
            }
            jack::Control::Continue
        });
        let active = c
            .activate_async((), jack::ClosureProcessHandler::new(process))
            .map_err(|e| format!("Couldn't start the monitor ({e})."))?;
        let client = active.as_client();
        let links = [
            (source.0.clone(), in_names[0].clone()),
            (source.1.clone(), in_names[1].clone()),
            (out_names[0].clone(), sink.0.clone()),
            (out_names[1].clone(), sink.1.clone()),
        ];
        for (a, b) in &links {
            if let Err(e) = client.connect_ports_by_name(a, b) {
                let _ = active.deactivate();
                return Err(format!("Couldn't connect {a} to {b} ({e})."));
            }
        }
        let short = |s: &str| super::split(s).0.to_string();
        let rate = client.sample_rate();
        let said = format!(
            "Hearing {} on {} ({} at {} kHz, {:.1} ms a buffer).",
            short(&source.0),
            short(&sink.0),
            client.buffer_size(),
            rate as f32 / 1000.0,
            client.buffer_size() as f32 * 1000.0 / rate.max(1) as f32
        );
        Ok((Running(active), said))
    }
}

#[cfg(not(target_os = "linux"))]
mod direct {
    use std::sync::Arc;

    use super::{Ports, Settings, Shared};

    pub struct Running;

    impl Running {
        pub fn stop(self) {}
    }

    pub fn ports() -> Result<Ports, String> {
        Err("The monitor works through JACK or PipeWire, on Linux.".into())
    }

    pub fn start(_: &Settings, _: Arc<Shared>) -> Result<(Running, String), String> {
        Err("The monitor works through JACK or PipeWire, on Linux.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str) -> Port {
        Port {
            name: name.into(),
            device: split(name).0.into(),
            physical: true,
        }
    }

    fn sink(name: &str) -> Port {
        Port {
            physical: false,
            ..port(name)
        }
    }

    #[test]
    fn offers_pipewire_sinks() {
        assert!(offered("AES Out - RME RayDAT:playback_FL", false, true));
        assert!(!offered("AES Out - RME RayDAT:monitor_FL", false, false));
        assert!(offered("Main - Yamaha MODX:capture_FL", false, false));
        assert!(!offered("REAPER:in1", false, true));
        assert!(!offered("MODX Multichannel:input_AUX0", false, true));
        assert!(!offered("Firefox:output_FL", false, false));
        assert!(offered("system:playback_1", true, true));
        let sinks = vec![
            port("RME RayDAT Pro:playback_AUX0"),
            port("RME RayDAT Pro:playback_AUX1"),
            sink("AES Out - RME RayDAT:playback_FL"),
            sink("AES Out - RME RayDAT:playback_FR"),
        ];
        assert_eq!(
            Ports::pairs(&sinks)[0],
            (
                "AES Out - RME RayDAT:playback_FL".into(),
                "AES Out - RME RayDAT:playback_FR".into()
            )
        );
        assert_eq!(sinks[2].short(), "playback_FL");
        let p = Ports {
            sources: vec![
                sink("Main - Yamaha MODX:capture_FL"),
                sink("Main - Yamaha MODX:capture_FR"),
                port("MODX Multichannel:capture_AUX0"),
                port("MODX Multichannel:capture_AUX1"),
            ],
            sinks,
        };
        assert_eq!(
            p.modx(),
            Some((
                "MODX Multichannel:capture_AUX0".into(),
                "MODX Multichannel:capture_AUX1".into()
            ))
        );
    }

    #[test]
    fn finds_the_modx_and_speakers() {
        let p = Ports {
            sources: vec![
                port("system:capture_1"),
                port("system:capture_2"),
                port("MODX:capture_AUX0"),
                port("MODX:capture_AUX1"),
                port("MODX:capture_AUX2"),
            ],
            sinks: vec![
                port("MODX:playback_AUX0"),
                port("system:playback_1"),
                port("system:playback_2"),
            ],
        };
        assert_eq!(
            p.modx(),
            Some(("MODX:capture_AUX0".into(), "MODX:capture_AUX1".into()))
        );
        assert_eq!(
            p.speakers(),
            Some(("system:playback_1".into(), "system:playback_2".into()))
        );
        assert_eq!(
            Ports::pairs(&p.sources),
            vec![
                ("system:capture_1".into(), "system:capture_2".into()),
                ("MODX:capture_AUX0".into(), "MODX:capture_AUX1".into()),
            ]
        );
    }

    /// Needs a JACK server running, as `jackd -d dummy`: a stand-in MODX
    /// plays a constant, and the monitor's output should carry it at the
    /// level set.
    #[test]
    #[ignore]
    #[cfg(target_os = "linux")]
    fn monitors_through_jack() {
        use jack::{AudioOut, Client, ClientOptions};
        let (c, _) = Client::new("MODX", ClientOptions::NO_START_SERVER).unwrap();
        let mut l = c.register_port("main_l", AudioOut).unwrap();
        let mut r = c.register_port("main_r", AudioOut).unwrap();
        let fake = c
            .activate_async(
                (),
                jack::ClosureProcessHandler::new(move |_: &Client, ps: &jack::ProcessScope| {
                    l.as_mut_slice(ps).fill(0.5);
                    r.as_mut_slice(ps).fill(-0.25);
                    jack::Control::Continue
                }),
            )
            .unwrap();
        let found = ports().unwrap();
        assert_eq!(
            found.modx(),
            Some(("MODX:main_l".into(), "MODX:main_r".into()))
        );
        let m = Monitor::default();
        let mut s = Settings {
            on: true,
            level_db: -6.0,
            ..Settings::default()
        };
        m.apply(&s);
        let status = m.status();
        assert!(status.running, "{:?}", status.message);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let peak = m.status().peak;
        assert!((peak[0] - 0.5 * gain(-6.0)).abs() < 0.01, "{peak:?}");
        assert!((peak[1] - 0.25 * gain(-6.0)).abs() < 0.01, "{peak:?}");
        s.mute = true;
        m.apply(&s);
        std::thread::sleep(std::time::Duration::from_millis(300));
        m.status();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(m.status().peak, [0.0, 0.0]);
        s.on = false;
        m.apply(&s);
        assert!(!m.status().running);
        let _ = fake.deactivate();
    }

    #[test]
    fn settings_last_for_every_project() {
        assert!(Settings::default().on);
        assert_eq!(Settings::load_from(None), Settings::default());
        let s: Settings = serde_json::from_str(r#"{"level_db": -6.0}"#).unwrap();
        assert!(s.on && s.level_db == -6.0);
    }

    #[test]
    fn levels() {
        assert_eq!(gain(0.0), 1.0);
        assert_eq!(gain(-60.0), 0.0);
        assert!((gain(6.0) - 1.995).abs() < 0.01);
    }
}
