//! The Monitor page: switch the monitor on, set its level, and pick which
//! of the MODX's outputs are heard on which of the system's.

use std::sync::{Arc, RwLock};

use nih_plug_egui::egui::{self, RichText, Ui};

use crate::monitor::{self, Monitor, Ports, Settings};
use crate::theme::{self, Palette};

pub struct MonitorPage {
    settings: Arc<RwLock<Settings>>,
    monitor: Arc<Monitor>,
    ports: Option<Result<Ports, String>>,
    /// The meters as drawn, falling back slowly.
    shown: [f32; 2],
}

impl MonitorPage {
    pub fn new(settings: Arc<RwLock<Settings>>, monitor: Arc<Monitor>) -> Self {
        MonitorPage {
            settings,
            monitor,
            ports: None,
            shown: [0.0; 2],
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, pal: &Palette) {
        let before = self.settings.read().unwrap().clone();
        let mut s = before.clone();
        let status = self.monitor.status();

        ui.horizontal(|ui| {
            ui.label(RichText::new("Monitor").size(22.0).color(pal.text));
            ui.add_space(8.0);
            ui.label(
                RichText::new("Hear the MODX straight from its USB audio, not through the DAW.")
                    .color(pal.dim),
            );
        });
        ui.add_space(12.0);

        egui::Frame::NONE
            .fill(pal.view)
            .stroke(egui::Stroke::new(1.0_f32, pal.line))
            .corner_radius(3.0)
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.on, RichText::new("Monitor on").size(16.0));
                    ui.add_space(16.0);
                    let dot = if status.running {
                        theme::POSITIVE
                    } else {
                        pal.dim
                    };
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 5.0, dot);
                    let text = status.message.clone().unwrap_or_else(|| {
                        if s.on {
                            "Starting…".into()
                        } else {
                            "Off.".into()
                        }
                    });
                    let color = if s.on && !status.running {
                        theme::NEUTRAL
                    } else {
                        pal.dim
                    };
                    ui.label(RichText::new(text).color(color));
                });
                ui.add_space(10.0);
                grid_row(ui, "Level", pal, |ui| {
                    ui.spacing_mut().slider_width = 240.0;
                    ui.visuals_mut().widgets.inactive.bg_fill = pal.line;
                    ui.add(
                        egui::Slider::new(&mut s.level_db, -60.0..=6.0)
                            .suffix(" dB")
                            .step_by(0.5)
                            .trailing_fill(true)
                            .custom_formatter(|v, _| {
                                if v <= -60.0 {
                                    "off".into()
                                } else {
                                    format!("{v:+.1}")
                                }
                            }),
                    );
                    ui.add_space(12.0);
                    ui.checkbox(&mut s.mute, "Mute");
                });
                grid_row(ui, "Meters", pal, |ui| self.meters(ui, status.peak, pal));
                ui.add_space(6.0);
                let ports = self.ports.get_or_insert_with(monitor::ports).clone();
                match &ports {
                    Ok(p) => {
                        grid_row(ui, "From the MODX", pal, |ui| {
                            pick(
                                ui,
                                "monitor-from",
                                &mut s.source,
                                &Ports::pairs(&p.sources),
                                p.modx(),
                                "the MODX's Main L&R",
                            )
                        });
                        grid_row(ui, "To", pal, |ui| {
                            pick(
                                ui,
                                "monitor-to",
                                &mut s.sink,
                                &Ports::pairs(&p.sinks),
                                p.speakers(),
                                "the first outputs",
                            )
                        });
                    }
                    Err(e) => {
                        ui.label(RichText::new(e).color(theme::NEUTRAL));
                    }
                }
                ui.horizontal(|ui| {
                    ui.add_space(170.0);
                    if ui.button("Look for ports again").clicked() {
                        self.ports = None;
                        self.monitor
                            .failed
                            .store(false, std::sync::atomic::Ordering::Relaxed);
                        self.monitor.apply(&Settings {
                            on: false,
                            ..s.clone()
                        });
                        if s.on {
                            self.monitor.apply(&s);
                        }
                    }
                });
            });
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Turn off the DAW's input monitoring on the MODX's track while this is on, or it's heard twice.",
            )
            .color(pal.dim),
        );

        if s != before {
            *self.settings.write().unwrap() = s.clone();
            self.monitor.apply(&s);
        }
    }

    fn meters(&mut self, ui: &mut Ui, peak: [f32; 2], pal: &Palette) {
        ui.vertical(|ui| {
            for (shown, peak) in self.shown.iter_mut().zip(peak) {
                // Hold the peak a little and let it fall.
                *shown = peak.max(*shown * 0.85);
                let db = 20.0 * shown.max(1e-6).log10();
                let fill = ((db + 60.0) / 66.0).clamp(0.0, 1.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(260.0, 7.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 2.0, pal.alternate);
                let mut bar = rect;
                bar.set_width(rect.width() * fill);
                let color = if db > -0.5 {
                    egui::Color32::from_rgb(218, 68, 83)
                } else {
                    theme::POSITIVE
                };
                ui.painter().rect_filled(bar, 2.0, color);
                ui.add_space(3.0);
            }
        });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
}

fn grid_row(ui: &mut Ui, label: &str, pal: &Palette, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(170.0, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(170.0);
                ui.label(RichText::new(label).color(pal.dim));
            },
        );
        add(ui);
    });
    ui.add_space(4.0);
}

/// A pair of ports, or Auto (`None`) for what's found by itself.
fn pick(
    ui: &mut Ui,
    id: &str,
    value: &mut Option<(String, String)>,
    pairs: &[(String, String)],
    auto: Option<(String, String)>,
    auto_what: &str,
) {
    let name = |p: &(String, String)| {
        let short = |s: &str| s.to_string();
        format!(
            "{} + {}",
            short(&p.0),
            p.1.split_once(':').map_or(p.1.as_str(), |x| x.1)
        )
    };
    let auto_text = match &auto {
        Some(p) => format!("Auto: {}", name(p)),
        None => format!("Auto: {auto_what}, not found"),
    };
    let selected = value.as_ref().map_or(auto_text.clone(), name);
    egui::ComboBox::from_id_salt(id)
        .width(320.0)
        .selected_text(selected)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, auto_text);
            for p in pairs {
                ui.selectable_value(value, Some(p.clone()), name(p));
            }
        });
}
