//! The plugin's window in a plain desktop window, for working on the
//! editor without a DAW or a MODX. It shows a made-up MODX playing a
//! made-up Performance; `--empty` shows it with nothing connected, and
//! `--light` and `--dark` pick a theme instead of following the desktop's.
//! `--page NAME` opens on another page; `--view library` shows every project's takes in the Librarian,
//! `--search TEXT` searches the Performances, and
//! `--ask` opens its store question, and `--monitor` the Monitor dialog;
//! `--song` puts the play position in bar 6; `--notes` opens the MIDI editor on the first take; `--stacked` stacks an audio take in the first block. `--section common|effects|N` and
//! `--param-page NAME` open the Performance page on a Part and page.
//!
//!     cargo run -p openmodx-plugin --example preview

use std::sync::{Arc, RwLock};

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use modx_sysex::performance::{Performance, Slot};
use modx_sysex::Address;
use openmodx_plugin::editor::{Editor, Page};
use openmodx_plugin::lanes::{Clock, Lanes, Tap};
use openmodx_plugin::librarian::Scope;
use openmodx_plugin::library::{Bank, Banks, Entry, MidiFile, PerformanceFile};
use openmodx_plugin::modx::{PartSummary, State, Summary};
use openmodx_plugin::performance_page::Section;
use openmodx_plugin::takes::{Arrangement, Lane, Recording, TakeInfo};
use openmodx_plugin::theme::{self, Theme};

struct App {
    state: State,
    editor: Editor,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.editor.ui(ctx, &self.state, &mut |_| {});
    }
}

