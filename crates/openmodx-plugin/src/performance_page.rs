//! The Performance page: the Performance being played, as an overview of
//! its Parts and then every mapped parameter, by Part and by the pages of
//! Yamaha's editor. A change goes to the MODX at once (into the
//! Performance being played; nothing is stored) and is read back.

use modx_sysex::params::{self, Kind, Param};
use modx_sysex::performance::Performance;
use std::sync::{Arc, RwLock};

use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::modx::{syx, syx_name, Command, State};
use crate::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Overview,
    Common,
    Effects,
    /// Part 0..15.
    Part(u8),
}

/// The parameter tables a section shows, with their names.
fn tables(section: Section) -> Vec<(&'static str, &'static [Param])> {
    match section {
        Section::Overview => vec![],
        Section::Common => vec![("Common", params::PERFORMANCE)],
        Section::Effects => vec![("Effects", params::EFFECTS)],
        Section::Part(_) => vec![
            ("Part", params::PART),
            ("Insertion Effects", params::INSERTION),
            ("Scenes", params::SCENE_MIXING),
            ("AWM2 Elements", params::AWM2),
            ("FM-X", params::FMX),
        ],
    }
}

/// A name's element, operator or Scene and the rest of it: "AWM2 El 3
/// Pan" is element 3's "Pan".
pub fn unit(name: &str) -> Option<(&'static str, u8, &str)> {
    for (prefix, label) in [
        ("AWM2 El ", "Element"),
        ("FM-X Op ", "Operator"),
        ("Scene ", "Scene"),
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                let n = rest[..digits].parse().ok()?;
                return Some((label, n, rest[digits..].trim_start()));
            }
        }
    }
    None
}

/// The values a parameter can be set to here, or `None` when it's only
/// shown: two-byte values, effect parameters (their meaning changes with
/// the effect Type), categories and catalog entries.
fn choices(p: &Performance, param: &Param, part: u8) -> Option<Choices> {
    if p.effect_type(param, part).is_some()
        || p.effect_slot(param, part).is_some()
        || p.sub_category(param, part).is_some()
        || p.catalog_name(param, part).is_some()
    {
        return None;
    }
    Some(match param.kind {
        Kind::Switch | Kind::Bit(_) => Choices::Toggle,
        Kind::Names(names) => Choices::List((0..names.len() as u16).collect()),
        Kind::NamesFrom { first, names } => {
            Choices::List((first as u16..first as u16 + names.len() as u16).collect())
        }
        Kind::Sparse(names) => Choices::List(names.iter().map(|(v, _)| *v as u16).collect()),
        Kind::Plain { max } => Choices::Drag(0, max as u16),
        Kind::Signed
        | Kind::Pan
        | Kind::Offset { .. }
        | Kind::Doubled
        | Kind::HalfDb
        | Kind::Note
        | Kind::Number
        | Kind::Tenths => Choices::Drag(0, 127),
        _ => return None,
    })
}

enum Choices {
    Toggle,
    List(Vec<u16>),
    Drag(u16, u16),
}

