//! The Utility page: every System and Sequencer setting of the MODX (the
//! Data List's System block), read from it and changed in place. A change
//! goes to the MODX at once and is read back to check it took.

use modx_sysex::params::{Kind, Param};
use modx_sysex::system::{self, range};
use modx_sysex::Address;
use nih_plug_egui::egui::{self, RichText, Ui};

use crate::modx::{system_param, Command, State};
use crate::theme::Palette;

/// The settings in groups, as the MODX's Utility screens group them.
pub const GROUPS: &[(&str, &[&str])] = &[
    ("Tone Generator", &["Volume", "Note Shift", "Tune"]),
    (
        "Keyboard",
        &[
            "Keyboard Transpose",
            "Keyboard Octave",
            "Velocity Curve",
            "Fixed Velocity",
            "Local Control",
            "Sustain Pedal",
        ],
    ),
    (
        "Controllers",
        &[
            "Controller Reset",
            "Foot Switch CC",
            "Super Knob CC",
            "Scene Select CC",
        ],
    ),
    (
        "MIDI",
        &[
            "MIDI In/Out",
            "MIDI I/O Mode",
            "MIDI I/O Channel",
            "Bank Select",
            "Program Change",
            "Arp MIDI Out",
            "MIDI Thru",
            "Bulk Interval",
        ],
    ),
    (
        "Audio I/O",
        &[
            "Analog Output Gain",
            "USB Main Output Gain",
            "USB Individual Output Gain",
            "A/D Input Gain",
            "Direct Monitor",
        ],
    ),
    (
        "Power On",
        &[
            "Power On Mode",
            "Power On Live Set Bank",
            "Power On Live Set Page",
            "Power On Live Set Slot",
        ],
    ),
    (
        "Panel",
        &["Touch Panel Sound", "LED Half Glow", "Audition Lock"],
    ),
    (
        "Sequencer",
        &[
            "Click Mode",
            "Click Output",
            "Click Volume",
            "Click Type",
            "Click Beat",
            "Recording Count",
            "Transmit Sequencer Control",
            "Receive Sequencer Control",
            "Song Event Chase",
            "MIDI Sync",
            "MIDI Clock Out",
        ],
    ),
];

/// What a setting does that's worth knowing before changing it.
fn note(name: &str) -> Option<&'static str> {
    Some(match name {
        "MIDI In/Out" => "MIDI cuts the MODX off from USB MIDI, and so from here",
        "Local Control" => "Off: the keys play only what's sent back over MIDI",
        "MIDI I/O Mode" | "MIDI I/O Channel" => "Choosing Performances from here follows it",
        "Bank Select" | "Program Change" => "Off: Performances can't be chosen from here",
        _ => return None,
    })
}

fn find(name: &str) -> Option<&'static Param> {
    system::SYSTEM
        .iter()
        .chain(system::SEQUENCER)
        .find(|p| p.name == name)
}

/// A value as shown: Tune in cents, the rest as the Data List shows it.
pub fn show(p: &Param, v: u16) -> String {
    if p.address == Address::new(0, 0, 2) {
        let t = v as i32 - 1024;
        let sign = if t < 0 {
            "-"
        } else if t > 0 {
            "+"
        } else {
            ""
        };
        return format!("{sign}{}.{} cents", t.abs() / 10, t.abs() % 10);
    }
    let s = p.show(v);
    if matches!(p.kind, Kind::Switch) {
        if v != 0 { "On" } else { "Off" }.to_string()
    } else {
        s
    }
}

#[derive(Default)]
pub struct SystemPage {
    /// A value being dragged, sent when the drag ends.
    dragging: Option<(Address, u16)>,
    /// MIDI In/Out about to be set to MIDI, waiting for a yes.
    asking: Option<u16>,
    /// Read once by itself, the first time the page is shown connected.
    asked: bool,
    /// The user Micro Tuning table (0..8) and Curve (0..32) shown.
    tuning: u8,
    curve: u8,
}

