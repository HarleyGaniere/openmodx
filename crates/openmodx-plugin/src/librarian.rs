//! The Librarian: the takes recorded from the MODX, MIDI and audio, for
//! this project or every project, above the lanes they're placed on.
//!
//! MIDI takes are what was played on the MODX, recorded on the lanes;
//! audio takes are the lanes rendered through the MODX. Each is a file in
//! the project's folder, with a copy in the OpenMODX folder's MIDI or
//! Renders folder for other projects. Takes are dragged onto the lanes, or
//! out of the window onto the DAW's tracks.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nih_plug_egui::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Ui};

use crate::lanes_view::{DragTake, LanesView};
use crate::library::{date, short};
use crate::modx::{Command, State};
use crate::render::Take;
use crate::song::Song;
use crate::takes::TakeId;
use crate::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Midi,
    Audio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The project's own takes.
    Project,
    /// Every take, from any project, in the OpenMODX folder.
    Library,
}

/// One take in the list.
#[derive(Clone, Debug)]
struct Row {
    kind: Kind,
    name: String,
    path: PathBuf,
    /// The project's MIDI take, when it is one.
    take: Option<TakeId>,
    performance: String,
    channels: String,
    length: String,
    date: String,
    notes: Option<Arc<Vec<(f64, f64, u8)>>>,
    /// Beats the notes span, to draw them.
    beats: f64,
    peaks: Option<Arc<Vec<f32>>>,
}

/// A MIDI file's details, read once.
#[derive(Clone, Debug)]
struct MidiInfo {
    beats: f64,
    channels: Vec<u8>,
    notes: Arc<Vec<(f64, f64, u8)>>,
}

pub struct Librarian {
    search: String,
    /// `None` shows both kinds.
    kind: Option<Kind>,
    pub scope: Scope,
    picked: Option<PathBuf>,
    note: Option<String>,
    midi: HashMap<PathBuf, Option<MidiInfo>>,
    /// Audio takes on the lanes, read once.
    lane_audio: HashMap<PathBuf, Option<crate::render::Take>>,
    /// The project's audio takes, looked for now and then.
    audio: (Option<(PathBuf, Instant)>, Vec<Take>),
    /// Takes being dragged out of the window, so it's started once.
    dragging_out: bool,
}

impl Default for Librarian {
    fn default() -> Self {
        Librarian {
            search: String::new(),
            kind: None,
            scope: Scope::Project,
            picked: None,
            note: None,
            midi: HashMap::new(),
            lane_audio: HashMap::new(),
            audio: (None, Vec::new()),
            dragging_out: false,
        }
    }
}

const ROW: f32 = 30.0;
/// Columns: preview, name, type, Performance, channels, length, recorded.
const COLS: [f32; 7] = [96.0, 230.0, 60.0, 180.0, 80.0, 70.0, 130.0];

impl Librarian {
    pub fn set_search(&mut self, text: &str) {
        self.search = text.to_string();
    }

