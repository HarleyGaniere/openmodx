//! The MIDI In dialog: where the MIDI the DAW sends this track goes on
//! the MODX, input channel by input channel.

use std::sync::{Arc, RwLock};

use nih_plug_egui::egui::{self, RichText, Ui};

use crate::theme::Palette;
use crate::thru::{Route, Routing};

pub struct MidiInPage {
    routing: Arc<RwLock<Routing>>,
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
    pub fn new(routing: Arc<RwLock<Routing>>) -> Self {
        MidiInPage { routing }
    }

    /// Whether MIDI In is on.
    pub fn is_on(&self) -> bool {
        self.routing.read().unwrap().on
    }

    pub fn ui(&mut self, ui: &mut Ui, pal: &Palette) {
        let before = self.routing.read().unwrap().clone();
        let mut r = before.clone();

        ui.label(
            RichText::new(
                "MIDI the DAW sends this track, from a controller or a MIDI item, \
                 plays the MODX. Arm the track and turn its input monitoring on.",
            )
            .color(pal.dim),
        );
        ui.add_space(6.0);
        ui.checkbox(
            &mut r.on,
            RichText::new("Send MIDI In to the MODX").size(16.0),
        );
        ui.add_space(6.0);

        ui.add_enabled_ui(r.on, |ui| {
            ui.horizontal(|ui| {
                ui.label("Every channel:");
                if ui.button("As played").clicked() {
                    r.channels = [Route::AsPlayed; 16];
                }
                if ui
                    .button("All 16 Parts")
                    .on_hover_text("Each key plays every Part at once")
                    .clicked()
                {
                    r.channels = [Route::ALL_PARTS; 16];
                }
                if ui
                    .button("Like channel 1")
                    .on_hover_text("The other 15 channels go where channel 1 goes")
                    .clicked()
                {
                    r.channels = [r.channels[0]; 16];
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(420.0)
                .show(ui, |ui| {
                    egui::Grid::new("midi-in")
                        .num_columns(3)
                        .spacing([10.0, 6.0])
                        .show(ui, |ui| {
                            for ch in 0..16u8 {
                                channel_row(ui, ch, &mut r.channels[ch as usize], pal);
                                ui.end_row();
                            }
                        });
                });
        });

        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Each Part listens on its own channel (Part 1 on channel 1 and so \
                 on) when the MODX's MIDI I/O Mode is Multi, on the Utility page. \
                 In Single mode it listens only on its MIDI I/O Channel.",
            )
            .color(pal.dim),
        );

        if r != before {
            *self.routing.write().unwrap() = r;
        }
    }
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
