//! The connection to the MODX: finds its MIDI port, checks that a MODX
//! answers there, and reads the Performance being played.
//!
//! All MIDI happens on one thread of its own, never on the audio or GUI
//! thread. The editor reads [`State`] and sends [`Command`]s. The thread
//! stops when the [`Modx`] is dropped.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use modx_sysex::performance::{part_common, Performance, Slot};
use modx_sysex::{values, BulkDump, Message, SysexAssembler};

/// The port the MODX takes SysEx on. Its USB connection has three; the
/// first is the instrument itself.
pub const PORT: &str = "MODX MIDI 1";
const CLIENT: &str = "OpenMODX";
/// The MODX's device number (Utility > Settings > MIDI shows it as 1..16).
const DEVICE: u8 = 0;
/// How often to look for the MODX while it isn't connected.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// What the editor shows.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The port in use, once a MODX has answered on it.
    pub port: Option<String>,
    /// The firmware bytes from the identity reply.
    pub version: Option<[u8; 4]>,
    pub performance: Option<Summary>,
    /// A read is under way.
    pub busy: bool,
    pub message: Option<String>,
}

/// The parts of a Performance the editor shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub name: String,
    pub parts: Vec<PartSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartSummary {
    /// 1..16, as the MODX shows it.
    pub number: u8,
    pub name: String,
    /// "Main / Sub", as on the MODX's Home screen.
    pub category: String,
}

impl Summary {
    pub fn of(p: &Performance) -> Self {
        let parts = p
            .parts()
            .into_iter()
            .map(|n| {
                let block = p.blocks.get(&part_common(n));
                let byte = |i: usize| block.and_then(|b| b.get(i)).copied().unwrap_or(0) as u16;
                let (main, sub) = (byte(0x14), byte(0x15));
                let main_name = values::MAIN_CATEGORY
                    .get(main as usize)
                    .copied()
                    .unwrap_or("?");
                let category = match values::sub_category(main, sub) {
                    Some(s) => format!("{main_name} / {s}"),
                    None => main_name.to_string(),
                };
                PartSummary {
                    number: n + 1,
                    name: p.part_name(n).unwrap_or_default(),
                    category,
                }
            })
            .collect();
        Summary {
            name: p.name().unwrap_or_default(),
            parts,
        }
    }
}

pub enum Command {
    /// Read the Performance being played again.
    Refresh,
}

pub struct Modx {
    state: Arc<Mutex<State>>,
    tx: Mutex<Option<Sender<Command>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for Modx {
    fn default() -> Self {
        Modx {
            state: Arc::new(Mutex::new(State::default())),
            tx: Mutex::new(None),
            thread: Mutex::new(None),
        }
    }
}

impl Modx {
    /// Starts looking for the MODX; does nothing after the first call. Not
    /// done when the plugin is created, so a host scanning plugins doesn't
    /// open MIDI ports or start threads.
    pub fn start(&self) {
        let mut tx = self.tx.lock().unwrap();
        if tx.is_some() {
            return;
        }
        let (t, rx) = mpsc::channel();
        let state = self.state.clone();
        let handle = std::thread::Builder::new()
            .name("openmodx-midi".into())
            .spawn(move || Worker::new(state).run(rx))
            .expect("start the MIDI thread");
        *tx = Some(t);
        *self.thread.lock().unwrap() = Some(handle);
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    pub fn send(&self, cmd: Command) {
        if let Some(tx) = &*self.tx.lock().unwrap() {
            let _ = tx.send(cmd);
        }
    }
}

impl Drop for Modx {
    fn drop(&mut self) {
        // Closing the channel tells the thread to stop.
        self.tx.lock().unwrap().take();
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
    }
}

/// An open connection: what we send on, and the messages coming back.
struct Link {
    port: String,
    out: MidiOutputConnection,
    _in: MidiInputConnection<SysexAssembler>,
    rx: Receiver<Vec<u8>>,
}

impl Link {
    fn open(port: &str) -> Result<Link, String> {
        let mut input = MidiInput::new(CLIENT).map_err(|e| format!("MIDI input: {e}"))?;
        input.ignore(Ignore::None);
        let output = MidiOutput::new(CLIENT).map_err(|e| format!("MIDI output: {e}"))?;
        let in_port = input
            .ports()
            .into_iter()
            .find(|p| input.port_name(p).ok().as_deref() == Some(port))
            .ok_or_else(|| format!("{port} has gone"))?;
        let out_port = output
            .ports()
            .into_iter()
            .find(|p| output.port_name(p).ok().as_deref() == Some(port))
            .ok_or_else(|| format!("{port} has no output"))?;
        let (tx, rx) = mpsc::channel();
        let conn_in = input
            .connect(
                &in_port,
                "in",
                move |_, bytes, asm: &mut SysexAssembler| {
                    for m in asm.push(bytes) {
                        let _ = tx.send(m);
                    }
                },
                SysexAssembler::new(),
            )
            .map_err(|e| format!("opening {port}: {e}"))?;
        let out = output
            .connect(&out_port, "out")
            .map_err(|e| format!("opening {port}: {e}"))?;
        Ok(Link {
            port: port.to_string(),
            out,
            _in: conn_in,
            rx,
        })
    }

    fn send(&mut self, m: &Message) -> Result<(), String> {
        self.out.send(&m.encode()).map_err(|e| e.to_string())
    }

    /// Throws away anything that came in unasked.
    fn drain(&self) {
        while self.rx.try_recv().is_ok() {}
    }