pub struct PerformancePage {
    /// The Performance kept with the DAW project, as `.syx` bytes.
    kept: Arc<RwLock<Option<Vec<u8>>>>,
    /// The Performance being played as `.syx` bytes, for comparing with
    /// the kept one, and the read it came from.
    playing: Option<(Arc<Performance>, Vec<u8>)>,
    /// Asking before sending the kept one.
    asking: bool,
    section: Section,
    table: &'static str,
    page: Option<&'static str>,
    /// The element, operator or Scene shown, 1..8.
    unit: u8,
    filter: String,
    /// A value being dragged, sent when the drag ends.
    dragging: Option<(&'static str, u16)>,
}

impl PerformancePage {
    pub fn new(kept: Arc<RwLock<Option<Vec<u8>>>>) -> Self {
        PerformancePage {
            kept,
            playing: None,
            asking: false,
            section: Section::Overview,
            table: "",
            page: None,
            unit: 1,
            filter: String::new(),
            dragging: None,
        }
    }
}

impl PerformancePage {
    /// Opens on a section and page, for the preview.
    pub fn show(&mut self, section: Section, page: Option<&'static str>) {
        self.section = section;
        self.page = page;
        if let Some(pg) = page {
            if let Some((name, _)) = tables(section)
                .into_iter()
                .find(|(_, t)| t.iter().any(|x| x.page == pg))
            {
                self.table = name;
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        ui.horizontal(|ui| {
            let name = state
                .edit
                .as_ref()
                .and_then(|p| p.name())
                .map(|n| n.trim_end().to_string());
            ui.label(
                RichText::new(name.as_deref().unwrap_or("Performance"))
                    .size(22.0)
                    .color(pal.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can = state.port.is_some() && !state.busy && state.reading.is_none();
                if ui
                    .add_enabled(can, egui::Button::new("Read again"))
                    .clicked()
                {
                    send(Command::Refresh);
                }
                if state.busy {
                    ui.spinner();
                }
            });
        });
        self.keeping(ui, state, send, pal);
        ui.add_space(8.0);
        let Some(p) = state.edit.clone() else {
            ui.label(RichText::new("No Performance read yet.").color(pal.dim));
            return;
        };
        egui::TopBottomPanel::bottom("performance-status")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin { top: 6, ..Default::default() }))
            .show_inside(ui, |ui| {
                let text = state.done.as_deref().unwrap_or(
                    "Changes go to the Performance being played; store it from the Librarian to keep them.",
                );
                ui.label(RichText::new(text).color(pal.dim));
            });
        egui::SidePanel::left("performance-sections")
            .resizable(false)
            .exact_width(190.0)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                right: 12,
                ..Default::default()
            }))
            .show_inside(ui, |ui| self.sections(ui, &p, pal));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| match self.section {
                Section::Overview => overview(ui, state, pal),
                section => self.params(ui, section, &p, state, send, pal),
            });
    }

    /// The Performance kept with the project: keep the one playing, or
    /// send the kept one back to the MODX.
    fn keeping(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        if let Some(edit) = &state.edit {
            if self
                .playing
                .as_ref()
                .is_none_or(|(p, _)| !Arc::ptr_eq(p, edit))
            {
                self.playing = Some((edit.clone(), syx(edit)));
            }
        }
        let kept = self.kept.read().unwrap().clone();
        let playing = self.playing.as_ref().map(|(_, b)| b);
        let free = state.port.is_some() && !state.busy && state.reading.is_none();
        ui.horizontal(|ui| match (&kept, playing) {
            (None, Some(now)) => {
                ui.label(RichText::new("Nothing kept with the project.").color(pal.dim));
                if ui
                    .button("Keep this one with the project")
                    .on_hover_text(
                        "Saved with the DAW project, to send back to the MODX when it opens",
                    )
                    .clicked()
                {
                    *self.kept.write().unwrap() = Some(now.clone());
                }
            }
            (Some(k), now) => {
                let name = syx_name(k).unwrap_or_default();
                if now == Some(k) {
                    ui.label(
                        RichText::new(format!(
                            "Kept with the project: \"{name}\", as it's playing."
                        ))
                        .color(pal.dim),
                    );
                } else {
                    ui.label(
                        RichText::new(format!(
                            "Kept with the project: \"{name}\", not what's playing."
                        ))
                        .color(crate::theme::NEUTRAL),
                    );
                    if ui
                        .add_enabled(free, egui::Button::new("Send it to the MODX…"))
                        .clicked()
                    {
                        self.asking = true;
                    }
                    if let Some(now) = now {
                        if ui.button("Keep this one instead").clicked() {
                            *self.kept.write().unwrap() = Some(now.clone());
                        }
                    }
                }
                if ui.small_button("Forget it").clicked() {
                    *self.kept.write().unwrap() = None;
                }
            }
            (None, None) => {}
        });
        if self.asking {
            let mut answer = None;
            let modal = egui::Modal::new(egui::Id::new("send-kept")).show(ui.ctx(), |ui| {
                ui.set_width(400.0);
                ui.label(
                    RichText::new("Send the kept Performance?")
                        .size(17.0)
                        .color(pal.text),
                );
                ui.add_space(6.0);
                ui.label(format!(
                    "\"{}\" replaces the Performance being played. Nothing is stored.",
                    kept.as_deref().and_then(syx_name).unwrap_or_default()
                ));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Send it").clicked() {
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
                self.asking = false;
                if let (true, Some(k)) = (yes, kept) {
                    send(Command::PlayBytes(Arc::new(k)));
                }
            }
        }
    }

    fn sections(&mut self, ui: &mut Ui, p: &Performance, pal: &Palette) {
        list(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut items = vec![
                        (Section::Overview, "Overview".to_string(), String::new()),
                        (Section::Common, "Common".to_string(), String::new()),
                        (Section::Effects, "Effects".to_string(), String::new()),
                    ];
                    for part in p.parts() {
                        items.push((
                            Section::Part(part),
                            format!("Part {}", part + 1),
                            p.part_name(part).unwrap_or_default().trim_end().to_string(),
                        ));
                    }
                    for (section, name, extra) in items {
                        let selected = self.section == section;
                        if side_row(ui, &name, &extra, selected, pal).clicked() && !selected {
                            self.section = section;
                            self.page = None;
                            self.unit = 1;
                        }
                    }
                });
        });
    }

    fn params(
        &mut self,
        ui: &mut Ui,
        section: Section,
        p: &Performance,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let part = match section {
            Section::Part(n) => n,
            _ => 0,
        };
        // Only what this Performance has: an AWM2 Part has no FM-X block.
        let has = |t: &[Param]| t.iter().any(|param| p.param(param, part).is_some());
        let tables: Vec<_> = tables(section)
            .into_iter()
            .filter(|(_, t)| has(t))
            .collect();
        let Some(&(first, _)) = tables.first() else {
            ui.label(RichText::new("Nothing mapped here.").color(pal.dim));
            return;
        };
        if !tables.iter().any(|(n, _)| *n == self.table) {
            self.table = first;
        }
        if tables.len() > 1 {
            ui.horizontal(|ui| {
                for (name, _) in &tables {
                    if tab(ui, name, *name == self.table, pal).clicked() && *name != self.table {
                        self.table = name;
                        self.page = None;
                        self.unit = 1;
                    }
                }
            });
            ui.add_space(6.0);
        }
        let table = tables
            .iter()
            .find(|(n, _)| *n == self.table)
            .map_or(&[][..], |t| t.1);
        let present: Vec<&'static Param> = table
            .iter()
            .filter(|param| p.param(param, part).is_some())
            .collect();
        let mut pages: Vec<&'static str> = Vec::new();
        for param in &present {
            if !pages.contains(&param.page) {
                pages.push(param.page);
            }
        }
        let page = match self.page {
            Some(pg) if pages.contains(&pg) => pg,
            _ => match pages.first() {
                Some(pg) => *pg,
                None => {
                    ui.label(RichText::new("Nothing mapped here.").color(pal.dim));
                    return;
                }
            },
        };
        self.page = Some(page);

        ui.horizontal_wrapped(|ui| {
            for pg in &pages {
                if ui.selectable_label(*pg == page, *pg).clicked() {
                    self.page = Some(pg);
                    self.unit = 1;
                }
            }
        });
        let on_page: Vec<&'static Param> =
            present.iter().copied().filter(|x| x.page == page).collect();
        let mut units: Vec<u8> = on_page
            .iter()
            .filter_map(|x| unit(x.name).map(|u| u.1))
            .collect();
        units.dedup();
        units.sort();
        units.dedup();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if let Some(label) = on_page.iter().find_map(|x| unit(x.name).map(|u| u.0)) {
                ui.label(RichText::new(label).color(pal.dim));
                for u in &units {
                    if ui
                        .selectable_label(self.unit == *u, u.to_string())
                        .clicked()
                    {
                        self.unit = *u;
                    }
                }
                if !units.contains(&self.unit) {
                    self.unit = units.first().copied().unwrap_or(1);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("Filter")
                        .desired_width(140.0),
                );
            });
        });
        ui.add_space(6.0);

        let filter = self.filter.trim().to_lowercase();
        let rows: Vec<&'static Param> = on_page
            .into_iter()
            .filter(|x| unit(x.name).is_none_or(|u| u.1 == self.unit))
            .filter(|x| filter.is_empty() || x.name.to_lowercase().contains(&filter))
            .collect();
        let free = state.port.is_some() && !state.busy && state.reading.is_none();
        list(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (i, param) in rows.iter().enumerate() {
                        let Some(v) = p.param(param, part) else {
                            continue;
                        };
                        let fill = if i % 2 == 1 { pal.alternate } else { pal.view };
                        egui::Frame::NONE
                            .fill(fill)
                            .inner_margin(egui::Margin::symmetric(10, 2))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let name = unit(param.name).map_or(param.name, |u| u.2);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(230.0, 22.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_min_width(230.0);
                                            ui.label(RichText::new(name).color(pal.dim));
                                        },
                                    );
                                    self.control(ui, p, param, part, v, send, free, pal);
                                });
                            });
                    }
                });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn control(
        &mut self,
        ui: &mut Ui,
        p: &Performance,
        param: &'static Param,
        part: u8,
        v: u16,
        send: &mut dyn FnMut(Command),
        free: bool,
        pal: &Palette,
    ) {
        let Some(choices) = choices(p, param, part) else {
            ui.label(RichText::new(p.show(param, part, v)).color(pal.text));
            return;
        };
        let mut set = |value: u16| {
            if value != v {
                send(Command::SetParam { param, part, value });
            }
        };
        ui.add_enabled_ui(free, |ui| match choices {
            Choices::Toggle => {
                let mut on = v != 0;
                let text = if on { "On" } else { "Off" };
                if ui.checkbox(&mut on, text).changed() {
                    set(on as u16);
                }
            }
            Choices::List(values) => {
                let mut chosen = v;
                egui::ComboBox::from_id_salt((param.name, part))
                    .width(170.0)
                    .selected_text(param.show(v))
                    .show_ui(ui, |ui| {
                        for x in values {
                            ui.selectable_value(&mut chosen, x, param.show(x));
                        }
                    });
                set(chosen);
            }
            Choices::Drag(lo, hi) => {
                let shown = match self.dragging {
                    Some((n, d)) if n == param.name => d,
                    _ => v,
                };
                let mut x = shown as f64;
                let r = ui.add(
                    egui::DragValue::new(&mut x)
                        .range(lo as f64..=hi as f64)
                        .speed(0.25)
                        .custom_formatter(|n, _| param.show(n.round() as u16))
                        .custom_parser(|t| {
                            let t = t.trim();
                            (lo..=hi).find(|&c| param.show(c) == t).map(|c| c as f64)
                        }),
                );
                let now = x.round() as u16;
                if r.dragged() {
                    self.dragging = Some((param.name, now));
                } else if r.drag_stopped() || r.changed() {
                    self.dragging = None;
                    set(now);
                }
            }
        });
    }
}

