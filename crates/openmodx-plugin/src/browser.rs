//! The MODX's Performances, for the Performance page: the Preset banks,
//! then the Libraries, then the User banks, as a tree whose banks open on
//! their slots; and the Performance files on this computer. A bank is read
//! only when asked (Read, or its right-click menu). Banks and the 8
//! Libraries can be renamed from that menu: the MODX doesn't tell a
//! Library's name.
//!
//! Choosing a Performance only changes what the MODX plays. Playing a file
//! replaces the Performance being played, and storing writes over a User
//! slot: both ask first, and storing saves what the slot held in the
//! Backups folder before it writes.

use std::path::PathBuf;

use modx_sysex::performance::{Slot, LIBRARY_BANKS, NAME_LEN};
use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::library::{Bank, Entry, Labels};
use crate::modx::{Command, Source, State};
use crate::theme::{self, Palette};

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

const ROW: f32 = 22.0;

pub struct Browser {
    search: String,
    /// Only Performances in this Main Category (an index into
    /// `MAIN_CATEGORY`), as the MODX's Category Search shows them.
    category: Option<usize>,
    /// The slot or file picked.
    slot: Option<Slot>,
    file: Option<PathBuf>,
    ask: Option<Ask>,
    /// The Preset banks to list. The MODX has 16 unless a firmware adds
    /// more, which show once read.
    presets: u8,
    /// Names given to banks and Libraries.
    labels: Labels,
    /// The bank or Library being renamed, by key, and the name so far.
    renaming: Option<(String, String)>,
}

impl Browser {
    /// A Library's name as listed: the one given here, else its Live
    /// Set's, else its number.
    pub fn library_title(&self, state: &State, number: u8) -> String {
        let default = state
            .live_sets
            .banks
            .get(&modx_sysex::liveset::Bank::Library(number))
            .map(|s| s.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Library {number}"));
        self.labels.get(&Labels::library_key(number), default)
    }

    /// Starts a search, as if typed: `text` and a Main Category by name.
    pub fn search_for(&mut self, text: &str, category: Option<&str>) {
        self.search = text.into();
        self.category = category.and_then(|c| {
            modx_sysex::values::MAIN_CATEGORY
                .iter()
                .position(|m| m.eq_ignore_ascii_case(c))
        });
    }
}

impl Default for Browser {
    fn default() -> Self {
        Browser {
            search: String::new(),
            category: None,
            slot: None,
            file: None,
            ask: None,
            presets: 16,
            labels: Labels::load(),
            renaming: None,
        }
    }
}

impl Browser {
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

    /// Asks where to store the Performance being played.
    pub fn store_playing(&mut self, state: &State) {
        let playing = state
            .performance
            .as_ref()
            .map(|p| p.name.trim_end().to_string())
            .unwrap_or_default();
        let (bank, number) = match self.slot {
            Some(Slot::User(b, n)) => (b, n),
            _ => first_empty(state).unwrap_or((1, 1)),
        };
        self.ask = Some(Ask::Store {
            from: Source::Edit,
            what: format!("\"{playing}\", the Performance being played,"),
            bank,
            number,
            name: playing,
        });
    }

