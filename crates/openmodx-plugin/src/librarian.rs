//! The Librarian page: the MODX's banks on the left with the computer's
//! Performance files and MIDI takes under them, what's picked on the
//! right, and the lanes along the bottom.
//!
//! Reading names and choosing a Performance only read from the MODX and
//! change what it plays. Playing a file replaces the Performance being
//! played, and storing writes over a User slot: both ask first, and
//! storing saves what the slot held in the Backups folder before it writes.

use std::path::PathBuf;

use modx_sysex::performance::{Slot, NAME_LEN};
use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::lanes_view::LanesView;
use crate::library::{date, short, Bank, Entry};
use crate::modx::{Command, Source, State};
use crate::theme::{self, Palette};

/// What the right side shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Bank(Bank),
    Files,
    /// The project's MIDI takes.
    Takes,
    /// Every take and MIDI file, in the OpenMODX folder's MIDI folder.
    Midi,
}

/// A question asked before something is written to the MODX.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    Play {
        path: PathBuf,
        name: String,
    },
    Store {
        from: Source,
        /// What's being stored, for the question.
        what: String,
        bank: u8,
        number: u8,
        name: String,
    },
}

pub struct Librarian {
    pub view: View,
    /// The slot picked in a bank's list.
    slot: Option<Slot>,
    /// The file picked in a file list.
    file: Option<PathBuf>,
    search: String,
    ask: Option<Ask>,
    /// How the last action on the MIDI library went.
    note: Option<String>,
    /// The Preset banks to list. The MODX has 16 unless a firmware adds
    /// more, which show once read.
    presets: u8,
}

impl Default for Librarian {
    fn default() -> Self {
        Librarian {
            view: View::Bank(Bank::User(1)),
            slot: None,
            file: None,
            search: String::new(),
            ask: None,
            note: None,
            presets: 16,
        }
    }
}

const ROW: f32 = 24.0;