/// The Parts as a Breeze list, with names and categories.
fn overview(ui: &mut Ui, state: &State, pal: &Palette) {
    let Some(p) = &state.performance else {
        return;
    };
    list(ui, pal, |ui| {
        let row = |ui: &mut Ui, fill: Color32, cells: [RichText; 3]| {
            egui::Frame::NONE
                .fill(fill)
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let [a, b, c] = cells;
                        for (text, width) in [(a, 48.0), (b, 220.0)] {
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, 18.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(width);
                                    ui.label(text);
                                },
                            );
                        }
                        ui.label(c);
                    });
                });
        };
        row(
            ui,
            pal.header,
            [
                RichText::new("Part").strong(),
                RichText::new("Name").strong(),
                RichText::new("Category").strong(),
            ],
        );
        for (i, part) in p.parts.iter().enumerate() {
            let fill = if i % 2 == 1 { pal.alternate } else { pal.view };
            row(
                ui,
                fill,
                [
                    RichText::new(part.number.to_string()).color(pal.dim),
                    RichText::new(&part.name),
                    RichText::new(&part.category).color(pal.dim),
                ],
            );
        }
    });
}

/// A tab: text with an underline when it's the one shown, as in the
/// toolbar.
fn tab(ui: &mut Ui, text: &str, selected: bool, pal: &Palette) -> egui::Response {
    let color = if selected { pal.text } else { pal.dim };
    let r = ui
        .add(
            egui::Label::new(RichText::new(text).color(color))
                .sense(egui::Sense::click())
                .selectable(false),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if selected || r.hovered() {
        let line = if selected { pal.accent } else { pal.line };
        let y = r.rect.bottom() + 3.0;
        ui.painter().line_segment(
            [egui::pos2(r.rect.left(), y), egui::pos2(r.rect.right(), y)],
            egui::Stroke::new(2.0_f32, line),
        );
    }
    ui.add_space(6.0);
    r
}

fn list(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(pal.view)
        .stroke(egui::Stroke::new(1.0_f32, pal.line))
        .corner_radius(3.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

fn side_row(ui: &mut Ui, name: &str, extra: &str, selected: bool, pal: &Palette) -> egui::Response {
    let (rect, r) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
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
        rect.left_center() + egui::vec2(62.0, 0.0),
        egui::Align2::LEFT_CENTER,
        extra,
        font,
        dim,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        assert_eq!(unit("AWM2 El 3 Pan"), Some(("Element", 3, "Pan")));
        assert_eq!(unit("FM-X Op 8 Level"), Some(("Operator", 8, "Level")));
        assert_eq!(unit("Scene 2 Mute"), Some(("Scene", 2, "Mute")));
        assert_eq!(unit("Scene Select"), None);
        assert_eq!(unit("Volume"), None);
    }
}