    /// Asks who is there; the firmware bytes if it's a Yamaha. A request
    /// sent the moment a connection opens can be lost, so it asks twice.
    fn identify(&mut self) -> Result<[u8; 4], String> {
        self.drain();
        for wait in [Duration::from_millis(500), Duration::from_millis(1500)] {
            self.send(&Message::identity_request(DEVICE))?;
            let deadline = Instant::now() + wait;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                let Ok(m) = self.rx.recv_timeout(left) else {
                    break;
                };
                if let Ok(Message::IdentityReply {
                    manufacturer,
                    version,
                    ..
                }) = Message::decode(&m)
                {
                    if manufacturer == [modx_sysex::YAMAHA] {
                        return Ok(version);
                    }
                }
            }
        }
        Err(format!(
            "the MODX didn't answer on {} yet; trying again",
            self.port
        ))
    }

    /// The Performance in `slot`, waiting for its footer.
    fn read(&mut self, slot: Slot) -> Result<Performance, String> {
        self.drain();
        self.send(&Message::bulk_request(DEVICE, slot.header()))?;
        let mut dumps: Vec<BulkDump> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Ok(m) = self.rx.recv_timeout(left) else {
                break;
            };
            if let Ok(Message::BulkDump(d)) = Message::decode(&m) {
                let end = d.address == slot.footer();
                dumps.push(d);
                if end {
                    return Performance::from_dumps(&dumps).map_err(|e| e.to_string());
                }
            }
        }
        Err(format!(
            "the Performance didn't arrive whole ({} blocks came)",
            dumps.len()
        ))
    }
}

/// The input port to use: the MODX's first port, or failing that the
/// first port with MODX in its name.
pub fn pick(ports: &[String]) -> Option<&String> {
    ports
        .iter()
        .find(|p| p.contains(PORT))
        .or_else(|| ports.iter().find(|p| p.to_uppercase().contains("MODX")))
}

struct Worker {
    state: Arc<Mutex<State>>,
    link: Option<Link>,
    last_look: Option<Instant>,
}

impl Worker {
    fn new(state: Arc<Mutex<State>>) -> Self {
        Worker {
            state,
            link: None,
            last_look: None,
        }
    }

    fn set(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.state.lock().unwrap());
    }

    fn run(mut self, rx: Receiver<Command>) {
        loop {
            let due = self.last_look.is_none_or(|t| t.elapsed() >= LOOK_EVERY);
            if self.link.is_none() && due {
                self.last_look = Some(Instant::now());
                if self.connect() {
                    self.refresh();
                }
            }
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(Command::Refresh) => self.refresh(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn input_ports() -> Vec<String> {
        let Ok(input) = MidiInput::new(CLIENT) else {
            return Vec::new();
        };
        input
            .ports()
            .iter()
            .filter_map(|p| input.port_name(p).ok())
            .collect()
    }

    /// Looks for the MODX; true once one has answered.
    fn connect(&mut self) -> bool {
        let ports = Self::input_ports();
        let Some(port) = pick(&ports).cloned() else {
            self.set(|s| {
                s.message = Some("Looking for the MODX: is it on and plugged in by USB?".into())
            });
            return false;
        };
        let result = Link::open(&port).and_then(|mut l| l.identify().map(|v| (l, v)));
        match result {
            Ok((link, version)) => {
                self.set(|s| {
                    s.port = Some(port.clone());
                    s.version = Some(version);
                    s.message = None;
                });
                self.link = Some(link);
                true
            }
            Err(e) => {
                self.set(|s| s.message = Some(e));
                false
            }
        }
    }

    fn refresh(&mut self) {
        let Some(link) = self.link.as_mut() else {
            return;
        };
        self.state.lock().unwrap().busy = true;
        let result = link.read(Slot::Edit);
        let mut s = self.state.lock().unwrap();
        s.busy = false;
        match result {
            Ok(p) => {
                s.performance = Some(Summary::of(&p));
                s.message = None;
            }
            Err(e) => {
                // It may have been unplugged or switched off: look again.
                s.message = Some(format!("Lost the MODX: {e}"));
                s.port = None;
                s.version = None;
                drop(s);
                self.link = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_first_modx_port() {
        let ports = vec![
            "Midi Through:Midi Through Port-0 14:0".to_string(),
            "MODX:MODX MIDI 2 20:1".to_string(),
            "MODX:MODX MIDI 1 20:0".to_string(),
        ];
        assert_eq!(pick(&ports), Some(&ports[2]));
        assert_eq!(pick(&ports[..2]), Some(&ports[1]));
        assert_eq!(pick(&ports[..1]), None);
    }

    #[test]
    fn summarizes_parts() {
        let mut p = Performance::default();
        let mut common = vec![0u8; 0x20];
        common[..5].copy_from_slice(b"Piano");
        p.blocks
            .insert(modx_sysex::performance::PERFORMANCE_COMMON, {
                let mut c = vec![b' '; 0x20];
                c[..11].copy_from_slice(b"CFX + FM EP");
                c
            });
        common[0x14] = 1;
        common[0x15] = 1;
        p.blocks.insert(part_common(4), common);
        let s = Summary::of(&p);
        assert_eq!(s.name, "CFX + FM EP");
        assert_eq!(
            s.parts,
            vec![PartSummary {
                number: 5,
                name: "Piano".into(),
                category: "Keyboard / FM Piano".into(),
            }]
        );
    }
}
