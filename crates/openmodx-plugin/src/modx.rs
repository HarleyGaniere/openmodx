//! The connection to the MODX: finds its MIDI port, checks that a MODX
//! answers there, reads the Performance being played, and does the
//! librarian's work: reading banks, choosing Performances, and saving and
//! storing them.
//!
//! All MIDI happens on one thread of its own, never on the audio or GUI
//! thread. The editor reads [`State`] and sends [`Command`]s. The thread
//! stops when the [`Modx`] is dropped.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use modx_sysex::liveset::{self, Bank as LiveBank, LiveSet};
use modx_sysex::params::{Kind, Param};
use modx_sysex::performance::{part_common, Performance, Slot, NAME_LEN, PERFORMANCE_COMMON};
use modx_sysex::{system, values, Address, BulkDump, Message, SysexAssembler};

use crate::library::{self, today, Bank, Banks, Entry, Folders, MidiFile, PerformanceFile};

/// The port the MODX takes SysEx on. Its USB connection has three; the
/// first is the instrument itself.
pub const PORT: &str = "MODX MIDI 1";
const CLIENT: &str = "OpenMODX";
/// The MODX's device number (Utility > Settings > MIDI shows it as 1..16).
const DEVICE: u8 = 0;
/// How often to look for the MODX while it isn't connected.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// How often the MODX is asked which Performance it plays.
const POLL_EVERY: Duration = Duration::from_secs(3);
/// An empty slot gets no answer at all; a filled one starts answering
/// well within this.
const FIRST_BLOCK: Duration = Duration::from_millis(1000);
/// The time a whole Performance may take to arrive.
const WHOLE: Duration = Duration::from_secs(5);
/// The pause between bulk dumps sent to the MODX, as the command line
/// tool uses.
const GAP: Duration = Duration::from_millis(20);

/// When the MODX is asked which Performance it plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ask {
    Never,
    /// While the plugin's window is open.
    #[default]
    WindowOpen,
    Always,
}

/// Settings of the MIDI thread kept with the project.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub tempo_sync: bool,
    pub ask_panel: Ask,
}

/// What the editor shows.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The port in use, once a MODX has answered on it.
    pub port: Option<String>,
    /// The firmware bytes from the identity reply.
    pub version: Option<[u8; 4]>,
    pub performance: Option<Summary>,
    /// The whole Performance being played, as last read.
    pub edit: Option<Arc<Performance>>,
    /// A read is under way.
    pub busy: bool,
    pub message: Option<String>,
    /// What the MIDI thread is doing, when it takes a while.
    pub doing: Option<String>,
    /// How the last librarian action went.
    pub done: Option<String>,
    /// The bank being read and the slot it's at.
    pub reading: Option<(Bank, u8)>,
    /// The slot last chosen from here.
    pub chosen: Option<Slot>,
    pub banks: Arc<Banks>,
    /// A slot's Performance read for its Parts, without playing it.
    pub fetched: Option<(Slot, Arc<Performance>)>,
    /// The Performance's tempo follows the DAW's.
    pub tempo_sync: bool,
    /// When to ask the MODX every few seconds which Performance it plays:
    /// a change on its panel sends nothing. The MODX shows a pop-up each
    /// time it answers.
    pub ask_panel: Ask,
    /// User Micro Tuning tables and Curves read, by address.
    pub user_data: Arc<BTreeMap<Address, u16>>,
    /// Their names, by the address of their block.
    pub user_names: Arc<BTreeMap<Address, String>>,
    /// When the editor last drew its window.
    pub seen: Arc<Mutex<Option<Instant>>>,
    pub folders: Folders,
    pub files: Arc<Vec<PerformanceFile>>,
    pub midi: Arc<Vec<MidiFile>>,
    /// The System and Sequencer settings read, by address.
    pub system: Arc<BTreeMap<Address, u16>>,
    /// Where a MIDI file being played into the MODX has got to, in seconds.
    pub playing: Option<f64>,
    /// How a render is going.
    pub render: crate::render::Progress,
    /// The rendered takes in the Renders folder.
    pub takes: Arc<Vec<crate::render::Take>>,
    /// The MIDI input ports seen when last looking for the MODX.
    pub ports: Vec<String>,
    /// The port picked in Settings; `None` finds the MODX by itself.
    pub wanted: Option<String>,
    /// The Live Set banks read.
    pub live_sets: Arc<crate::livesets::LiveSets>,
    /// The Live Set bank being read or written.
    pub live_busy: Option<LiveBank>,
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

/// Where a Performance to store comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The Performance being played.
    Edit,
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Read the Performance being played again.
    Refresh,
    /// Read the names in a bank; with `again`, the ones already read too.
    /// [`Command::Stop`] stops it between slots.
    ReadBank {
        bank: Bank,
        again: bool,
    },
    /// Read the names in these banks, one after another, skipping slots
    /// already read. [`Command::Stop`] stops them all.
    ReadBanks(Vec<Bank>),
    /// Choose a Performance on the MODX, as its Bank Select and Program
    /// Change would.
    Choose(Slot),
    /// Save a slot's Performance (or the one being played) to a file in
    /// the Performances folder.
    Save(Slot),
    /// Send a Performance file to the MODX to play: it replaces the
    /// Performance being played, but stores nothing.
    Play(PathBuf),
    /// Send a Performance, as the bytes of a `.syx` file, to the MODX to
    /// play, as [`Command::Play`] does a file.
    PlayBytes(Arc<Vec<u8>>),
    /// Send a Performance from a MODX file (a `DPFM` item of an `.X8U` or
    /// `.X8L`) to the MODX to play, from the MODX's Init: it replaces the
    /// Performance being played, but stores nothing. The file's own
    /// waveforms get the numbers the MODX gives them when it loads the
    /// file.
    PlayItem {
        item: Arc<Vec<u8>>,
        own: Arc<ysfc::dpfm::Numbers>,
    },
    /// Save a Performance from a MODX file, as [`Command::PlayItem`]
    /// would send it, as a new `.syx` file in the Performances folder.
    SaveItem {
        item: Arc<Vec<u8>>,
        own: Arc<ysfc::dpfm::Numbers>,
    },
    /// Store a Performance in a User slot, renamed if `name` is given.
    /// What the slot held is saved in the Backups folder first.
    Store {
        from: Source,
        to: Slot,
        name: Option<String>,
    },
    /// Sample the MODX as the plan says, into the Samples folder.
    Sample(crate::sampler::Plan),
    /// Play a few loud notes as the plan would and say whether the level
    /// is right.
    CheckLevel(crate::sampler::Plan),
    /// Save every Performance in these banks, one `.syx` file each, in a
    /// new folder in the Backups folder. [`Command::Stop`] stops it.
    BackUp(Vec<Bank>),
    /// Store Performance files in User slots, one after another: a
    /// backup's going back, or files imported. What each slot held is
    /// saved first. [`Command::Stop`] stops it.
    StoreMany(Vec<(Slot, PathBuf)>),
    /// Read a slot's Performance into [`State::fetched`], for its Parts:
    /// nothing is played or stored.
    Fetch(Slot),
    /// Have the Performance's tempo follow the DAW's, or stop.
    SyncTempo(bool),
    /// When to ask the MODX which Performance it plays.
    AskPanel(Ask),
    /// Read a user Micro Tuning table or Curve: its name (at `name`) and
    /// `fields`, from `block`.
    ReadUserTable {
        block: Address,
        name: Address,
        fields: &'static [modx_sysex::params::Field],
    },
    /// Change one value of a user Micro Tuning table or Curve.
    SetUserField {
        address: Address,
        kind: Kind,
        value: u16,
    },
    /// Look at the folders again.
    Rescan,
    /// Read Live Set banks: one, or with `None` every one there is.
    ReadLiveSets(Option<LiveBank>),
    /// Make a User Live Set bank as `set` is, by parameter changes. What
    /// it held is saved in the Backups folder first.
    WriteLiveSet {
        bank: LiveBank,
        set: Arc<LiveSet>,
    },
    /// Stop reading a bank, after the slot being read.
    Stop,
    /// Read every System and Sequencer setting.
    ReadSystem,
    /// Play a MIDI file into the MODX from `from` seconds.
    PlaySong {
        song: Arc<crate::song::Song>,
        from: f64,
    },
    /// Stop playing it, and silence every channel.
    StopSong,
    /// Play a song into the MODX and record what it plays to a take in
    /// `dir` (the Renders folder without one), with a copy in the
    /// Renders folder.
    Render {
        song: Arc<crate::song::Song>,
        dir: Option<PathBuf>,
    },
    CancelRender,
    /// Use this MIDI port for the MODX, or with `None` find it by itself.
    UsePort(Option<String>),
    /// Change a System or Sequencer setting.
    SetSystem {
        address: Address,
        value: u16,
    },
    /// Change a parameter of the Performance being played, for Part
    /// `part` (0..15; ignored for Performance parameters). Nothing is
    /// stored.
    SetParam {
        param: &'static Param,
        part: u8,
        value: u16,
    },
    /// Copy files the desktop's file chooser picks into the Performances
    /// or (with `midi`) the MIDI folder.
    Import {
        midi: bool,
    },
}