impl Librarian {
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        lanes: &mut LanesView,
    ) {
        let connected = state.port.is_some();
        egui::TopBottomPanel::bottom("librarian-status")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                top: 8,
                ..Default::default()
            }))
            .show_inside(ui, |ui| status_line(ui, state, pal));
        let tall = ui.available_height();
        egui::TopBottomPanel::bottom("librarian-lanes")
            .resizable(true)
            .default_height((tall * 0.45).max(200.0))
            .height_range(150.0..=(tall - 160.0).max(160.0))
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                top: 10,
                ..Default::default()
            }))
            .show_inside(ui, |ui| lanes.ui(ui, state, send, pal));
        egui::SidePanel::left("librarian-banks")
            .resizable(false)
            .exact_width(190.0)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                right: 12,
                ..Default::default()
            }))
            .show_inside(ui, |ui| self.sidebar(ui, state, pal, lanes));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| {
                if !self.search.trim().is_empty() {
                    self.results(ui, state, send, pal, connected);
                } else {
                    match self.view {
                        View::Bank(bank) => self.bank(ui, bank, state, send, pal, connected),
                        View::Files => self.files(ui, state, send, pal, connected),
                        View::Takes => self.takes(ui, state, send, pal, lanes),
                        View::Midi => self.midi(ui, state, send, pal, lanes),
                    }
                }
            });
        self.asking(ui.ctx(), state, send, pal);
    }

    fn sidebar(&mut self, ui: &mut Ui, state: &State, pal: &Palette, lanes: &LanesView) {
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("Search")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        list_frame(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    heading(ui, "On the MODX", pal);
                    let presets = (1..=Bank::PRESETS)
                        .filter(|&b| b <= self.presets || state.banks.count(Bank::Preset(b)).1 > 0);
                    let banks: Vec<Bank> = (1..=Bank::USERS)
                        .map(Bank::User)
                        .chain(presets.map(Bank::Preset))
                        .collect();
                    for bank in banks {
                        self.bank_row(ui, bank, state, pal);
                    }
                    let libs =
                        egui::CollapsingHeader::new(RichText::new("Libraries").color(pal.dim))
                            .id_salt("libraries")
                            .default_open(matches!(self.view, View::Bank(Bank::Library(_))));
                    libs.show(ui, |ui| {
                        for b in 1..=Bank::LIBRARIES {
                            self.bank_row(ui, Bank::Library(b), state, pal);
                        }
                    });
                    ui.add_space(6.0);
                    heading(ui, "On this computer", pal);
                    let files = format!("{}", state.files.len());
                    if side_row(
                        ui,
                        "Performance files",
                        &files,
                        self.showing(View::Files),
                        pal,
                    )
                    .clicked()
                    {
                        self.show(View::Files);
                    }
                    let takes = format!("{}", lanes.lanes().arrangement().takes.len());
                    if side_row(
                        ui,
                        "This project's takes",
                        &takes,
                        self.showing(View::Takes),
                        pal,
                    )
                    .clicked()
                    {
                        self.show(View::Takes);
                    }
                    let midi = format!("{}", state.midi.len());
                    if side_row(ui, "MIDI library", &midi, self.showing(View::Midi), pal).clicked()
                    {
                        self.show(View::Midi);
                    }
                });
        });
    }

    pub fn set_search(&mut self, text: &str) {
        self.search = text.to_string();
    }

    /// Opens the store question as if for the Performance being played,
    /// for the preview.
    pub fn ask_store_demo(&mut self) {
        self.slot = Some(Slot::User(1, 9));
        self.ask = Some(Ask::Store {
            from: Source::Edit,
            what: "\"CFX + FM EP\", the Performance being played,".into(),
            bank: 1,
            number: 9,
            name: "CFX + FM EP".into(),
        });
    }

    fn show(&mut self, view: View) {
        self.view = view;
        self.search.clear();
    }

    /// Whether the right side shows `view`.
    fn showing(&self, view: View) -> bool {
        self.view == view && self.search.trim().is_empty()
    }

    fn bank_row(&mut self, ui: &mut Ui, bank: Bank, state: &State, pal: &Palette) {
        let (read, filled) = state.banks.count(bank);
        let count = match (state.reading, read) {
            (Some((b, n)), _) if b == bank => format!("{n}/128"),
            (_, 0) => "–".to_string(),
            _ => filled.to_string(),
        };
        if side_row(
            ui,
            &bank.name(),
            &count,
            self.showing(View::Bank(bank)),
            pal,
        )
        .clicked()
        {
            self.show(View::Bank(bank));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn bank(
        &mut self,
        ui: &mut Ui,
        bank: Bank,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        connected: bool,
    ) {
        let (read, filled) = state.banks.count(bank);
        ui.horizontal(|ui| {
            ui.label(RichText::new(bank.name()).size(22.0).color(pal.text));
            ui.add_space(8.0);
            let what = if read == 0 {
                "not read yet".to_string()
            } else {
                format!("{filled} Performances")
            };
            ui.label(RichText::new(what).color(pal.dim));
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| match state.reading {
                    Some((b, n)) => {
                        if ui.button("Stop").clicked() {
                            send(Command::Stop);
                        }
                        ui.label(
                            RichText::new(format!("Reading {} · {n} of 128", b.name()))
                                .color(pal.dim),
                        );
                        ui.spinner();
                    }
                    None => {
                        let free = connected && !state.busy;
                        if read == 128 {
                            if ui
                                .add_enabled(free, egui::Button::new("Read again"))
                                .clicked()
                            {
                                send(Command::ReadBank { bank, again: true });
                            }
                        } else if ui
                            .add_enabled(free, egui::Button::new("Read names"))
                            .on_hover_text(
                                "Reads each slot's name from the MODX; nothing is changed",
                            )
                            .clicked()
                        {
                            send(Command::ReadBank { bank, again: false });
                        }
                    }
                },
            );
        });
        ui.add_space(8.0);

        let cols = [44.0, 210.0, 190.0];
        let actions = 40.0;
        let height = ui.available_height() - actions;
        let mut chose = None;
        list_frame(ui, pal, |ui| {
            ui.set_height(height);
            header_row(ui, pal, &cols, ["No.", "Name", "Category", "Parts"]);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, ROW, 128, |ui, range| {
                    for i in range {
                        let n = i as u8 + 1;
                        let slot = bank.slot(n);
                        let entry = state.banks.get(bank, n);
                        let picked = self.slot == Some(slot);
                        let playing = state.chosen == Some(slot);
                        let r = slot_row(ui, pal, &cols, i, picked, playing, n, entry);
                        if r.clicked() {
                            self.slot = Some(slot);
                        }
                        if r.double_clicked() && matches!(entry, Entry::Filled { .. }) {
                            chose = Some(slot);
                        }
                    }
                });
        });
        if let Some(slot) = chose {
            if connected && !state.busy {
                send(Command::Choose(slot));
            }
        }
        ui.add_space(8.0);
        self.slot_actions(ui, state, send, connected);
    }

    /// The buttons under a bank's list, for the slot picked in it.
    fn slot_actions(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        connected: bool,
    ) {
        let free = connected && !state.busy && state.reading.is_none();
        ui.horizontal(|ui| {
            let slot = self.slot;
            let entry = slot.and_then(|s| Bank::of(s).map(|(b, n)| state.banks.get(b, n)));
            let readable = slot.is_some() && entry != Some(&Entry::Empty);
            if ui
                .add_enabled(free && readable, egui::Button::new("Play on the MODX"))
                .on_hover_text(
                    "Chooses it on the MODX, as its Bank Select and Program Change would",
                )
                .clicked()
            {
                send(Command::Choose(slot.unwrap()));
            }
            if ui
                .add_enabled(free && readable, egui::Button::new("Save to a file"))
                .on_hover_text("Reads it from the MODX into the Performances folder")
                .clicked()
            {
                send(Command::Save(slot.unwrap()));
            }
            if let Some(Slot::User(b, n)) = slot {
                if ui
                    .add_enabled(free, egui::Button::new("Store the one playing here…"))
                    .clicked()
                {
                    let playing = state
                        .performance
                        .as_ref()
                        .map(|p| p.name.trim_end().to_string());
                    self.ask = Some(Ask::Store {
                        from: Source::Edit,
                        what: format!(
                            "\"{}\", the Performance being played,",
                            playing.clone().unwrap_or_default()
                        ),
                        bank: b,
                        number: n,
                        name: playing.unwrap_or_default(),
                    });
                }
            }
        });
    }

    fn results(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        connected: bool,
    ) {
        let found = state.banks.search(self.search.trim());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search").size(22.0).color(pal.text));
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("{} found in the banks read so far", found.len()))
                    .color(pal.dim),
            );
        });
        ui.add_space(8.0);
        let cols = [72.0, 200.0, 180.0];
        let height = ui.available_height() - 40.0;
        let mut chose = None;
        list_frame(ui, pal, |ui| {
            ui.set_height(height);
            header_row(ui, pal, &cols, ["Slot", "Name", "Category", "Parts"]);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, ROW, found.len(), |ui, range| {
                    for i in range {
                        let (bank, n, entry) = found[i];
                        let slot = bank.slot(n);
                        let r = slot_row_named(
                            ui,
                            pal,
                            &cols,
                            i,
                            self.slot == Some(slot),
                            state.chosen == Some(slot),
                            slot.to_string(),
                            entry,
                        );
                        if r.clicked() {
                            self.slot = Some(slot);
                        }
                        if r.double_clicked() {
                            chose = Some(slot);
                        }
                    }
                });
        });
        if let Some(slot) = chose {
            if connected && !state.busy {
                send(Command::Choose(slot));
            }
        }
        ui.add_space(8.0);
        self.slot_actions(ui, state, send, connected);
    }

    fn files(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        connected: bool,
    ) {
        let free = connected && !state.busy && state.reading.is_none();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Performance files")
                    .size(22.0)
                    .color(pal.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Look again").clicked() {
                    send(Command::Rescan);
                }
                if ui.button("Add a file…").clicked() {
                    send(Command::Import { midi: false });
                }
                if ui
                    .add_enabled(free, egui::Button::new("Save the one playing"))
                    .on_hover_text("Reads the Performance being played into this folder")
                    .clicked()
                {
                    send(Command::Save(Slot::Edit));
                }
            });
        });
        ui.label(RichText::new(short(&state.folders.performances())).color(pal.dim));
        ui.add_space(8.0);

        let cols = [210.0, 190.0, 50.0];
        let height = ui.available_height() - 40.0;
        let files = state.files.clone();
        list_frame(ui, pal, |ui| {
            ui.set_height(height);
            header_row(ui, pal, &cols, ["Name", "Category", "Parts", "File"]);
            if files.is_empty() {
                empty(
                    ui,
                    pal,
                    "No Performance files yet. Save one from the MODX, or add a .syx file.",
                );
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, ROW, files.len(), |ui, range| {
                    for i in range {
                        let f = &files[i];
                        let picked = self.file.as_ref() == Some(&f.path);
                        let category = f
                            .summary
                            .parts
                            .first()
                            .map(|p| p.category.clone())
                            .unwrap_or_default();
                        let file = f
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let r = row(
                            ui,
                            pal,
                            &cols,
                            i,
                            picked,
                            [
                                cell(f.summary.name.trim_end(), pal, picked, false),
                                cell(&category, pal, picked, true),
                                cell(&f.summary.parts.len().to_string(), pal, picked, true),
                                cell(&file, pal, picked, true),
                            ],
                        );
                        if r.clicked() {
                            self.file = Some(f.path.clone());
                        }
                    }
                });
        });
        ui.add_space(8.0);
        let picked = self
            .file
            .as_ref()
            .and_then(|p| files.iter().find(|f| &f.path == p));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    free && picked.is_some(),
                    egui::Button::new("Play on the MODX…"),
                )
                .clicked()
            {
                let f = picked.unwrap();
                self.ask = Some(Ask::Play {
                    path: f.path.clone(),
                    name: f.summary.name.trim_end().to_string(),
                });
            }
            if ui
                .add_enabled(
                    free && picked.is_some(),
                    egui::Button::new("Store in a User slot…"),
                )
                .clicked()
            {
                let f = picked.unwrap();
                let (bank, number) = match self.slot {
                    Some(Slot::User(b, n)) => (b, n),
                    _ => (1, 1),
                };
                self.ask = Some(Ask::Store {
                    from: Source::File(f.path.clone()),
                    what: format!("\"{}\"", f.summary.name.trim_end()),
                    bank,
                    number,
                    name: f.summary.name.trim_end().to_string(),
                });
            }
        });
    }

    /// The project's takes: what's been recorded, and MIDI files brought
    /// in from the library.
    fn takes(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        lanes: &mut LanesView,
    ) {
        let mut arr = lanes.lanes().arrangement();
        let dir = arr.dir(&state.folders);
        let picked = arr
            .takes
            .iter()
            .find(|t| self.file.as_ref() == Some(&t.file))
            .cloned();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("This project's takes")
                    .size(22.0)
                    .color(pal.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Open the folder")
                    .on_hover_text("Drag takes from there onto the DAW's tracks")
                    .clicked()
                {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
                }
                if let Some(t) = &picked {
                    if ui
                        .button("Forget")
                        .on_hover_text(
                            "Take it out of the project and off the lanes; the file stays",
                        )
                        .clicked()
                    {
                        let id = t.id;
                        lanes.lanes().edit(|a| a.forget(id));
                        self.file = None;
                    }
                    preview_buttons(ui, state, send, &t.file);
                    if ui
                        .button(format!("Place on lane {}", lanes.lane + 1))
                        .on_hover_text("At the play position")
                        .clicked()
                    {
                        lanes.place(t.id);
                    }
                }
            });
        });
        let where_ = if arr.folder.is_some() {
            format!("{} (the folder chosen for the project)", short(&dir))
        } else {
            short(&dir)
        };
        ui.label(RichText::new(where_).color(pal.dim));
        ui.add_space(8.0);
        let cols = [250.0, 80.0, 90.0, 140.0];
        let height = ui.available_height() - 4.0;
        list_frame(ui, pal, |ui| {
            ui.set_height(height);
            header_row(ui, pal, &cols, ["Name", "Bars", "Channels", "Recorded"]);
            if arr.takes.is_empty() {
                empty(
                    ui,
                    pal,
                    "No takes yet. Arm a lane (R), press Record, and play the MODX while the DAW or the lanes play.",
                );
            }
            let bar = arr.bar_beats();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, ROW, arr.takes.len(), |ui, range| {
                    for i in range {
                        let t = &arr.takes[i];
                        let is = self.file.as_ref() == Some(&t.file);
                        let channels = t
                            .channels
                            .iter()
                            .map(|c| (c + 1).to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        let r = row5(
                            ui,
                            pal,
                            &cols,
                            i,
                            is,
                            [
                                cell(&t.name, pal, is, false),
                                cell(&format!("{:.1}", t.beats / bar), pal, is, true),
                                cell(&channels, pal, is, true),
                                cell(&t.date, pal, is, true),
                                cell(&format!("{} notes", t.notes), pal, is, true),
                            ],
                        );
                        if r.clicked() {
                            self.file = Some(t.file.clone());
                        }
                        if r.double_clicked() {
                            lanes.place(t.id);
                        }
                    }
                });
        });
    }

    /// The MIDI folder: every take recorded, from any project, and MIDI
    /// files added.
    fn midi(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        lanes: &mut LanesView,
    ) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("MIDI library").size(22.0).color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Look again").clicked() {
                    send(Command::Rescan);
                }
                if ui.button("Add a file…").clicked() {
                    send(Command::Import { midi: true });
                }
                if let Some(f) = self.file.clone().filter(|f| state.midi.iter().any(|m| &m.path == f)) {
                    preview_buttons(ui, state, send, &f);
                    if ui
                        .button("Use in this project")
                        .on_hover_text(format!(
                            "Copy it into the project's takes and place it on lane {} at the play position",
                            lanes.lane + 1
                        ))
                        .clicked()
                    {
                        let result = lanes
                            .lanes()
                            .edit(|a| crate::lanes::import(a, &state.folders, &f));
                        match result {
                            Ok(id) => {
                                lanes.place(id);
                                self.note = Some(format!("Added {} to the project.", short(&f)));
                            }
                            Err(e) => self.note = Some(e),
                        }
                    }
                }
            });
        });
        ui.label(
            RichText::new(format!(
                "{}: every take recorded, from any project, and MIDI files added",
                short(&state.folders.midi())
            ))
            .color(pal.dim),
        );
        if let Some(n) = &self.note {
            ui.label(RichText::new(n).color(pal.dim));
        }
        ui.add_space(8.0);
        let cols = [300.0, 90.0];
        let height = ui.available_height() - 4.0;
        let files = state.midi.clone();
        list_frame(ui, pal, |ui| {
            ui.set_height(height);
            header_row(ui, pal, &cols, ["Name", "Size", "Changed", ""]);
            if files.is_empty() {
                empty(
                    ui,
                    pal,
                    "No MIDI files yet. Takes recorded on the lanes are copied here; add a .mid file, or put some in the folder.",
                );
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, ROW, files.len(), |ui, range| {
                    for i in range {
                        let f = &files[i];
                        let picked = self.file.as_ref() == Some(&f.path);
                        let name = f
                            .path
                            .file_stem()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let size = format!("{:.1} KB", f.size as f64 / 1024.0);
                        let changed = f.modified.map(date).unwrap_or_default();
                        let r = row(
                            ui,
                            pal,
                            &cols,
                            i,
                            picked,
                            [
                                cell(&name, pal, picked, false),
                                cell(&size, pal, picked, true),
                                cell(&changed, pal, picked, true),
                                RichText::new(""),
                            ],
                        );
                        if r.clicked() {
                            self.file = Some(f.path.clone());
                            self.note = None;
                        }
                    }
                });
        });
    }

    /// The question before playing a file or storing, as a dialog.
    fn asking(
        &mut self,
        ctx: &egui::Context,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let Some(ask) = self.ask.as_mut() else {
            return;
        };
        let mut answer: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::new("librarian-ask")).show(ctx, |ui| {
            ui.set_width(420.0);
            match ask {
                Ask::Play { name, .. } => {
                    ui.label(RichText::new("Play this file on the MODX?").size(17.0).color(pal.text));
                    ui.add_space(6.0);
                    ui.label(format!(
                        "\"{name}\" replaces the Performance being played. Nothing is stored: \
                         choose a Performance on the MODX to get back to it, unless you've stored \
                         your changes."
                    ));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button("Play it").clicked() {
                            answer = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(false);
                        }
                    });
                }
                Ask::Store { what, bank, number, name, .. } => {
                    ui.label(RichText::new("Store in a User slot?").size(17.0).color(pal.text));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Slot: User");
                        egui::ComboBox::from_id_salt("store-bank")
                            .width(40.0)
                            .selected_text(bank.to_string())
                            .show_ui(ui, |ui| {
                                for b in 1..=Bank::USERS {
                                    ui.selectable_value(bank, b, b.to_string());
                                }
                            });
                        ui.label("number");
                        ui.add(egui::DragValue::new(number).range(1..=128));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Name:");
                        ui.add(egui::TextEdit::singleline(name).char_limit(NAME_LEN).desired_width(200.0));
                    });
                    let ok_name = !name.trim().is_empty() && name.chars().all(|c| (' '..='~').contains(&c));
                    if !ok_name {
                        ui.label(RichText::new("Names are up to 20 plain letters, digits and signs.").color(theme::NEUTRAL));
                    }
                    ui.add_space(6.0);
                    let slot = Slot::User(*bank, *number);
                    let holds = match state.banks.get(Bank::User(*bank), *number) {
                        Entry::Filled { name, .. } => format!(
                            "{slot} holds \"{}\": it is saved in the Backups folder first, then written over.",
                            name.trim_end()
                        ),
                        Entry::Empty => format!("{slot} is empty."),
                        Entry::Unread => format!(
                            "Whatever {slot} holds is saved in the Backups folder first, then written over."
                        ),
                    };
                    ui.label(format!("{what} is stored in {slot}."));
                    ui.label(RichText::new(holds).color(theme::NEUTRAL));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(ok_name, egui::Button::new(format!("Store in {slot}"))).clicked() {
                            answer = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(false);
                        }
                    });
                }
            }
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            let ask = self.ask.take().unwrap();
            if yes {
                send(match ask {
                    Ask::Play { path, .. } => Command::Play(path),
                    Ask::Store {
                        from,
                        bank,
                        number,
                        name,
                        ..
                    } => Command::Store {
                        from,
                        to: Slot::User(bank, number),
                        name: Some(name),
                    },
                });
            }
        }
    }
}

