//! The Live Sets page: the MODX's Live Set banks, their 16 pages of 16
//! slots, and for the User banks, changing them.
//!
//! Changes are drafted here and only reach the MODX with Send, after
//! asking; what the bank held is saved in the Backups folder first. The
//! Preset and Library banks can only be looked at and played.

use modx_sysex::liveset::{Bank, LiveSet, LiveSlot};
use modx_sysex::performance::Slot;
use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::library::{self, Entry};
use crate::modx::{Command, State};
use crate::theme::{self, Palette};

/// The slot colours as drawn here, 0..15. The MODX's own names for them
/// aren't known yet, so they go by number.
const COLORS: [Color32; 16] = [
    Color32::from_rgb(110, 110, 110),
    Color32::from_rgb(218, 68, 83),
    Color32::from_rgb(233, 100, 140),
    Color32::from_rgb(155, 89, 182),
    Color32::from_rgb(61, 174, 233),
    Color32::from_rgb(29, 153, 243),
    Color32::from_rgb(26, 188, 156),
    Color32::from_rgb(39, 174, 96),
    Color32::from_rgb(140, 200, 60),
    Color32::from_rgb(246, 199, 66),
    Color32::from_rgb(243, 156, 18),
    Color32::from_rgb(230, 120, 60),
    Color32::from_rgb(160, 110, 70),
    Color32::from_rgb(120, 140, 220),
    Color32::from_rgb(200, 200, 200),
    Color32::from_rgb(90, 200, 230),
];

/// What a slot dragged onto another carries.
#[derive(Clone, Copy)]
struct DragSlot(u8);

pub struct LiveSetsPage {
    bank: Bank,
    page: u8,
    picked: Option<u8>,
    /// Changes to a User bank not sent yet.
    draft: Option<(Bank, LiveSet)>,
    sending: bool,
    /// Choosing a Performance for the picked slot.
    choosing: bool,
    search: String,
}

impl Default for LiveSetsPage {
    fn default() -> Self {
        LiveSetsPage {
            bank: Bank::User(1),
            page: 0,
            picked: None,
            draft: None,
            sending: false,
            choosing: false,
            search: String::new(),
        }
    }
}

