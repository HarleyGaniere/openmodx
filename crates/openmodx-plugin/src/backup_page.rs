//! Back up and restore: every Performance in the User (and Library) banks
//! saved as `.syx` files in a folder of its own, a backup's User banks put
//! back, and `.syx` files imported into User slots in a row. Writing to
//! the MODX asks first, and what each slot held is saved before it's
//! written over.

use std::path::PathBuf;

use modx_sysex::performance::Slot;
use nih_plug_egui::egui::{self, RichText, Ui};

use crate::library::{short, Bank, Entry};
use crate::modx::{backup_contents, backups, Command, State};
use crate::theme::Palette;

/// What's waiting for a yes.
enum Ask {
    Restore(PathBuf, Vec<(Slot, PathBuf)>),
    Import(Vec<(Slot, PathBuf)>),
}

pub struct BackupPage {
    users: [bool; 5],
    libraries: bool,
    /// The backup picked to restore.
    chosen: Option<PathBuf>,
    /// Where imported files go: a User bank and the first slot.
    bank: u8,
    first: u8,
    ask: Option<Ask>,
    note: Option<String>,
}

impl Default for BackupPage {
    fn default() -> Self {
        BackupPage {
            users: [true; 5],
            libraries: false,
            chosen: None,
            bank: 1,
            first: 1,
            ask: None,
            note: None,
        }
    }
}

impl BackupPage {
    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        let free = state.port.is_some() && !state.busy && state.reading.is_none();
        let working = state.reading.is_some() || state.busy;