/// What the MIDI thread is doing, or how the last action went.
fn status_line(ui: &mut Ui, state: &State, pal: &Palette) {
    ui.horizontal(|ui| {
        if let Some(d) = &state.doing {
            ui.spinner();
            ui.label(RichText::new(d).color(pal.text));
        } else if let Some(d) = &state.done {
            ui.label(RichText::new(d).color(pal.dim));
        } else {
            ui.label(
                RichText::new("Double-click a Performance to play it. Reading and playing change nothing stored.")
                    .color(pal.dim),
            );
        }
    });
}

fn heading(ui: &mut Ui, text: &str, pal: &Palette) {
    egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 8,
            top: 6,
            bottom: 2,
            right: 8,
        })
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(pal.dim))
        });
}

/// A Breeze list: the view colour in a thin frame.
fn list_frame(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(pal.view)
        .stroke(egui::Stroke::new(1.0_f32, pal.line))
        .corner_radius(3.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

/// A row in the sidebar: a name and a count, highlighted when shown.
fn side_row(ui: &mut Ui, name: &str, count: &str, selected: bool, pal: &Palette) -> egui::Response {
    let (rect, r) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
    let fill = if selected {
        pal.accent
    } else if r.hovered() {
        pal.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    let text = if selected { pal.on_accent } else { pal.text };
    let dim = if selected { pal.on_accent } else { pal.dim };
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(
        rect.left_center() + egui::vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        name,
        font.clone(),
        text,
    );
    ui.painter().text(
        rect.right_center() - egui::vec2(10.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        count,
        font,
        dim,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn empty(ui: &mut Ui, pal: &Palette, text: &str) {
    egui::Frame::NONE
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| ui.label(RichText::new(text).color(pal.dim)));
}

fn header_row(ui: &mut Ui, pal: &Palette, cols: &[f32], names: [&str; 4]) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, pal.header);
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        egui::Stroke::new(1.0_f32, pal.line),
    );
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut x = rect.left() + 10.0;
    for (i, name) in names.iter().enumerate() {
        ui.painter().text(
            egui::pos2(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            *name,
            font.clone(),
            pal.text,
        );
        x += cols.get(i).copied().unwrap_or(0.0);
    }
}

fn cell(text: &str, pal: &Palette, picked: bool, dim: bool) -> RichText {
    let color = match (picked, dim) {
        (true, _) => pal.on_accent,
        (false, true) => pal.dim,
        (false, false) => pal.text,
    };
    RichText::new(text).color(color)
}

/// A list row of four cells; clickable.
fn row(
    ui: &mut Ui,
    pal: &Palette,
    cols: &[f32],
    i: usize,
    picked: bool,
    cells: [RichText; 4],
) -> egui::Response {
    let (rect, r) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
    let fill = if picked {
        pal.accent
    } else if r.hovered() {
        pal.hover
    } else if i % 2 == 1 {
        pal.alternate
    } else {
        pal.view
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    let mut x = rect.left() + 10.0;
    for (j, c) in cells.into_iter().enumerate() {
        let width = cols.get(j).copied().unwrap_or(rect.right() - x - 10.0);
        let cell =
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(width - 8.0, ROW));
        let galley = egui::WidgetText::from(c).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            cell.width(),
            egui::TextStyle::Body,
        );
        let pos = egui::pos2(cell.left(), cell.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, pal.text);
        x += width;
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn slot_row(
    ui: &mut Ui,
    pal: &Palette,
    cols: &[f32],
    i: usize,
    picked: bool,
    playing: bool,
    n: u8,
    entry: &Entry,
) -> egui::Response {
    slot_row_named(ui, pal, cols, i, picked, playing, n.to_string(), entry)
}

#[allow(clippy::too_many_arguments)]
fn slot_row_named(
    ui: &mut Ui,
    pal: &Palette,
    cols: &[f32],
    i: usize,
    picked: bool,
    playing: bool,
    label: String,
    entry: &Entry,
) -> egui::Response {
    let cells = match entry {
        Entry::Unread => [
            cell(&label, pal, picked, true),
            cell("·", pal, picked, true),
            RichText::new(""),
            RichText::new(""),
        ],
        Entry::Empty => [
            cell(&label, pal, picked, true),
            cell("(empty)", pal, picked, true).italics(),
            RichText::new(""),
            RichText::new(""),
        ],
        Entry::Filled {
            name,
            parts,
            category,
        } => [
            cell(&label, pal, picked, true),
            cell(name.trim_end(), pal, picked, false).strong(),
            cell(category, pal, picked, true),
            cell(&parts.to_string(), pal, picked, true),
        ],
    };
    let r = row(ui, pal, cols, i, picked, cells);
    if playing {
        // A play sign at the end of the first column, and a bar at the
        // row's edge.
        let color = if picked { pal.on_accent } else { pal.accent };
        let x = r.rect.left() + 10.0 + cols[0] - 18.0;
        let y = r.rect.center().y;
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(x, y - 5.0),
                egui::pos2(x + 8.0, y),
                egui::pos2(x, y + 5.0),
            ],
            color,
            egui::Stroke::NONE,
        ));
        if !picked {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(r.rect.left_top(), egui::vec2(3.0, ROW)),
                0.0,
                pal.accent,
            );
        }
    }
    r
}

