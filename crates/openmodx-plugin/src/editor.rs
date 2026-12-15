//! The plugin's window: whether the MODX is there, and the Performance
//! it's playing.

use std::time::Duration;

use nih_plug_egui::egui::{self, Color32, RichText};

use crate::modx::{Command, Modx, State};

pub fn ui(ctx: &egui::Context, modx: &Modx) {
    show(ctx, &modx.state(), &mut |c| modx.send(c));
}

/// Draws `state`; what the buttons ask for goes to `send`.
pub fn show(ctx: &egui::Context, state: &State, send: &mut dyn FnMut(Command)) {
    // The MIDI thread changes the state on its own; look again regularly.
    ctx.request_repaint_after(Duration::from_millis(250));

    egui::TopBottomPanel::top("status").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.heading("OpenMODX");
            ui.separator();
            match (&state.port, state.version) {
                (Some(port), Some(v)) => {
                    dot(ui, Color32::from_rgb(80, 200, 120));
                    ui.label(format!(
                        "MODX on {port}, firmware {:02X} {:02X} {:02X} {:02X}",
                        v[0], v[1], v[2], v[3]
                    ));
                }
                _ => {
                    dot(ui, Color32::GRAY);
                    ui.label("Not connected");
                }
            }
        });
        if let Some(m) = &state.message {
            ui.label(RichText::new(m).color(Color32::from_rgb(230, 170, 60)));
        }
        ui.add_space(4.0);
    });

    egui::CentralPanel::default().show(ctx, |ui| {
        ui.horizontal(|ui| {
            let can = state.port.is_some() && !state.busy;
            if ui
                .add_enabled(can, egui::Button::new("Read Performance"))
                .clicked()
            {
                send(Command::Refresh);
            }
            if state.busy {
                ui.spinner();
            }
        });
        ui.add_space(8.0);

        let Some(p) = &state.performance else {
            ui.label("No Performance read yet.");
            return;
        };
        ui.label(RichText::new(&p.name).size(28.0).strong());
        ui.add_space(8.0);
        egui::Grid::new("parts")
            .striped(true)
            .num_columns(3)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Part").strong());
                ui.label(RichText::new("Name").strong());
                ui.label(RichText::new("Category").strong());
                ui.end_row();
                for part in &p.parts {
                    ui.label(part.number.to_string());
                    ui.label(&part.name);
                    ui.label(&part.category);
                    ui.end_row();
                }
            });
    });
}

/// A small filled circle, for the connection status.
fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}