        ui.label(RichText::new("Back up").strong().color(pal.text));
        ui.label(
            RichText::new(
                "Saves every Performance in the banks ticked as a .syx file, in a new folder in \
                 the Backups folder. It reads the MODX only: nothing on it changes.",
            )
            .color(pal.dim),
        );
        ui.horizontal(|ui| {
            for (i, on) in self.users.iter_mut().enumerate() {
                ui.checkbox(on, format!("User {}", i + 1));
            }
            ui.checkbox(&mut self.libraries, "The Libraries")
                .on_hover_text(
                    "Their Performances are saved too, but can't be put back over MIDI: \
                     load the Library's file on the MODX instead",
                );
        });
        let mut banks: Vec<Bank> = (1..=5u8)
            .filter(|b| self.users[*b as usize - 1])
            .map(Bank::User)
            .collect();
        if self.libraries {
            banks.extend((1..=40u8).map(Bank::Library));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(free && !banks.is_empty(), egui::Button::new("Back up"))
                .on_hover_text("The MODX shows a pop-up while it answers, for each Performance")
                .clicked()
            {
                send(Command::BackUp(banks.clone()));
            }
            if working && ui.button("Stop").clicked() {
                send(Command::Stop);
            }
            if let Some(d) = &state.doing {
                ui.spinner();
                ui.label(RichText::new(d).color(pal.dim));
            }
        });

        ui.add_space(12.0);
        ui.label(RichText::new("Restore").strong().color(pal.text));
        let all = backups(&state.folders);
        if all.is_empty() {
            ui.label(RichText::new("No backups yet.").color(pal.dim));
        } else {
            if self.chosen.as_ref().is_none_or(|c| !all.contains(c)) {
                self.chosen = all.first().cloned();
            }
            let label = |p: &PathBuf| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("backup-chosen")
                    .width(260.0)
                    .selected_text(self.chosen.as_ref().map(label).unwrap_or_default())
                    .show_ui(ui, |ui| {
                        for b in &all {
                            ui.selectable_value(&mut self.chosen, Some(b.clone()), label(b));
                        }
                    });
                if let Some(dir) = &self.chosen {
                    let todo = backup_contents(dir);
                    ui.label(
                        RichText::new(format!("{} User Performances", todo.len())).color(pal.dim),
                    );
                    if ui
                        .add_enabled(free && !todo.is_empty(), egui::Button::new("Restore…"))
                        .clicked()
                    {
                        self.ask = Some(Ask::Restore(dir.clone(), todo));
                    }
                }
            });
        }

        ui.add_space(12.0);
        ui.label(RichText::new("Import").strong().color(pal.text));
        ui.label(
            RichText::new(
                "Stores .syx Performance files in User slots one after another, from the slot \
                 chosen.",
            )
            .color(pal.dim),
        );
        ui.horizontal(|ui| {
            ui.label(RichText::new("From").color(pal.dim));
            egui::ComboBox::from_id_salt("import-bank")
                .selected_text(format!("User {}", self.bank))
                .show_ui(ui, |ui| {
                    for b in 1..=5 {
                        ui.selectable_value(&mut self.bank, b, format!("User {b}"));
                    }
                });
            let mut first = self.first as u32;
            ui.add(
                egui::DragValue::new(&mut first)
                    .range(1..=128)
                    .prefix("number "),
            );
            self.first = first as u8;
            if ui
                .add_enabled(free, egui::Button::new("Choose files…"))
                .clicked()
            {
                match crate::desktop::choose_many(
                    "Import Performances",
                    "Performance files",
                    &["syx"],
                ) {
                    Ok(mut files) if !files.is_empty() => {
                        files.sort();
                        let room = 129 - self.first as usize;
                        if files.len() > room {
                            self.note = Some(format!(
                                "Only {room} slots from User {} number {}: the first {room} \
                                 files are taken.",
                                self.bank, self.first
                            ));
                            files.truncate(room);
                        } else {
                            self.note = None;
                        }
                        let todo = files
                            .into_iter()
                            .enumerate()
                            .map(|(i, f)| (Slot::User(self.bank, self.first + i as u8), f))
                            .collect();
                        self.ask = Some(Ask::Import(todo));
                    }
                    Ok(_) => {}
                    Err(e) => self.note = Some(e),
                }
            }
        });
        if let Some(n) = &self.note {
            ui.label(RichText::new(n).color(crate::theme::NEUTRAL));
        }
        if let Some(d) = &state.done {
            ui.add_space(6.0);
            ui.label(RichText::new(d).color(pal.dim));
        }
        self.asking(ui.ctx(), state, send, pal);
    }

    /// Asks before writing to User slots, naming the ones that hold
    /// something now.
    fn asking(
        &mut self,
        ctx: &egui::Context,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let Some(ask) = &self.ask else {
            return;
        };
        let (title, todo) = match ask {
            Ask::Restore(dir, todo) => (format!("Restore {}?", short(dir)), todo),
            Ask::Import(todo) => (format!("Import {} files?", todo.len()), todo),
        };
        let filled: Vec<String> = todo
            .iter()
            .filter_map(|(slot, _)| {
                let (bank, n) = Bank::of(*slot)?;
                match state.banks.get(bank, n) {
                    Entry::Filled { name, .. } => Some(format!("{slot} {}", name.trim_end())),
                    _ => None,
                }
            })
            .collect();
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("backup-ask")).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.label(RichText::new(title).size(17.0).color(pal.text));
            ui.add_space(6.0);
            let (lo, hi) = (todo.first().map(|t| t.0), todo.last().map(|t| t.0));
            if let (Some(lo), Some(hi)) = (lo, hi) {
                ui.label(format!(
                    "{} Performances go into the User slots from {lo} to {hi}, over what's there.",
                    todo.len()
                ));
            }
            ui.label(
                RichText::new("What each slot holds now is saved in the Backups folder first.")
                    .color(pal.dim),
            );
            if !filled.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("{} of them hold a Performance now:", filled.len()))
                        .color(crate::theme::NEUTRAL),
                );
                egui::ScrollArea::vertical()
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for f in &filled {
                            ui.label(RichText::new(f).color(pal.dim));
                        }
                    });
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Write them").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            if let (true, Some(ask)) = (yes, self.ask.take()) {
                let todo = match ask {
                    Ask::Restore(_, t) | Ask::Import(t) => t,
                };
                send(Command::StoreMany(todo));
            }
            self.ask = None;
        }
    }
}