    fn midi_info(&mut self, path: &Path) -> Option<MidiInfo> {
        self.midi
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                let song = Song::load(path).ok()?;
                let b = song.bpm / 60.0;
                let mut channels: Vec<u8> = song
                    .tracks
                    .iter()
                    .flat_map(|t| t.channels.clone())
                    .collect();
                channels.sort();
                channels.dedup();
                Some(MidiInfo {
                    beats: song.length * b,
                    channels,
                    notes: Arc::new(
                        song.tracks
                            .iter()
                            .flat_map(|t| t.notes.iter())
                            .map(|n| (n.start * b, n.length * b, n.key))
                            .collect(),
                    ),
                })
            })
            .clone()
    }

    /// The project's audio takes, looked for again every few seconds.
    fn project_audio(&mut self, dir: &Path) -> Vec<Take> {
        let stale = match &self.audio.0 {
            Some((d, t)) => d != dir || t.elapsed() > Duration::from_secs(3),
            None => true,
        };
        if stale {
            self.audio = (
                Some((dir.to_path_buf(), Instant::now())),
                crate::library::takes(dir),
            );
        }
        self.audio.1.clone()
    }

    fn rows(&mut self, state: &State, lanes: &LanesView) -> Vec<Row> {
        let mut arr = lanes.lanes().arrangement();
        let bar = arr.bar_beats();
        let channels = |c: &[u8]| {
            c.iter()
                .map(|c| (c + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut rows = Vec::new();
        let audio_row = |t: &Take, performance: String| Row {
            kind: Kind::Audio,
            name: stem(&t.path),
            path: t.path.clone(),
            take: None,
            performance,
            channels: "Main L&R".into(),
            length: format!("{}:{:04.1}", (t.seconds / 60.0) as u32, t.seconds % 60.0),
            date: std::fs::metadata(&t.path)
                .and_then(|m| m.modified())
                .map(date)
                .unwrap_or_default(),
            notes: None,
            beats: 0.0,
            peaks: Some(Arc::new(t.peaks.clone())),
        };
        match self.scope {
            Scope::Project => {
                for t in arr.takes.iter().filter(|t| t.audio) {
                    // An audio take on the lanes: listed as the project's.
                    let a = self
                        .lane_audio
                        .entry(t.file.clone())
                        .or_insert_with(|| crate::render::read_take(&t.file).ok())
                        .clone();
                    if let Some(a) = a {
                        let mut row = audio_row(&a, t.performance.clone());
                        row.name = t.name.clone();
                        row.take = Some(t.id);
                        rows.push(row);
                    }
                }
                for t in arr.takes.iter().filter(|t| !t.audio) {
                    let info = self.midi_info(&t.file);
                    rows.push(Row {
                        kind: Kind::Midi,
                        name: t.name.clone(),
                        path: t.file.clone(),
                        take: Some(t.id),
                        performance: t.performance.clone(),
                        channels: channels(&t.channels),
                        length: format!("{:.1} bars", t.beats / bar),
                        date: t.date.clone(),
                        beats: t.beats,
                        notes: info.map(|i| i.notes),
                        peaks: None,
                    });
                }
                let dir = arr.audio_dir(&state.folders);
                for t in self.project_audio(&dir) {
                    if !arr.takes.iter().any(|x| x.file == t.path) {
                        rows.push(audio_row(&t, String::new()));
                    }
                }
            }
            Scope::Library => {
                for f in state.midi.iter() {
                    let info = self.midi_info(&f.path);
                    rows.push(Row {
                        kind: Kind::Midi,
                        name: stem(&f.path),
                        path: f.path.clone(),
                        take: None,
                        performance: String::new(),
                        channels: info
                            .as_ref()
                            .map(|i| channels(&i.channels))
                            .unwrap_or_default(),
                        length: info
                            .as_ref()
                            .map(|i| format!("{:.1} bars", i.beats / bar))
                            .unwrap_or_default(),
                        date: f.modified.map(date).unwrap_or_default(),
                        beats: info.as_ref().map_or(0.0, |i| i.beats),
                        notes: info.map(|i| i.notes),
                        peaks: None,
                    });
                }
                for t in state.takes.iter() {
                    rows.push(audio_row(t, String::new()));
                }
            }
        }
        rows
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        lanes: &mut LanesView,
    ) {
        let tall = ui.available_height();
        egui::TopBottomPanel::bottom("librarian-lanes")
            .resizable(true)
            .default_height((tall * 0.55).max(240.0))
            .height_range(200.0..=(tall - 140.0).max(200.0))
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                top: 8,
                ..Default::default()
            }))
            .show_inside(ui, |ui| lanes.ui(ui, state, send, pal));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| self.takes(ui, state, send, pal, lanes));
        self.drag_out(ui.ctx(), lanes);
    }

    fn takes(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
        lanes: &mut LanesView,
    ) {
        let all = self.rows(state, lanes);
        let search = self.search.trim().to_lowercase();
        let rows: Vec<&Row> = all
            .iter()
            .filter(|r| self.kind.is_none_or(|k| k == r.kind))
            .filter(|r| {
                search.is_empty()
                    || r.name.to_lowercase().contains(&search)
                    || r.performance.to_lowercase().contains(&search)
            })
            .collect();

        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search takes")
                    .desired_width(220.0),
            );
            ui.add_space(6.0);
            for (k, name) in [
                (None, "All"),
                (Some(Kind::Midi), "MIDI"),
                (Some(Kind::Audio), "Audio"),
            ] {
                if ui.selectable_label(self.kind == k, name).clicked() {
                    self.kind = k;
                }
            }
            ui.add_space(6.0);
            egui::ComboBox::from_id_salt("takes-scope")
                .width(150.0)
                .selected_text(match self.scope {
                    Scope::Project => "This project",
                    Scope::Library => "Every project",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.scope, Scope::Project, "This project");
                    ui.selectable_value(&mut self.scope, Scope::Library, "Every project")
                        .on_hover_text(format!(
                            "{} and {}",
                            short(&state.folders.midi()),
                            short(&state.folders.renders())
                        ));
                });
            let filtered = !self.search.is_empty() || self.kind.is_some();
            if ui
                .add_enabled(filtered, egui::Button::new("Clear filters"))
                .clicked()
            {
                self.search.clear();
                self.kind = None;
            }
            if ui
                .button("Import MIDI…")
                .on_hover_text(format!(
                    "Copies a .mid file into {}",
                    short(&state.folders.midi())
                ))
                .clicked()
            {
                send(Command::Import { midi: true });
                self.scope = Scope::Library;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} of {} takes", rows.len(), all.len())).color(pal.dim),
                );
            });
        });
        ui.label(
            RichText::new(
                "Drag takes onto the lanes, or out onto the DAW's tracks. Double-click places a MIDI take at the play position.",
            )
            .color(pal.dim),
        );
        ui.add_space(4.0);

        // The picked take's buttons.
        let picked = rows
            .iter()
            .find(|r| Some(&r.path) == self.picked.as_ref())
            .cloned()
            .cloned();
        ui.horizontal(|ui| {
            let Some(r) = &picked else {
                ui.label(RichText::new(self.note.clone().unwrap_or_default()).color(pal.dim));
                return;
            };
            if r.kind == Kind::Midi {
                if ui
                    .button(format!("Place on lane {}", lanes.lane + 1))
                    .on_hover_text("At the play position")
                    .clicked()
                {
                    self.place(r, state, lanes);
                }
                if state.playing.is_some() {
                    if ui.button("Stop").clicked() {
                        send(Command::StopSong);
                    }
                } else if ui
                    .add_enabled(state.port.is_some(), egui::Button::new("Play on the MODX"))
                    .on_hover_text("On the channels it was recorded on")
                    .clicked()
                {
                    if let Ok(song) = Song::load(&r.path) {
                        send(Command::PlaySong {
                            song: Arc::new(song),
                            from: 0.0,
                        });
                    }
                }
            } else if ui
                .button("Open")
                .on_hover_text("In the desktop's audio player")
                .clicked()
            {
                let _ = std::process::Command::new("xdg-open").arg(&r.path).spawn();
            }
            if ui.button("Show in the folder").clicked() {
                if let Some(dir) = r.path.parent() {
                    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
                }
            }
            if let Some(id) = r.take {
                if ui
                    .button("Forget")
                    .on_hover_text("Take it out of the project and off the lanes; the file stays")
                    .clicked()
                {
                    lanes.lanes().edit(|a| a.forget(id));
                    self.picked = None;
                }
            }
            if let Some(n) = &self.note {
                ui.label(RichText::new(n).color(pal.dim));
            }
        });
        ui.add_space(4.0);

        let height = ui.available_height().max(60.0);
        egui::Frame::NONE
            .fill(pal.view)
            .stroke(Stroke::new(1.0_f32, pal.line))
            .corner_radius(3.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(height);
                header(ui, pal);
                if rows.is_empty() {
                    let text = if all.is_empty() {
                        match self.scope {
                            Scope::Project => "No takes yet. Arm a lane (R), press Record, and play the MODX while the DAW or the lanes play.",
                            Scope::Library => "No takes in the OpenMODX folder yet.",
                        }
                    } else {
                        "No takes match."
                    };
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.label(RichText::new(text).color(pal.dim));
                    });
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, ROW, rows.len(), |ui, range| {
                        for i in range {
                            let r = rows[i].clone();
                            let picked = self.picked.as_ref() == Some(&r.path);
                            let resp = self.row(ui, &r, i, picked, pal);
                            if resp.clicked() || resp.drag_started() {
                                self.picked = Some(r.path.clone());
                                self.note = None;
                            }
                            if resp.double_clicked() && r.kind == Kind::Midi {
                                self.place(&r, state, lanes);
                            }
                            resp.dnd_set_drag_payload(DragTake {
                                path: r.path.clone(),
                                take: r.take,
                                midi: r.kind == Kind::Midi,
                            });
                        }
                    });
            });
    }

    /// Places a MIDI take on the picked lane, bringing it into the
    /// project first if it's from the library.
    fn place(&mut self, r: &Row, state: &State, lanes: &mut LanesView) {
        let id = match r.take {
            Some(id) => Ok(id),
            None => lanes
                .lanes()
                .edit(|a| crate::lanes::import(a, &state.folders, &r.path)),
        };
        match id {
            Ok(id) => lanes.place(id),
            Err(e) => self.note = Some(e),
        }
    }

    fn row(&self, ui: &mut Ui, r: &Row, i: usize, picked: bool, pal: &Palette) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), ROW),
            egui::Sense::click_and_drag(),
        );
        let fill = if picked {
            pal.accent
        } else if resp.hovered() {
            pal.hover
        } else if i % 2 == 1 {
            pal.alternate
        } else {
            pal.view
        };
        let p = ui.painter();
        p.rect_filled(rect, 0.0, fill);
        let text = if picked { pal.on_accent } else { pal.text };
        let dim = if picked { pal.on_accent } else { pal.dim };
        // The preview: notes or a waveform.
        let pv = Rect::from_min_size(
            rect.min + egui::vec2(8.0, 4.0),
            egui::vec2(COLS[0] - 16.0, ROW - 8.0),
        );
        p.rect_filled(pv, 2.0, if picked { pal.accent } else { pal.window });
        let ink = if picked {
            pal.on_accent
        } else {
            crate::theme::POSITIVE
        };
        if let Some(notes) = &r.notes {
            let (lo, hi) = notes
                .iter()
                .fold((127u8, 0u8), |(lo, hi), n| (lo.min(n.2), hi.max(n.2)));
            let range = hi.saturating_sub(lo).max(12) as f32;
            let span = r.beats.max(1.0);
            for &(s, l, k) in notes.iter() {
                let x0 = pv.left() + (s / span) as f32 * pv.width();
                let x1 = (pv.left() + ((s + l) / span) as f32 * pv.width()).max(x0 + 1.0);
                let y =
                    pv.bottom() - 2.0 - (k.saturating_sub(lo)) as f32 / range * (pv.height() - 4.0);
                p.line_segment(
                    [Pos2::new(x0, y), Pos2::new(x1.min(pv.right()), y)],
                    Stroke::new(1.5_f32, ink),
                );
            }
        }
        if let Some(peaks) = &r.peaks {
            let n = peaks.len().max(1);
            let w = pv.width() as usize;
            for x in 0..w {
                let a = x * n / w.max(1);
                let b = ((x + 1) * n / w.max(1)).max(a + 1).min(n);
                let peak = peaks[a.min(n - 1)..b].iter().fold(0f32, |m, v| m.max(*v));
                let h = peak.min(1.0) * pv.height() / 2.0;
                let cx = pv.left() + x as f32;
                p.line_segment(
                    [
                        Pos2::new(cx, pv.center().y - h),
                        Pos2::new(cx, pv.center().y + h),
                    ],
                    Stroke::new(1.0_f32, if picked { pal.on_accent } else { pal.accent }),
                );
            }
        }
        let cells = [
            (r.name.as_str(), text),
            (
                if r.kind == Kind::Midi {
                    "MIDI"
                } else {
                    "Audio"
                },
                dim,
            ),
            (r.performance.as_str(), dim),
            (r.channels.as_str(), dim),
            (r.length.as_str(), dim),
            (r.date.as_str(), dim),
        ];
        let mut x = rect.left() + COLS[0];
        for (j, (t, color)) in cells.into_iter().enumerate() {
            let w = COLS[j + 1];
            let galley = egui::WidgetText::from(RichText::new(t).color(color)).into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                w - 10.0,
                egui::TextStyle::Body,
            );
            ui.painter().galley(
                Pos2::new(x, rect.center().y - galley.size().y / 2.0),
                galley,
                color,
            );
            x += w;
        }
        resp.on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(short(&r.path))
    }

    /// A take dragged out of the window: the desktop carries the file to
    /// the DAW from here.
    fn drag_out(&mut self, ctx: &egui::Context, lanes: &mut LanesView) {
        let payload = egui::DragAndDrop::payload::<DragTake>(ctx);
        let Some(drag) = payload else {
            self.dragging_out = false;
            return;
        };
        let inside = ctx
            .input(|i| i.pointer.latest_pos())
            .is_some_and(|p| ctx.screen_rect().shrink(3.0).contains(p));
        if inside || self.dragging_out {
            return;
        }
        self.dragging_out = true;
        egui::DragAndDrop::clear_payload(ctx);
        let path = drag.path.clone();
        let lanes = lanes.lanes().clone();
        std::thread::spawn(move || {
            let said = crate::desktop::drag_out(&path);
            lanes.say(said);
        });
    }
}

fn header(ui: &mut Ui, pal: &Palette) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, pal.header);
    let mut x = rect.left();
    for (name, w) in [
        "Take",
        "Name",
        "Type",
        "Performance",
        "Channels",
        "Length",
        "Recorded",
    ]
    .iter()
    .zip(COLS)
    {
        ui.painter().text(
            Pos2::new(x + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            egui::FontId::proportional(13.0),
            pal.dim,
        );
        x += w;
    }
    let _ = Color32::TRANSPARENT;
}

fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}
