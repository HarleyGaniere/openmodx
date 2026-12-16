//! The MIDI In dialog: which sources play the MODX (this track, MIDI
//! devices), where each one's channels go, and presets of it all.

use std::path::Path;
use std::sync::{Arc, RwLock};

use nih_plug_egui::egui::{self, RichText, Ui};

use crate::theme::{self, Palette};
use crate::thru::{self, Device, Route, Routing, Source, Status};

pub struct MidiInPage {
    routing: Arc<RwLock<Routing>>,
    status: Arc<Status>,
    /// The source shown, by its place in the list.
    selected: usize,
    /// The name typed for saving a preset.
    name: String,
    /// The preset last loaded or saved.
    preset: Option<String>,
    /// A question waiting for an answer.
    ask: Option<Ask>,
    /// What the last preset action did.
    note: Option<String>,
}

enum Ask {
    Replace(String),
    Delete(String),
}

/// The choices for a channel, by name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Off,
    AsPlayed,
    Channel,
    Parts,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::AsPlayed, Kind::Channel, Kind::Parts, Kind::Off];

    fn of(r: Route) -> Kind {
        match r {
            Route::Off => Kind::Off,
            Route::AsPlayed => Kind::AsPlayed,
            Route::Channel(_) => Kind::Channel,
            Route::Parts(_) => Kind::Parts,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Off => "Off",
            Kind::AsPlayed => "As played",
            Kind::Channel => "To channel",
            Kind::Parts => "To Parts",
        }
    }

    /// The route on choosing this, from `ch`, the input channel.
    fn route(self, ch: u8) -> Route {
        match self {
            Kind::Off => Route::Off,
            Kind::AsPlayed => Route::AsPlayed,
            Kind::Channel => Route::Channel(ch),
            Kind::Parts => Route::Parts(1 << ch),
        }
    }
}

impl MidiInPage {
    pub fn new(routing: Arc<RwLock<Routing>>, status: Arc<Status>) -> Self {
        MidiInPage {
            routing,
            status,
            selected: 0,
            name: String::new(),
            preset: None,
            ask: None,
            note: None,
        }
    }

    /// Whether MIDI In is on.
    pub fn is_on(&self) -> bool {
        self.routing.read().unwrap().on
    }

    pub fn ui(&mut self, ui: &mut Ui, pal: &Palette, root: &Path) {
        let before = self.routing.read().unwrap().clone();
        let mut r = before.clone();

        ui.label(
            RichText::new(
                "MIDI from this track and from MIDI devices plays the MODX. For the \
                 track, arm it and turn its input monitoring on.",
            )
            .color(pal.dim),
        );
        ui.add_space(6.0);
        self.presets(ui, pal, root, &mut r);
        ui.separator();
        ui.checkbox(
            &mut r.on,
            RichText::new("Send MIDI In to the MODX").size(16.0),
        );
        ui.add_space(6.0);

        ui.add_enabled_ui(r.on, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(220.0);
                    self.sources(ui, pal, &mut r);
                });
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    if let Some(s) = r.sources.get_mut(self.selected) {
                        channels(ui, s, pal);
                    } else {
                        ui.label(RichText::new("Add a source to route it.").color(pal.dim));
                    }
                });
            });
        });

        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Each Part listens on its own channel (Part 1 on channel 1 and so on) \
                 when the MODX's MIDI I/O Mode is Multi, on the Utility page. A device \
                 that also reaches this track through the DAW plays twice: route it \
                 one way only.",
            )
            .color(pal.dim),
        );

        if r != before {
            *self.routing.write().unwrap() = r;
        }
    }

    fn presets(&mut self, ui: &mut Ui, pal: &Palette, root: &Path, r: &mut Routing) {
        let names = thru::presets(root);
        ui.horizontal(|ui| {
            ui.label("Preset");
            let shown = self.preset.clone().unwrap_or_else(|| "Choose…".into());
            let mut chosen = None;
            egui::ComboBox::from_id_salt("midi-in-preset")
                .width(180.0)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if names.is_empty() {
                        ui.label(RichText::new("None saved yet").color(pal.dim));
                    }
                    for n in &names {
                        if ui
                            .selectable_label(self.preset.as_ref() == Some(n), n)
                            .clicked()
                        {
                            chosen = Some(n.clone());
                        }
                    }
                });
            if let Some(n) = chosen {
                match thru::load_preset(root, &n) {
                    Ok(sources) => {
                        r.sources = sources;
                        self.selected = 0;
                        self.name = n.clone();
                        self.note = Some(format!("Loaded \"{n}\"."));
                        self.preset = Some(n);
                    }
                    Err(e) => self.note = Some(e),
                }
            }
            ui.add_space(12.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Name")
                    .desired_width(160.0),
            );
            let name = self.name.trim().to_string();
            if ui
                .add_enabled(thru::valid_name(&name), egui::Button::new("Save"))
                .clicked()
            {
                if thru::preset_exists(root, &name) {
                    self.ask = Some(Ask::Replace(name));
                } else {
                    self.save(root, &name, &r.sources, false);
                }
            }
            if let Some(p) = self.preset.clone() {
                if ui.button("Delete…").clicked() {
                    self.ask = Some(Ask::Delete(p));
                }
            }
        });
        match &self.ask {
            Some(Ask::Replace(n)) => {
                let n = n.clone();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("A preset named \"{n}\" is there already."))
                            .color(theme::NEUTRAL),
                    );
                    if ui.button("Replace it").clicked() {
                        self.save(root, &n, &r.sources, true);
                        self.ask = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.ask = None;
                    }
                });
            }
            Some(Ask::Delete(n)) => {
                let n = n.clone();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Delete the preset \"{n}\"?")).color(theme::NEUTRAL),
                    );
                    if ui.button("Delete it").clicked() {
                        match thru::delete_preset(root, &n) {
                            Ok(()) => {
                                self.note = Some(format!("Deleted \"{n}\"."));
                                self.preset = None;
                            }
                            Err(e) => self.note = Some(e),
                        }
                        self.ask = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.ask = None;
                    }
                });
            }
            None => {
                if let Some(n) = &self.note {
                    ui.label(RichText::new(n).color(pal.dim));
                }
            }
        }
    }

    fn save(&mut self, root: &Path, name: &str, sources: &[Source], replace: bool) {
        match thru::save_preset(root, name, sources, replace) {
            Ok(()) => {
                self.note = Some(format!("Saved \"{name}\"."));
                self.preset = Some(name.to_string());
            }
            Err(e) => self.note = Some(e),
        }
    }

    fn sources(&mut self, ui: &mut Ui, pal: &Palette, r: &mut Routing) {
        ui.label(RichText::new("Sources").color(pal.text));
        let open = self.status.open.lock().unwrap().clone();
        let mut remove = None;
        for (i, s) in r.sources.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.on, "");
                let live = match &s.device {
                    Device::Track => true,
                    Device::Port(_) => open.iter().any(|n| n == s.device.name()),
                };
                let text = RichText::new(s.device.name()).color(if live || !s.on {
                    pal.text
                } else {
                    pal.dim
                });
                let label = ui.selectable_label(self.selected == i, text);
                let label = if !live && s.on {
                    label.on_hover_text("Not plugged in, or not found")
                } else {
                    label
                };
                if label.clicked() {
                    self.selected = i;
                }
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            r.sources.remove(i);
            self.selected = self.selected.min(r.sources.len().saturating_sub(1));
        }
        ui.add_space(6.0);
        let ports = self.status.ports.lock().unwrap().clone();
        let mut add = None;
        egui::ComboBox::from_id_salt("midi-in-add")
            .width(200.0)
            .selected_text("Add a source…")
            .show_ui(ui, |ui| {
                let mut any = false;
                let devices = std::iter::once(Device::Track)
                    .chain(ports.iter().map(|p| Device::Port(p.clone())));
                for d in devices {
                    if r.sources.iter().any(|s| s.device == d) {
                        continue;
                    }
                    any = true;
                    if ui.selectable_label(false, d.name()).clicked() {
                        add = Some(d);
                    }
                }
                if !any {
                    ui.label(RichText::new("No other MIDI devices found").color(pal.dim));
                }
            });
        if let Some(d) = add {
            r.sources.push(Source::new(d));
            self.selected = r.sources.len() - 1;
        }
    }
}

