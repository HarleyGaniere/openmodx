//! The plugin's window in a plain desktop window, for working on the
//! editor without a DAW or a MODX. It shows a made-up MODX playing a
//! made-up Performance; `--empty` shows it with nothing connected, and
//! `--light` and `--dark` pick a theme instead of following the desktop's.
//! `--page NAME` opens on another page; `--view files`, `--view midi`,
//! `--view PRE1` or `--search TEXT` picks what the Librarian shows, and
//! `--ask` opens its store question.
//!
//!     cargo run -p openmodx-plugin --example preview

use std::sync::{Arc, RwLock};

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use modx_sysex::performance::Slot;
use openmodx_plugin::editor::{Editor, Page};
use openmodx_plugin::librarian::View;
use openmodx_plugin::library::{Bank, Banks, Entry, MidiFile, PerformanceFile};
use openmodx_plugin::modx::{PartSummary, State, Summary};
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
        ..State::default()
    }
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
    b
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
            viewport: eframe::egui::ViewportBuilder::default().with_inner_size([900.0, 600.0]),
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
            let mut editor = Editor::new(Arc::new(RwLock::new(choice)));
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
            if let Some(v) = arg("--view") {
                let lib = editor.librarian();
                lib.view = match v.as_str() {
                    "files" => View::Files,
                    "midi" => View::Midi,
                    s => match s
                        .parse::<Slot>()
                        .ok()
                        .or_else(|| format!("{s}:1").parse().ok())
                    {
                        Some(slot) => {
                            View::Bank(Bank::of(slot).map(|b| b.0).unwrap_or(Bank::User(1)))
                        }
                        None => View::Bank(Bank::User(1)),
                    },
                };
            }
            if let Some(s) = arg("--search") {
                editor.librarian().set_search(&s);
            }
            if flag("--ask") {
                editor.librarian().ask_store_demo();
            }
            Ok(Box::new(App { state, editor }))
        }),
    )
}
