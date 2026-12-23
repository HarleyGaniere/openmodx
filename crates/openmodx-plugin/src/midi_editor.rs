//! The MIDI editor: a take's notes in a piano roll, to move, lengthen,
//! add, take out and change in velocity. Opened by double-clicking a take
//! on a lane. Saving writes a new take beside the old one (the old file is
//! left as it was) and the block plays the new take from then on.

use std::path::PathBuf;

use nih_plug_egui::egui::{self, Pos2, Rect, RichText, Sense, Stroke, Ui};

use crate::library::{self, Folders};
use crate::takes::{Arrangement, BlockId, Events, Recording, TakeInfo};
use crate::theme::Palette;

/// A note: where it starts and how long it is in beats, its key, velocity
/// and channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub start: f64,
    pub len: f64,
    pub key: u8,
    pub vel: u8,
    pub ch: u8,
}

/// A take's events as notes, and the rest (controllers, pitch bend...)
/// kept as they are.
pub fn split_notes(events: &Events) -> (Vec<Note>, Events) {
    let mut notes = Vec::new();
    let mut others = Vec::new();
    // Notes still sounding: index into `notes`.
    let mut held: Vec<(u8, u8, usize)> = Vec::new();
    for (t, e) in events {
        match e[..] {
            [s, key, vel] if s & 0xF0 == 0x90 && vel > 0 => {
                held.push((s & 0x0F, key, notes.len()));
                notes.push(Note {
                    start: *t,
                    len: 0.0,
                    key,
                    vel,
                    ch: s & 0x0F,
                });
            }
            [s, key, _] if s & 0xF0 == 0x80 || s & 0xF0 == 0x90 => {
                if let Some(i) = held.iter().position(|h| h.0 == s & 0x0F && h.1 == key) {
                    let (_, _, n) = held.remove(i);
                    notes[n].len = (t - notes[n].start).max(0.0);
                }
            }
            _ => others.push((*t, e.clone())),
        }
    }
    let end = events.last().map_or(0.0, |e| e.0);
    for (_, _, n) in held {
        notes[n].len = (end - notes[n].start).max(0.0);
    }
    (notes, others)
}

/// Notes and the other events back as events, in order.
pub fn join_notes(notes: &[Note], others: &Events) -> Events {
    let mut out = others.clone();
    for n in notes {
        out.push((n.start, vec![0x90 | n.ch, n.key, n.vel.max(1)]));
        out.push((n.start + n.len.max(1e-3), vec![0x80 | n.ch, n.key, 0]));
    }
    // Note-offs before note-ons at the same time, so a repeated key sounds.
    out.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| (a.1[0] & 0xF0 == 0x90).cmp(&(b.1[0] & 0xF0 == 0x90)))
    });
    out
}

const ROW: f32 = 11.0;
const KEYS_W: f32 = 44.0;
const EDGE: f32 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// Moving notes: where the pointer took hold, in beats and keys.
    Move { beat: f64, key: i32 },
    /// Lengthening or shortening the picked note.
    Length,
}

pub struct MidiEditor {
    pub block: BlockId,
    take: TakeInfo,
    notes: Vec<Note>,
    others: Events,
    picked: Option<usize>,
    drag: Option<(Drag, Vec<Note>)>,
    /// Beats to snap to; 0 is off.
    snap: f64,
    /// Points a beat.
    zoom: f32,
    changed: bool,
    message: Option<String>,
}

/// What the editor asks of the lanes when it's done.
pub enum Done {
    /// Still open.
    Open,
    /// Closed with nothing to keep.
    Closed,
    /// Saved: the new take, already in the arrangement.
    Saved(String),
}

impl MidiEditor {
    pub fn open(block: BlockId, take: &TakeInfo) -> Result<Self, String> {
        let events = crate::takes::events(&take.file)?;
        let (notes, others) = split_notes(&events);
        Ok(MidiEditor {
            block,
            take: take.clone(),
            notes,
            others,
            picked: None,
            drag: None,
            snap: 0.25,
            zoom: 60.0,
            changed: false,
            message: None,
        })
    }