    /// The tree, filling `ui`.
    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("Search Performances")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Category").color(pal.dim));
            let cats = modx_sysex::values::MAIN_CATEGORY;
            egui::ComboBox::from_id_salt("browser-category")
                .width(ui.available_width() - 8.0)
                .selected_text(
                    self.category
                        .and_then(|c| cats.get(c).copied())
                        .unwrap_or("Any"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.category, None, "Any");
                    for (i, c) in cats.iter().enumerate() {
                        ui.selectable_value(&mut self.category, Some(i), *c);
                    }
                })
                .response
                .on_hover_text(
                    "The first Part's Main Category, as the MODX's Category Search uses",
                );
        });
        ui.add_space(6.0);
        if let Some((b, n)) = state.reading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(format!("Reading {} · {n} of 128", self.labels.bank(b)))
                        .color(pal.dim),
                );
                if ui.small_button("Stop").clicked() {
                    send(Command::Stop);
                }
            });
        }
        egui::Frame::NONE
            .fill(pal.view)
            .stroke(egui::Stroke::new(1.0_f32, pal.line))
            .corner_radius(3.0)
            .inner_margin(egui::Margin::symmetric(4, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.search.trim().is_empty() && self.category.is_none() {
                            self.tree(ui, state, send, pal);
                        } else {
                            self.results(ui, state, send, pal);
                        }
                    });
            });
        self.asking(ui.ctx(), state, send, pal);
    }

    fn tree(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        let presets: Vec<Bank> = (1..=Bank::PRESETS)
            .filter(|&b| b <= self.presets || state.banks.count(Bank::Preset(b)).1 > 0)
            .map(Bank::Preset)
            .collect();
        let libraries: Vec<Bank> = (1..=Bank::LIBRARIES).map(Bank::Library).collect();
        let users: Vec<Bank> = (1..=Bank::USERS).map(Bank::User).collect();
        // The group holding what's playing starts open.
        let playing = state.chosen.and_then(Bank::of).map(|b| b.0);
        for (name, banks) in [
            ("Presets", presets),
            ("Libraries", libraries),
            ("User", users),
        ] {
            let open =
                banks.iter().any(|b| Some(*b) == playing) || (name == "User" && playing.is_none());
            egui::CollapsingHeader::new(RichText::new(name).strong().color(pal.text))
                .id_salt(("group", name))
                .default_open(open)
                .show(ui, |ui| {
                    if name == "Libraries" {
                        // 8 Libraries, each of 5 banks, as the MODX has them.
                        for (i, five) in banks.chunks(LIBRARY_BANKS as usize).enumerate() {
                            self.library(ui, i as u8 + 1, five, state, send, pal);
                        }
                    } else {
                        for bank in banks {
                            self.bank(ui, bank, state, send, pal);
                        }
                    }
                });
        }
        egui::CollapsingHeader::new(RichText::new("Files").strong().color(pal.text))
            .id_salt("group-files")
            .show(ui, |ui| self.files(ui, state, send, pal));
    }

    /// One Library: its banks, and how many Performances were found in it.
    fn library(
        &mut self,
        ui: &mut Ui,
        number: u8,
        banks: &[Bank],
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let (read, filled) = banks.iter().fold((0, 0), |(r, f), b| {
            let (br, bf) = state.banks.count(*b);
            (r + br, f + bf)
        });
        let playing = state
            .chosen
            .and_then(Bank::of)
            .is_some_and(|(b, _)| banks.contains(&b));
        let id = ui.make_persistent_id(("library", number));
        let key = Labels::library_key(number);
        let mut cs =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, playing);
        let header = cs.show_header(ui, |ui| {
            // A Library's Live Set carries its name.
            let default = state
                .live_sets
                .banks
                .get(&modx_sysex::liveset::Bank::Library(number))
                .map(|s| s.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("Library {number}"));
            let r = self.head_label(ui, &key, default, pal);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                let count = if read == 0 {
                    "–".to_string()
                } else {
                    filled.to_string()
                };
                ui.label(RichText::new(count).color(pal.dim));
            });
            r
        });
        let (_, head, _) = header.body(|ui| {
            for bank in banks {
                self.bank(ui, *bank, state, send, pal);
            }
        });
        if let Some(label) = head.inner {
            if label.clicked() {
                cs = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    id,
                    false,
                );
                cs.toggle(ui);
                cs.store(ui.ctx());
            }
            let label = if self.labels.given(&key).is_some() {
                label.on_hover_text(format!("Library {number}"))
            } else {
                label
            };
            label.context_menu(|ui| {
                if ui.button("Rename…").clicked() {
                    self.renaming = Some((key.clone(), self.labels.get(&key, String::new())));
                    ui.close_menu();
                }
            });
        }
    }

    /// A bank's or Library's name in the tree, or the box renaming it.
    /// `None` while it's being renamed.
    fn head_label(
        &mut self,
        ui: &mut Ui,
        key: &str,
        default: String,
        pal: &Palette,
    ) -> Option<egui::Response> {
        if let Some((k, text)) = &mut self.renaming {
            if k == key {
                let r = ui.add(
                    egui::TextEdit::singleline(text)
                        .hint_text(default.as_str())
                        .desired_width(140.0),
                );
                r.request_focus();
                let (enter, escape) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::Enter),
                        i.key_pressed(egui::Key::Escape),
                    )
                });
                if escape {
                    self.renaming = None;
                } else if enter || r.lost_focus() || r.clicked_elsewhere() {
                    let text = text.clone();
                    self.labels.set(key, &text);
                    self.labels.save();
                    self.renaming = None;
                }
                return None;
            }
        }
        let name = self.labels.get(key, default);
        Some(
            ui.add(
                egui::Label::new(RichText::new(name).color(pal.text))
                    .sense(egui::Sense::click())
                    .selectable(false),
            ),
        )
    }

    fn bank(
        &mut self,
        ui: &mut Ui,
        bank: Bank,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let (read, filled) = state.banks.count(bank);
        let free = state.port.is_some() && !state.busy && state.reading.is_none();
        let count = match (state.reading, read) {
            (Some((b, n)), _) if b == bank => format!("{n}/128"),
            (_, 0) => "–".to_string(),
            _ => filled.to_string(),
        };
        let id = ui.make_persistent_id(("bank", bank.name()));
        let cs = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            id,
            state
                .chosen
                .and_then(Bank::of)
                .is_some_and(|(b, _)| b == bank),
        );
        let key = bank.key();
        let header = cs.show_header(ui, |ui| {
            // Within its Library, a Library bank is just Bank 1..5.
            let default = match bank {
                Bank::Library(b) => {
                    format!("Bank {}", modx_sysex::performance::library_bank(b).1)
                }
                _ => bank.name(),
            };
            let r = self.head_label(ui, &key, default, pal);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(count).color(pal.dim));
            });
            r
        });
        let (_, head, _) = header.body(|ui| {
            if read < 128 && state.reading.map(|r| r.0) != Some(bank) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Names not read yet").color(pal.dim));
                    if ui
                        .add_enabled(free, egui::Button::new("Read"))
                        .on_hover_text("Reads each slot's name from the MODX; nothing is changed")
                        .clicked()
                    {
                        send(Command::ReadBank { bank, again: false });
                    }
                });
            }
            for n in 1..=128u8 {
                let entry = state.banks.get(bank, n);
                // Empty Preset and Library slots aren't worth a row.
                let skip = match entry {
                    Entry::Unread => true,
                    Entry::Empty => !matches!(bank, Bank::User(_)),
                    Entry::Filled { .. } => false,
                };
                if !skip {
                    self.slot_row(ui, bank.slot(n), n.to_string(), entry, state, send, pal);
                }
            }
        });
        let Some(label) = head.inner else {
            return;
        };
        if label.clicked() {
            let mut cs = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                false,
            );
            cs.toggle(ui);
            cs.store(ui.ctx());
        }
        let label = if self.labels.given(&key).is_some() || matches!(bank, Bank::Library(_)) {
            label.on_hover_text(bank.name())
        } else {
            label
        };
        // Opening a bank doesn't read it: Read, or the menu here, does.
        label.context_menu(|ui| {
            let text = if read == 128 {
                "Read the names again"
            } else {
                "Read the names"
            };
            if ui.add_enabled(free, egui::Button::new(text)).clicked() {
                send(Command::ReadBank {
                    bank,
                    again: read == 128,
                });
                ui.close_menu();
            }
            if ui.button("Rename…").clicked() {
                self.renaming = Some((key.clone(), self.labels.get(&key, String::new())));
                ui.close_menu();
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn slot_row(
        &mut self,
        ui: &mut Ui,
        slot: Slot,
        label: String,
        entry: &Entry,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let picked = self.slot == Some(slot);
        let playing = state.chosen == Some(slot);
        let (rect, r) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
        let fill = if picked {
            pal.accent
        } else if r.hovered() {
            pal.hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 2.0, fill);
        let text = if picked { pal.on_accent } else { pal.text };
        let dim = if picked { pal.on_accent } else { pal.dim };
        let font = egui::TextStyle::Body.resolve(ui.style());
        if playing {
            let x = rect.left() + 4.0;
            let y = rect.center().y;
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x, y - 5.0),
                    egui::pos2(x + 7.0, y),
                    egui::pos2(x, y + 5.0),
                ],
                if picked { pal.on_accent } else { pal.accent },
                egui::Stroke::NONE,
            ));
        }
        let shown = ui.painter().text(
            rect.left_center() + egui::vec2(14.0, 0.0),
            egui::Align2::LEFT_CENTER,
            &label,
            font.clone(),
            dim,
        );
        // Long labels ("LIB7-1:12") push the name along rather than under it.
        let name_x = (rect.left() + 56.0).max(shown.right() + 8.0);
        let (name, color) = match entry {
            Entry::Filled { name, .. } => (name.trim_end().to_string(), text),
            Entry::Empty => ("(empty)".to_string(), dim),
            Entry::Unread => ("·".to_string(), dim),
        };
        let galley = egui::WidgetText::from(RichText::new(name).color(color)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (rect.right() - name_x - 8.0).max(10.0),
            egui::TextStyle::Body,
        );
        ui.painter().galley(
            egui::pos2(name_x, rect.center().y - galley.size().y / 2.0),
            galley,
            text,
        );
        let r = match entry {
            Entry::Filled {
                category, parts, ..
            } => r.on_hover_text(format!(
                "{slot} · {category} · {parts} Parts\nDouble-click to play it"
            )),
            _ => r,
        };
        let free = state.port.is_some() && !state.busy && state.reading.is_none();
        let filled = matches!(entry, Entry::Filled { .. });
        if r.clicked() {
            self.slot = Some(slot);
            self.file = None;
        }
        if r.double_clicked() && filled && free {
            send(Command::Choose(slot));
        }
        r.context_menu(|ui| {
            self.slot = Some(slot);
            if ui
                .add_enabled(free && filled, egui::Button::new("Play on the MODX"))
                .clicked()
            {
                send(Command::Choose(slot));
                ui.close_menu();
            }
            if ui
                .add_enabled(free && filled, egui::Button::new("Save to a file"))
                .on_hover_text("Reads it from the MODX into the Performances folder")
                .clicked()
            {
                send(Command::Save(slot));
                ui.close_menu();
            }
            if let Slot::User(..) = slot {
                if ui
                    .add_enabled(free, egui::Button::new("Store the one playing here…"))
                    .clicked()
                {
                    self.store_playing(state);
                    ui.close_menu();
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
    ) {
        let main = self
            .category
            .and_then(|c| modx_sysex::values::MAIN_CATEGORY.get(c).copied());
        let found: Vec<(Bank, u8, Entry)> = state
            .banks
            .search(self.search.trim())
            .into_iter()
            .filter(|(_, _, e)| match (main, e) {
                (None, _) => true,
                (Some(m), Entry::Filled { category, .. }) => {
                    category == m || category.starts_with(&format!("{m} /"))
                }
                _ => false,
            })
            .map(|(b, n, e)| (b, n, e.clone()))
            .collect();
        ui.label(
            RichText::new(format!("{} found in the banks read so far", found.len())).color(pal.dim),
        );
        // Banks never read can't be searched: offer to read them all.
        let unread: Vec<Bank> = (1..=Bank::PRESETS)
            .map(Bank::Preset)
            .chain((1..=Bank::USERS).map(Bank::User))
            .chain((1..=Bank::LIBRARIES).map(Bank::Library))
            .filter(|&b| state.banks.count(b).0 < 128)
            .collect();
        let free = state.port.is_some() && !state.busy && state.reading.is_none();
        if !unread.is_empty() && state.reading.is_none() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} banks not read yet", unread.len())).color(pal.dim),
                );
                if ui
                    .add_enabled(free, egui::Button::new("Read them"))
                    .on_hover_text(
                        "Reads every slot's name and category from the MODX, bank after bank; \
                         nothing is changed. Stop halts it.",
                    )
                    .clicked()
                {
                    send(Command::ReadBanks(unread));
                }
            });
        }
        for (bank, n, entry) in found {
            self.slot_row(
                ui,
                bank.slot(n),
                bank.slot(n).to_string(),
                &entry,
                state,
                send,
                pal,
            );
        }
    }

    fn files(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        let free = state.port.is_some() && !state.busy && state.reading.is_none();
        ui.horizontal(|ui| {
            if ui.small_button("Add a file…").clicked() {
                send(Command::Import { midi: false });
            }
            if ui.small_button("Look again").clicked() {
                send(Command::Rescan);
            }
        });
        if state.files.is_empty() {
            ui.label(RichText::new("No Performance files yet.").color(pal.dim));
        }
        for f in state.files.iter() {
            let picked = self.file.as_ref() == Some(&f.path);
            let r = ui
                .add(egui::SelectableLabel::new(
                    picked,
                    f.summary.name.trim_end(),
                ))
                .on_hover_text(format!(
                    "{} Parts · {}\nDouble-click to play it on the MODX",
                    f.summary.parts.len(),
                    crate::library::short(&f.path)
                ));
            let ask_play = |this: &mut Self| {
                this.ask = Some(Ask::Play {
                    path: f.path.clone(),
                    name: f.summary.name.trim_end().to_string(),
                });
            };
            if r.clicked() {
                self.file = Some(f.path.clone());
                self.slot = None;
            }
            if r.double_clicked() && free {
                ask_play(self);
            }
            r.context_menu(|ui| {
                if ui
                    .add_enabled(free, egui::Button::new("Play on the MODX…"))
                    .clicked()
                {
                    ask_play(self);
                    ui.close_menu();
                }
                if ui
                    .add_enabled(free, egui::Button::new("Store in a User slot…"))
                    .clicked()
                {
                    let (bank, number) = first_empty(state).unwrap_or((1, 1));
                    self.ask = Some(Ask::Store {
                        from: Source::File(f.path.clone()),
                        what: format!("\"{}\" from its file", f.summary.name.trim_end()),
                        bank,
                        number,
                        name: f.summary.name.trim_end().to_string(),
                    });
                    ui.close_menu();
                }
            });
        }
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
        let modal = egui::Modal::new(egui::Id::new("browser-ask")).show(ctx, |ui| {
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

/// The first User slot known to be empty.
fn first_empty(state: &State) -> Option<(u8, u8)> {
    (1..=Bank::USERS).find_map(|b| {
        (1..=128u8)
            .find(|&n| matches!(state.banks.get(Bank::User(b), n), Entry::Empty))
            .map(|n| (b, n))
    })
}