pub struct Modx {
    state: Arc<Mutex<State>>,
    player: crate::song::Player,
    renderer: crate::render::Renderer,
    stop: Arc<AtomicBool>,
    /// What's played on the MODX, for the lanes to record.
    tap: Arc<crate::lanes::Tap>,
    /// The DAW's transport, for the tempo to follow.
    clock: Arc<crate::lanes::Clock>,
    tx: Mutex<Option<Sender<Command>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for Modx {
    fn default() -> Self {
        Modx {
            state: Arc::new(Mutex::new(State::default())),
            player: crate::song::Player::new(),
            renderer: crate::render::Renderer::new(),
            tap: Arc::default(),
            clock: Arc::default(),
            stop: Arc::new(AtomicBool::new(false)),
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
        let stop = self.stop.clone();
        let tap = self.tap.clone();
        let clock = self.clock.clone();
        let handle = std::thread::Builder::new()
            .name("openmodx-midi".into())
            .spawn(move || {
                let mut w = Worker::new(state, stop, tap);
                w.clock = clock;
                w.run(rx)
            })
            .expect("start the MIDI thread");
        *tx = Some(t);
        *self.thread.lock().unwrap() = Some(handle);
    }

    /// What's played on the MODX, for the lanes to record.
    pub fn tap(&self) -> Arc<crate::lanes::Tap> {
        self.tap.clone()
    }

    /// The DAW's transport, written by the audio thread.
    pub fn clock(&self) -> Arc<crate::lanes::Clock> {
        self.clock.clone()
    }

    /// The MODX's port, while connected.
    pub fn port(&self) -> Option<String> {
        self.state.lock().unwrap().port.clone()
    }

    /// Whether [`Modx::start`] has been called.
    pub fn started(&self) -> bool {
        self.tx.lock().unwrap().is_some()
    }

    pub fn state(&self) -> State {
        let mut s = self.state.lock().unwrap().clone();
        s.playing = self.player.position();
        s.render = self.renderer.progress();
        s
    }

    pub fn send(&self, cmd: Command) {
        // A bank being read holds up the queue, so this goes round it.
        match cmd {
            Command::Stop => {
                self.stop.store(true, Ordering::Relaxed);
                return;
            }
            // The player has its own connection, so its timing doesn't
            // wait on the MIDI thread.
            Command::PlaySong { song, from } => {
                let port = self.state.lock().unwrap().port.clone();
                let result = port
                    .ok_or_else(|| "The MODX isn't connected.".to_string())
                    .and_then(|p| output(&p));
                match result {
                    Ok(out) => self.player.play(song, from, out),
                    Err(e) => self.state.lock().unwrap().done = Some(e),
                }
                return;
            }
            Command::StopSong => {
                self.player.stop();
                return;
            }
            Command::Sample(_) | Command::CheckLevel(_) => {
                let (plan, check) = match cmd {
                    Command::Sample(p) => (p, false),
                    Command::CheckLevel(p) => (p, true),
                    _ => unreachable!(),
                };
                let (port, dir) = {
                    let s = self.state.lock().unwrap();
                    (s.port.clone(), s.folders.root.join("Samples"))
                };
                let port = match &plan.midi_port {
                    Some(other) => Some(other.clone()),
                    None => port,
                };
                match port
                    .ok_or_else(|| "The MODX isn't connected.".to_string())
                    .and_then(|p| output(&p))
                {
                    Ok(out) => self.renderer.sample(plan, check, out, dir, Box::new(|| {})),
                    Err(e) => self.state.lock().unwrap().done = Some(e),
                }
                return;
            }
            Command::Render { song, dir } => {
                let (port, renders) = {
                    let s = self.state.lock().unwrap();
                    (s.port.clone(), s.folders.renders())
                };
                let dir = dir.unwrap_or_else(|| renders.clone());
                let result = port
                    .ok_or_else(|| "The MODX isn't connected.".to_string())
                    .and_then(|p| output(&p));
                match result {
                    Ok(out) => {
                        let state = self.state.clone();
                        let then = move |path: Option<PathBuf>| {
                            // A copy for other projects.
                            if let Some(p) = path.filter(|p| p.parent() != Some(renders.as_path()))
                            {
                                let name = p
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                if std::fs::create_dir_all(&renders).is_ok() {
                                    let copy = Folders::new_file(&renders, &name, "wav");
                                    let _ = std::fs::copy(&p, copy);
                                }
                            }
                            rescan(&state)
                        };
                        self.renderer.start(song, None, out, dir, Box::new(then));
                    }
                    Err(e) => self.state.lock().unwrap().done = Some(e),
                }
                return;
            }
            Command::CancelRender => {
                self.renderer.cancel();
                return;
            }
            _ => {}
        }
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
    /// The last Bank Select MSB and LSB the MODX sent.
    bank: (u8, u8),
}

impl Link {
    fn open(port: &str, tap: Arc<crate::lanes::Tap>) -> Result<Link, String> {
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
                    tap.push(bytes);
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
            bank: (0, 0),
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
        let raw = self
            .read_raw(slot)?
            .ok_or_else(|| format!("{slot} didn't answer"))?;
        Performance::from_dumps(&library::dumps_of(&raw.concat())).map_err(|e| e.to_string())
    }

    /// The messages `slot` answers with, header to footer, as they came;
    /// `None` when it doesn't answer, which is how an empty slot is told.
    fn read_raw(&mut self, slot: Slot) -> Result<Option<Vec<Vec<u8>>>, String> {
        self.read_between(slot.header(), slot.footer(), &slot.to_string())
    }

    /// What a bulk request for `header` answers with, up to `footer`.
    fn read_between(
        &mut self,
        header: Address,
        footer: Address,
        what: &str,
    ) -> Result<Option<Vec<Vec<u8>>>, String> {
        let slot = what;
        self.drain();
        self.send(&Message::bulk_request(DEVICE, header))?;
        let mut got = Vec::new();
        let start = Instant::now();
        loop {
            let until = start + if got.is_empty() { FIRST_BLOCK } else { WHOLE };
            let Some(left) = until.checked_duration_since(Instant::now()) else {
                break;
            };
            let Ok(m) = self.rx.recv_timeout(left) else {
                break;
            };
            if let Ok(Message::BulkDump(d)) = Message::decode(&m) {
                let end = d.address == footer;
                got.push(m);
                if end {
                    return Ok(Some(got));
                }
            }
        }
        if got.is_empty() {
            Ok(None)
        } else {
            Err(format!(
                "{slot} didn't arrive whole ({} blocks came)",
                got.len()
            ))
        }
    }

    /// A parameter's bytes, by parameter request; `None` if it doesn't
    /// answer.
    fn request(&mut self, address: Address) -> Result<Option<Vec<u8>>, String> {
        self.drain();
        self.send(&Message::parameter_request(DEVICE, address))?;
        let deadline = Instant::now() + Duration::from_millis(400);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Ok(m) = self.rx.recv_timeout(left) else {
                break;
            };
            if let Ok(Message::ParameterChange {
                address: a, data, ..
            }) = Message::decode(&m)
            {
                if a == address {
                    return Ok(Some(data));
                }
            }
        }
        Ok(None)
    }

    fn send_dumps(&mut self, dumps: Vec<BulkDump>) -> Result<(), String> {
        for d in dumps {
            self.send(&Message::BulkDump(d))?;
            std::thread::sleep(GAP);
        }
        Ok(())
    }

    /// Points the Live Set addresses at `bank` and reads it whole.
    fn read_live(&mut self, bank: LiveBank) -> Result<LiveSet, String> {
        self.send(&Message::parameter_change(
            DEVICE,
            liveset::SELECT,
            vec![bank.number()],
        ))?;
        std::thread::sleep(Duration::from_millis(30));
        let raw = self
            .read_between(liveset::HEADER, liveset::FOOTER, &bank.name())?
            .ok_or_else(|| format!("Live Set {}: the MODX didn't answer", bank.name()))?;
        LiveSet::from_dumps(&library::dumps_of(&raw.concat()))
    }

    /// Bank Select MSB, LSB and Program Change on `channel` (0..15).
    fn choose(&mut self, slot: Slot, channel: u8) -> Result<(), String> {
        let (msb, lsb, pc) = slot
            .bank_select()
            .ok_or_else(|| format!("{slot} can't be chosen by Bank Select"))?;
        let ch = channel & 0x0F;
        for m in [
            [0xB0 | ch, 0x00, msb].as_slice(),
            &[0xB0 | ch, 0x20, lsb],
            &[0xC0 | ch, pc],
        ] {
            self.out.send(m).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// A Performance as the bytes of a `.syx` file, for keeping.
pub fn syx(p: &Performance) -> Vec<u8> {
    p.dumps(DEVICE, Slot::Edit, &[])
        .into_iter()
        .flat_map(|d| Message::BulkDump(d).encode())
        .collect()
}

/// The name of the Performance in `.syx` bytes.
pub fn syx_name(bytes: &[u8]) -> Option<String> {
    Performance::from_dumps(&library::dumps_of(bytes))
        .ok()?
        .name()
        .map(|n| n.trim_end().to_string())
}

/// The MIDI ports notes can be sent to, but OpenMODX's own.
pub fn output_ports() -> Vec<String> {
    let Ok(output) = MidiOutput::new(CLIENT) else {
        return Vec::new();
    };
    let mut v: Vec<String> = output
        .ports()
        .iter()
        .filter_map(|p| output.port_name(p).ok())
        .filter(|n| !n.contains("OpenMODX") && !n.starts_with("Midi Through"))
        .collect();
    v.dedup();
    v
}

/// A connection of its own to `port`, for the player.
pub fn output(port: &str) -> Result<crate::song::Out, String> {
    let output = MidiOutput::new(CLIENT).map_err(|e| format!("MIDI output: {e}"))?;
    let p = output
        .ports()
        .into_iter()
        .find(|p| output.port_name(p).ok().as_deref() == Some(port))
        .ok_or_else(|| format!("{port} has no output"))?;
    let mut conn = output
        .connect(&p, "player")
        .map_err(|e| format!("opening {port}: {e}"))?;
    Ok(Box::new(move |m: &[u8]| {
        let _ = conn.send(m);
    }))
}

/// The System or Sequencer setting at `address`.
pub fn system_param(address: Address) -> Option<&'static modx_sysex::params::Param> {
    system::SYSTEM
        .iter()
        .chain(system::SEQUENCER)
        .find(|p| p.address == address)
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
    stop: Arc<AtomicBool>,
    tap: Arc<crate::lanes::Tap>,
    link: Option<Link>,
    last_look: Option<Instant>,
    clock: Arc<crate::lanes::Clock>,
    /// The tempo last sent to follow the DAW.
    synced: Option<u16>,
    /// When the MODX was last asked which Performance it plays.
    last_poll: Option<Instant>,
}

impl Worker {
    fn new(state: Arc<Mutex<State>>, stop: Arc<AtomicBool>, tap: Arc<crate::lanes::Tap>) -> Self {
        Worker {
            state,
            stop,
            tap,
            link: None,
            last_look: None,
            clock: Arc::default(),
            synced: None,
            last_poll: None,
        }
    }

    fn set(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.state.lock().unwrap());
    }

    fn run(mut self, rx: Receiver<Command>) {
        self.set(|s| {
            s.banks = Arc::new(Banks::load());
            s.live_sets = Arc::new(crate::livesets::LiveSets::load());
        });
        rescan(&self.state);
        loop {
            let due = self.last_look.is_none_or(|t| t.elapsed() >= LOOK_EVERY);
            if self.link.is_none() && due {
                self.last_look = Some(Instant::now());
                if self.connect() {
                    self.refresh();
                }
            }
            self.follow();
            self.poll();
            self.sync_tempo();
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Refresh => self.refresh(),
            Command::Rescan => rescan(&self.state),
            Command::SaveItem { item, own } => {
                let result = save_item(&self.state, &item, &own);
                self.set(|s| s.done = Some(result.unwrap_or_else(|e| e)));
            }
            Command::UsePort(port) => {
                self.set(|s| {
                    s.wanted = port;
                    s.port = None;
                    s.version = None;
                });
                self.link = None;
                self.last_look = None;
            }
            Command::Stop
            | Command::PlaySong { .. }
            | Command::StopSong
            | Command::Render { .. }
            | Command::CancelRender => {}
            Command::Import { midi } => {
                let state = self.state.clone();
                // The file chooser waits for the user: not on this thread.
                let _ = std::thread::Builder::new()
                    .name("openmodx-import".into())
                    .spawn(move || import(&state, midi));
            }
            Command::ReadBank { bank, again } => {
                self.stop.store(false, Ordering::Relaxed);
                self.read_bank(bank, again);
            }
            Command::BackUp(banks) => {
                self.stop.store(false, Ordering::Relaxed);
                self.back_up(&banks);
            }
            Command::StoreMany(todo) => {
                self.stop.store(false, Ordering::Relaxed);
                self.store_many(&todo);
            }
            Command::ReadBanks(banks) => {
                self.stop.store(false, Ordering::Relaxed);
                for bank in banks {
                    if self.read_bank(bank, false) {
                        break;
                    }
                }
            }
            Command::ReadLiveSets(bank) => self.read_live_sets(bank),
            Command::WriteLiveSet { bank, set } => self.write_live_set(bank, &set),
            Command::ReadSystem => self.read_system(),
            Command::SetSystem { address, value } => self.set_system(address, value),
            Command::SetParam { param, part, value } => self.set_param(param, part, value),
            Command::AskPanel(on) => self.set(|s| s.ask_panel = on),
            Command::ReadUserTable {
                block,
                name,
                fields,
            } => self.read_user_table(block, name, fields),
            Command::SetUserField {
                address,
                kind,
                value,
            } => self.set_user_field(address, kind, value),
            Command::SyncTempo(on) => {
                self.synced = None;
                self.set(|s| s.tempo_sync = on);
            }
            cmd => {
                if self.link.is_none() {
                    self.set(|s| s.done = Some("The MODX isn't connected.".into()));
                    return;
                }
                self.set(|s| s.busy = true);
                let result = match cmd {
                    Command::Choose(slot) => self.choose(slot),
                    Command::Save(slot) => self.save(slot),
                    Command::Fetch(slot) => self.fetch(slot),
                    Command::Play(path) => self.play(&path),
                    Command::PlayBytes(bytes) => self.play_bytes(&bytes),
                    Command::PlayItem { item, own } => self.play_item(&item, &own),
                    Command::Store { from, to, name } => self.store(from, to, name.as_deref()),
                    _ => Ok(String::new()),
                };
                self.set(|s| {
                    s.busy = false;
                    s.doing = None;
                    s.done = Some(result.unwrap_or_else(|e| e));
                });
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
        let wanted = self.state.lock().unwrap().wanted.clone();
        self.set(|s| s.ports = ports.clone());
        let found = match &wanted {
            Some(w) => ports.iter().find(|p| *p == w),
            None => pick(&ports),
        };
        let Some(port) = found.cloned() else {
            if let Some(w) = wanted {
                self.set(|s| {
                    s.message = Some(format!(
                        "{w} isn't there: is the MODX on? (The menu picks another port.)"
                    ))
                });
                return false;
            }
            self.set(|s| {
                s.message = Some("Looking for the MODX: is it on and plugged in by USB?".into())
            });
            return false;
        };
        let result =
            Link::open(&port, self.tap.clone()).and_then(|mut l| l.identify().map(|v| (l, v)));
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

    /// Forgets the connection after an error, so it's looked for again.
    fn lost(&mut self, e: &str) {
        self.set(|s| {
            s.message = Some(format!("Lost the MODX: {e}"));
            s.port = None;
            s.version = None;
        });
        self.link = None;
    }

    fn refresh(&mut self) {
        if self.link.is_none() {
            return;
        }
        self.set(|s| s.busy = true);
        let result = self.link().and_then(|l| l.read(Slot::Edit));
        self.set(|s| s.busy = false);
        match result {
            Ok(p) => self.set(|s| {
                s.performance = Some(Summary::of(&p));
                s.edit = Some(Arc::new(p));
                s.message = None;
            }),
            // It may have been unplugged or switched off: look again.
            Err(e) => self.lost(&e),
        }
    }

    /// Keeps up with the MODX between commands: a Performance chosen on
    /// its panel (it sends Bank Select and Program Change, when its System
    /// settings say to transmit them) is read, and settings it reports are
    /// noted.
    fn follow(&mut self) {
        let Some(link) = self.link.as_mut() else {
            return;
        };
        let mut chosen = None;
        while let Ok(m) = link.rx.try_recv() {
            match (m.as_slice(), Message::decode(&m)) {
                ([s, 0x00, v], _) if s & 0xF0 == 0xB0 => link.bank.0 = *v,
                ([s, 0x20, v], _) if s & 0xF0 == 0xB0 => link.bank.1 = *v,
                ([s, pc], _) if s & 0xF0 == 0xC0 => {
                    let (msb, lsb) = link.bank;
                    chosen = Some(if msb == 64 {
                        Slot::of_header(Address::new(0x0E, lsb, *pc))
                    } else {
                        None
                    });
                }
                (_, Ok(Message::ParameterChange { address, data, .. })) => {
                    if let Some(p) = system_param(address) {
                        if let Some(v) = p.value(&data) {
                            let mut s = self.state.lock().unwrap();
                            Arc::make_mut(&mut s.system).insert(address, v);
                        }
                    } else {
                        // An edit made on the MODX's panel, if it says so:
                        // into the Performance shown.
                        let block = Address::new(address.high(), address.mid(), 0);
                        let at = address.low() as usize;
                        let mut s = self.state.lock().unwrap();
                        let fits = s.edit.as_ref().is_some_and(|e| {
                            e.blocks
                                .get(&block)
                                .is_some_and(|d| at + data.len() <= d.len())
                        });
                        if fits {
                            if let Some(e) = s.edit.as_mut() {
                                let e = Arc::make_mut(e);
                                if let Some(d) = e.blocks.get_mut(&block) {
                                    d[at..at + data.len()].copy_from_slice(&data);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(slot) = chosen {
            // Let it settle before asking what it plays.
            std::thread::sleep(Duration::from_millis(200));
            self.refresh();
            let playing = self.state.lock().unwrap().performance.clone();
            self.set(|s| s.chosen = slot);
            if let (Some(slot), Some(p)) = (slot, &playing) {
                self.note(slot, Entry::of(p));
            }
        }
    }

    /// Asks now and then for the name of the Performance being played: a
    /// change on the MODX's panel that sent no Program Change shows that
    /// way, and it's read again.
    fn poll(&mut self) {
        if self.link.is_none() || self.last_poll.is_some_and(|t| t.elapsed() < POLL_EVERY) {
            return;
        }
        self.last_poll = Some(Instant::now());
        let known = {
            let s = self.state.lock().unwrap();
            let open = s
                .seen
                .lock()
                .unwrap()
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
            let ask = match s.ask_panel {
                Ask::Never => false,
                Ask::WindowOpen => open,
                Ask::Always => true,
            };
            if !ask || s.busy || s.reading.is_some() || s.playing.is_some() {
                return;
            }
            match &s.performance {
                Some(p) => p.name.trim_end().to_string(),
                None => return,
            }
        };
        let Some(link) = self.link.as_mut() else {
            return;
        };
        let at = |i: usize| {
            Address::new(
                PERFORMANCE_COMMON.high(),
                PERFORMANCE_COMMON.mid(),
                PERFORMANCE_COMMON.low() + i as u8,
            )
        };
        let mut name: Vec<u8> = match link.request(at(0)) {
            Ok(Some(d)) => d,
            _ => return,
        };
        while name.len() < NAME_LEN {
            match link.request(at(name.len())) {
                Ok(Some(d)) if !d.is_empty() => name.push(d[0]),
                _ => return,
            }
        }
        name.truncate(NAME_LEN);
        let now: String = name.iter().map(|&b| b as char).collect();
        if now.trim_end() != known {
            self.refresh();
            self.set(|s| s.chosen = None);
        }
    }

    /// A name of 20 characters, by parameter request, one character at a
    /// time unless the MODX answers with more.
    fn read_name(link: &mut Link, at: Address) -> Option<String> {
        let byte = |i: usize| Address::new(at.high(), at.mid(), at.low() + i as u8);
        let mut name = link.request(at).ok()??;
        while name.len() < NAME_LEN {
            let d = link.request(byte(name.len())).ok()??;
            name.push(*d.first()?);
        }
        name.truncate(NAME_LEN);
        Some(name.iter().map(|&b| b as char).collect())
    }

    fn read_user_table(
        &mut self,
        block: Address,
        name_at: Address,
        fields: &'static [modx_sysex::params::Field],
    ) {
        let Some(link) = self.link.as_mut() else {
            self.set(|s| s.done = Some("The MODX isn't connected.".into()));
            return;
        };
        let name = Self::read_name(link, name_at);
        let mut values = Vec::new();
        for f in fields {
            let address = Address::new(block.high(), block.mid(), f.offset);
            let param = Param {
                name: f.name,
                page: "",
                address,
                kind: f.kind,
            };
            if let Ok(Some(d)) = link.request(address) {
                if let Some(v) = param.value(&d) {
                    values.push((address, v));
                }
            }
        }
        let read = values.len();
        self.set(|s| {
            let data = Arc::make_mut(&mut s.user_data);
            for (a, v) in values {
                data.insert(a, v);
            }
            if let Some(n) = name {
                Arc::make_mut(&mut s.user_names).insert(block, n);
            }
            s.done = Some(if read == fields.len() {
                "Read.".to_string()
            } else {
                format!(
                    "Read {read} of {} values: the MODX didn't answer the rest.",
                    fields.len()
                )
            });
        });
    }

    fn set_user_field(&mut self, address: Address, kind: Kind, value: u16) {
        let param = Param {
            name: "",
            page: "",
            address,
            kind,
        };
        let bytes = param.bytes(value);
        let result = self.link().and_then(|l| {
            l.send(&Message::parameter_change(DEVICE, address, bytes))?;
            std::thread::sleep(Duration::from_millis(50));
            l.request(address)
        });
        let mut s = self.state.lock().unwrap();
        match result {
            Ok(Some(d)) => {
                if let Some(v) = param.value(&d) {
                    Arc::make_mut(&mut s.user_data).insert(address, v);
                    if v != value {
                        s.done = Some("It didn't change as asked.".into());
                    }
                }
            }
            Ok(None) => s.done = Some("The MODX didn't answer.".into()),
            Err(e) => s.done = Some(e),
        }
    }

    /// Sends the DAW's tempo to the Performance while it's to follow it.
    fn sync_tempo(&mut self) {
        let on = self.state.lock().unwrap().tempo_sync;
        if !on || self.link.is_none() {
            return;
        }
        let Some(host) = self.clock.load() else {
            return;
        };
        let bpm = host.tempo.round().clamp(5.0, 300.0) as u16;
        if self.synced == Some(bpm) {
            return;
        }
        if let Some(tempo) = modx_sysex::params::PERFORMANCE
            .iter()
            .find(|p| p.name == "Tempo")
        {
            self.synced = Some(bpm);
            self.set_param(tempo, 0, bpm);
        }
    }

    fn read_system(&mut self) {
        self.set(|s| {
            s.busy = true;
            s.doing = Some("Reading the System settings…".into());
        });
        let mut values = BTreeMap::new();
        let mut missing = 0;
        for p in system::SYSTEM.iter().chain(system::SEQUENCER) {
            match self.link().and_then(|l| l.request(p.address)) {
                Ok(Some(data)) => {
                    if let Some(v) = p.value(&data) {
                        values.insert(p.address, v);
                    }
                }
                Ok(None) => missing += 1,
                Err(e) => {
                    self.lost(&e);
                    break;
                }
            }
        }
        let n = values.len();
        self.set(|s| {
            s.busy = false;
            s.doing = None;
            s.system = Arc::new(values);
            s.done = Some(if missing == 0 {
                format!("Read {n} settings.")
            } else {
                format!("Read {n} settings; {missing} didn't answer.")
            });
        });
    }

    fn set_system(&mut self, address: Address, value: u16) {
        let Some(p) = system_param(address) else {
            return;
        };
        let result = self.link().and_then(|l| {
            l.send(&Message::parameter_change(DEVICE, address, p.bytes(value)))?;
            std::thread::sleep(Duration::from_millis(50));
            l.request(address)
        });
        let mut s = self.state.lock().unwrap();
        match result {
            Ok(Some(data)) => {
                let now = p.value(&data);
                if let Some(v) = now {
                    Arc::make_mut(&mut s.system).insert(address, v);
                }
                s.done = Some(if now == Some(value) {
                    format!("{} is now {}.", p.name, p.show(value))
                } else {
                    format!(
                        "{} didn't change: the MODX says {}.",
                        p.name,
                        now.map_or("nothing".into(), |v| p.show(v))
                    )
                });
            }
            Ok(None) => s.done = Some(format!("{}: the MODX didn't answer.", p.name)),
            Err(e) => s.done = Some(e),
        }
    }

    fn set_param(&mut self, param: &'static Param, part: u8, value: u16) {
        let Some(edit) = self.state.lock().unwrap().edit.clone() else {
            return;
        };
        let address = param.address(part);
        let block = Address::new(address.high(), address.mid(), 0);
        let at = address.low() as usize;
        // A switch that is one bit of a byte is set by sending the byte.
        let bytes = match param.kind {
            Kind::Bit(b) => {
                let Some(&byte) = edit.blocks.get(&block).and_then(|d| d.get(at)) else {
                    return;
                };
                let byte = if value != 0 {
                    byte | (1 << b)
                } else {
                    byte & !(1 << b)
                };
                vec![byte]
            }
            _ => param.bytes(value),
        };
        let result = self.link().and_then(|l| {
            l.send(&Message::parameter_change(DEVICE, address, bytes.clone()))?;
            std::thread::sleep(Duration::from_millis(30));
            l.request(address)
        });
        let mut s = self.state.lock().unwrap();
        match result {
            Ok(Some(back)) => {
                let mut p = (*edit).clone();
                if let Some(d) = p.blocks.get_mut(&block) {
                    for (i, b) in back.iter().enumerate() {
                        if let Some(x) = d.get_mut(at + i) {
                            *x = *b;
                        }
                    }
                }
                let now = p.param(param, part);
                s.done = Some(if back == bytes {
                    format!(
                        "{} is now {}.",
                        param.name,
                        now.map_or_else(String::new, |v| p.show(param, part, v))
                    )
                } else {
                    format!(
                        "{} didn't change as asked: the MODX says {}.",
                        param.name,
                        now.map_or_else(|| "nothing".into(), |v| p.show(param, part, v))
                    )
                });
                s.edit = Some(Arc::new(p));
            }
            Ok(None) => s.done = Some(format!("{}: the MODX didn't answer.", param.name)),
            Err(e) => s.done = Some(e),
        }
        drop(s);
        // A new effect Type or Preset sets the effect's other parameters:
        // read the Performance again.
        let effect = modx_sysex::effects::Block::of(address).is_some()
            && (address.low() == modx_sysex::effects::TYPE_OFFSET || address.low() == 0x02);
        if effect {
            let done = self.state.lock().unwrap().done.clone();
            self.refresh();
            self.set(|s| s.done = done);
        }
    }

    /// Notes what a slot holds, in the state and the cache on disk.
    fn note(&self, slot: Slot, entry: Entry) {
        if let Some((bank, n)) = Bank::of(slot) {
            let mut s = self.state.lock().unwrap();
            Arc::make_mut(&mut s.banks).set(bank, n, entry);
            s.banks.save();
        }
    }

    fn back_up(&mut self, banks: &[Bank]) {
        let folders = self.state.lock().unwrap().folders.clone();
        let dir = folders
            .backups()
            .join(format!("MODX backup {}", library::now()));
        let (mut saved, mut stopped) = (0, false);
        'banks: for &bank in banks {
            let sub = dir.join(bank.name());
            if let Err(e) = std::fs::create_dir_all(&sub) {
                self.set(|s| s.done = Some(format!("{}: {e}", sub.display())));
                return;
            }
            for n in 1..=128u8 {
                if self.stop.swap(false, Ordering::Relaxed) || self.link.is_none() {
                    stopped = true;
                    break 'banks;
                }
                self.set(|s| {
                    s.reading = Some((bank, n));
                    s.doing = Some(format!(
                        "Backing up {} {n:03}… ({saved} saved)",
                        bank.name()
                    ));
                });
                let slot = bank.slot(n);
                let raw = match self.link().and_then(|l| l.read_raw(slot)) {
                    Ok(r) => r,
                    Err(e) => {
                        self.lost(&e);
                        stopped = true;
                        break 'banks;
                    }
                };
                let entry = match &raw {
                    None => Entry::Empty,
                    Some(raw) => match Performance::from_dumps(&library::dumps_of(&raw.concat())) {
                        Ok(p) => {
                            let name = p.name().unwrap_or_default();
                            let path = Folders::new_file(
                                &sub,
                                &format!("{n:03} {}", name.trim_end()),
                                "syx",
                            );
                            if let Err(e) = std::fs::write(&path, raw.concat()) {
                                self.set(|s| s.done = Some(format!("{}: {e}", path.display())));
                                stopped = true;
                                break 'banks;
                            }
                            saved += 1;
                            Entry::of(&Summary::of(&p))
                        }
                        Err(_) => continue,
                    },
                };
                let mut s = self.state.lock().unwrap();
                Arc::make_mut(&mut s.banks).set(bank, n, entry);
            }
        }
        rescan(&self.state);
        let mut s = self.state.lock().unwrap();
        s.reading = None;
        s.doing = None;
        s.banks.save();
        s.done = Some(format!(
            "{} {saved} Performances to {}.",
            if stopped {
                "Stopped: backed up"
            } else {
                "Backed up"
            },
            library::short(&dir)
        ));
    }

    fn store_many(&mut self, todo: &[(Slot, PathBuf)]) {
        let (mut stored, mut failed, mut stopped) = (0, Vec::new(), false);
        for (i, (slot, path)) in todo.iter().enumerate() {
            if self.stop.swap(false, Ordering::Relaxed) || self.link.is_none() {
                stopped = true;
                break;
            }
            self.set(|s| {
                s.busy = true;
                s.doing = Some(format!("Storing in {slot} ({} of {})…", i + 1, todo.len()))
            });
            match self.store(Source::File(path.clone()), *slot, None) {
                Ok(_) => stored += 1,
                Err(e) => failed.push(format!("{slot}: {e}")),
            }
        }
        rescan(&self.state);
        self.set(|s| {
            s.busy = false;
            s.doing = None;
            s.done = Some(format!(
                "{} {stored} of {} Performances.{}{}",
                if stopped { "Stopped: stored" } else { "Stored" },
                todo.len(),
                if failed.is_empty() {
                    ""
                } else {
                    " Not stored: "
                },
                failed.join("; ")
            ));
        });
    }

    /// Reads a bank's names; `true` if it was stopped or the MODX was lost.
    /// The caller clears the stop flag first, so a Stop pressed between
    /// two banks of [`Command::ReadBanks`] still counts.
    fn read_bank(&mut self, bank: Bank, again: bool) -> bool {
        let mut stopped = false;
        for n in 1..=128u8 {
            if self.stop.swap(false, Ordering::Relaxed) {
                stopped = true;
                break;
            }
            let known = *self.state.lock().unwrap().banks.get(bank, n) != Entry::Unread;
            if known && !again {
                continue;
            }
            if self.link.is_none() {
                stopped = true;
                break;
            }
            self.set(|s| s.reading = Some((bank, n)));
            let slot = bank.slot(n);
            let entry = match self.link().and_then(|l| l.read_raw(slot)) {
                Ok(None) => Entry::Empty,
                Ok(Some(raw)) => match Performance::from_dumps(&library::dumps_of(&raw.concat())) {
                    Ok(p) => Entry::of(&Summary::of(&p)),
                    Err(e) => {
                        self.set(|s| s.done = Some(format!("{slot}: {e}")));
                        continue;
                    }
                },
                Err(e) => {
                    self.lost(&e);
                    stopped = true;
                    break;
                }
            };
            let mut s = self.state.lock().unwrap();
            Arc::make_mut(&mut s.banks).set(bank, n, entry);
        }
        let mut s = self.state.lock().unwrap();
        s.reading = None;
        s.banks.save();
        let (read, filled) = s.banks.count(bank);
        s.done = Some(format!(
            "{} {}: {read} of 128 slots read, {filled} hold a Performance.",
            bank.name(),
            if stopped { "stopped" } else { "read" },
        ));
        stopped
    }

    /// Reads Live Set banks. A Library without one leaves the MODX on the
    /// bank it was on, so each Library is read just after the Preset bank
    /// and is missing if it reads the same.
    fn read_live_sets(&mut self, only: Option<LiveBank>) {
        let banks: Vec<LiveBank> = match only {
            Some(b) => vec![b],
            None => LiveBank::all().collect(),
        };
        let mut sets = (*self.state.lock().unwrap().live_sets).clone();
        let mut message = None;
        let mut read = 0;
        for bank in banks {
            if self.link.is_none() {
                break;
            }
            self.set(|s| s.live_busy = Some(bank));
            let result = (|| {
                let link = self.link()?;
                if let LiveBank::Library(_) = bank {
                    let preset = link.read_live(LiveBank::Preset)?;
                    let set = link.read_live(bank)?;
                    Ok(if set == preset { None } else { Some(set) })
                } else {
                    link.read_live(bank).map(Some)
                }
            })();
            match result {
                Ok(Some(set)) => {
                    sets.missing.remove(&bank);
                    sets.banks.insert(bank, set);
                    read += 1;
                }
                Ok(None) => {
                    sets.banks.remove(&bank);
                    sets.missing.insert(bank);
                }
                Err(e) => {
                    message = Some(e);
                    break;
                }
            }
            let snapshot = Arc::new(sets.clone());
            self.set(|s| s.live_sets = snapshot);
        }
        sets.save();
        self.set(|s| {
            s.live_busy = None;
            s.done = Some(message.unwrap_or_else(|| match only {
                Some(b) => format!("Live Set {} read.", b.name()),
                None => format!("{read} Live Set banks read."),
            }));
        });
    }

    fn write_live_set(&mut self, bank: LiveBank, to: &LiveSet) {
        let result = (|| -> Result<String, String> {
            if !bank.writable() {
                return Err(format!("{} can't be changed.", bank.name()));
            }
            self.set(|s| {
                s.live_busy = Some(bank);
                s.doing = Some(format!("Saving what Live Set {} holds first…", bank.name()));
            });
            let folders = self.state.lock().unwrap().folders.clone();
            folders.make().map_err(|e| e.to_string())?;
            let now = self.link()?.read_live(bank)?;
            let label = format!("{} Live Set {} {}", today(), bank.name(), now.name);
            let path = Folders::new_file(&folders.backups(), label.trim_end(), "syx");
            std::fs::write(&path, crate::livesets::syx(&now))
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let changes = now.changes(to);
            self.set(|s| {
                s.doing = Some(format!(
                    "Writing {} changes to Live Set {}…",
                    changes.len(),
                    bank.name()
                ))
            });
            let link = self.link()?;
            for (address, byte) in &changes {
                link.send(&Message::parameter_change(DEVICE, *address, vec![*byte]))?;
                std::thread::sleep(Duration::from_millis(3));
            }
            std::thread::sleep(Duration::from_millis(100));
            let back = link.read_live(bank)?;
            let left = back.changes(to).len();
            let mut sets = (*self.state.lock().unwrap().live_sets).clone();
            sets.banks.insert(bank, back);
            sets.save();
            self.set(|s| s.live_sets = Arc::new(sets));
            let kept = format!("What it held is in {}.", library::short(&path));
            Ok(if left == 0 {
                format!("Live Set {} changed. {kept}", bank.name())
            } else {
                format!(
                    "Live Set {}: {left} values didn't take; it reads back as the MODX has it. {kept}",
                    bank.name()
                )
            })
        })();
        self.set(|s| {
            s.live_busy = None;
            s.doing = None;
            s.done = Some(result.unwrap_or_else(|e| e));
        });
    }

    fn link(&mut self) -> Result<&mut Link, String> {
        self.link
            .as_mut()
            .ok_or_else(|| "The MODX isn't connected.".to_string())
    }

    fn choose(&mut self, slot: Slot) -> Result<String, String> {
        // In Single mode the MODX listens on its MIDI I/O Channel only;
        // in Multi mode a Performance is chosen on channel 1.
        let channel = {
            let s = self.state.lock().unwrap();
            let single = s.system.get(&Address::new(0, 0, 0x30)) == Some(&1);
            let ch = s
                .system
                .get(&Address::new(0, 0, 0x31))
                .copied()
                .unwrap_or(0);
            if single {
                ch as u8
            } else {
                0
            }
        };
        self.link()?.choose(slot, channel)?;
        // Give it a moment to change over before reading what it plays.
        std::thread::sleep(Duration::from_millis(300));
        self.refresh();
        let playing = self.state.lock().unwrap().performance.clone();
        self.set(|s| s.chosen = Some(slot));
        let name = playing.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        // What was chosen is what's playing now.
        if let Some(p) = &playing {
            self.note(slot, Entry::of(p));
        }
        Ok(format!("Chose {slot}: \"{}\".", name.trim_end()))
    }

    /// Reads `slot` whole, for saving.
    fn read_whole(&mut self, slot: Slot) -> Result<(Vec<Vec<u8>>, Performance), String> {
        self.set(|s| s.doing = Some(format!("Reading {slot}…")));
        let raw = self
            .link()?
            .read_raw(slot)?
            .ok_or_else(|| format!("{slot} is empty."))?;
        let p = Performance::from_dumps(&library::dumps_of(&raw.concat()))
            .map_err(|e| format!("{slot}: {e}"))?;
        Ok((raw, p))
    }

    fn fetch(&mut self, slot: Slot) -> Result<String, String> {
        let (_, p) = self.read_whole(slot)?;
        let name = p.name().unwrap_or_default();
        self.set(|s| s.fetched = Some((slot, Arc::new(p))));
        Ok(format!("Read \"{}\" from {slot}.", name.trim_end()))
    }

    fn save(&mut self, slot: Slot) -> Result<String, String> {
        let (raw, p) = self.read_whole(slot)?;
        let folders = self.state.lock().unwrap().folders.clone();
        folders.make().map_err(|e| e.to_string())?;
        let name = p.name().unwrap_or_default();
        let path = Folders::new_file(&folders.performances(), &name, "syx");
        std::fs::write(&path, raw.concat()).map_err(|e| format!("{}: {e}", path.display()))?;
        rescan(&self.state);
        Ok(format!(
            "Saved \"{}\" from {slot} to {}.",
            name.trim_end(),
            library::short(&path)
        ))
    }

    fn play(&mut self, path: &Path) -> Result<String, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.play_bytes(&bytes)
    }

    /// Sends a Performance, as the bytes of a `.syx` file, to be played.
    fn play_bytes(&mut self, bytes: &[u8]) -> Result<String, String> {
        let dumps = library::dumps_of(bytes);
        let p = Performance::from_dumps(&dumps).map_err(|e| e.to_string())?;
        let order: Vec<Address> = dumps.iter().map(|d| d.address).collect();
        self.set(|s| {
            s.doing = Some(format!(
                "Sending \"{}\"…",
                p.name().unwrap_or_default().trim_end()
            ))
        });
        self.link()?
            .send_dumps(p.dumps(DEVICE, Slot::Edit, &order))?;
        std::thread::sleep(Duration::from_millis(500));
        self.refresh();
        Ok(format!(
            "Sent \"{}\" to the MODX to play; nothing was stored.",
            p.name().unwrap_or_default().trim_end()
        ))
    }

    /// Sends a Performance from a MODX file to be played.
    fn play_item(&mut self, item: &[u8], own: &ysfc::dpfm::Numbers) -> Result<String, String> {
        let p = item_performance(item, own)?;
        let name = p.name().unwrap_or_default().trim_end().to_string();
        self.set(|s| s.doing = Some(format!("Sending \"{name}\"…")));
        self.link()?.send_dumps(p.dumps(DEVICE, Slot::Edit, &[]))?;
        std::thread::sleep(Duration::from_millis(500));
        self.refresh();
        Ok(format!(
            "Sent \"{name}\" to the MODX to play; nothing was stored."
        ))
    }

    fn store(&mut self, from: Source, to: Slot, name: Option<&str>) -> Result<String, String> {
        if !matches!(to, Slot::User(..)) {
            return Err(format!("{to} isn't a User slot."));
        }
        let (mut p, order) = match &from {
            Source::Edit => {
                let (raw, p) = self.read_whole(Slot::Edit)?;
                let order = library::dumps_of(&raw.concat())
                    .iter()
                    .map(|d| d.address)
                    .collect();
                (p, order)
            }
            Source::File(path) => library::read_file(path)?,
        };
        if let Some(name) = name {
            p.set_name(name)?;
        }
        let title = p.name().unwrap_or_default().trim_end().to_string();

        // Keep what the slot holds before writing over it.
        let folders = self.state.lock().unwrap().folders.clone();
        folders.make().map_err(|e| e.to_string())?;
        self.set(|s| s.doing = Some(format!("Saving what {to} holds first…")));
        let backup = match self.link()?.read_raw(to)? {
            Some(raw) => {
                let old = Performance::from_dumps(&library::dumps_of(&raw.concat()))
                    .ok()
                    .and_then(|p| p.name())
                    .unwrap_or_default();
                let label = format!(
                    "{} {} {}",
                    today(),
                    to.to_string().replace(':', "-"),
                    old.trim_end()
                );
                let path = Folders::new_file(&folders.backups(), &label, "syx");
                std::fs::write(&path, raw.concat())
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                format!(" What it held is in {}.", library::short(&path))
            }
            None => String::new(),
        };

        self.set(|s| s.doing = Some(format!("Storing \"{title}\" in {to}…")));
        let sent = p.dumps(DEVICE, to, &order);
        self.link()?.send_dumps(sent)?;
        std::thread::sleep(Duration::from_millis(500));

        self.set(|s| s.doing = Some(format!("Reading {to} back…")));
        let back = self.link()?.read(to)?;
        let same = p
            .blocks
            .iter()
            .filter(|(a, d)| back.blocks.get(a) == Some(d))
            .count();
        self.note(to, Entry::of(&Summary::of(&back)));
        let all = p.blocks.len();
        let check = if same == all {
            "it reads back the same".to_string()
        } else {
            format!("only {same} of {all} blocks read back the same")
        };
        Ok(format!("Stored \"{title}\" in {to}; {check}.{backup}"))
    }
}

/// Lists the files in the folders again.
/// A Performance from a MODX file, converted from the MODX's Init.
fn item_performance(item: &[u8], own: &ysfc::dpfm::Numbers) -> Result<Performance, String> {
    let blocks = ysfc::dpfm::to_blocks(item, &ysfc::dpfm::init(), own)?;
    Ok(Performance {
        blocks: blocks.into_iter().map(|(a, d)| (Address(a), d)).collect(),
        slot: None,
    })
}

/// Saves a Performance from a MODX file as a new `.syx` file in the
/// Performances folder, never over another file.
fn save_item(
    state: &Arc<Mutex<State>>,
    item: &[u8],
    own: &ysfc::dpfm::Numbers,
) -> Result<String, String> {
    let p = item_performance(item, own)?;
    let bytes: Vec<u8> = p
        .dumps(DEVICE, Slot::Edit, &[])
        .into_iter()
        .flat_map(|d| Message::BulkDump(d).encode())
        .collect();
    let folders = state.lock().unwrap().folders.clone();
    folders.make().map_err(|e| e.to_string())?;
    let name = p.name().unwrap_or_default().trim_end().to_string();
    let path = Folders::new_file(&folders.performances(), &name, "syx");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    std::io::Write::write_all(&mut file, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    rescan(state);
    Ok(format!("Saved \"{name}\" to {}.", library::short(&path)))
}

fn rescan(state: &Arc<Mutex<State>>) {
    let folders = state.lock().unwrap().folders.clone();
    let files = library::performance_files(&folders.performances());
    let midi = library::midi_files(&folders.midi());
    let takes = library::takes(&folders.renders());
    let mut s = state.lock().unwrap();
    s.files = Arc::new(files);
    s.midi = Arc::new(midi);
    s.takes = Arc::new(takes);
}

fn import(state: &Arc<Mutex<State>>, midi: bool) {
    let folders = state.lock().unwrap().folders.clone();
    let (title, kind, ext, dir) = if midi {
        ("Add a MIDI file", "MIDI files", "mid", folders.midi())
    } else {
        (
            "Add a Performance file",
            "Performance files",
            "syx",
            folders.performances(),
        )
    };
    let done = match crate::desktop::choose_file(title, kind, ext) {
        Ok(Some(from)) => {
            let stem = from
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let to = Folders::new_file(&dir, &stem, ext);
            if !midi && library::read_file(&from).is_err() {
                Some(format!(
                    "{} isn't a whole MODX Performance.",
                    from.display()
                ))
            } else {
                match folders.make().and_then(|_| std::fs::copy(&from, &to)) {
                    Ok(_) => Some(format!("Added {}.", library::short(&to))),
                    Err(e) => Some(format!("{}: {e}", to.display())),
                }
            }
        }
        Ok(None) => None,
        Err(e) => Some(e),
    };
    rescan(state);
    if let Some(d) = done {
        state.lock().unwrap().done = Some(d);
    }
}

/// What a backup folder can restore: its User banks' files (`User 3/017
/// Name.syx` goes to User 3, number 17), in order. Library banks can't be
/// written over MIDI, so they're left out.
pub fn backup_contents(dir: &Path) -> Vec<(Slot, PathBuf)> {
    let mut out = Vec::new();
    for b in 1..=5u8 {
        let Ok(files) = std::fs::read_dir(dir.join(format!("User {b}"))) else {
            continue;
        };
        for f in files.flatten() {
            let path = f.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let number = name.get(..3).and_then(|n| n.parse::<u8>().ok());
            if let Some(n) = number.filter(|n| (1..=128).contains(n)) {
                if ext.eq_ignore_ascii_case("syx") {
                    out.push((Slot::User(b, n), path));
                }
            }
        }
    }
    out.sort_by_key(|(s, _)| match s {
        Slot::User(b, n) => (*b, *n),
        _ => (0, 0),
    });
    out
}

/// The backups in the Backups folder, newest first.
pub fn backups(folders: &Folders) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folders.backups())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("MODX backup"))
        })
        .collect();
    v.sort();
    v.reverse();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_lists_its_user_slots_in_order() {
        let dir = std::env::temp_dir().join(format!("openmodx-backup-{}", std::process::id()));
        for (sub, name) in [
            ("User 2", "017 Strings.syx"),
            ("User 2", "003 Piano.syx"),
            ("User 1", "128 Last.syx"),
            ("User 1", "notes.txt"),
            ("User 1", "200 Too far.syx"),
            ("Library 1-1", "001 Lib.syx"),
        ] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
            std::fs::write(dir.join(sub).join(name), b"").unwrap();
        }
        let got: Vec<Slot> = backup_contents(&dir).into_iter().map(|t| t.0).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            got,
            vec![Slot::User(1, 128), Slot::User(2, 3), Slot::User(2, 17)]
        );
    }

    #[test]
    fn a_file_performance_saves_as_a_syx_that_reads_back() {
        let item = include_bytes!("../../ysfc/templates/init-modx.bin");
        let own = ysfc::dpfm::Numbers::new();
        let p = item_performance(item, &own).unwrap();
        let bytes: Vec<u8> = p
            .dumps(DEVICE, Slot::Edit, &[])
            .into_iter()
            .flat_map(|d| Message::BulkDump(d).encode())
            .collect();
        let back = Performance::from_dumps(&library::dumps_of(&bytes)).unwrap();
        assert_eq!(back.blocks, p.blocks);
        assert!(back.blocks.len() > 100);
    }

    #[test]
    fn keeps_a_performance_as_syx() {
        let bytes = include_bytes!("../../modx-sysex/tests/data/edit-buffer.syx");
        let p = Performance::from_dumps(&library::dumps_of(bytes)).unwrap();
        let kept = syx(&p);
        let back = Performance::from_dumps(&library::dumps_of(&kept)).unwrap();
        assert_eq!(back.blocks, p.blocks);
        assert_eq!(syx_name(&kept), p.name().map(|n| n.trim_end().to_string()));
    }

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