impl LiveSetsPage {
    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        let free = state.port.is_some() && !state.busy && state.live_busy.is_none();
        egui::SidePanel::left("live-banks")
            .resizable(true)
            .default_width(210.0)
            .width_range(170.0..=360.0)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                right: 12,
                ..Default::default()
            }))
            .show_inside(ui, |ui| self.banks(ui, state, send, pal, free));

        let read = state.live_sets.banks.get(&self.bank).cloned();
        let Some(read) = read else {
            ui.add_space(8.0);
            ui.heading(self.bank.name());
            ui.add_space(6.0);
            if state.live_busy == Some(self.bank) {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Reading…").color(pal.dim));
                });
            } else {
                ui.label(
                    RichText::new(
                        "Not read from the MODX yet. Read it, or Read all for every bank \
                         (about 10 seconds); reading changes nothing.",
                    )
                    .color(pal.dim),
                );
                if ui.add_enabled(free, egui::Button::new("Read it")).clicked() {
                    send(Command::ReadLiveSets(Some(self.bank)));
                }
            }
            return;
        };
        let writable = self.bank.writable();
        // A draft is for one bank; a new read of it under the draft stays.
        if self
            .draft
            .as_ref()
            .is_some_and(|(b, d)| *b == self.bank && *d == read)
        {
            self.draft = None;
        }
        let mut set = match &self.draft {
            Some((b, d)) if *b == self.bank => d.clone(),
            _ => read.clone(),
        };
        let before = set.clone();

        // The bank's name and what can be done with it.
        ui.horizontal(|ui| {
            if writable {
                ui.add(
                    egui::TextEdit::singleline(&mut set.name)
                        .font(egui::TextStyle::Heading)
                        .char_limit(20)
                        .desired_width(260.0)
                        .hint_text(self.bank.name()),
                );
            } else {
                ui.heading(&set.name);
            }
            ui.label(RichText::new(self.bank.name()).color(pal.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(free, egui::Button::new("Read again"))
                    .on_hover_text("Reads this bank from the MODX; nothing is changed")
                    .clicked()
                {
                    send(Command::ReadLiveSets(Some(self.bank)));
                }
                if ui.button("Save to a file").clicked() {
                    let folders = &state.folders;
                    let _ = folders.make();
                    let path = library::Folders::new_file(
                        &folders.performances(),
                        &format!("Live Set {}", set.name),
                        "syx",
                    );
                    let _ = std::fs::write(&path, crate::livesets::syx(&set));
                }
            });
        });
        ui.label(
            RichText::new(if writable {
                "Click a slot to change it, drag it onto another to swap them, double-click to play it."
            } else {
                "Preset and Library Live Sets can't be changed on the MODX. Double-click a slot to play it."
            })
            .color(pal.dim),
        );
        if self.draft.as_ref().is_some_and(|(b, _)| *b == self.bank) || set != read {
            self.drafting(ui, state, send, pal, &read, &set, free);
        }
        ui.add_space(6.0);

        egui::SidePanel::left("live-pages")
            .resizable(false)
            .exact_width(180.0)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                right: 10,
                ..Default::default()
            }))
            .show_inside(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("live-pages")
                    .show(ui, |ui| {
                        for p in 0..16u8 {
                            let name = &set.pages[p as usize];
                            let text = format!("{:>2}  {}", p + 1, name);
                            if list_row(ui, self.page == p, text).clicked() {
                                self.page = p;
                                self.picked = None;
                            }
                        }
                    });
            });

        egui::ScrollArea::vertical()
            .id_salt("live-slots")
            .show(ui, |ui| {
                if writable {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Page name").color(pal.dim));
                        ui.add(
                            egui::TextEdit::singleline(&mut set.pages[self.page as usize])
                                .char_limit(20)
                                .desired_width(220.0),
                        );
                    });
                    ui.add_space(4.0);
                }
                self.grid(ui, state, send, pal, &mut set, writable);
                ui.add_space(10.0);
                if let Some(n) = self.picked {
                    self.slot_editor(ui, state, send, pal, &mut set, n, writable);
                }
            });

        if writable && set != before {
            self.draft = Some((self.bank, set));
        }
    }

    fn banks(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        free: bool,
    ) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Live Set banks").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(free, egui::Button::new("Read all"))
                    .on_hover_text("Reads every Live Set bank from the MODX; nothing is changed")
                    .clicked()
                {
                    send(Command::ReadLiveSets(None));
                }
            });
        });
        if let Some(b) = state.live_busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(format!("Reading {}…", b.name())).color(pal.dim));
            });
        }
        ui.add_space(4.0);
        let sets = &state.live_sets;
        egui::ScrollArea::vertical()
            .id_salt("live-banks")
            .show(ui, |ui| {
                for (group, banks) in [
                    ("Preset", vec![Bank::Preset]),
                    ("User", (1..=8).map(Bank::User).collect::<Vec<_>>()),
                    ("Libraries", (1..=8).map(Bank::Library).collect()),
                ] {
                    ui.add_space(4.0);
                    ui.label(RichText::new(group).small().strong().color(pal.dim));
                    for bank in banks {
                        if sets.missing.contains(&bank) {
                            continue;
                        }
                        let name = sets
                            .banks
                            .get(&bank)
                            .map(|s| s.name.clone())
                            .filter(|n| !n.is_empty());
                        let drafted = self.draft.as_ref().is_some_and(|(b, _)| *b == bank);
                        let text = match (&name, bank) {
                            (Some(n), Bank::User(u)) if *n != format!("User {u}") => {
                                format!("{n}  ·  {}", bank.name())
                            }
                            (Some(n), Bank::Library(_)) => format!("{n}  ·  {}", bank.name()),
                            (Some(n), _) => n.clone(),
                            (None, _) => format!("{}  (not read)", bank.name()),
                        };
                        let text = if drafted {
                            format!("{text}  •")
                        } else {
                            text
                        };
                        let r = list_row(ui, self.bank == bank, text);
                        if r.clicked() {
                            self.bank = bank;
                            self.picked = None;
                            self.choosing = false;
                        }
                    }
                }
            });
    }

    fn grid(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        set: &mut LiveSet,
        writable: bool,
    ) {
        let gap = 8.0;
        let w = ((ui.available_width() - gap * 3.0) / 4.0).max(90.0);
        let h = 64.0;
        let mut swap = None;
        for row in 0..4u8 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for col in 0..4u8 {
                    let n = row * 4 + col;
                    let slot = set.slot(self.page, n).clone();
                    let (rect, r) =
                        ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click_and_drag());
                    let picked = self.picked == Some(n);
                    let used = slot.used();
                    let color = COLORS[slot.color() as usize % 16];
                    let fill = if used {
                        color.gamma_multiply(if pal.dark { 0.35 } else { 0.25 })
                    } else {
                        pal.view
                    };
                    let p = ui.painter();
                    p.rect_filled(rect, 4.0, fill);
                    p.rect_stroke(
                        rect,
                        4.0,
                        if picked {
                            egui::Stroke::new(2.0_f32, pal.accent)
                        } else if r.hovered() {
                            egui::Stroke::new(1.0_f32, pal.text)
                        } else {
                            egui::Stroke::new(1.0_f32, pal.line)
                        },
                        egui::StrokeKind::Inside,
                    );
                    if used {
                        let bar = egui::Rect::from_min_size(rect.min, egui::vec2(5.0, h));
                        p.rect_filled(bar, 4.0, color);
                    }
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let small = egui::TextStyle::Small.resolve(ui.style());
                    let title = title(&slot, state);
                    let galley =
                        p.layout(title, font, if used { pal.text } else { pal.dim }, w - 18.0);
                    p.galley(rect.min + egui::vec2(11.0, 6.0), galley, pal.text);
                    let under = match slot.performance() {
                        Some(perf) => format!("{perf} · vol {}", slot.volume()),
                        None => format!("{}", n + 1),
                    };
                    p.text(
                        egui::pos2(rect.left() + 11.0, rect.bottom() - 6.0),
                        egui::Align2::LEFT_BOTTOM,
                        under,
                        small,
                        pal.dim,
                    );
                    if r.clicked() {
                        self.picked = Some(n);
                        self.choosing = false;
                    }
                    if r.double_clicked() {
                        if let Some(perf) = slot.performance() {
                            send(Command::Choose(perf));
                        }
                    }
                    if writable {
                        r.dnd_set_drag_payload(DragSlot(n));
                        if let Some(from) = r.dnd_release_payload::<DragSlot>() {
                            if from.0 != n {
                                swap = Some((from.0, n));
                            }
                        }
                        if r.dnd_hover_payload::<DragSlot>().is_some() {
                            ui.painter().rect_stroke(
                                rect,
                                4.0,
                                egui::Stroke::new(2.0_f32, pal.accent),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                    let tip = match slot.performance() {
                        Some(perf) => format!(
                            "Slot {} · {perf} · colour {}\nDouble-click to play it",
                            n + 1,
                            slot.color()
                        ),
                        None => format!("Slot {}: empty", n + 1),
                    };
                    r.on_hover_text(tip);
                }
            });
            ui.add_space(gap);
        }
        if let Some((a, b)) = swap {
            let x = set.slot(self.page, a).clone();
            let y = set.slot(self.page, b).clone();
            *set.slot_mut(self.page, a) = y;
            *set.slot_mut(self.page, b) = x;
            self.picked = Some(b);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn slot_editor(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        set: &mut LiveSet,
        n: u8,
        writable: bool,
    ) {
        let page = self.page;
        egui::Frame::NONE
            .fill(pal.view)
            .stroke(egui::Stroke::new(1.0_f32, pal.line))
            .corner_radius(3.0)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let slot = set.slot_mut(page, n);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Page {} · slot {}", page + 1, n + 1)).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(perf) = slot.performance() {
                            if ui.button("Play it").clicked() {
                                send(Command::Choose(perf));
                            }
                        }
                    });
                });
                ui.add_space(6.0);
                if !writable {
                    ui.label(format!("Name: {}", title(slot, state)));
                    ui.label(format!(
                        "Performance: {}",
                        slot.performance()
                            .map_or("none".into(), |p| perf_text(p, state))
                    ));
                    ui.label(format!(
                        "Volume: {} · colour {}",
                        slot.volume(),
                        slot.color()
                    ));
                    return;
                }
                let row = |ui: &mut Ui, label: &str, add: &mut dyn FnMut(&mut Ui)| {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [110.0, 22.0],
                            egui::Label::new(RichText::new(label).color(pal.dim)),
                        );
                        add(ui);
                    });
                };
                let mut name = slot.name();
                let hint = slot
                    .performance()
                    .and_then(|p| perf_name(p, state))
                    .unwrap_or_default();
                row(ui, "Name", &mut |ui| {
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut name)
                                .char_limit(20)
                                .desired_width(240.0)
                                .hint_text(hint.as_str()),
                        )
                        .on_hover_text("Left empty, the slot shows its Performance's name")
                        .changed()
                    {
                        slot.set_name(&name);
                    }
                });
                row(ui, "Performance", &mut |ui| {
                    ui.label(
                        slot.performance()
                            .map_or("none".into(), |p| perf_text(p, state)),
                    );
                    if ui.button("Choose…").clicked() {
                        self.choosing = !self.choosing;
                    }
                    if let Some(playing) = state.chosen {
                        if ui
                            .button("The one playing")
                            .on_hover_text(format!("{} ({playing})", perf_text(playing, state)))
                            .clicked()
                        {
                            slot.set_performance(Some(playing));
                        }
                    }
                    if slot.used() && ui.button("Empty the slot").clicked() {
                        slot.set_performance(None);
                    }
                });
                if !slot.used() {
                    return;
                }
                row(ui, "Volume", &mut |ui| {
                    let mut v = slot.volume();
                    ui.spacing_mut().slider_width = 240.0;
                    ui.visuals_mut().widgets.inactive.bg_fill = pal.line;
                    if ui
                        .add(egui::Slider::new(&mut v, 0..=127).trailing_fill(true))
                        .changed()
                    {
                        slot.set_volume(v);
                    }
                });
                row(ui, "Colour", &mut |ui| {
                    for (c, color) in COLORS.iter().enumerate() {
                        let (rect, r) =
                            ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                        ui.painter().rect_filled(rect, 3.0, *color);
                        if slot.color() as usize == c {
                            ui.painter().rect_stroke(
                                rect.expand(2.0),
                                3.0,
                                egui::Stroke::new(2.0_f32, pal.text),
                                egui::StrokeKind::Outside,
                            );
                        }
                        if r.on_hover_text(format!("Colour {c}")).clicked() {
                            slot.set_color(c as u8);
                        }
                    }
                });
            });
        if self.choosing && writable {
            self.chooser(ui, state, pal, set, n);
        }
    }

    /// Picks a Performance for slot `n` from the banks read on the
    /// Performance page.
    fn chooser(&mut self, ui: &mut Ui, state: &State, pal: &Palette, set: &mut LiveSet, n: u8) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search the Performances read")
                    .desired_width(260.0),
            );
            if ui.button("Close").clicked() {
                self.choosing = false;
            }
        });
        let t = self.search.trim();
        if t.is_empty() {
            ui.label(
                RichText::new(
                    "Type part of a name. Only banks read on the Performance page are searched.",
                )
                .color(pal.dim),
            );
            return;
        }
        let found = state.banks.search(t);
        ui.label(RichText::new(format!("{} found", found.len())).color(pal.dim));
        egui::ScrollArea::vertical()
            .id_salt("live-choose")
            .max_height(220.0)
            .show(ui, |ui| {
                for (bank, number, entry) in found.into_iter().take(300) {
                    let slot = bank.slot(number);
                    let name = entry.name().unwrap_or_default().trim_end().to_string();
                    if ui
                        .selectable_label(false, format!("{slot}   {name}"))
                        .clicked()
                    {
                        set.slot_mut(self.page, n).set_performance(Some(slot));
                        self.choosing = false;
                    }
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn drafting(
        &mut self,
        ui: &mut Ui,
        _state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        read: &LiveSet,
        set: &LiveSet,
        free: bool,
    ) {
        let changes = read.changes(set);
        let slots = read
            .slots
            .iter()
            .zip(&set.slots)
            .filter(|(a, b)| a != b)
            .count();
        ui.add_space(6.0);
        egui::Frame::NONE
            .fill(theme::NEUTRAL.gamma_multiply(0.18))
            .corner_radius(3.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Changed, not sent yet: {slots} slots, {} values.",
                            changes.len()
                        ))
                        .color(pal.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Undo the changes").clicked() {
                            self.draft = None;
                        }
                        if ui
                            .add_enabled(free, egui::Button::new("Send to the MODX…"))
                            .clicked()
                        {
                            self.sending = true;
                        }
                    });
                });
            });
        if !self.sending {
            return;
        }
        let bank = self.bank;
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("send-live-set")).show(ui.ctx(), |ui| {
            ui.set_width(440.0);
            ui.label(
                RichText::new(format!("Change Live Set {} on the MODX?", bank.name()))
                    .size(17.0)
                    .color(pal.text),
            );
            ui.add_space(6.0);
            ui.label(format!(
                "This writes {} values to {} straight away, over what it holds. \
                 What it holds now is saved in the Backups folder first.",
                changes.len(),
                bank.name()
            ));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Send").clicked() {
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
            self.sending = false;
            if yes {
                send(Command::WriteLiveSet {
                    bank,
                    set: std::sync::Arc::new(set.clone()),
                });
            }
        }
    }
}

/// A row of a list, left-aligned and as wide as the list.
fn list_row(ui: &mut Ui, selected: bool, text: String) -> egui::Response {
    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
        ui.add(egui::SelectableLabel::new(selected, text))
    })
    .inner
}

/// What a slot shows: its own name, or its Performance's.
fn title(slot: &LiveSlot, state: &State) -> String {
    let own = slot.name();
    if !own.is_empty() {
        return own;
    }
    match slot.performance() {
        Some(p) => perf_name(p, state).unwrap_or_else(|| p.to_string()),
        None => "(empty)".into(),
    }
}

/// A Performance's name, if its bank has been read.
fn perf_name(p: Slot, state: &State) -> Option<String> {
    let (bank, n) = library::Bank::of(p)?;
    match state.banks.get(bank, n) {
        Entry::Filled { name, .. } => Some(name.trim_end().to_string()),
        _ => None,
    }
}

fn perf_text(p: Slot, state: &State) -> String {
    match perf_name(p, state) {
        Some(name) => format!("{name} ({p})"),
        None => p.to_string(),
    }
}