fn flag(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

fn demo() -> State {
    let part = |number, name: &str, category: &str| PartSummary {
        number,
        name: name.into(),
        category: category.into(),
    };
    State {
        port: Some("MODX:MODX MIDI 1 20:0".into()),
        version: Some([0x0F, 0x00, 0x00, 0x7F]),
        performance: Some(Summary {
            name: "CFX + FM EP".into(),
            parts: vec![
                part(1, "CFX + FM EP", "Piano / Acoustic"),
                part(2, "PIANO", "Piano / Acoustic"),
                part(3, "PIANO", "Piano / Acoustic"),
                part(4, "PIANO", "Piano / Acoustic"),
                part(5, "KEYBOARD", "Keyboard / FM Piano"),
            ],
        }),
        busy: false,
        message: None,
        chosen: Some(Slot::Preset(1, 1)),
        reading: Some((Bank::User(2), 37)),
        done: Some(
            "Saved \"CFX + FM EP\" from PRE1:1 to ~/OpenMODX/Performances/CFX + FM EP.syx.".into(),
        ),
        banks: Arc::new(demo_banks()),
        files: Arc::new(demo_files()),
        midi: Arc::new(demo_midi()),
        system: Arc::new(demo_system()),
        edit: Some(Arc::new(demo_edit())),
        live_sets: Arc::new(demo_live_sets()),
        ..State::default()
    }
}

/// Live Set banks like the MODX's: the Preset bank's pages, User 1 as
/// read from a MODX, and two Libraries with Live Sets.
fn demo_live_sets() -> openmodx_plugin::livesets::LiveSets {
    use modx_sysex::liveset::{Bank as L, LiveSet};
    let mut out = openmodx_plugin::livesets::LiveSets::default();
    let mut preset = LiveSet {
        name: "Preset".into(),
        ..Default::default()
    };
    for (p, name) in [
        "Best of MODX 1",
        "Best of MODX 2",
        "Best of V2.5",
        "Spiralizer + Synth",
        "Motion Synth",
        "FM",
        "Motion Control",
        "KEYBOARD 1",
        "KEYBOARD 2",
        "ORGAN",
        "SYNTH 1",
        "SYNTH 2",
        "SYNTH 3",
        "ORCHESTRA",
        "GUITAR/BASS",
        "C.PERC/DRUM&PERC",
    ]
    .iter()
    .enumerate()
    {
        preset.pages[p] = name.to_string();
    }
    let names = [
        ("A.PIANO CFX+FM EP", 4),
        ("SYN PAD w/ Auto SK", 6),
        ("CHILL OUT Style ARP", 15),
        ("DANCE Style ARP", 1),
        ("E.PIANO RD", 4),
        ("SYN PAD", 6),
        ("SYN PAD", 6),
        ("DANCE Style ARP", 1),
        ("E.PIANO WR", 4),
        ("STRINGS Ensemble", 11),
        ("SYN PAD", 6),
        ("SYN PAD", 6),
        ("ORGAN", 7),
        ("E.GUITAR Clean", 5),
        ("SYN COMP", 8),
        ("SYN COMP w/ M.SEQ", 8),
    ];
    for (i, (name, color)) in names.iter().enumerate() {
        let s = preset.slot_mut(0, i as u8);
        s.set_performance(Some(Slot::Preset(1, i as u8 + 1)));
        s.set_name(name);
        s.set_color(*color);
        s.set_volume(100 + (i as u8 * 3) % 27);
    }
    out.banks.insert(L::Preset, preset);
    let raw = include_bytes!("../../modx-sysex/tests/data/liveset-user1.syx");
    let mut user = openmodx_plugin::livesets::parse(raw).unwrap();
    for i in 3..9u8 {
        let s = user.slot_mut(0, i);
        s.set_performance(Some(Slot::Preset(1, i + 4)));
        s.set_color(i);
    }
    user.slot_mut(0, 4).set_name("Verse pad");
    out.banks.insert(L::User(1), user);
    for (n, name) in [(7, "SFAM"), (8, "IMAGES&WORDS")] {
        out.banks.insert(
            L::Library(n),
            LiveSet {
                name: name.into(),
                ..Default::default()
            },
        );
    }
    for n in 1..=6 {
        out.missing.insert(L::Library(n));
    }
    out
}

fn filled(name: &str, parts: u8, category: &str) -> Entry {
    Entry::Filled {
        name: name.into(),
        parts,
        category: category.into(),
    }
}

/// Made-up names in the MODX's style.
fn demo_banks() -> Banks {
    let mut b = Banks::default();
    let names = [
        ("CFX + FM EP", 5, "Piano / Acoustic"),
        ("Rock Stack", 3, "Organ / Tone Wheel"),
        ("Warm Pad Layers", 4, "Pad/Choir / Warm"),
        ("Tight Funk Bass", 1, "Bass / Electric"),
        ("Glass Bells", 2, "Chromatic Perc. / Mallet"),
        ("Strings Section", 8, "Strings / Ensemble"),
        ("Brass Fanfare", 3, "Brass / Ensemble"),
        ("Saw Lead Mono", 1, "Syn Lead / Analog"),
    ];
    for n in 1..=128u8 {
        let (name, parts, cat) = names[(n as usize - 1) % names.len()];
        b.set(Bank::Preset(1), n, filled(name, parts, cat));
    }
    for n in 1..=40u8 {
        let (name, parts, cat) = names[(n as usize * 3) % names.len()];
        b.set(Bank::Preset(2), n, filled(name, parts, cat));
    }
    for n in 1..=12u8 {
        b.set(Bank::User(1), n, Entry::Empty);
    }
    b.set(Bank::User(1), 1, filled("My Split", 2, "Piano / Acoustic"));
    b.set(
        Bank::User(1),
        2,
        filled("Gig Organ", 3, "Organ / Tone Wheel"),
    );
    b.set(
        Bank::User(1),
        9,
        filled("OpenMODX Test", 5, "Piano / Acoustic"),
    );
    for n in 1..=36u8 {
        b.set(
            Bank::User(2),
            n,
            if n % 5 == 0 {
                Entry::Empty
            } else {
                filled(names[n as usize % 8].0, 2, names[n as usize % 8].2)
            },
        );
    }
    // Library banks: their long labels ("LIB7-12") must not run into names.
    for n in 1..=24u8 {
        let (name, parts, cat) = names[(n as usize * 5) % names.len()];
        b.set(Bank::Library(7), n, filled(name, parts, cat));
    }
    b
}

/// A real edit buffer, "CFX + FM EP", from the tests.
fn demo_edit() -> Performance {
    let bytes = include_bytes!("../../modx-sysex/tests/data/edit-buffer.syx");
    let dumps = openmodx_plugin::library::dumps_of(bytes);
    Performance::from_dumps(&dumps).expect("the test edit buffer")
}

/// A made-up arrangement: three takes on three lanes, their files
/// written to a folder in /tmp.
fn demo_lanes() -> Arc<Lanes> {
    let dir = std::env::temp_dir().join("openmodx-preview");
    std::fs::create_dir_all(&dir).unwrap();
    let roots = [48u8, 45, 41, 43, 48, 45, 41, 43];
    let mut keys = Vec::new();
    let mut bass = Vec::new();
    let mut lead = Vec::new();
    for (bar, &r) in roots.iter().enumerate() {
        let t = bar as f64 * 4.0;
        // A mod wheel swell over every bar, for the editor's CC lane.
        for s in 0..16 {
            let v = (s as f64 / 15.0 * 127.0) as u8;
            keys.push((t + s as f64 * 0.25, vec![0xB0, 1, v]));
        }
        for (n, k) in [r + 12, r + 16, r + 19].into_iter().enumerate() {
            keys.push((t, vec![0x90, k, 70 + 15 * n as u8]));
            keys.push((t + 3.8, vec![0x80, k, 0]));
        }
        for b in 0..4 {
            let k = r - 12 + if b == 2 { 7 } else { 0 };
            bass.push((t + b as f64, vec![0x91, k, 100]));
            bass.push((t + b as f64 + 0.8, vec![0x81, k, 0]));
        }
        if bar >= 4 {
            for (i, d) in [0u8, 4, 7, 12, 7, 4].iter().enumerate() {
                let at = t + i as f64 * 0.66;
                lead.push((at, vec![0x94, r + 24 + d, 80]));
                lead.push((at + 0.5, vec![0x84, r + 24 + d, 0]));
            }
        }
    }
    let mut arr = Arrangement {
        project: "Ballad sketch".into(),
        bpm: 92.0,
        ..Arrangement::default()
    };
    arr.lanes = vec![Lane::new("Keys"), Lane::new("Bass"), Lane::new("Lead")];
    arr.lanes[0].channel = Some(0);
    arr.lanes[1].channel = Some(1);
    arr.lanes[1].rec = true;
    arr.lanes[2].mute = flag("--song");
    for (i, (name, mut events)) in [
        ("Keys take 1", keys),
        ("Bass take 2", bass),
        ("Lead take 3", lead),
    ]
    .into_iter()
    .enumerate()
    {
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        let rec = Recording { bpm: 92.0, events };
        let file = dir.join(format!("{name}.mid"));
        std::fs::write(&file, rec.to_smf(name)).unwrap();
        let id = arr.next_id();
        arr.takes.push(TakeInfo {
            audio: false,
            lead: 0.0,
            id,
            name: name.into(),
            file,
            beats: 32.0,
            bpm: 92.0,
            date: format!("2026-12-1{} 21.{}4", i + 2, i),
            performance: ["CFX + FM EP", "Tight Funk Bass", "Saw Lead Mono"][i].into(),
            notes: rec.notes(),
            channels: rec.channels(),
        });
        arr.place(id, i, 0.0);
    }
    if flag("--stacked") {
        // What the MODX might have made of the keys: a chord a bar, dying away.
        let rate = 48_000u32;
        let secs = 32.0 * 60.0 / 92.0 + 2.0;
        let bar = 4.0 * 60.0 / 92.0;
        let frames: Vec<[f32; 2]> = (0..(secs * rate as f64) as usize)
            .map(|i| {
                let t = i as f64 / rate as f64;
                let into = t % bar;
                let v = (t * 220.0 * std::f64::consts::TAU).sin() * 0.6 * (-into * 1.5).exp();
                [v as f32, v as f32 * 0.9]
            })
            .collect();
        let file = dir.join("Keys take 1 (MODX audio).wav");
        openmodx_plugin::render::write_wav(&file, rate, &frames).unwrap();
        let id = openmodx_plugin::lanes::import_audio(&mut arr, &file, 92.0).unwrap();
        let first = arr.blocks[0].id;
        arr.stack(first, id);
    }
    let lanes = Lanes::new(
        Arc::new(RwLock::new(arr)),
        Arc::new(Clock::default()),
        Arc::new(Tap::default()),
    );
    lanes.locate(if flag("--song") { 21.0 } else { 0.0 });
    Arc::new(lanes)
}

/// The Data List's defaults.
fn demo_system() -> BTreeMap<Address, u16> {
    let defaults: &[(u8, u8, u16)] = &[
        (0, 0x00, 127),
        (0, 0x01, 64),
        (0, 0x02, 1024),
        (0, 0x06, 1),
        (0, 0x07, 64),
        (0, 0x08, 64),
        (0, 0x09, 1),
        (0, 0x0C, 1),
        (0, 0x0D, 1),
        (0, 0x0F, 1),
        (0, 0x10, 1),
        (0, 0x11, 0),
        (0, 0x12, 64),
        (0, 0x14, 1),
        (0, 0x15, 1),
        (0, 0x16, 0x60),
        (0, 0x17, 0x5F),
        (0, 0x18, 1),
        (0, 0x19, 0x5E),
        (0, 0x1D, 0),
        (0, 0x1E, 1),
        (0, 0x1F, 1),
        (0, 0x20, 1),
        (0, 0x21, 0),
        (0, 0x22, 0),
        (0, 0x24, 1),
        (0, 0x26, 1),
        (0, 0x27, 0),
        (0, 0x28, 0),
        (0, 0x29, 0),
        (0, 0x30, 0),
        (0, 0x31, 0),
        (0, 0x3B, 0),
        (5, 0x00, 1),
        (5, 0x01, 0),
        (5, 0x02, 64),
        (5, 0x03, 0),
        (5, 0x04, 2),
        (5, 0x05, 1),
        (5, 0x07, 1),
        (5, 0x08, 0),
        (5, 0x09, 0),
        (5, 0x0B, 1),
        (5, 0x0C, 1),
    ];
    defaults
        .iter()
        .map(|&(b, a, v)| (Address::new(0, b, a), v))
        .collect()
}

fn demo_files() -> Vec<PerformanceFile> {
    let file = |name: &str, cat: &str, parts: u8| PerformanceFile {
        path: PathBuf::from(format!("/home/me/OpenMODX/Performances/{name}.syx")),
        summary: Summary {
            name: name.into(),
            parts: (1..=parts)
                .map(|n| PartSummary {
                    number: n,
                    name: name.to_uppercase(),
                    category: cat.into(),
                })
                .collect(),
        },
        modified: None,
    };
    vec![
        file("CFX + FM EP", "Piano / Acoustic", 5),
        file("Gig Organ", "Organ / Tone Wheel", 3),
        file("OpenMODX Test", "Piano / Acoustic", 5),
    ]
}

fn demo_midi() -> Vec<MidiFile> {
    let t = SystemTime::UNIX_EPOCH + Duration::from_secs(20_437 * 86_400);
    ["Ballad sketch", "Groove 92 bpm", "Song intro"]
        .iter()
        .enumerate()
        .map(|(i, n)| MidiFile {
            path: PathBuf::from(format!("/home/me/OpenMODX/MIDI/{n}.mid")),
            size: 3_000 + 4_100 * i as u64,
            modified: Some(t),
        })
        .collect()
}

fn main() -> eframe::Result {
    let state = if flag("--empty") {
        State {
            message: Some("Looking for the MODX: is it on and plugged in by USB?".into()),
            ..State::default()
        }
    } else {
        demo()
    };
    eframe::run_native(
        "OpenMODX preview",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1100.0, 720.0]),
            ..Default::default()
        },
        Box::new(move |cc| {
            theme::load_fonts(&cc.egui_ctx);
            let choice = if flag("--light") {
                Some(Theme::Light)
            } else if flag("--dark") {
                Some(Theme::Dark)
            } else {
                None
            };
            let mut editor = Editor::new(
                Arc::new(RwLock::new(choice)),
                Arc::new(RwLock::new(None)),
                Arc::new(RwLock::new(flag("--kept").then(|| {
                    let mut p = demo_edit();
                    p.set_name("Song Pad Layers").unwrap();
                    openmodx_plugin::modx::syx(&p)
                }))),
                Arc::new(RwLock::new(Default::default())),
                Arc::new(Default::default()),
                demo_lanes(),
                Arc::default(),
                {
                    use openmodx_plugin::thru::{Device, Route, Routing, Source, Status};
                    let mut r = Routing::default();
                    let mut atelier = Source::new(Device::Port("Atelier:Atelier MIDI 1".into()));
                    atelier.channels[12] = Route::Parts(0b11);
                    atelier.channels[11] = Route::Channel(11);
                    atelier.channels[9] = Route::Off;
                    let mut keystep =
                        Source::new(Device::Port("KeyStep Pro:KeyStep Pro MIDI 1".into()));
                    keystep.channels[0] = Route::ALL_PARTS;
                    r.sources.push(atelier);
                    r.sources.push(keystep);
                    let status = Status::default();
                    *status.open.lock().unwrap() = vec!["Atelier:Atelier MIDI 1".into()];
                    *status.ports.lock().unwrap() = vec![
                        "Atelier:Atelier MIDI 1".into(),
                        "KeyStep Pro:KeyStep Pro MIDI 1".into(),
                        "Midi Through:Midi Through Port-0".into(),
                    ];
                    (Arc::new(RwLock::new(r)), Arc::new(status))
                },
            );
            let args: Vec<String> = std::env::args().collect();
            if let Some(name) = args
                .iter()
                .position(|a| a == "--page")
                .and_then(|i| args.get(i + 1))
            {
                if let Some(p) = Page::ALL
                    .into_iter()
                    .find(|p| p.name().eq_ignore_ascii_case(name))
                {
                    editor.show_page(p);
                }
            }
            let arg = |name: &str| {
                args.iter()
                    .position(|a| a == name)
                    .and_then(|i| args.get(i + 1))
                    .cloned()
            };
            if arg("--search").is_some() || arg("--category").is_some() {
                editor.performance().browser.search_for(
                    &arg("--search").unwrap_or_default(),
                    arg("--category").as_deref(),
                );
            }
            if let Some(path) = arg("--open") {
                editor.open_file(path.into());
            }
            if let Some(v) = arg("--view") {
                editor.librarian().scope = match v.as_str() {
                    "library" | "midi" => Scope::Library,
                    _ => Scope::Project,
                };
            }
            if let Some(sec) = arg("--section") {
                let section = match sec.as_str() {
                    "common" => Section::Common,
                    "effects" => Section::Effects,
                    n => Section::Part(n.parse::<u8>().map_or(0, |n| n.saturating_sub(1))),
                };
                let page = arg("--param-page").map(|s| &*Box::leak(s.into_boxed_str()));
                editor.performance().show(section, page);
            }
            if flag("--notes") {
                if let Some(b) = editor.lanes().first_block() {
                    editor.lanes().edit_notes(b);
                }
            }
            if flag("--midi-in") {
                editor.show_midi_in();
            }
            if flag("--monitor") {
                editor.show_monitor();
            }
            if let Some(s) = arg("--search") {
                editor.performance().browser.set_search(&s);
            }
            if flag("--ask") {
                editor.performance().browser.ask_store_demo();
            }
            Ok(Box::new(App { state, editor }))
        }),
    )
}