impl SystemPage {
    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        let connected = state.port.is_some();
        let free = connected && !state.busy && state.reading.is_none();
        if free && state.system.is_empty() && !self.asked {
            // Reading changes nothing on the MODX.
            self.asked = true;
            send(Command::ReadSystem);
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Utility").size(22.0).color(pal.text));
            ui.add_space(8.0);
            let what = if state.system.is_empty() {
                "not read yet".to_string()
            } else {
                "changes go to the MODX as you make them".to_string()
            };
            ui.label(RichText::new(what).color(pal.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if state.system.is_empty() {
                    "Read from the MODX"
                } else {
                    "Read again"
                };
                if ui.add_enabled(free, egui::Button::new(label)).clicked() {
                    send(Command::ReadSystem);
                }
                if let Some(d) = &state.doing {
                    ui.label(RichText::new(d).color(pal.dim));
                    ui.spinner();
                }
            });
        });
        ui.label(
            RichText::new(
                "The MODX's own settings, from its UTILITY pages: they apply whatever Performance is \
                 playing, and the MODX keeps them when it's switched off. Tuning, the keyboard's touch, \
                 the knobs' and pedals' behaviour, MIDI channels and sync, audio input and USB levels, \
                 what it starts up with, and the sequencer's click.",
            )
            .color(pal.dim),
        );
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = (ui.available_width() - 12.0) / 2.0;
                ui.horizontal_top(|ui| {
                    for column in [&GROUPS[..4], &GROUPS[4..]] {
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            for (title, names) in column {
                                self.group(ui, title, names, state, send, pal, free);
                                ui.add_space(10.0);
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                self.user_tables(ui, state, send, pal, free);
                if let Some(d) = &state.done {
                    ui.label(RichText::new(d).color(pal.dim));
                }
            });
        self.ask(ui.ctx(), send, pal);
    }

    /// The user Micro Tuning tables and Curves: one at a time, read on
    /// request (the MODX shows a pop-up while it answers), changed in place.
    fn user_tables(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        free: bool,
    ) {
        egui::CollapsingHeader::new(RichText::new("User Micro Tuning").strong().color(pal.text))
            .id_salt("user-tuning")
            .show(ui, |ui| {
                let block = system::micro_tuning(self.tuning).expect("0..8");
                let name = system::micro_tuning_name(self.tuning).expect("0..8");
                self.table_head(
                    ui,
                    state,
                    send,
                    free,
                    block,
                    name,
                    system::MICRO_TUNING,
                    8,
                    true,
                );
                egui::Grid::new("tuning-grid")
                    .num_columns(4)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        for (i, f) in system::MICRO_TUNING.iter().enumerate() {
                            let a = Address::new(block.high(), block.mid(), f.offset);
                            ui.label(
                                RichText::new(f.name.trim_end_matches(" Offset")).color(pal.dim),
                            );
                            // Cents, -99..+99, around 128.
                            user_value(ui, state, send, free, a, f.kind, 29, 227, |v| {
                                let c = v as i32 - 128;
                                if c == 0 {
                                    "0".into()
                                } else {
                                    format!("{c:+}")
                                }
                            });
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
            });
        egui::CollapsingHeader::new(RichText::new("User Curves").strong().color(pal.text))
            .id_salt("user-curves")
            .show(ui, |ui| {
                let block = system::curve(self.curve).expect("0..32");
                self.table_head(
                    ui,
                    state,
                    send,
                    free,
                    block,
                    block,
                    system::CURVE,
                    32,
                    false,
                );
                egui::Grid::new("curve-grid")
                    .num_columns(3)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new("Input").color(pal.dim));
                        ui.label(RichText::new("Output").color(pal.dim));
                        ui.end_row();
                        for n in 0..8 {
                            ui.label(RichText::new(format!("Point {}", n + 1)).color(pal.dim));
                            for f in [&system::CURVE[n], &system::CURVE[n + 8]] {
                                let a = Address::new(block.high(), block.mid(), f.offset);
                                user_value(ui, state, send, free, a, f.kind, 0, 127, |v| {
                                    v.to_string()
                                });
                            }
                            ui.end_row();
                        }
                    });
                let step = &system::CURVE[16];
                let a = Address::new(block.high(), block.mid(), step.offset);
                if let Some(&v) = state.user_data.get(&a) {
                    let mut on = v != 0;
                    if ui
                        .add_enabled(free, egui::Checkbox::new(&mut on, "Step"))
                        .changed()
                    {
                        send(Command::SetUserField {
                            address: a,
                            kind: step.kind,
                            value: on as u16,
                        });
                    }
                }
            });
    }

    /// Which table, its name, and reading it.
    #[allow(clippy::too_many_arguments)]
    fn table_head(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        free: bool,
        block: Address,
        name: Address,
        fields: &'static [modx_sysex::params::Field],
        count: u8,
        tuning: bool,
    ) {
        ui.horizontal(|ui| {
            let which = if tuning {
                &mut self.tuning
            } else {
                &mut self.curve
            };
            egui::ComboBox::from_id_salt(("user-table", tuning))
                .selected_text(format!("User {}", *which + 1))
                .show_ui(ui, |ui| {
                    for n in 0..count {
                        ui.selectable_value(which, n, format!("User {}", n + 1));
                    }
                });
            if let Some(n) = state.user_names.get(&block) {
                ui.label(n.trim_end());
            }
            let label = if state.user_names.contains_key(&block) {
                "Read again"
            } else {
                "Read it"
            };
            if ui
                .add_enabled(free, egui::Button::new(label))
                .on_hover_text("The MODX shows a pop-up while it answers")
                .clicked()
            {
                send(Command::ReadUserTable {
                    block,
                    name,
                    fields,
                });
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn group(
        &mut self,
        ui: &mut Ui,
        title: &str,
        names: &[&str],
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        free: bool,
    ) {
        ui.label(RichText::new(title).strong().color(pal.text));
        ui.add_space(2.0);
        egui::Frame::NONE
            .fill(pal.view)
            .stroke(egui::Stroke::new(1.0_f32, pal.line))
            .corner_radius(3.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for name in names {
                    let Some(p) = find(name) else { continue };
                    ui.horizontal(|ui| {
                        let r = ui.allocate_ui_with_layout(
                            egui::vec2(170.0, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(170.0);
                                ui.label(RichText::new(p.name).color(pal.dim))
                            },
                        );
                        if let Some(n) = note(p.name) {
                            r.inner.on_hover_text(n);
                        }
                        match state.system.get(&p.address) {
                            Some(&v) => self.control(ui, p, v, send, free),
                            None => {
                                ui.label(RichText::new("·").color(pal.dim));
                            }
                        }
                    });
                }
            });
    }

    fn control(
        &mut self,
        ui: &mut Ui,
        p: &'static Param,
        v: u16,
        send: &mut dyn FnMut(Command),
        free: bool,
    ) {
        let Some(values) = range(p) else {
            ui.label(show(p, v));
            return;
        };
        let mut set = |page: &mut Self, value: u16| {
            if value == v {
                return;
            }
            if p.name == "MIDI In/Out" && value == 0 {
                page.asking = Some(value);
            } else {
                send(Command::SetSystem {
                    address: p.address,
                    value,
                });
            }
        };
        ui.add_enabled_ui(free, |ui| {
            let count = values.end() - values.start() + 1;
            if matches!(p.kind, Kind::Switch) {
                let mut on = v != 0;
                let text = if on { "On" } else { "Off" };
                if ui.checkbox(&mut on, text).changed() {
                    set(self, on as u16);
                }
            } else if !matches!(
                p.kind,
                Kind::Plain { .. } | Kind::Signed | Kind::Nibbles { .. }
            ) && count <= 128
            {
                let mut chosen = v;
                egui::ComboBox::from_id_salt(p.address)
                    .width(150.0)
                    .selected_text(show(p, v))
                    .show_ui(ui, |ui| {
                        for x in values.clone() {
                            ui.selectable_value(&mut chosen, x, show(p, x));
                        }
                    });
                if chosen != v {
                    set(self, chosen);
                }
            } else {
                let shown = match self.dragging {
                    Some((a, d)) if a == p.address => d,
                    _ => v,
                };
                let mut x = shown as f64;
                let (lo, hi) = (*values.start(), *values.end());
                let r = ui.add(
                    egui::DragValue::new(&mut x)
                        .range(lo as f64..=hi as f64)
                        .speed(if hi > 200 { 1.0 } else { 0.25 })
                        .custom_formatter(|n, _| show(p, n.round() as u16))
                        .custom_parser(|t| {
                            let t = t.trim();
                            (lo..=hi)
                                .find(|&c| show(p, c) == t || p.show(c) == t)
                                .map(|c| c as f64)
                        }),
                );
                let now = x.round() as u16;
                if r.dragged() {
                    self.dragging = Some((p.address, now));
                } else if r.drag_stopped() || r.changed() {
                    self.dragging = None;
                    set(self, now);
                }
            }
        });
    }

    fn ask(&mut self, ctx: &egui::Context, send: &mut dyn FnMut(Command), pal: &Palette) {
        let Some(value) = self.asking else {
            return;
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("system-ask")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(
                RichText::new("Set MIDI In/Out to MIDI?")
                    .size(17.0)
                    .color(pal.text),
            );
            ui.add_space(6.0);
            ui.label(
                "The MODX then takes MIDI from its MIDI sockets only, so it stops answering \
                 over USB, and this plugin loses it. Set it back to USB on the MODX itself: \
                 Utility > Settings > MIDI I/O.",
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Set it to MIDI").clicked() {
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
            self.asking = None;
            if yes {
                if let Some(p) = find("MIDI In/Out") {
                    send(Command::SetSystem {
                        address: p.address,
                        value,
                    });
                }
            }
        }
    }
}

/// Whether an address is one of the System page's settings.
pub fn shown(address: Address) -> bool {
    system_param(address).is_some_and(|p| GROUPS.iter().any(|(_, names)| names.contains(&p.name)))
}

/// One value of a user table, once read: changed as it's dragged out.
#[allow(clippy::too_many_arguments)]
fn user_value(
    ui: &mut Ui,
    state: &State,
    send: &mut dyn FnMut(Command),
    free: bool,
    address: Address,
    kind: Kind,
    lo: u16,
    hi: u16,
    show: impl Fn(u16) -> String,
) {
    let Some(&v) = state.user_data.get(&address) else {
        ui.label("–");
        return;
    };
    // Held while dragged, sent when the drag ends.
    let id = egui::Id::new(("user-drag", address.0));
    let mut x = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(v as f64);
    let r = ui.add_enabled(
        free,
        egui::DragValue::new(&mut x)
            .range(lo as f64..=hi as f64)
            .speed(0.25)
            .custom_formatter(|n, _| show(n.round() as u16))
            .custom_parser(|t| (lo..=hi).find(|&c| show(c) == t.trim()).map(|c| c as f64)),
    );
    let now = x.round() as u16;
    if r.dragged() {
        ui.data_mut(|d| d.insert_temp(id, x));
    } else {
        ui.data_mut(|d| d.remove::<f64>(id));
        if (r.drag_stopped() || r.changed()) && now != v {
            send(Command::SetUserField {
                address,
                kind,
                value: now,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_once() {
        let all: Vec<&str> = GROUPS.iter().flat_map(|(_, n)| n.iter().copied()).collect();
        for p in system::SYSTEM.iter().chain(system::SEQUENCER) {
            assert_eq!(
                all.iter().filter(|n| **n == p.name).count(),
                1,
                "{}",
                p.name
            );
        }
        assert_eq!(all.len(), system::SYSTEM.len() + system::SEQUENCER.len());
        assert!(shown(Address::new(0, 0, 0x11)));
    }

    #[test]
    fn tune_in_cents() {
        let tune = find("Tune").unwrap();
        assert_eq!(show(tune, 1024), "0.0 cents");
        assert_eq!(show(tune, 1029), "+0.5 cents");
        assert_eq!(show(tune, 0), "-102.4 cents");
        assert_eq!(show(find("Local Control").unwrap(), 1), "On");
    }
}
