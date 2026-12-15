//! The MIDI page: a MIDI file from the library as a piano roll, with its
//! tracks and the Parts they play, and playing it into the MODX. In the
//! MODX's Multi mode, Part n plays what comes in on channel n.

use std::path::PathBuf;
use std::sync::Arc;

use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::library::short;
use crate::modx::{Command, State};
use crate::song::Song;
use crate::theme::{Palette, NEUTRAL};

/// Track colours, Breeze's accents.
const COLORS: [Color32; 8] = [
    Color32::from_rgb(61, 174, 233),
    Color32::from_rgb(39, 174, 96),
    Color32::from_rgb(246, 116, 0),
    Color32::from_rgb(155, 89, 182),
    Color32::from_rgb(218, 68, 83),
    Color32::from_rgb(253, 188, 75),
    Color32::from_rgb(26, 188, 156),
    Color32::from_rgb(201, 206, 59),
];

#[derive(Default)]
pub struct MidiPage {
    file: Option<PathBuf>,
    song: Option<Result<Arc<Song>, String>>,
    /// Where playing starts, in seconds.
    from: f64,
}

impl MidiPage {
    /// Opens a song, for the preview.
    pub fn open(&mut self, path: PathBuf, song: Result<Song, String>) {
        self.file = Some(path);
        self.song = Some(song.map(Arc::new));
        self.from = 0.0;
    }

    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        egui::SidePanel::left("midi-files")
            .resizable(false)
            .exact_width(190.0)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                right: 12,
                ..Default::default()
            }))
            .show_inside(ui, |ui| self.files(ui, state, send, pal));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| self.song(ui, state, send, pal));
    }

    fn files(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("MIDI files").strong().color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Add…").clicked() {
                    send(Command::Import { midi: true });
                }
            });
        });
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(pal.view)
            .stroke(egui::Stroke::new(1.0_f32, pal.line))
            .corner_radius(3.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());
                if state.midi.is_empty() {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "None yet. Add one, or put .mid files in {}.",
                                    short(&state.folders.midi())
                                ))
                                .color(pal.dim),
                            );
                        });
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for f in state.midi.iter() {
                            let name = f
                                .path
                                .file_stem()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let selected = self.file.as_ref() == Some(&f.path);
                            let (rect, r) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 24.0),
                                egui::Sense::click(),
                            );
                            let fill = if selected {
                                pal.accent
                            } else if r.hovered() {
                                pal.hover
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, 0.0, fill);
                            ui.painter().text(
                                rect.left_center() + egui::vec2(10.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                name,
                                egui::TextStyle::Body.resolve(ui.style()),
                                if selected { pal.on_accent } else { pal.text },
                            );
                            if r.clicked() && !selected {
                                send(Command::StopSong);
                                self.file = Some(f.path.clone());
                                self.song = Some(Song::load(&f.path).map(Arc::new));
                                self.from = 0.0;
                            }
                        }
                    });
            });
    }

    fn song(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        let song = match &self.song {
            None => {
                ui.label(RichText::new("MIDI").size(22.0).color(pal.text));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Pick a MIDI file to see it and play it into the MODX.")
                        .color(pal.dim),
                );
                return;
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(NEUTRAL));
                return;
            }
            Some(Ok(s)) => s.clone(),
        };
        let playing = state.playing;
        ui.horizontal(|ui| {
            ui.label(RichText::new(&song.name).size(22.0).color(pal.text));
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "{:.0} bpm · {}/4 · {}",
                    song.bpm,
                    song.beats,
                    clock(song.length)
                ))
                .color(pal.dim),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let rendering = state.render.done;
                if let Some(f) = rendering {
                    if ui.button("Cancel").clicked() {
                        send(Command::CancelRender);
                    }
                    ui.add(egui::ProgressBar::new(f).desired_width(120.0).text("Rendering"));
                } else if playing.is_none()
                    && ui
                        .add_enabled(state.port.is_some(), egui::Button::new("Render to a take"))
                        .on_hover_text(
                            "Plays it into the MODX from the start and records the MODX's USB audio \
                             to a take on the Lanes page",
                        )
                        .clicked()
                {
                    send(Command::Render(song.clone()));
                }
                if rendering.is_some() {
                } else if playing.is_some() {
                    if ui.button("Stop").clicked() {
                        send(Command::StopSong);
                    }
                } else if ui
                    .add_enabled(
                        state.port.is_some(),
                        egui::Button::new("Play into the MODX"),
                    )
                    .on_hover_text(
                        "Plays it from the marker; each channel plays the Part of the same number",
                    )
                    .clicked()
                {
                    send(Command::PlaySong {
                        song: song.clone(),
                        from: self.from,
                    });
                }
                let at = playing.unwrap_or(self.from);
                ui.label(RichText::new(clock(at)).monospace().color(pal.text));
            });
        });
        ui.add_space(8.0);

        let tracks_h = (song.tracks.len() as f32 * 24.0 + 30.0).min(170.0);
        let roll_h = (ui.available_height() - tracks_h - 10.0).max(120.0);
        let (rect, r) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), roll_h),
            egui::Sense::click_and_drag(),
        );
        self.roll(ui, rect, &song, playing, pal);
        if let Some(pos) = r.interact_pointer_pos() {
            if r.clicked() || r.dragged() {
                let x = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
                self.from = x * song.length.max(0.001);
            }
        }
        if playing.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        ui.add_space(10.0);

        egui::Frame::NONE
            .fill(pal.view)
            .stroke(egui::Stroke::new(1.0_f32, pal.line))
            .corner_radius(3.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .max_height(tracks_h)
                    .show(ui, |ui| {
                        for (i, t) in song.tracks.iter().enumerate() {
                            let fill = if i % 2 == 1 { pal.alternate } else { pal.view };
                            egui::Frame::NONE
                                .fill(fill)
                                .inner_margin(egui::Margin::symmetric(10, 3))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (sw, _) = ui.allocate_exact_size(
                                            egui::vec2(10.0, 10.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(sw, 2.0, COLORS[i % COLORS.len()]);
                                        let parts: Vec<String> = t
                                            .channels
                                            .iter()
                                            .map(|c| (c + 1).to_string())
                                            .collect();
                                        let part = match parts.len() {
                                            0 => String::new(),
                                            1 => format!("Part {}", parts[0]),
                                            _ => format!("Parts {}", parts.join(", ")),
                                        };
                                        let part = match (&state.performance, t.channels.first()) {
                                            (Some(p), Some(&c)) if t.channels.len() == 1 => match p
                                                .parts
                                                .iter()
                                                .find(|x| x.number == c + 1)
                                            {
                                                Some(x) => format!("{part}: {}", x.name.trim_end()),
                                                None => format!("{part}: none in this Performance"),
                                            },
                                            _ => part,
                                        };
                                        for (text, w, color) in [
                                            (t.name.clone(), 200.0, pal.text),
                                            (part, 280.0, pal.dim),
                                            (format!("{} notes", t.notes.len()), 100.0, pal.dim),
                                        ] {
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(w, 18.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.set_min_width(w);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(text).color(color),
                                                        )
                                                        .truncate(),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                });
                        }
                    });
            });
    }

    fn roll(&self, ui: &Ui, rect: egui::Rect, song: &Song, playing: Option<f64>, pal: &Palette) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, pal.view);
        painter.rect_stroke(
            rect,
            3.0,
            egui::Stroke::new(1.0_f32, pal.line),
            egui::StrokeKind::Inside,
        );
        let notes = song.tracks.iter().flat_map(|t| &t.notes);
        let (lo, hi) = notes.fold((127u8, 0u8), |(a, b), n| (a.min(n.key), b.max(n.key)));
        let (lo, hi) = if lo > hi {
            (48, 72)
        } else {
            (lo.saturating_sub(2), (hi + 2).min(127))
        };
        let keys = (hi - lo + 1) as f32;
        let len = song.length.max(0.001);
        let x = |t: f64| rect.left() + (t / len) as f32 * rect.width();
        let y = |k: u8| rect.bottom() - (k - lo + 1) as f32 / keys * rect.height();
        let row = rect.height() / keys;
        // Black keys' rows shaded, C's marked.
        for k in lo..=hi {
            if matches!(k % 12, 1 | 3 | 6 | 8 | 10) {
                painter.rect_filled(
                    egui::Rect::from_min_size(
                        egui::pos2(rect.left(), y(k)),
                        egui::vec2(rect.width(), row),
                    ),
                    0.0,
                    pal.alternate,
                );
            }
            if k % 12 == 0 && row * 12.0 > 30.0 {
                painter.text(
                    egui::pos2(rect.left() + 4.0, y(k) + row / 2.0),
                    egui::Align2::LEFT_CENTER,
                    crate::song::note_name(k),
                    egui::FontId::proportional(10.0),
                    pal.dim,
                );
            }
        }
        // Bars.
        let bar = song.bar();
        if bar > 0.0 && len / bar < 400.0 {
            let mut t = 0.0;
            let mut n = 1;
            while t <= len {
                painter.line_segment(
                    [
                        egui::pos2(x(t), rect.top()),
                        egui::pos2(x(t), rect.bottom()),
                    ],
                    egui::Stroke::new(1.0_f32, pal.line),
                );
                if x(bar) - x(0.0) > 24.0 || n % 4 == 1 {
                    painter.text(
                        egui::pos2(x(t) + 3.0, rect.top() + 2.0),
                        egui::Align2::LEFT_TOP,
                        n.to_string(),
                        egui::FontId::proportional(10.0),
                        pal.dim,
                    );
                }
                t += bar;
                n += 1;
            }
        }
        for (i, t) in song.tracks.iter().enumerate() {
            let color = COLORS[i % COLORS.len()];
            for n in &t.notes {
                let r = egui::Rect::from_min_max(
                    egui::pos2(x(n.start), y(n.key)),
                    egui::pos2(
                        (x(n.start + n.length)).max(x(n.start) + 1.5),
                        y(n.key) + row.max(1.5),
                    ),
                );
                painter.rect_filled(r, 1.0, color);
            }
        }
        // Where playing starts, and where it's got to.
        painter.line_segment(
            [
                egui::pos2(x(self.from), rect.top()),
                egui::pos2(x(self.from), rect.bottom()),
            ],
            egui::Stroke::new(1.5_f32, pal.dim),
        );
        if let Some(at) = playing {
            painter.line_segment(
                [
                    egui::pos2(x(at), rect.top()),
                    egui::pos2(x(at), rect.bottom()),
                ],
                egui::Stroke::new(2.0_f32, pal.playhead),
            );
        }
    }
}

/// Minutes, seconds and tenths.
fn clock(t: f64) -> String {
    let t = t.max(0.0);
    format!("{}:{:04.1}", (t / 60.0) as u32, t % 60.0)
}