    fn snapped(&self, b: f64) -> f64 {
        if self.snap > 0.0 {
            (b / self.snap).round() * self.snap
        } else {
            b
        }
    }

    /// Draws its window; `arr` gets the new take when it's saved.
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        arr: &mut Arrangement,
        folders: &Folders,
        pal: &Palette,
    ) -> Done {
        let mut open = true;
        let mut done = Done::Open;
        egui::Window::new(format!("Notes: {}", self.take.name))
            .id(egui::Id::new("midi-editor"))
            .open(&mut open)
            .default_size([900.0, 520.0])
            .resizable(true)
            .show(ctx, |ui| {
                done = self.toolbar(ui, arr, folders, pal);
                ui.add_space(4.0);
                self.roll(ui, pal);
            });
        if !open {
            return Done::Closed;
        }
        done
    }

    fn toolbar(
        &mut self,
        ui: &mut Ui,
        arr: &mut Arrangement,
        folders: &Folders,
        pal: &Palette,
    ) -> Done {
        let mut done = Done::Open;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Snap").color(pal.dim));
            let text = |s: f64| match s {
                0.0 => "Off".to_string(),
                1.0 => "Beat".to_string(),
                s => format!("1/{} beat", (1.0 / s).round()),
            };
            egui::ComboBox::from_id_salt("roll-snap")
                .selected_text(text(self.snap))
                .show_ui(ui, |ui| {
                    for s in [0.0, 1.0 / 8.0, 0.25, 0.5, 1.0] {
                        ui.selectable_value(&mut self.snap, s, text(s));
                    }
                });
            ui.label(RichText::new("Zoom").color(pal.dim));
            ui.add(egui::Slider::new(&mut self.zoom, 15.0..=240.0).show_value(false));
            ui.separator();
            if let Some(i) = self.picked.filter(|i| *i < self.notes.len()) {
                let n = &mut self.notes[i];
                ui.label(RichText::new(note_name(n.key)).color(pal.text));
                ui.label(RichText::new("Velocity").color(pal.dim));
                let mut v = n.vel as u32;
                if ui
                    .add(egui::DragValue::new(&mut v).range(1..=127))
                    .changed()
                {
                    n.vel = v as u8;
                    self.changed = true;
                }
                if ui.button("Take it out").clicked() {
                    self.notes.remove(i);
                    self.picked = None;
                    self.changed = true;
                }
            } else {
                ui.label(
                    RichText::new("Double-click to add a note; drag a note's end to lengthen it.")
                        .color(pal.dim),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(self.changed, egui::Button::new("Save as a new take"))
                    .on_hover_text(
                        "The take's file is left as it was; this block plays the new one",
                    )
                    .clicked()
                {
                    match self.save(arr, folders) {
                        Ok(m) => done = Done::Saved(m),
                        Err(e) => self.message = Some(e),
                    }
                }
                if ui.button("Close").clicked() {
                    done = Done::Closed;
                }
            });
        });
        if let Some(m) = &self.message {
            ui.label(RichText::new(m).color(pal.dim));
        }
        if self.picked.is_some()
            && ui.input(|i| i.key_pressed(egui::Key::Delete))
            && !ui.ctx().wants_keyboard_input()
        {
            if let Some(i) = self.picked.take().filter(|i| *i < self.notes.len()) {
                self.notes.remove(i);
                self.changed = true;
            }
        }
        done
    }

    fn roll(&mut self, ui: &mut Ui, pal: &Palette) {
        let (lo, hi) = self
            .notes
            .iter()
            .fold((60u8, 72u8), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
        let lo = lo.saturating_sub(12) as i32;
        let hi = (hi as i32 + 12).min(127);
        let beats = self
            .notes
            .iter()
            .map(|n| n.start + n.len)
            .fold(self.take.beats, f64::max)
            + 8.0;
        let width = KEYS_W + beats as f32 * self.zoom;
        let height = (hi - lo + 1) as f32 * ROW;
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (rect, bg) =
                    ui.allocate_exact_size(egui::vec2(width, height), Sense::click_and_drag());
                let p = ui.painter_at(rect);
                let grid = Rect::from_min_max(
                    Pos2::new(rect.left() + KEYS_W, rect.top()),
                    rect.right_bottom(),
                );
                let x_of = |b: f64| grid.left() + b as f32 * self.zoom;
                let beat_of = |x: f32| ((x - grid.left()) / self.zoom) as f64;
                let y_of = |k: i32| rect.top() + (hi - k) as f32 * ROW;
                let key_of = |y: f32| hi - ((y - rect.top()) / ROW).floor() as i32;
                // Rows, black keys darker; C's named.
                for k in lo..=hi {
                    let r = Rect::from_min_size(
                        Pos2::new(rect.left(), y_of(k)),
                        egui::vec2(rect.width(), ROW),
                    );
                    let black = matches!(k % 12, 1 | 3 | 6 | 8 | 10);
                    p.rect_filled(r, 0.0_f32, if black { pal.alternate } else { pal.view });
                    if k % 12 == 0 {
                        p.text(
                            Pos2::new(rect.left() + 3.0, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            note_name(k as u8),
                            egui::FontId::proportional(10.0),
                            pal.dim,
                        );
                        p.line_segment(
                            [r.left_bottom(), r.right_bottom()],
                            Stroke::new(1.0_f32, pal.line),
                        );
                    }
                }
                for b in 0..=beats as i64 {
                    let x = x_of(b as f64);
                    let strong = b % 4 == 0;
                    p.line_segment(
                        [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                        Stroke::new(if strong { 1.0_f32 } else { 0.5 }, pal.line),
                    );
                }
                // The take's end.
                let end = x_of(self.take.beats);
                p.line_segment(
                    [Pos2::new(end, rect.top()), Pos2::new(end, rect.bottom())],
                    Stroke::new(1.5_f32, pal.dim),
                );
                // Notes.
                let pointer = ui.ctx().pointer_interact_pos();
                let mut over = None;
                for (i, n) in self.notes.iter().enumerate() {
                    if (n.key as i32) < lo || n.key as i32 > hi {
                        continue;
                    }
                    let r = Rect::from_min_max(
                        Pos2::new(x_of(n.start), y_of(n.key as i32) + 1.0),
                        Pos2::new(
                            x_of(n.start + n.len).max(x_of(n.start) + 3.0),
                            y_of(n.key as i32) + ROW - 1.0,
                        ),
                    );
                    let shade = 0.35 + 0.65 * n.vel as f32 / 127.0;
                    p.rect_filled(r, 2.0_f32, pal.accent.gamma_multiply(shade));
                    if self.picked == Some(i) {
                        p.rect_stroke(
                            r,
                            2.0_f32,
                            Stroke::new(1.5_f32, pal.text),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if let Some(at) = pointer.filter(|at| r.expand(1.0).contains(*at)) {
                        over = Some((i, r.right() - at.x < EDGE));
                    }
                }
                if let Some((_, true)) = over {
                    if bg.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                }
                let at = bg.interact_pointer_pos();
                if bg.double_clicked() {
                    if let Some(at) = at.filter(|a| a.x > grid.left() && over.is_none()) {
                        let len = if self.snap > 0.0 { self.snap } else { 0.25 };
                        let start = self.snapped(beat_of(at.x)).max(0.0);
                        let key = key_of(at.y).clamp(0, 127) as u8;
                        let ch = self
                            .notes
                            .first()
                            .map_or(self.take.channels.first().copied().unwrap_or(0), |n| n.ch);
                        self.notes.push(Note {
                            start,
                            len,
                            key,
                            vel: 100,
                            ch,
                        });
                        self.picked = Some(self.notes.len() - 1);
                        self.changed = true;
                    }
                } else if bg.clicked() {
                    self.picked = over.map(|o| o.0);
                }
                if bg.drag_started() {
                    if let (Some(at), Some((i, edge))) = (at, over) {
                        self.picked = Some(i);
                        let how = if edge {
                            Drag::Length
                        } else {
                            Drag::Move {
                                beat: beat_of(at.x),
                                key: key_of(at.y),
                            }
                        };
                        self.drag = Some((how, self.notes.clone()));
                    }
                }
                if let (Some((how, before)), Some(at), Some(i)) =
                    (self.drag.clone(), at, self.picked)
                {
                    if bg.dragged() && i < self.notes.len() {
                        let was = before[i];
                        let n = &mut self.notes[i];
                        match how {
                            Drag::Move { beat, key } => {
                                let start = was.start + (beat_of(at.x) - beat);
                                n.start = if self.snap > 0.0 {
                                    (start / self.snap).round() * self.snap
                                } else {
                                    start
                                }
                                .max(0.0);
                                n.key = (was.key as i32 + key_of(at.y) - key).clamp(0, 127) as u8;
                            }
                            Drag::Length => {
                                let end = beat_of(at.x);
                                let end = if self.snap > 0.0 {
                                    (end / self.snap).round() * self.snap
                                } else {
                                    end
                                };
                                let min = if self.snap > 0.0 {
                                    self.snap
                                } else {
                                    1.0 / 32.0
                                };
                                n.len = (end - was.start).max(min);
                            }
                        }
                        if *n != was {
                            self.changed = true;
                        }
                    }
                }
                if bg.drag_stopped() {
                    self.drag = None;
                }
            });
    }

    /// Writes the notes as a new take beside the old one, puts it in the
    /// arrangement and has the block play it.
    fn save(&mut self, arr: &mut Arrangement, folders: &Folders) -> Result<String, String> {
        let events = join_notes(&self.notes, &self.others);
        let name = format!("{} (edited)", self.take.name);
        let rec = Recording {
            bpm: self.take.bpm,
            events,
        };
        let bytes = rec.to_smf(&name);
        let dir: PathBuf = arr.dir(folders);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = Folders::new_file(&dir, &name, "mid");
        std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let id = arr.next_id();
        let beats = rec.events.last().map_or(0.0, |e| e.0).max(self.take.beats);
        arr.takes.push(TakeInfo {
            id,
            name: name.clone(),
            file: path.clone(),
            beats,
            bpm: self.take.bpm,
            date: library::now(),
            notes: rec.notes(),
            channels: rec.channels(),
            performance: self.take.performance.clone(),
        });
        if let Some(b) = arr.blocks.iter_mut().find(|b| b.id == self.block) {
            b.take = id;
        }
        self.take = arr.take(id).cloned().unwrap_or_else(|| self.take.clone());
        self.changed = false;
        Ok(format!("Saved {} as {}.", name, library::short(&path)))
    }
}

fn note_name(k: u8) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", N[k as usize % 12], k as i32 / 12 - 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_come_back_as_they_were() {
        let events: Events = vec![
            (0.0, vec![0x90, 60, 100]),
            (0.5, vec![0xB0, 1, 64]),
            (1.0, vec![0x80, 60, 0]),
            (1.0, vec![0x90, 60, 90]),
            (2.0, vec![0x90, 60, 0]),
        ];
        let (notes, others) = split_notes(&events);
        assert_eq!(notes.len(), 2);
        assert_eq!(
            (notes[0].start, notes[0].len, notes[0].vel),
            (0.0, 1.0, 100)
        );
        assert_eq!((notes[1].start, notes[1].len, notes[1].vel), (1.0, 1.0, 90));
        assert_eq!(others, vec![(0.5, vec![0xB0, 1, 64])]);
        let back = join_notes(&notes, &others);
        assert_eq!(back[2], (1.0, vec![0x80, 60, 0]));
        assert_eq!(back[3], (1.0, vec![0x90, 60, 90]));
        assert_eq!(split_notes(&back).0, notes);
    }

    #[test]
    fn names_notes_as_the_modx_does() {
        assert_eq!(note_name(60), "C3");
        assert_eq!(note_name(0), "C-2");
    }
}
