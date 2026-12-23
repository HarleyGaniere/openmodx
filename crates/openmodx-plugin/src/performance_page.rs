//! The Performance page: the Performance being played, as an overview of
//! its Parts and then every mapped parameter, by Part and by the pages of
//! Yamaha's editor. A change goes to the MODX at once (into the
//! Performance being played; nothing is stored) and is read back.
//!
//! Parts can be added on any of the 16 channels, moved to another, and
//! taken out. Those change the whole Performance, so they're gathered in a
//! draft and sent together, after asking.

use modx_sysex::params::{self, Kind, Param};
use modx_sysex::performance::{Performance, Slot, LIBRARY_BANKS};
use std::sync::{Arc, RwLock};

use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::library::Bank;
use crate::modx::{syx, syx_name, Ask, Command, State};

/// The Performance's tempo.
const TEMPO: modx_sysex::Address = modx_sysex::Address::new(0x30, 0x40, 0x2C);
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
/// shown (two-byte values whose range isn't known, and a few others).
fn choices(p: &Performance, param: &Param, part: u8) -> Option<Choices> {
    use modx_sysex::{catalog, effects, values};
    let a = param.address(part);
    if let Some(block) = effects::Block::of(a).filter(|_| a.low() == effects::TYPE_OFFSET) {
        if p.effect_type(param, part).is_some() {
            return Some(Choices::List(
                effects::TYPES
                    .iter()
                    .filter(|t| t.allowed_in(block))
                    .map(|t| t.value())
                    .collect(),
            ));
        }
    }
    if let Some(s) = p.effect_slot(param, part) {
        return Some(Choices::Drag(s.min, s.max));
    }
    if p.sub_category(param, part).is_some() {
        let main = p
            .blocks
            .get(&modx_sysex::performance::part_common(part))?
            .get(0x14)?;
        return Some(Choices::List(
            (0..=8)
                .filter(|&x| values::sub_category(*main as u16, x).is_some())
                .collect(),
        ));
    }
    if p.catalog_name(param, part).is_some() {
        let block = p
            .blocks
            .get(&modx_sysex::Address::new(a.high(), a.mid(), 0))?;
        return match (a.high(), a.low()) {
            // A preset Waveform; User and Library ones are only shown.
            (0x41, 0x03) if *block.get(0x01)? == 0 => {
                Some(Choices::Drag(1, catalog::wave_count() as u16))
            }
            (0x31, _) if param.name.contains("Arp") => Some(Choices::Drag(0, 12543)),
            (_, 0x02) if effects::Block::of(a).is_some() => {
                let t = block.get(effects::TYPE_OFFSET as usize..2)?;
                let t = effects::find(effects::Block::of(a)?, (t[0] as u16) << 7 | t[1] as u16)?;
                let n = catalog::effect_presets(t.name)?.len() as u16;
                Some(Choices::List((0..n).collect()))
            }
            _ => None,
        };
    }
    Some(match param.kind {
        Kind::Switch | Kind::Bit(_) => Choices::Toggle,
        Kind::Names(names) | Kind::WideNames(names) => {
            Choices::List((0..names.len() as u16).collect())
        }
        Kind::NamesFrom { first, names } => {
            Choices::List((first as u16..first as u16 + names.len() as u16).collect())
        }
        Kind::Sparse(names) => Choices::List(names.iter().map(|(v, _)| *v as u16).collect()),
        Kind::Plain { max } => Choices::Drag(0, max as u16),
        // The MODX's tempo, 5 to 300 BPM.
        Kind::Wide { zero: 0 } if param.address == TEMPO => Choices::Drag(5, 300),
        Kind::Hz(n) => {
            let t = effects::table(n)?;
            Choices::Drag(t.first, t.first + t.values.len() as u16 - 1)
        }
        Kind::ControlNumber(names) => Choices::Drag(0, 95 + names.len() as u16),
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

/// A value as its control shows it: an effect parameter's meaning, an
/// effect Type's or catalog entry's name, as the MODX shows them.
fn display(p: &Performance, param: &Param, part: u8, v: u16) -> String {
    use modx_sysex::{catalog, effects, values};
    let a = param.address(part);
    if let Some(block) = effects::Block::of(a).filter(|_| a.low() == effects::TYPE_OFFSET) {
        if p.effect_type(param, part).is_some() {
            if let Some(t) = effects::find(block, v) {
                return format!("{} {}", t.category, t.name);
            }
        }
    }
    if let Some(s) = p.effect_slot(param, part) {
        return s.format(v);
    }
    if p.sub_category(param, part).is_some() {
        let main = p
            .blocks
            .get(&modx_sysex::performance::part_common(part))
            .and_then(|d| d.get(0x14).copied())
            .unwrap_or(0);
        return values::sub_category(main as u16, v)
            .unwrap_or("–")
            .to_string();
    }
    if p.catalog_name(param, part).is_some() {
        let block = p
            .blocks
            .get(&modx_sysex::Address::new(a.high(), a.mid(), 0));
        match (a.high(), a.low()) {
            (0x41, 0x03) if block.and_then(|b| b.get(0x01)) == Some(&0) => {
                if let Some(w) = catalog::wave(v) {
                    return format!("{v} {}", w.name);
                }
            }
            (0x31, _) if param.name.contains("Arp") => return catalog::arp_number(v),
            (_, 0x02) => {
                if let Some(t) = block
                    .and_then(|b| b.get(effects::TYPE_OFFSET as usize..2))
                    .and_then(|t| {
                        effects::find(effects::Block::of(a)?, (t[0] as u16) << 7 | t[1] as u16)
                    })
                {
                    if let Some(n) =
                        catalog::effect_presets(t.name).and_then(|ps| ps.get(v as usize))
                    {
                        return n.to_string();
                    }
                }
            }
            _ => {}
        }
    }
    param.show(v)
}

enum Choices {
    Toggle,
    List(Vec<u16>),
    Drag(u16, u16),
}

/// Where an added Part comes from.
#[derive(Clone, Debug, PartialEq)]
enum From {
    /// An empty AWM2 Part, as in Init Normal (AWM2).
    Init,
    /// A copy of a Part of this Performance.
    Copy(u8),
    /// A Part of a Performance file.
    File(std::path::PathBuf, u8),
    /// A Part of a Performance on the MODX, read for it.
    Modx(Slot, u8),
}

/// The Add a Part dialog.
#[derive(Clone, Debug, PartialEq)]
struct Adding {
    to: u8,
    from: From,
    /// Looking among the MODX's Performances: the category and the text.
    category: String,
    search: String,
    /// The one picked there, being read or read.
    picked: Option<Slot>,
    /// Every Part of the source, on channels from `to` on.
    all: bool,
}

impl Adding {
    fn new(to: u8) -> Self {
        Adding {
            to,
            from: From::Init,
            category: String::new(),
            search: String::new(),
            picked: None,
            all: false,
        }
    }
}

pub struct PerformancePage {
    /// The MODX's Performances, to choose one.
    pub browser: crate::browser::Browser,
    /// Part changes not sent yet: the whole Performance as it would be.
    draft: Option<Performance>,
    adding: Option<Adding>,
    /// Asking before sending the draft.
    sending: bool,
    /// Why the last Part couldn't be added.
    error: Option<String>,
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
            browser: Default::default(),
            draft: None,
            adding: None,
            sending: false,
            error: None,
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
        egui::SidePanel::left("performance-browser")
            .resizable(true)
            .default_width(270.0)
            .width_range(200.0..=480.0)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                right: 12,
                ..Default::default()
            }))
            .show_inside(ui, |ui| self.browser.ui(ui, state, send, pal));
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
                if ui
                    .add_enabled(can, egui::Button::new("Store…"))
                    .on_hover_text("Store it in a User slot (asks first)")
                    .clicked()
                {
                    self.browser.store_playing(state);
                }
                if ui
                    .add_enabled(can, egui::Button::new("Save to a file"))
                    .on_hover_text("Reads it into the Performances folder")
                    .clicked()
                {
                    send(Command::Save(modx_sysex::performance::Slot::Edit));
                }
                if state.busy {
                    ui.spinner();
                }
            });
        });
        self.keeping(ui, state, send, pal);
        self.panel_note(ui, state, send, pal);
        let Some(edit) = state.edit.clone() else {
            ui.add_space(8.0);
            ui.label(RichText::new("No Performance read yet.").color(pal.dim));
            return;
        };
        self.drafting(ui, state, &edit, send, pal);
        ui.add_space(8.0);
        let p = match &self.draft {
            Some(d) => Arc::new(d.clone()),
            None => edit.clone(),
        };
        if let Section::Part(n) = self.section {
            if !p.parts().contains(&n) {
                self.section = Section::Overview;
            }
        }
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
            .show_inside(ui, |ui| self.sections(ui, &p, state, pal));
        let drafting = self.draft.is_some();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| match self.section {
                Section::Overview => overview(ui, &p, state, pal),
                section => {
                    if let Section::Part(n) = section {
                        self.part_channel(ui, n, &p, pal);
                    }
                    // Values wait until the Part changes are sent.
                    ui.add_enabled_ui(!drafting, |ui| {
                        self.params(ui, section, &p, state, send, pal)
                    });
                }
            });
        self.add_dialog(ui.ctx(), &p, state, send, pal);
    }

    /// The draft's line: what's changed, and sending it.
    fn drafting(
        &mut self,
        ui: &mut Ui,
        state: &State,
        edit: &Performance,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let Some(d) = self.draft.clone() else {
            return;
        };
        if &d == edit {
            self.draft = None;
            return;
        }
        let parts = |p: &Performance| {
            p.parts()
                .iter()
                .map(|n| (n + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let free = state.port.is_some() && !state.busy && state.reading.is_none();
        ui.add_space(6.0);
        egui::Frame::NONE
            .fill(crate::theme::NEUTRAL.gamma_multiply(0.18))
            .corner_radius(3.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Parts changed, not sent yet: channels {} (was {}).",
                            parts(&d),
                            parts(edit)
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
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("send-parts")).show(ui.ctx(), |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new("Send the changed Parts?").size(17.0).color(pal.text));
            ui.add_space(6.0);
            ui.label(format!(
                "\"{}\" with Parts on channels {} replaces the Performance being played. Nothing is stored: store it from the Librarian to keep it.",
                d.name().unwrap_or_default(),
                parts(&d)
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
            self.sending = false;
            if yes {
                if let Some(d) = self.draft.take() {
                    send(Command::PlayBytes(Arc::new(syx(&d))));
                }
            }
        }
    }

    /// Changes the draft (made from `p` if there's none yet).
    fn change(&mut self, p: &Performance, f: impl FnOnce(&mut Performance)) {
        let mut d = self.draft.take().unwrap_or_else(|| p.clone());
        f(&mut d);
        self.draft = Some(d);
    }

    /// A Part's channel, to move it to another.
    fn part_channel(&mut self, ui: &mut Ui, n: u8, p: &Performance, pal: &Palette) {
        let used = p.parts();
        let mut to = n;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Channel").color(pal.dim));
            egui::ComboBox::from_id_salt("part-channel")
                .width(170.0)
                .selected_text(format!("{}", n + 1))
                .show_ui(ui, |ui| {
                    for c in 0..16u8 {
                        let text = match (c == n, used.contains(&c)) {
                            (true, _) => format!("{}", c + 1),
                            (false, true) => format!(
                                "{}: swap with {}",
                                c + 1,
                                p.part_name(c).unwrap_or_default().trim_end()
                            ),
                            (false, false) => format!("{}", c + 1),
                        };
                        ui.selectable_value(&mut to, c, text);
                    }
                })
                .response
                .on_hover_text(
                    "Each Part plays on its own MIDI channel: Part 1 on channel 1, and so on",
                );
            ui.add_space(8.0);
            if ui
                .add_enabled(used.len() > 1, egui::Button::new("Remove this Part"))
                .on_hover_text("Takes it out of the Performance (sent after asking)")
                .clicked()
            {
                self.change(p, |d| d.remove_part(n));
                self.section = Section::Overview;
            }
        });
        if to != n {
            self.change(p, |d| d.move_part(n, to));
            self.section = Section::Part(to);
        }
        ui.add_space(6.0);
    }

    /// The Add a Part dialog: what goes in, and on which channel.
    fn add_dialog(
        &mut self,
        ctx: &egui::Context,
        p: &Performance,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let Some(mut a) = self.adding.clone() else {
            return;
        };
        let used = p.parts();
        let libraries: Vec<String> = (1..=8)
            .map(|n| self.browser.library_title(state, n))
            .collect();
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("add-part")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new("Add a Part").size(17.0).color(pal.text));
            ui.add_space(8.0);
            egui::Grid::new("add-part-grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("On channel").color(pal.dim));
                    egui::ComboBox::from_id_salt("add-to")
                        .width(220.0)
                        .selected_text(channel_text(a.to, p))
                        .show_ui(ui, |ui| {
                            for c in 0..16u8 {
                                ui.selectable_value(&mut a.to, c, channel_text(c, p));
                            }
                        });
                    ui.end_row();
                    ui.label(RichText::new("What").color(pal.dim));
                    let what = match &a.from {
                        From::Init => "An empty AWM2 Part".to_string(),
                        From::Copy(n) => format!(
                            "A copy of Part {}: {}",
                            n + 1,
                            p.part_name(*n).unwrap_or_default().trim_end()
                        ),
                        From::File(f, n) => format!(
                            "{}, Part {}",
                            f.file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                            n + 1
                        ),
                        From::Modx(slot, n) => modx_part_text(state, *slot, *n),
                    };
                    egui::ComboBox::from_id_salt("add-from")
                        .width(300.0)
                        .selected_text(what)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut a.from,
                                From::Init,
                                "An empty AWM2 Part (Init Normal)",
                            );
                            for n in &used {
                                ui.selectable_value(
                                    &mut a.from,
                                    From::Copy(*n),
                                    format!(
                                        "A copy of Part {}: {}",
                                        n + 1,
                                        p.part_name(*n).unwrap_or_default().trim_end()
                                    ),
                                );
                            }
                            for f in state.files.iter() {
                                for (i, part) in f.summary.parts.iter().enumerate() {
                                    let n = part.number.saturating_sub(1);
                                    let _ = i;
                                    ui.selectable_value(
                                        &mut a.from,
                                        From::File(f.path.clone(), n),
                                        format!(
                                            "{}, Part {}: {}",
                                            f.summary.name.trim_end(),
                                            part.number,
                                            part.name
                                        ),
                                    );
                                }
                            }
                        });
                    ui.end_row();
                });
            modx_picker(ui, &mut a, state, &libraries, send, pal);
            let source = source_parts(&a, p, state);
            let k = source.len();
            if k > 1 {
                ui.add_space(6.0);
                let fits = a.to as usize + k <= 16;
                if !fits {
                    a.all = false;
                }
                ui.add_enabled(
                    fits,
                    egui::Checkbox::new(
                        &mut a.all,
                        format!(
                            "Add all {k} of its Parts, on channels {} to {}",
                            a.to + 1,
                            a.to as usize + k
                        ),
                    ),
                )
                .on_disabled_hover_text(format!(
                    "Only {} channels from {} on: choose a lower channel to add all {k}",
                    16 - a.to,
                    a.to + 1
                ));
            } else {
                a.all = false;
            }
            let targets: Vec<u8> = if a.all {
                (a.to..a.to + k as u8).collect()
            } else {
                vec![a.to]
            };
            for t in targets.iter().filter(|t| used.contains(t) && **t != a.to) {
                ui.label(
                    RichText::new(format!(
                        "Channel {} goes in place of Part {}: {}.",
                        t + 1,
                        t + 1,
                        p.part_name(*t).unwrap_or_default().trim_end()
                    ))
                    .color(crate::theme::NEUTRAL),
                );
            }
            if used.contains(&a.to) {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "It goes in place of Part {}: {}.",
                        a.to + 1,
                        p.part_name(a.to).unwrap_or_default().trim_end()
                    ))
                    .color(crate::theme::NEUTRAL),
                );
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Add it").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Nothing is sent until you send the changed Parts.").color(pal.dim),
            );
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        match answer {
            None => self.adding = Some(a),
            Some(false) => self.adding = None,
            Some(true) => {
                self.adding = None;
                let source = match &a.from {
                    From::Init => Ok(Performance::init()),
                    From::Copy(_) => Ok(p.clone()),
                    From::File(f, _) => crate::library::read_file(f).map(|(p, _)| p),
                    From::Modx(slot, _) => match &state.fetched {
                        Some((s, p)) if s == slot => Ok((**p).clone()),
                        _ => Err("That Performance hasn't been read yet.".to_string()),
                    },
                };
                let from = match a.from {
                    From::Init => 0,
                    From::Copy(n) | From::File(_, n) | From::Modx(_, n) => n,
                };
                match source {
                    Ok(src) => {
                        let parts = src.parts();
                        if a.all && a.to as usize + parts.len() <= 16 {
                            self.change(p, |d| {
                                for (i, n) in parts.iter().enumerate() {
                                    d.insert_part(a.to + i as u8, &src, *n);
                                }
                            });
                        } else {
                            self.change(p, |d| d.insert_part(a.to, &src, from));
                        }
                        self.section = Section::Part(a.to);
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
    }

    /// When the MODX is asked which Performance it plays: choosing one on
    /// its panel sends nothing, so it's asked every few seconds, and shows
    /// a pop-up each time it answers.
    fn panel_note(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        if state.port.is_none() {
            return;
        }
        let text = |a: Ask| match a {
            Ask::Never => "Never",
            Ask::WindowOpen => "While this window is open",
            Ask::Always => "Always",
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new("Follow the MODX's panel").color(pal.dim))
                .on_hover_text(
                    "The MODX says nothing when a Performance is chosen on it, so it's \
                     asked every 3 s, and shows \"Now transmitting MIDI bulk data\" each time",
                );
            let mut ask = state.ask_panel;
            egui::ComboBox::from_id_salt("ask-panel")
                .width(190.0)
                .selected_text(text(ask))
                .show_ui(ui, |ui| {
                    for a in [Ask::WindowOpen, Ask::Always, Ask::Never] {
                        ui.selectable_value(&mut ask, a, text(a));
                    }
                });
            if ask != state.ask_panel {
                send(Command::AskPanel(ask));
            }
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

    fn sections(&mut self, ui: &mut Ui, p: &Performance, state: &State, pal: &Palette) {
        let used = p.parts();
        ui.horizontal(|ui| {
            let free = p.free_part();
            if ui
                .add_enabled(
                    free.is_some(),
                    egui::Button::new(RichText::new("+").strong()).min_size(egui::vec2(28.0, 22.0)),
                )
                .on_hover_text("Add a Part on the next free channel, or one you choose")
                .clicked()
            {
                self.adding = Some(Adding::new(free.unwrap_or(0)));
            }
            let picked = match self.section {
                Section::Part(n) => Some(n),
                _ => None,
            };
            let last = used.last().copied();
            let which = picked.or(last);
            if ui
                .add_enabled(
                    used.len() > 1,
                    egui::Button::new(RichText::new("−").strong()).min_size(egui::vec2(28.0, 22.0)),
                )
                .on_hover_text(match which {
                    Some(n) => format!("Remove Part {}", n + 1),
                    None => "Remove a Part".into(),
                })
                .clicked()
            {
                if let Some(n) = which {
                    self.change(p, |d| d.remove_part(n));
                    self.section = Section::Overview;
                }
            }
            ui.label(RichText::new(format!("{} of 16 Parts", used.len())).color(pal.dim));
        });
        ui.add_space(4.0);
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).color(crate::theme::NEUTRAL));
        }
        let _ = state;
        list(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let items = [
                        (Section::Overview, "Overview"),
                        (Section::Common, "Common"),
                        (Section::Effects, "Effects"),
                    ];
                    for (section, name) in items {
                        let selected = self.section == section;
                        if side_row(ui, name, "", selected, pal).clicked() && !selected {
                            self.section = section;
                            self.page = None;
                            self.unit = 1;
                        }
                    }
                    ui.add_space(4.0);
                    for part in 0..16u8 {
                        let section = Section::Part(part);
                        let selected = self.section == section;
                        let number = format!("{}", part + 1);
                        if used.contains(&part) {
                            let name = p.part_name(part).unwrap_or_default().trim_end().to_string();
                            if side_row_part(ui, &number, &name, selected, false, pal).clicked()
                                && !selected
                            {
                                self.section = section;
                                self.page = None;
                                self.unit = 1;
                            }
                        } else if side_row_part(ui, &number, "+ Add a Part", false, true, pal)
                            .on_hover_text(format!("Add a Part on channel {}", part + 1))
                            .clicked()
                        {
                            self.adding = Some(Adding::new(part));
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
                                    if param.address == TEMPO {
                                        let mut on = state.tempo_sync;
                                        if ui
                                            .toggle_value(&mut on, "Sync")
                                            .on_hover_text(
                                                "Follow the DAW's tempo: it's sent to the MODX whenever it changes",
                                            )
                                            .changed()
                                        {
                                            send(Command::SyncTempo(on));
                                        }
                                    }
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
                    .selected_text(display(p, param, part, v))
                    .show_ui(ui, |ui| {
                        for x in values {
                            ui.selectable_value(&mut chosen, x, display(p, param, part, x));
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
                        .custom_formatter(|n, _| display(p, param, part, n.round() as u16))
                        .custom_parser(|t| {
                            let t = t.trim();
                            // As shown, or else the number itself.
                            (lo..=hi)
                                .find(|&c| display(p, param, part, c) == t)
                                .or_else(|| t.parse::<u16>().ok().filter(|c| (lo..=hi).contains(c)))
                                .map(|c| c as f64)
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
fn overview(ui: &mut Ui, p: &Performance, state: &State, pal: &Palette) {
    // Categories come with the summary read from the MODX.
    let category = |n: u8, name: &str| {
        state
            .performance
            .as_ref()
            .and_then(|s| {
                s.parts
                    .iter()
                    .find(|x| x.number == n + 1 && x.name.trim_end() == name)
            })
            .map(|x| x.category.clone())
            .unwrap_or_default()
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
                        for (text, width) in [(a, 64.0), (b, 220.0)] {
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
                RichText::new("Channel").strong(),
                RichText::new("Name").strong(),
                RichText::new("Category").strong(),
            ],
        );
        for (i, part) in p.parts().into_iter().enumerate() {
            let fill = if i % 2 == 1 { pal.alternate } else { pal.view };
            let name = p.part_name(part).unwrap_or_default().trim_end().to_string();
            row(
                ui,
                fill,
                [
                    RichText::new((part + 1).to_string()).color(pal.dim),
                    RichText::new(&name),
                    RichText::new(category(part, &name)).color(pal.dim),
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

/// A Part's row in the sidebar: its channel and name, or a dim offer to
/// add one.
fn side_row_part(
    ui: &mut Ui,
    number: &str,
    name: &str,
    selected: bool,
    empty: bool,
    pal: &Palette,
) -> egui::Response {
    let (rect, r) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::click());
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
        number,
        font.clone(),
        dim,
    );
    let shown = if empty && !r.hovered() { "—" } else { name };
    ui.painter().text(
        rect.left_center() + egui::vec2(36.0, 0.0),
        egui::Align2::LEFT_CENTER,
        shown,
        font,
        if empty { dim } else { text },
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A channel in the Add a Part dialog, with what's on it.
fn channel_text(c: u8, p: &Performance) -> String {
    match p.part_name(c) {
        Some(n) => format!("{}  (in place of {})", c + 1, n.trim_end()),
        None => format!("{}", c + 1),
    }
}

/// A group of the picker's list: its place, title, and slots with labels.
type Group = (usize, String, Vec<(Slot, String)>);

/// The Parts the dialog's source has, in order.
fn source_parts(a: &Adding, p: &Performance, state: &State) -> Vec<u8> {
    match &a.from {
        From::Init => vec![0],
        From::Copy(n) => {
            let _ = p;
            vec![*n]
        }
        From::File(f, _) => state
            .files
            .iter()
            .find(|x| &x.path == f)
            .map(|x| {
                x.summary
                    .parts
                    .iter()
                    .map(|q| q.number.saturating_sub(1))
                    .collect()
            })
            .unwrap_or_default(),
        From::Modx(slot, _) => match &state.fetched {
            Some((s, q)) if s == slot => q.parts(),
            _ => vec![],
        },
    }
}

/// A MODX Performance's Part, as the dialog names it.
fn modx_part_text(state: &State, slot: Slot, n: u8) -> String {
    match &state.fetched {
        Some((s, p)) if *s == slot => format!(
            "{}, Part {}: {}",
            p.name().unwrap_or_default().trim_end(),
            n + 1,
            p.part_name(n).unwrap_or_default().trim_end()
        ),
        _ => format!("{slot}, Part {}", n + 1),
    }
}

/// Finding a Part among the MODX's Performances, by category and name, as
/// the MODX's own Category Search does: picking one reads it (nothing is
/// played), then its Parts can be chosen.
fn modx_picker(
    ui: &mut Ui,
    a: &mut Adding,
    state: &State,
    libraries: &[String],
    send: &mut dyn FnMut(Command),
    pal: &Palette,
) {
    ui.add_space(10.0);
    ui.label(RichText::new("From the MODX's Performances").color(pal.text));
    let all = state.banks.search("");
    let mut categories: Vec<&str> = all
        .iter()
        .filter_map(|(_, _, e)| match e {
            crate::library::Entry::Filled { category, .. } => Some(category.as_str()),
            _ => None,
        })
        .collect();
    categories.sort_unstable();
    categories.dedup();
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("add-category")
            .width(180.0)
            .selected_text(if a.category.is_empty() {
                "Any category"
            } else {
                a.category.as_str()
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut a.category, String::new(), "Any category");
                for c in &categories {
                    ui.selectable_value(&mut a.category, c.to_string(), *c);
                }
            });
        ui.add(
            egui::TextEdit::singleline(&mut a.search)
                .hint_text("Name")
                .desired_width(160.0),
        );
    });
    if all.is_empty() {
        ui.label(
            RichText::new("Read some banks in the browser first to find them here.").color(pal.dim),
        );
        return;
    }
    let text = a.search.to_lowercase();
    let free = state.port.is_some() && !state.busy && state.reading.is_none();
    // Grouped as the browser has them: Presets, each Library, User.
    let mut groups: Vec<Group> = Vec::new();
    for (bank, n, e) in &all {
        let crate::library::Entry::Filled { name, category, .. } = e else {
            continue;
        };
        if (!a.category.is_empty() && category != &a.category)
            || (!text.is_empty() && !name.to_lowercase().contains(&text))
        {
            continue;
        }
        let (order, title) = match bank {
            Bank::Preset(_) => (0, "Presets".to_string()),
            Bank::Library(b) => {
                let l = (b.saturating_sub(1) / LIBRARY_BANKS) as usize;
                (
                    l + 1,
                    libraries
                        .get(l)
                        .cloned()
                        .unwrap_or_else(|| format!("Library {}", l + 1)),
                )
            }
            Bank::User(_) => (99, "User".to_string()),
        };
        let slot = bank.slot(*n);
        let item = (slot, format!("{}   {}", name.trim_end(), slot));
        match groups.iter_mut().find(|g| g.0 == order) {
            Some(g) => g.2.push(item),
            None => groups.push((order, title, vec![item])),
        }
    }
    groups.sort_by_key(|g| g.0);
    let filtering = !text.is_empty() || !a.category.is_empty();
    egui::ScrollArea::vertical()
        .id_salt("add-from-modx")
        .max_height(220.0)
        .show(ui, |ui| {
            for (order, title, items) in &groups {
                let holds = a.picked.is_some_and(|p| items.iter().any(|(s, _)| *s == p));
                egui::CollapsingHeader::new(
                    RichText::new(format!("{title}   {}", items.len())).color(pal.text),
                )
                .id_salt(("add-group", *order))
                .default_open(holds)
                .open(filtering.then_some(true))
                .show(ui, |ui| {
                    for (slot, label) in items {
                        let slot = *slot;
                        let r = ui.add_enabled(
                            free || a.picked == Some(slot),
                            egui::SelectableLabel::new(a.picked == Some(slot), label.as_str()),
                        );
                        if r.clicked() && a.picked != Some(slot) {
                            a.picked = Some(slot);
                            send(Command::Fetch(slot));
                        }
                    }
                });
            }
            if groups.is_empty() {
                ui.label(RichText::new("Nothing matches.").color(pal.dim));
            }
        });
    let Some(slot) = a.picked else { return };
    match &state.fetched {
        Some((s, p)) if *s == slot => {
            let parts = p.parts();
            if !matches!(a.from, From::Modx(s2, _) if s2 == slot) {
                if let Some(&first) = parts.first() {
                    a.from = From::Modx(slot, first);
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Its Part:").color(pal.dim));
                for n in parts {
                    ui.selectable_value(
                        &mut a.from,
                        From::Modx(slot, n),
                        format!(
                            "{}: {}",
                            n + 1,
                            p.part_name(n).unwrap_or_default().trim_end()
                        ),
                    );
                }
            });
        }
        _ => {
            ui.label(RichText::new(format!("Reading {slot}…")).color(pal.dim));
        }
    }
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