/// Play and Stop for a MIDI file, into the MODX as it's set up now.
fn preview_buttons(
    ui: &mut Ui,
    state: &State,
    send: &mut dyn FnMut(Command),
    file: &std::path::Path,
) {
    if state.playing.is_some() {
        if ui.button("Stop").clicked() {
            send(Command::StopSong);
        }
    } else if ui
        .add_enabled(state.port.is_some(), egui::Button::new("Play"))
        .on_hover_text("Play it into the MODX, on the channels it was recorded on")
        .clicked()
    {
        if let Ok(song) = crate::song::Song::load(file) {
            send(Command::PlaySong {
                song: std::sync::Arc::new(song),
                from: 0.0,
            });
        }
    }
}

/// A list row of five cells; clickable.
fn row5(
    ui: &mut Ui,
    pal: &Palette,
    cols: &[f32],
    i: usize,
    picked: bool,
    cells: [RichText; 5],
) -> egui::Response {
    let [a, b, c, d, e] = cells;
    let r = row(ui, pal, cols, i, picked, [a, b, c, d]);
    let x = r.rect.left() + 10.0 + cols.iter().sum::<f32>();
    if x < r.rect.right() - 20.0 {
        let galley = egui::WidgetText::from(e).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            r.rect.right() - x - 10.0,
            egui::TextStyle::Body,
        );
        ui.painter().galley(
            egui::pos2(x, r.rect.center().y - galley.size().y / 2.0),
            galley,
            pal.text,
        );
    }
    r
}