fn channels(ui: &mut Ui, s: &mut Source, pal: &Palette) {
    ui.label(RichText::new(s.device.name()).size(15.0).color(pal.text));
    ui.horizontal(|ui| {
        ui.label("Every channel:");
        if ui.button("As played").clicked() {
            s.channels = [Route::AsPlayed; 16];
        }
        if ui
            .button("All 16 Parts")
            .on_hover_text("Each key plays every Part at once")
            .clicked()
        {
            s.channels = [Route::ALL_PARTS; 16];
        }
        if ui
            .button("Like channel 1")
            .on_hover_text("The other 15 channels go where channel 1 goes")
            .clicked()
        {
            s.channels = [s.channels[0]; 16];
        }
    });
    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .id_salt("midi-in-channels")
        .max_height(290.0)
        .show(ui, |ui| {
            egui::Grid::new("midi-in")
                .num_columns(3)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    for ch in 0..16u8 {
                        channel_row(ui, ch, &mut s.channels[ch as usize], pal);
                        ui.end_row();
                    }
                });
        });
}

fn channel_row(ui: &mut Ui, ch: u8, route: &mut Route, pal: &Palette) {
    ui.label(RichText::new(format!("Channel {}", ch + 1)).color(pal.text));
    let mut kind = Kind::of(*route);
    egui::ComboBox::from_id_salt(("midi-in-kind", ch))
        .width(110.0)
        .selected_text(kind.name())
        .show_ui(ui, |ui| {
            for k in Kind::ALL {
                ui.selectable_value(&mut kind, k, k.name());
            }
        });
    if kind != Kind::of(*route) {
        *route = kind.route(ch);
    }
    ui.horizontal(|ui| match route {
        Route::Channel(c) => {
            let mut v = *c + 1;
            egui::ComboBox::from_id_salt(("midi-in-channel", ch))
                .width(60.0)
                .selected_text(v.to_string())
                .show_ui(ui, |ui| {
                    for n in 1..=16u8 {
                        ui.selectable_value(&mut v, n, n.to_string());
                    }
                });
            *c = v - 1;
        }
        Route::Parts(mask) => {
            ui.spacing_mut().item_spacing.x = 2.0;
            for p in 0..16u8 {
                let bit = 1u16 << p;
                let on = *mask & bit != 0;
                let b = egui::Button::new(RichText::new((p + 1).to_string()).size(12.0))
                    .selected(on)
                    .min_size(egui::vec2(24.0, 20.0));
                if ui.add(b).on_hover_text(format!("Part {}", p + 1)).clicked() {
                    *mask ^= bit;
                }
            }
            ui.add_space(6.0);
            if ui.small_button("All").clicked() {
                *mask = 0xFFFF;
            }
            if ui.small_button("None").clicked() {
                *mask = 0;
            }
        }
        Route::Off | Route::AsPlayed => {}
    });
}
