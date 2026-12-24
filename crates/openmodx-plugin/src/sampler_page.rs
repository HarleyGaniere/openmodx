//! The sampler's dialog: which Part, keys and velocities, how long each
//! note is held, then sampling with its progress.

use nih_plug_egui::egui::{self, RichText, Ui};

use crate::modx::{Command, State};
use crate::sampler::{Normalize, Plan};
use crate::song::note_name;
use crate::theme::Palette;

pub struct SamplerPage {
    plan: Plan,
    /// The velocity layers as typed, e.g. "64, 127".
    layers: String,
    /// The Performance the name was last taken from.
    named_from: Option<String>,
    /// MIDI output ports, and when they were listed.
    midi_ports: Vec<String>,
    listed: Option<std::time::Instant>,
    audio_ports: Option<Result<crate::monitor::Ports, String>>,
}

impl Default for SamplerPage {
    fn default() -> Self {
        let plan = Plan::default();
        SamplerPage {
            layers: list(&plan.velocities),
            plan,
            named_from: None,
            midi_ports: Vec::new(),
            listed: None,
            audio_ports: None,
        }
    }
}

fn list(v: &[u8]) -> String {
    v.iter()
        .map(|x| x.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn key_drag(ui: &mut Ui, key: &mut u8) {
    let mut k = *key as f64;
    ui.add(
        egui::DragValue::new(&mut k)
            .range(0.0..=127.0)
            .speed(0.2)
            .custom_formatter(|n, _| note_name(n.round() as u8))
            .custom_parser(|t| {
                (0..=127u8)
                    .find(|&c| note_name(c).eq_ignore_ascii_case(t.trim()))
                    .map(|c| c as f64)
            }),
    );
    *key = k.round() as u8;
}

impl SamplerPage {
    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        if self.listed.is_none_or(|t| t.elapsed().as_secs() >= 3) {
            self.midi_ports = crate::modx::output_ports()
                .into_iter()
                .filter(|n| Some(n) != state.port.as_ref())
                .collect();
            self.listed = Some(std::time::Instant::now());
        }
        let other = self.plan.midi_port.is_some();
        // Named after the Performance playing, or the synth played, until
        // a name is typed.
        let playing = match &self.plan.midi_port {
            Some(p) => Some(crate::thru::port_name(p)),
            None => state
                .performance
                .as_ref()
                .map(|p| p.name.trim_end().to_string()),
        };
        if playing.is_some() && playing != self.named_from {
            if self.named_from.is_none()
                || self.named_from.as_deref() == Some(self.plan.name.as_str())
            {
                self.plan.name = playing.clone().unwrap_or_default();
            }
            self.named_from = playing;
        }
        let running = state.render.done.is_some();
        ui.label(
            RichText::new(
                "Plays each note into the MODX, or another synth, and records it, then makes an \
                 instrument: 24-bit WAVs, an SFZ file mapping them, and a MODX Library file \
                 with them as one waveform. Everything goes in a new folder in Samples. \
                 Another synth can be heard through the MODX: plug its audio into the A/D \
                 Input, with the Performance's A/D Part on and the MODX's own Parts quiet.",
            )
            .color(pal.dim),
        );
        ui.add_space(6.0);
        ui.add_enabled_ui(!running, |ui| {
            egui::Grid::new("sampler-grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Name").color(pal.dim));
                    ui.add(egui::TextEdit::singleline(&mut self.plan.name).desired_width(240.0));
                    ui.end_row();

                    ui.label(RichText::new("Play on").color(pal.dim));
                    egui::ComboBox::from_id_salt("sampler-port")
                        .width(240.0)
                        .selected_text(match &self.plan.midi_port {
                            None => "The MODX".to_string(),
                            Some(n) => crate::thru::port_name(n),
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.plan.midi_port, None, "The MODX");
                            for n in &self.midi_ports {
                                ui.selectable_value(
                                    &mut self.plan.midi_port,
                                    Some(n.clone()),
                                    crate::thru::port_name(n),
                                );
                            }
                        })
                        .response
                        .on_hover_text("The MIDI port the notes are sent to");
                    ui.end_row();

                    ui.label(RichText::new("Record from").color(pal.dim));
                    let ports = self
                        .audio_ports
                        .get_or_insert_with(crate::monitor::ports)
                        .clone();
                    match &ports {
                        Ok(p) => crate::monitor_page::pick(
                            ui,
                            "sampler-audio",
                            &mut self.plan.audio,
                            &p.sources,
                            p.modx(),
                            "the MODX's Main L&R",
                            pal,
                        ),
                        Err(e) => {
                            ui.label(RichText::new(e).color(pal.dim));
                        }
                    }
                    ui.end_row();

                    ui.label(RichText::new(if other { "Channel" } else { "Part" }).color(pal.dim));
                    let part_text = |c: u8| {
                        let name = state
                            .edit
                            .as_ref()
                            .and_then(|p| p.part_name(c))
                            .map(|n| n.trim_end().to_string())
                            .unwrap_or_default();
                        if other {
                            format!("{}", c + 1)
                        } else {
                            format!("{} {name}", c + 1)
                        }
                    };
                    egui::ComboBox::from_id_salt("sampler-part")
                        .width(240.0)
                        .selected_text(part_text(self.plan.channel))
                        .show_ui(ui, |ui| {
                            let parts = if other {
                                Vec::new()
                            } else {
                                state.edit.as_ref().map(|p| p.parts()).unwrap_or_default()
                            };
                            for c in 0..16u8 {
                                if parts.is_empty() || parts.contains(&c) {
                                    ui.selectable_value(&mut self.plan.channel, c, part_text(c));
                                }
                            }
                        })
                        .response
                        .on_hover_text(
                            "Played on this Part's channel: the Parts that listen to it sound \
                             together, as on the keyboard",
                        );
                    ui.end_row();

                    ui.label(RichText::new("Keys").color(pal.dim));
                    ui.horizontal(|ui| {
                        key_drag(ui, &mut self.plan.low);
                        ui.label("to");
                        key_drag(ui, &mut self.plan.high);
                        ui.label("every");
                        let mut step = self.plan.step as u32;
                        ui.add(egui::DragValue::new(&mut step).range(1..=24).suffix(" keys"));
                        self.plan.step = step as u8;
                    });
                    ui.end_row();

                    ui.label(RichText::new("Velocities").color(pal.dim));
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.layers)
                            .hint_text("e.g. 40, 80, 127")
                            .desired_width(240.0),
                    );
                    if r.changed() {
                        self.plan.velocities = self
                            .layers
                            .split([',', ' '])
                            .filter_map(|t| t.trim().parse::<u8>().ok())
                            .filter(|v| (1..=127).contains(v))
                            .collect();
                    }
                    ui.end_row();

                    ui.label(RichText::new("Hold").color(pal.dim));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.plan.hold)
                                .range(0.1..=30.0)
                                .speed(0.05)
                                .suffix(" s"),
                        );
                        ui.label(RichText::new("then release for").color(pal.dim));
                        ui.add(
                            egui::DragValue::new(&mut self.plan.release)
                                .range(0.0..=30.0)
                                .speed(0.05)
                                .suffix(" s"),
                        );
                    });
                    ui.end_row();

                    ui.label(RichText::new("Round robins").color(pal.dim));
                    ui.horizontal(|ui| {
                        let mut n = self.plan.round_robins.max(1) as u32;
                        ui.add(egui::DragValue::new(&mut n).range(1..=8).suffix(" each"))
                            .on_hover_text(
                                "Samples each note this many times; the SFZ plays them in turn, \
                                 so a repeated note isn't the same recording every time. Only \
                                 worth it for sounds that vary from one note to the next",
                            );
                        self.plan.round_robins = n as u8;
                        ui.add_space(12.0);
                        ui.checkbox(&mut self.plan.releases, "Release samples").on_hover_text(
                            "Keeps what sounds after each key is let go as a sample of its own, \
                             played on key up by the SFZ, so a note released early still ends \
                             as it should",
                        );
                    });
                    ui.end_row();

                    ui.label("");
                    ui.checkbox(&mut self.plan.loops, "Find a loop in each held note")
                        .on_hover_text("For sounds that hold steady, so a note can be held longer than it was sampled");
                    ui.end_row();
                    ui.label(RichText::new("Normalize").color(pal.dim));
                    let text = |n: Normalize| match n {
                        Normalize::Off => "Off",
                        Normalize::Together => "All notes together",
                        Normalize::Each => "Each note on its own",
                    };
                    egui::ComboBox::from_id_salt("sampler-normalize")
                        .width(240.0)
                        .selected_text(text(self.plan.normalize))
                        .show_ui(ui, |ui| {
                            for n in [Normalize::Together, Normalize::Each, Normalize::Off] {
                                ui.selectable_value(&mut self.plan.normalize, n, text(n));
                            }
                        })
                        .response
                        .on_hover_text(
                            "Raises the level so the loudest peak is at -1 dB. All together keeps \
                             soft layers softer than loud ones; each on its own makes every note \
                             as loud as the next",
                        );
                    ui.end_row();

                    ui.label("");
                    ui.checkbox(&mut self.plan.modx, "Make a MODX Library file too (.X8L)");
                    ui.end_row();
                });
        });
        if self.plan.low > self.plan.high {
            std::mem::swap(&mut self.plan.low, &mut self.plan.high);
        }
        let notes = self.plan.shots().len();
        let secs = self.plan.seconds();
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "{notes} notes ({} keys × {} layers × {} round robin{}), about {}:{:02} to \
                 sample.{}",
                self.plan.keys().len(),
                notes / self.plan.keys().len().max(1) / self.plan.round_robins.max(1) as usize,
                self.plan.round_robins.max(1),
                if self.plan.round_robins > 1 { "s" } else { "" },
                secs as u64 / 60,
                secs as u64 % 60,
                if self.plan.modx && (self.plan.round_robins > 1 || self.plan.releases) {
                    " The MODX file keeps the first round robin, without release samples."
                } else {
                    ""
                }
            ))
            .color(pal.dim),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let free = (other || state.port.is_some()) && !state.busy && !running;
            if ui
                .add_enabled(
                    free && !self.plan.name.trim().is_empty(),
                    egui::Button::new("Sample"),
                )
                .on_disabled_hover_text(
                    "The MODX must be connected (or another synth picked), and nothing else running",
                )
                .clicked()
            {
                let mut plan = self.plan.clone();
                plan.name = plan.name.trim().to_string();
                send(Command::Sample(plan));
            }
            if ui
                .add_enabled(free, egui::Button::new("Check the level"))
                .on_hover_text(
                    "Plays the lowest, middle and highest keys at the loudest velocity and says \
                     whether to turn the gain down (clipping) or up (too quiet)",
                )
                .clicked()
            {
                send(Command::CheckLevel(self.plan.clone()));
            }
            if running && ui.button("Cancel").clicked() {
                send(Command::CancelRender);
            }
            if let Some(f) = state.render.done {
                ui.add(
                    egui::ProgressBar::new(f)
                        .desired_width(220.0)
                        .show_percentage(),
                );
            }
        });
        if let Some(m) = &state.render.message {
            ui.label(RichText::new(m).color(pal.dim));
        }
    }
}
