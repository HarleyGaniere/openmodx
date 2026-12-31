//! The MIDI editor: a take's notes in a piano roll, to move, lengthen,
//! add, take out and change in velocity. Opened by double-clicking a take
//! on a lane. Saving writes a new take beside the old one (the old file is
//! left as it was) and the block plays the new take from then on.

use std::path::PathBuf;

use nih_plug_egui::egui::{
    self, Color32, CursorIcon, Key, Modifiers, PointerButton, Pos2, Rect, RichText, Sense, Stroke,
    Ui,
};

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

const KEYS_W: f32 = 72.0;
const RULER_H: f32 = 22.0;
const LANE_H: f32 = 110.0;
const BAR_H: f32 = 12.0;
const EDGE: f32 = 5.0;
/// The shortest note made by dragging, in beats.
const MIN_LEN: f64 = 1.0 / 64.0;

/// What the lane under the notes shows and edits, as REAPER's CC lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CcLane {
    Velocity,
    Cc(u8),
    PitchBend,
    Pressure,
}

impl CcLane {
    pub fn name(self) -> String {
        match self {
            CcLane::Velocity => "Velocity".into(),
            CcLane::PitchBend => "Pitch bend".into(),
            CcLane::Pressure => "Channel pressure".into(),
            CcLane::Cc(n) => match cc_name(n) {
                "" => format!("CC {n}"),
                s => format!("{n:02} {s}"),
            },
        }
    }

    pub fn max(self) -> u32 {
        match self {
            CcLane::PitchBend => 16383,
            _ => 127,
        }
    }

    /// The value of an event this lane shows, and its channel.
    pub fn value(self, e: &[u8]) -> Option<(u32, u8)> {
        let (kind, ch) = (e.first()? & 0xF0, e[0] & 0x0F);
        match (self, kind, e.len()) {
            (CcLane::Cc(n), 0xB0, 3) if e[1] == n => Some((e[2] as u32, ch)),
            (CcLane::PitchBend, 0xE0, 3) => Some((e[1] as u32 | (e[2] as u32) << 7, ch)),
            (CcLane::Pressure, 0xD0, 2) => Some((e[1] as u32, ch)),
            _ => None,
        }
    }

    pub fn event(self, ch: u8, v: u32) -> Vec<u8> {
        let v = v.min(self.max());
        match self {
            CcLane::Cc(n) => vec![0xB0 | ch, n, v as u8],
            CcLane::PitchBend => vec![0xE0 | ch, (v & 0x7F) as u8, (v >> 7) as u8],
            CcLane::Pressure => vec![0xD0 | ch, v as u8],
            CcLane::Velocity => vec![],
        }
    }
}

/// The usual names of controllers.
pub fn cc_name(n: u8) -> &'static str {
    match n {
        0 => "Bank Select MSB",
        1 => "Mod wheel",
        2 => "Breath",
        4 => "Foot pedal",
        5 => "Portamento time",
        7 => "Volume",
        10 => "Pan",
        11 => "Expression",
        32 => "Bank Select LSB",
        64 => "Sustain",
        65 => "Portamento",
        66 => "Sostenuto",
        67 => "Soft pedal",
        71 => "Resonance",
        72 => "Release",
        73 => "Attack",
        74 => "Cutoff",
        _ => "",
    }
}

const LANE_LIST: [CcLane; 15] = [
    CcLane::Velocity,
    CcLane::PitchBend,
    CcLane::Pressure,
    CcLane::Cc(1),
    CcLane::Cc(2),
    CcLane::Cc(4),
    CcLane::Cc(7),
    CcLane::Cc(10),
    CcLane::Cc(11),
    CcLane::Cc(64),
    CcLane::Cc(71),
    CcLane::Cc(72),
    CcLane::Cc(73),
    CcLane::Cc(74),
    CcLane::Cc(0),
];

/// A take's notes, which are picked, and its other events: what's edited
/// and undone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    pub notes: Vec<Note>,
    pub sel: Vec<bool>,
    pub others: Events,
}

impl Doc {
    pub fn new(notes: Vec<Note>, others: Events) -> Self {
        let sel = vec![false; notes.len()];
        Doc { notes, sel, others }
    }

    pub fn selected(&self) -> Vec<usize> {
        (0..self.notes.len()).filter(|&i| self.sel[i]).collect()
    }

    /// The picked notes, or every note when none is picked.
    pub fn targets(&self) -> Vec<usize> {
        let s = self.selected();
        if s.is_empty() {
            (0..self.notes.len()).collect()
        } else {
            s
        }
    }

    pub fn select_all(&mut self, on: bool) {
        self.sel.iter_mut().for_each(|s| *s = on);
    }

    pub fn push(&mut self, n: Note, picked: bool) -> usize {
        self.notes.push(n);
        self.sel.push(picked);
        self.notes.len() - 1
    }

    pub fn remove(&mut self, keep: impl Fn(usize) -> bool) {
        let (mut notes, mut sel) = (Vec::new(), Vec::new());
        for (i, (n, s)) in self.notes.iter().zip(&self.sel).enumerate() {
            if keep(i) {
                notes.push(*n);
                sel.push(*s);
            }
        }
        self.notes = notes;
        self.sel = sel;
    }

    pub fn delete_selected(&mut self) {
        let sel = self.sel.clone();
        self.remove(|i| !sel[i]);
    }

    /// Moves note starts to the nearest grid line; lengths stay.
    pub fn quantize(&mut self, step: f64) {
        for i in self.targets() {
            let n = &mut self.notes[i];
            n.start = ((n.start / step).round() * step).max(0.0);
        }
    }

    pub fn transpose(&mut self, by: i32) {
        for i in self.targets() {
            let n = &mut self.notes[i];
            n.key = (n.key as i32 + by).clamp(0, 127) as u8;
        }
    }

    pub fn nudge(&mut self, by: f64) {
        let t = self.targets();
        let least = t
            .iter()
            .map(|&i| self.notes[i].start)
            .fold(f64::MAX, f64::min);
        let by = by.max(-least);
        for i in t {
            self.notes[i].start += by;
        }
    }

    /// Each note lasts until the next one starts, as REAPER's legato.
    pub fn legato(&mut self) {
        let t = self.targets();
        let mut starts: Vec<f64> = t.iter().map(|&i| self.notes[i].start).collect();
        starts.sort_by(f64::total_cmp);
        starts.dedup();
        for i in t {
            let s = self.notes[i].start;
            if let Some(next) = starts.iter().find(|&&x| x > s + 1e-9) {
                self.notes[i].len = next - s;
            }
        }
    }

    /// The picked notes, from the first one's start.
    pub fn copy(&self) -> Vec<Note> {
        let s = self.selected();
        let from = s
            .iter()
            .map(|&i| self.notes[i].start)
            .fold(f64::MAX, f64::min);
        s.iter()
            .map(|&i| Note {
                start: self.notes[i].start - from,
                ..self.notes[i]
            })
            .collect()
    }

    /// Puts copied notes in at `at`, picked.
    pub fn paste(&mut self, clip: &[Note], at: f64) {
        self.select_all(false);
        for n in clip {
            self.push(
                Note {
                    start: n.start + at,
                    ..*n
                },
                true,
            );
        }
    }

    /// The picked notes again, just after themselves, moved on by their
    /// length rounded up to the grid.
    pub fn duplicate(&mut self, step: f64) {
        let s = self.selected();
        if s.is_empty() {
            return;
        }
        let from = s
            .iter()
            .map(|&i| self.notes[i].start)
            .fold(f64::MAX, f64::min);
        let to = s
            .iter()
            .map(|&i| self.notes[i].start + self.notes[i].len)
            .fold(0.0, f64::max);
        let clip = self.copy();
        let by = ((to - from) / step - 1e-9).ceil().max(1.0) * step;
        self.paste(&clip, from + by);
    }

    /// Velocities of the notes starting between `a` and `b` (beats with
    /// velocities), drawn as a line; only picked notes when some are.
    pub fn draw_velocity(&mut self, a: (f64, u8), b: (f64, u8), slack: f64, ch: Option<u8>) {
        let (a, b) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let only = self.sel.iter().any(|s| *s);
        for i in 0..self.notes.len() {
            let n = self.notes[i];
            if (only && !self.sel[i]) || ch.is_some_and(|c| c != n.ch) {
                continue;
            }
            if n.start < a.0 - slack || n.start > b.0 + slack {
                continue;
            }
            let t = if b.0 - a.0 > 1e-9 {
                ((n.start - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let v = a.1 as f64 + (b.1 as f64 - a.1 as f64) * t;
            self.notes[i].vel = (v.round() as u8).clamp(1, 127);
        }
    }

    /// Draws a lane's events from `a` to `b` (beats with values), one every
    /// `step`, in place of what was there.
    pub fn draw_cc(&mut self, lane: CcLane, ch: u8, a: (f64, u32), b: (f64, u32), step: f64) {
        let (a, b) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        let first = (a.0 / step).floor() * step;
        let last = (b.0 / step).floor() * step;
        self.erase_cc(lane, Some(ch), first.max(0.0), last + step);
        let mut t = first;
        while t <= last + 1e-9 {
            if t >= 0.0 {
                let f = if b.0 - a.0 > 1e-9 {
                    ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let v = a.1 as f64 + (b.1 as f64 - a.1 as f64) * f;
                self.others.push((t, lane.event(ch, v.round() as u32)));
            }
            t += step;
        }
        self.others.sort_by(|x, y| x.0.total_cmp(&y.0));
    }

    /// Takes out a lane's events from `a` up to `b`.
    pub fn erase_cc(&mut self, lane: CcLane, ch: Option<u8>, a: f64, b: f64) {
        self.others.retain(|(t, e)| match lane.value(e) {
            Some((_, c)) => !(*t >= a && *t < b && ch.is_none_or(|x| x == c)),
            None => true,
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Select,
    Draw,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorBy {
    Velocity,
    Channel,
    Pitch,
}

#[derive(Clone, PartialEq)]
enum Drag {
    /// Moving the picked notes; `grab` is the one taken hold of.
    Move {
        grab: usize,
        beat: f64,
        key: i32,
        was: Vec<(usize, Note)>,
    },
    /// Their ends, or their starts.
    End {
        grab: usize,
        was: Vec<(usize, Note)>,
    },
    Start {
        grab: usize,
        was: Vec<(usize, Note)>,
    },
    /// Picking with a rectangle.
    Marquee { from: Pos2, add: bool },
    /// The edit cursor along the ruler.
    Cursor,
    /// Drawing in the lane, or rubbing out (second button).
    Lane { erase: bool },
    /// The scroll bar's thumb, held this far from its left.
    Thumb(f32),
    /// Middle button: the view.
    Pan { from: Pos2, x0: f64, top: f32 },
}

/// Where things are drawn this frame.
#[derive(Clone, Copy)]
struct Geo {
    notes: Rect,
    keys: Rect,
    ruler: Rect,
    lane: Rect,
    lane_head: Rect,
    bar: Rect,
    x0: f64,
    zoom: f32,
    top: f32,
    row: f32,
}

impl Geo {
    fn x(&self, b: f64) -> f32 {
        self.notes.left() + ((b - self.x0) as f32) * self.zoom
    }
    fn beat(&self, x: f32) -> f64 {
        self.x0 + ((x - self.notes.left()) / self.zoom) as f64
    }
    /// The top of key value `v` (key k spans v = k to k + 1).
    fn y(&self, v: f32) -> f32 {
        self.notes.top() + (self.top - v) * self.row
    }
    fn key(&self, y: f32) -> i32 {
        (self.top - (y - self.notes.top()) / self.row).floor() as i32
    }
    fn note(&self, n: &Note) -> Rect {
        let x0 = self.x(n.start);
        Rect::from_min_max(
            Pos2::new(x0, self.y(n.key as f32 + 1.0) + 1.0),
            Pos2::new(
                self.x(n.start + n.len).max(x0 + 3.0),
                self.y(n.key as f32) - 1.0,
            ),
        )
    }
    fn lane_y(&self, v: u32, max: u32) -> f32 {
        let r = self.lane.shrink2(egui::vec2(0.0, 4.0));
        r.bottom() - v as f32 / max as f32 * r.height()
    }
    fn lane_value(&self, y: f32, max: u32) -> u32 {
        let r = self.lane.shrink2(egui::vec2(0.0, 4.0));
        (((r.bottom() - y) / r.height()).clamp(0.0, 1.0) * max as f32).round() as u32
    }
}

/// Colours for channels and pitches: Plasma's.
const COLS: [Color32; 12] = [
    Color32::from_rgb(0x3D, 0xAE, 0xE9),
    Color32::from_rgb(0xE9, 0x64, 0x3A),
    Color32::from_rgb(0x3D, 0xD4, 0x25),
    Color32::from_rgb(0xB8, 0x75, 0xDC),
    Color32::from_rgb(0xE8, 0xCB, 0x2D),
    Color32::from_rgb(0x00, 0xD3, 0xB8),
    Color32::from_rgb(0xE9, 0x3A, 0x9A),
    Color32::from_rgb(0x92, 0x6E, 0xE4),
    Color32::from_rgb(0xE9, 0x3D, 0x58),
    Color32::from_rgb(0x27, 0xAE, 0x60),
    Color32::from_rgb(0xF6, 0x74, 0x00),
    Color32::from_rgb(0x1D, 0x99, 0xF3),
];

pub struct MidiEditor {
    pub block: BlockId,
    take: TakeInfo,
    doc: Doc,
    /// What the take had when opened or last saved.
    saved: Doc,
    undo: Vec<Doc>,
    redo: Vec<Doc>,
    tool: Tool,
    /// The grid in beats (quarter notes).
    grid: f64,
    triplet: bool,
    snap: bool,
    /// Length of drawn notes in beats; none draws one grid step.
    length: Option<f64>,
    /// Only this channel shown and edited; none is all of them.
    channel: Option<u8>,
    color_by: ColorBy,
    lane: CcLane,
    other_cc: u8,
    follow: bool,
    /// Edit cursor, in beats from the take's start: where pasting goes.
    cursor: f64,
    clip: Vec<Note>,
    drag: Option<Drag>,
    /// Where drawing in the lane was last frame.
    lane_last: Option<(f64, u32)>,
    last_vel: u8,
    x0: f64,
    zoom: f32,
    top: f32,
    row: f32,
    bar: f64,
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
    /// Opened with the controller lane showing `lane`.
    pub fn open_on(block: BlockId, take: &TakeInfo, lane: CcLane) -> Result<Self, String> {
        let mut ed = Self::open(block, take)?;
        if let CcLane::Cc(n) = lane {
            ed.other_cc = n;
        }
        ed.lane = lane;
        Ok(ed)
    }

    pub fn open(block: BlockId, take: &TakeInfo) -> Result<Self, String> {
        let events = crate::takes::events(&take.file)?;
        let (notes, others) = split_notes(&events);
        let hi = notes.iter().map(|n| n.key).max().unwrap_or(72) as f32;
        let doc = Doc::new(notes, others);
        Ok(MidiEditor {
            block,
            take: take.clone(),
            saved: doc.clone(),
            doc,
            undo: Vec::new(),
            redo: Vec::new(),
            tool: Tool::Select,
            grid: 0.25,
            triplet: false,
            snap: true,
            length: None,
            channel: None,
            color_by: ColorBy::Velocity,
            lane: CcLane::Velocity,
            other_cc: 3,
            follow: true,
            cursor: 0.0,
            clip: Vec::new(),
            drag: None,
            lane_last: None,
            last_vel: 100,
            x0: 0.0,
            zoom: 80.0,
            top: (hi + 10.0).min(128.0),
            row: 12.0,
            bar: 4.0,
            message: None,
        })
    }

    fn step(&self) -> f64 {
        if self.triplet {
            self.grid * 2.0 / 3.0
        } else {
            self.grid
        }
    }

    /// `b` on the grid, unless snapping is off or Shift is held.
    fn snapped(&self, b: f64, shift: bool) -> f64 {
        if self.snap && !shift {
            (b / self.step()).round() * self.step()
        } else {
            b
        }
    }

    fn snapped_down(&self, b: f64, shift: bool) -> f64 {
        if self.snap && !shift {
            (b / self.step()).floor() * self.step()
        } else {
            b
        }
    }

    fn shows(&self, n: &Note) -> bool {
        self.channel.is_none_or(|c| c == n.ch)
    }

    /// The channel new notes and events go on.
    fn new_channel(&self) -> u8 {
        self.channel.unwrap_or_else(|| {
            self.doc
                .notes
                .first()
                .map_or(self.take.channels.first().copied().unwrap_or(0), |n| n.ch)
        })
    }

    fn checkpoint(&mut self) {
        self.undo.push(self.doc.clone());
        if self.undo.len() > 300 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Drops the last checkpoint when nothing changed since.
    fn settle(&mut self) {
        if self
            .undo
            .last()
            .is_some_and(|d| d.notes == self.doc.notes && d.others == self.doc.others)
        {
            self.undo.pop();
        }
    }

    /// Changes the notes, undoably.
    fn edit(&mut self, f: impl FnOnce(&mut Doc)) {
        self.checkpoint();
        f(&mut self.doc);
        self.settle();
    }

    fn undo(&mut self) {
        if let Some(d) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.doc, d));
        }
    }

    fn redo(&mut self) {
        if let Some(d) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.doc, d));
        }
    }

    fn changed(&self) -> bool {
        self.doc.notes != self.saved.notes || self.doc.others != self.saved.others
    }

    /// Draws its window; `arr` gets the new take when it's saved. `head` is
    /// the play position in the take's beats.
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        arr: &mut Arrangement,
        folders: &Folders,
        pal: &Palette,
        head: Option<f64>,
        playing: bool,
    ) -> Done {
        self.bar = arr.bar_beats();
        let mut open = true;
        let mut done = Done::Open;
        egui::Window::new(format!("MIDI take: {}", self.take.name))
            .id(egui::Id::new("midi-editor"))
            .open(&mut open)
            .default_size([1100.0, 640.0])
            .min_size([640.0, 380.0])
            .resizable(true)
            .show(ctx, |ui| {
                done = self.toolbar(ui, arr, folders, pal);
                self.info(ui, pal);
                ui.add_space(2.0);
                self.keys(ui);
                self.canvas(ui, pal, head, playing);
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
            ui.selectable_value(&mut self.tool, Tool::Select, "Select")
                .on_hover_text("Click and drag notes; drag on empty space to pick a group");
            ui.selectable_value(&mut self.tool, Tool::Draw, "Draw")
                .on_hover_text("Click or drag on empty space to draw notes (D)");
            ui.separator();
            ui.label(RichText::new("Grid").color(pal.dim));
            egui::ComboBox::from_id_salt("roll-grid")
                .width(56.0)
                .selected_text(fraction(self.grid))
                .show_ui(ui, |ui| {
                    for g in [1.0, 0.5, 0.25, 0.125, 0.0625] {
                        ui.selectable_value(&mut self.grid, g, fraction(g));
                    }
                });
            egui::ComboBox::from_id_salt("roll-triplet")
                .width(70.0)
                .selected_text(if self.triplet { "triplet" } else { "straight" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.triplet, false, "straight");
                    ui.selectable_value(&mut self.triplet, true, "triplet");
                });
            ui.toggle_value(&mut self.snap, "Snap")
                .on_hover_text("Hold Shift while dragging to go off the grid");
            ui.label(RichText::new("Notes").color(pal.dim));
            egui::ComboBox::from_id_salt("roll-len")
                .width(56.0)
                .selected_text(self.length.map_or("Grid".into(), fraction))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.length, None, "Grid");
                    for g in [4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 0.0625] {
                        ui.selectable_value(&mut self.length, Some(g), fraction(g));
                    }
                })
                .response
                .on_hover_text("How long drawn notes are");
            ui.separator();
            ui.label(RichText::new("Colour").color(pal.dim));
            egui::ComboBox::from_id_salt("roll-colour")
                .width(70.0)
                .selected_text(match self.color_by {
                    ColorBy::Velocity => "Velocity",
                    ColorBy::Channel => "Channel",
                    ColorBy::Pitch => "Pitch",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.color_by, ColorBy::Velocity, "Velocity");
                    ui.selectable_value(&mut self.color_by, ColorBy::Channel, "Channel");
                    ui.selectable_value(&mut self.color_by, ColorBy::Pitch, "Pitch");
                });
            let before = self.channel;
            egui::ComboBox::from_id_salt("roll-channel")
                .width(90.0)
                .selected_text(
                    self.channel
                        .map_or("All channels".into(), |c| format!("Channel {}", c + 1)),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.channel, None, "All channels");
                    for c in 0..16u8 {
                        let used = self.doc.notes.iter().any(|n| n.ch == c);
                        let text = format!("Channel {}{}", c + 1, if used { " •" } else { "" });
                        ui.selectable_value(&mut self.channel, Some(c), text);
                    }
                })
                .response
                .on_hover_text("Shows and edits one channel; the others are greyed");
            if self.channel != before {
                if let Some(c) = self.channel {
                    for i in 0..self.doc.notes.len() {
                        if self.doc.notes[i].ch != c {
                            self.doc.sel[i] = false;
                        }
                    }
                }
            }
            ui.toggle_value(&mut self.follow, "Follow")
                .on_hover_text("Scroll along with the play position");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    done = Done::Closed;
                }
                if ui
                    .add_enabled(self.changed(), egui::Button::new("Save as a new take"))
                    .on_hover_text(
                        "The take's file is left as it was; this block plays the new one (Ctrl+S)",
                    )
                    .clicked()
                    || (self.changed()
                        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)))
                {
                    match self.save(arr, folders) {
                        Ok(m) => done = Done::Saved(m),
                        Err(e) => self.message = Some(e),
                    }
                }
            });
        });
        done
    }

    /// What's picked, to change by number.
    fn info(&mut self, ui: &mut Ui, pal: &Palette) {
        let sel = self.doc.selected();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(!self.redo.is_empty(), egui::Button::new("Redo"))
                .on_hover_text("Ctrl+Shift+Z")
                .clicked()
            {
                self.redo();
            }
            ui.separator();
            if let Some(m) = &self.message {
                ui.label(RichText::new(m).color(pal.dim));
                ui.separator();
            }
            let Some(&first) = sel.first() else {
                ui.label(
                    RichText::new(
                        "Double-click or Draw (D) adds notes · drag on empty space picks · Ctrl+drag copies · Alt+click deletes · Q quantizes · arrows move · Ctrl+Z undoes",
                    )
                    .color(pal.dim),
                );
                return;
            };
            let n = self.doc.notes[first];
            ui.label(RichText::new(if sel.len() == 1 {
                format!("{} at {}", note_name(n.key), position(n.start, self.bar))
            } else {
                format!("{} notes", sel.len())
            }).strong());
            let mut changed = None;
            ui.label(RichText::new("Length").color(pal.dim));
            let mut len = n.len;
            if ui.add(egui::DragValue::new(&mut len).speed(self.step() / 4.0).range(MIN_LEN..=256.0).max_decimals(3).suffix(" beats")).changed() {
                changed = Some(("len", len));
            }
            ui.label(RichText::new("Velocity").color(pal.dim));
            let mut vel = n.vel as f64;
            if ui.add(egui::DragValue::new(&mut vel).range(1..=127)).changed() {
                changed = Some(("vel", vel));
            }
            ui.label(RichText::new("Channel").color(pal.dim));
            let mut ch = n.ch as f64 + 1.0;
            if ui.add(egui::DragValue::new(&mut ch).range(1..=16)).changed() {
                changed = Some(("ch", ch));
            }
            if let Some((what, v)) = changed {
                self.edit(|d| {
                    for &i in &sel {
                        let n = &mut d.notes[i];
                        match what {
                            "len" => n.len = v,
                            "vel" => n.vel = v as u8,
                            _ => n.ch = v as u8 - 1,
                        }
                    }
                });
            }
            ui.separator();
            if ui.button("Quantize").on_hover_text("Starts on the grid (Q)").clicked() {
                let s = self.step();
                self.edit(|d| d.quantize(s));
            }
            if ui.button("Legato").on_hover_text("Each note lasts until the next").clicked() {
                self.edit(Doc::legato);
            }
            if ui.button("Delete").clicked() {
                self.edit(Doc::delete_selected);
            }
        });
    }

    /// REAPER's keys, while no text box has the keyboard.
    fn keys(&mut self, ui: &mut Ui) {
        if ui.ctx().memory(|m| m.focused().is_some()) {
            return;
        }
        let cmd = Modifiers::COMMAND;
        let shift = Modifiers::SHIFT;
        let k = |m: Modifiers, key: Key| ui.input_mut(|i| i.consume_key(m, key));
        if k(cmd | shift, Key::Z) || k(cmd, Key::Y) {
            self.redo();
        } else if k(cmd, Key::Z) {
            self.undo();
        }
        if k(cmd, Key::A) {
            self.doc.select_all(true);
            if let Some(c) = self.channel {
                for i in 0..self.doc.notes.len() {
                    self.doc.sel[i] = self.doc.notes[i].ch == c;
                }
            }
        }
        if k(cmd, Key::D) {
            {
                let s = self.step();
                self.edit(|d| d.duplicate(s));
            }
        } else if k(Modifiers::NONE, Key::D) {
            self.tool = if self.tool == Tool::Draw {
                Tool::Select
            } else {
                Tool::Draw
            };
        }
        if k(Modifiers::NONE, Key::Q) {
            let s = self.step();
            self.edit(|d| d.quantize(s));
        }
        if k(Modifiers::NONE, Key::Escape) {
            self.doc.select_all(false);
        }
        if k(Modifiers::NONE, Key::Delete) || k(Modifiers::NONE, Key::Backspace) {
            self.edit(Doc::delete_selected);
        }
        let any = self.doc.sel.iter().any(|s| *s);
        if any {
            let s = self.step();
            for (m, key, f) in [
                (shift, Key::ArrowUp, 12),
                (shift, Key::ArrowDown, -12),
                (Modifiers::NONE, Key::ArrowUp, 1),
                (Modifiers::NONE, Key::ArrowDown, -1),
            ] {
                if k(m, key) {
                    self.edit(|d| d.transpose(f));
                }
            }
            if k(Modifiers::NONE, Key::ArrowLeft) {
                self.edit(|d| d.nudge(-s));
            }
            if k(Modifiers::NONE, Key::ArrowRight) {
                self.edit(|d| d.nudge(s));
            }
        }
        let (copy, cut, paste) = ui.input(|i| {
            let ev = |f: &dyn Fn(&egui::Event) -> bool| i.events.iter().any(f);
            (
                ev(&|e| matches!(e, egui::Event::Copy))
                    || (i.modifiers.command && i.key_pressed(Key::C)),
                ev(&|e| matches!(e, egui::Event::Cut))
                    || (i.modifiers.command && i.key_pressed(Key::X)),
                ev(&|e| matches!(e, egui::Event::Paste(_)))
                    || (i.modifiers.command && i.key_pressed(Key::V)),
            )
        });
        if (copy || cut) && any {
            self.clip = self.doc.copy();
        }
        if cut && any {
            self.edit(Doc::delete_selected);
        }
        if paste && !self.clip.is_empty() {
            let (clip, at) = (self.clip.clone(), self.cursor);
            self.edit(|d| d.paste(&clip, at));
        }
    }

    fn note_color(&self, n: &Note, pal: &Palette) -> Color32 {
        match self.color_by {
            ColorBy::Velocity => {
                Palette::mix(pal.view, pal.accent, 0.35 + 0.65 * n.vel as f32 / 127.0)
            }
            ColorBy::Channel => COLS[n.ch as usize % COLS.len()],
            ColorBy::Pitch => COLS[n.key as usize % 12],
        }
    }

    fn hit(&self, g: &Geo, at: Pos2) -> Option<(usize, i8)> {
        (0..self.doc.notes.len()).rev().find_map(|i| {
            let n = &self.doc.notes[i];
            if !self.shows(n) {
                return None;
            }
            let r = g.note(n);
            if !r.expand(1.0).contains(at) {
                return None;
            }
            let edge = EDGE.min(r.width() / 3.0);
            Some((
                i,
                if r.right() - at.x < edge {
                    1
                } else if at.x - r.left() < edge {
                    -1
                } else {
                    0
                },
            ))
        })
    }

    fn canvas(&mut self, ui: &mut Ui, pal: &Palette, head: Option<f64>, playing: bool) {
        let size = ui.available_size().max(egui::vec2(500.0, 280.0));
        let (all, _) = ui.allocate_exact_size(size, Sense::hover());
        let body_bottom = all.bottom() - LANE_H - BAR_H - 4.0;
        let notes = Rect::from_min_max(
            Pos2::new(all.left() + KEYS_W, all.top() + RULER_H),
            Pos2::new(all.right(), body_bottom),
        );
        let mut g = Geo {
            notes,
            keys: Rect::from_min_max(
                Pos2::new(all.left(), notes.top()),
                Pos2::new(notes.left(), notes.bottom()),
            ),
            ruler: Rect::from_min_max(
                Pos2::new(notes.left(), all.top()),
                Pos2::new(all.right(), notes.top()),
            ),
            lane: Rect::from_min_max(
                Pos2::new(notes.left(), body_bottom + 4.0),
                Pos2::new(all.right(), body_bottom + 4.0 + LANE_H),
            ),
            lane_head: Rect::from_min_max(
                Pos2::new(all.left(), body_bottom + 4.0),
                Pos2::new(notes.left(), body_bottom + 4.0 + LANE_H),
            ),
            bar: Rect::from_min_max(
                Pos2::new(notes.left(), all.bottom() - BAR_H),
                all.right_bottom(),
            ),
            x0: self.x0,
            zoom: self.zoom,
            top: self.top,
            row: self.row,
        };
        let visible_beats = notes.width() as f64 / self.zoom as f64;
        let end = self
            .doc
            .notes
            .iter()
            .map(|n| n.start + n.len)
            .fold(self.take.beats, f64::max);
        let total = (end + self.bar * 2.0).max(self.x0 + visible_beats);

        // Wheel: up and down the keys; Shift sideways; Ctrl zooms; Alt
        // makes the rows taller.
        if ui.rect_contains_pointer(all) {
            let (d, zoom, m, at) = ui.input(|i| {
                (
                    i.smooth_scroll_delta,
                    i.zoom_delta(),
                    i.modifiers,
                    i.pointer.hover_pos(),
                )
            });
            if zoom != 1.0 {
                if let Some(at) = at {
                    let b = g.beat(at.x);
                    self.zoom = (self.zoom * zoom).clamp(8.0, 1200.0);
                    self.x0 = (b - ((at.x - notes.left()) / self.zoom) as f64).max(0.0);
                }
            } else if m.alt && d.y != 0.0 {
                self.row = (self.row * (1.0 + d.y / 300.0)).clamp(5.0, 32.0);
            } else if m.shift && (d.y != 0.0 || d.x != 0.0) {
                self.x0 = (self.x0 - ((d.y + d.x) / self.zoom) as f64).max(0.0);
            } else {
                self.top += d.y / self.row;
                self.x0 = (self.x0 - (d.x / self.zoom) as f64).max(0.0);
            }
            let rows = notes.height() / self.row;
            self.top = self.top.clamp(rows.min(128.0), 128.0);
            g.x0 = self.x0;
            g.zoom = self.zoom;
            g.top = self.top;
            g.row = self.row;
        }
        if let (true, true, Some(h)) = (self.follow, playing, head) {
            if h < self.x0 || h > self.x0 + visible_beats * 0.9 {
                self.x0 = (h - visible_beats * 0.1).max(0.0);
                g.x0 = self.x0;
            }
        }

        let id = ui.id().with("roll");
        let m = ui.input(|i| i.modifiers);
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let origin = ui.input(|i| i.pointer.press_origin());

        // ----- the notes area -----
        let r = ui.interact(notes, id.with("notes"), Sense::click_and_drag());
        let over = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| notes.contains(*p))
            .and_then(|p| self.hit(&g, p));
        if r.hovered() {
            match over {
                Some((_, 0)) if m.alt => ui.ctx().set_cursor_icon(CursorIcon::NotAllowed),
                Some((_, 0)) => ui.ctx().set_cursor_icon(CursorIcon::Grab),
                Some(_) => ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal),
                None if self.tool == Tool::Draw => ui.ctx().set_cursor_icon(CursorIcon::Crosshair),
                None => {}
            }
        }
        if r.drag_started_by(PointerButton::Primary) {
            let at = origin.unwrap_or_default();
            match self.hit(&g, at) {
                Some((i, zone)) => {
                    self.checkpoint();
                    if !self.doc.sel[i] {
                        if !(m.shift || m.command) {
                            self.doc.select_all(false);
                        }
                        self.doc.sel[i] = true;
                    }
                    let mut grab = i;
                    if m.command && zone == 0 {
                        // Ctrl+drag copies: the copies move.
                        let sel = self.doc.selected();
                        self.doc.select_all(false);
                        for j in sel {
                            let n = self.doc.notes[j];
                            let c = self.doc.push(n, true);
                            if j == i {
                                grab = c;
                            }
                        }
                    }
                    let was: Vec<(usize, Note)> = self
                        .doc
                        .selected()
                        .into_iter()
                        .map(|j| (j, self.doc.notes[j]))
                        .collect();
                    self.drag = Some(match zone {
                        1 => Drag::End { grab, was },
                        -1 => Drag::Start { grab, was },
                        _ => Drag::Move {
                            grab,
                            beat: g.beat(at.x),
                            key: g.key(at.y),
                            was,
                        },
                    });
                }
                None if self.tool == Tool::Draw => {
                    self.checkpoint();
                    if !m.shift {
                        self.doc.select_all(false);
                    }
                    let n = Note {
                        start: self.snapped_down(g.beat(at.x), m.shift).max(0.0),
                        len: self.step().max(MIN_LEN),
                        key: g.key(at.y).clamp(0, 127) as u8,
                        vel: self.last_vel,
                        ch: self.new_channel(),
                    };
                    let grab = self.doc.push(n, true);
                    self.drag = Some(Drag::End {
                        grab,
                        was: vec![(grab, n)],
                    });
                }
                None => {
                    self.drag = Some(Drag::Marquee {
                        from: at,
                        add: m.shift || m.command,
                    });
                }
            }
        }
        if r.drag_started_by(PointerButton::Middle) {
            self.drag = Some(Drag::Pan {
                from: origin.unwrap_or_default(),
                x0: self.x0,
                top: self.top,
            });
        }
        if let (Some(d), Some(at)) = (self.drag.clone(), pointer) {
            match d {
                Drag::Move {
                    grab,
                    beat,
                    key,
                    was,
                } => {
                    let g0 = was.iter().find(|w| w.0 == grab).map_or(0.0, |w| w.1.start);
                    let least = was.iter().map(|w| w.1.start).fold(f64::MAX, f64::min);
                    let by = (self.snapped(g0 + g.beat(at.x) - beat, m.shift) - g0).max(-least);
                    let dk = g.key(at.y) - key;
                    for (j, n) in &was {
                        if let Some(x) = self.doc.notes.get_mut(*j) {
                            x.start = n.start + by;
                            x.key = (n.key as i32 + dk).clamp(0, 127) as u8;
                        }
                    }
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                }
                Drag::End { grab, was } => {
                    let g0 = was
                        .iter()
                        .find(|w| w.0 == grab)
                        .map(|w| w.1)
                        .unwrap_or(self.doc.notes[grab]);
                    let to = self.snapped(g.beat(at.x), m.shift);
                    let by = to - (g0.start + g0.len);
                    let least = if self.snap && !m.shift {
                        self.step().min(1.0 / 16.0)
                    } else {
                        MIN_LEN
                    };
                    for (j, n) in &was {
                        if let Some(x) = self.doc.notes.get_mut(*j) {
                            x.len = (n.len + by).max(least);
                        }
                    }
                }
                Drag::Start { grab, was } => {
                    let g0 = was
                        .iter()
                        .find(|w| w.0 == grab)
                        .map(|w| w.1)
                        .unwrap_or(self.doc.notes[grab]);
                    let by = self.snapped(g.beat(at.x), m.shift) - g0.start;
                    for (j, n) in &was {
                        if let Some(x) = self.doc.notes.get_mut(*j) {
                            let d = by.min(n.len - MIN_LEN).max(-n.start);
                            x.start = n.start + d;
                            x.len = n.len - d;
                        }
                    }
                }
                Drag::Pan { from, x0, top } => {
                    self.x0 = (x0 - ((at.x - from.x) / self.zoom) as f64).max(0.0);
                    self.top = (top + (at.y - from.y) / self.row)
                        .clamp((notes.height() / self.row).min(128.0), 128.0);
                }
                _ => {}
            }
        }
        if r.drag_stopped() {
            if let Some(Drag::Marquee { from, add }) = &self.drag {
                if let Some(at) = pointer {
                    let rect = Rect::from_two_pos(*from, at);
                    if !add {
                        self.doc.select_all(false);
                    }
                    for i in 0..self.doc.notes.len() {
                        if self.shows(&self.doc.notes[i])
                            && g.note(&self.doc.notes[i]).intersects(rect)
                        {
                            self.doc.sel[i] = true;
                        }
                    }
                }
            }
            if let Some(
                Drag::End { grab, .. } | Drag::Start { grab, .. } | Drag::Move { grab, .. },
            ) = &self.drag
            {
                if let Some(n) = self.doc.notes.get(*grab) {
                    self.last_vel = n.vel;
                }
                self.settle();
            }
            self.drag = None;
        }
        if r.clicked() {
            let at = pointer.unwrap_or_default();
            match self.hit(&g, at) {
                Some((i, _)) if m.alt => self.edit(|d| d.remove(|j| j != i)),
                Some((i, _)) => {
                    if m.shift || m.command {
                        self.doc.sel[i] = !self.doc.sel[i];
                    } else {
                        self.doc.select_all(false);
                        self.doc.sel[i] = true;
                    }
                    self.last_vel = self.doc.notes[i].vel;
                }
                None if self.tool == Tool::Draw => self.add_note(&g, at, m.shift),
                None => {
                    if !(m.shift || m.command) {
                        self.doc.select_all(false);
                    }
                    self.cursor = self.snapped(g.beat(at.x), m.shift).max(0.0);
                }
            }
        }
        if r.double_clicked() && self.tool == Tool::Select {
            let at = pointer.unwrap_or_default();
            if self.hit(&g, at).is_none() {
                self.add_note(&g, at, m.shift);
            }
        }
        r.context_menu(|ui| self.menu(ui));

        // ----- keys: a click picks every note of that key -----
        let kr = ui.interact(g.keys, id.with("keys"), Sense::click());
        if kr.clicked() {
            if let Some(at) = pointer {
                let k = g.key(at.y);
                if !m.shift {
                    self.doc.select_all(false);
                }
                for i in 0..self.doc.notes.len() {
                    if self.doc.notes[i].key as i32 == k && self.shows(&self.doc.notes[i]) {
                        self.doc.sel[i] = true;
                    }
                }
            }
        }

        // ----- ruler: the edit cursor -----
        let rr = ui.interact(g.ruler, id.with("ruler"), Sense::click_and_drag());
        if rr.drag_started() || rr.clicked() {
            self.drag = Some(Drag::Cursor);
        }
        if let (Some(Drag::Cursor), Some(at)) = (&self.drag, pointer) {
            self.cursor = self.snapped(g.beat(at.x), m.shift).max(0.0);
        }
        if rr.drag_stopped() || rr.clicked() {
            self.drag = None;
        }

        // ----- the lane -----
        let lr = ui.interact(g.lane, id.with("lane"), Sense::click_and_drag());
        let lane_start = lr.drag_started_by(PointerButton::Primary)
            || lr.drag_started_by(PointerButton::Secondary)
            || lr.clicked();
        if lane_start {
            self.checkpoint();
            self.lane_last = None;
            self.drag = Some(Drag::Lane {
                erase: lr.drag_started_by(PointerButton::Secondary),
            });
        }
        if let (Some(Drag::Lane { erase }), Some(at)) = (self.drag.clone(), pointer) {
            let b = g.beat(at.x).max(0.0);
            let v = g.lane_value(at.y, self.lane.max());
            let last = self.lane_last.unwrap_or((b, v));
            let lane = self.lane;
            let ch = self.new_channel();
            let slack = 4.0 / self.zoom as f64;
            let step = if self.snap { self.step() } else { 1.0 / 32.0 };
            let filter = self.channel;
            match (lane, erase) {
                (CcLane::Velocity, _) => self.doc.draw_velocity(
                    (last.0, last.1.max(1) as u8),
                    (b, v.max(1) as u8),
                    slack,
                    filter,
                ),
                (_, true) => {
                    self.doc
                        .erase_cc(lane, filter, last.0.min(b) - slack, last.0.max(b) + slack)
                }
                (_, false) => self.doc.draw_cc(lane, ch, last, (b, v), step),
            }
            self.lane_last = Some((b, v));
        }
        if (lr.drag_stopped() || lr.clicked()) && matches!(self.drag, Some(Drag::Lane { .. })) {
            self.drag = None;
            self.lane_last = None;
            self.settle();
        }

        // ----- the scroll bar -----
        let br = ui.interact(g.bar, id.with("bar"), Sense::click_and_drag());
        let w = g.bar.width();
        let thumb_w = ((visible_beats / total) as f32 * w).clamp(30.0, w);
        let thumb_x = g.bar.left()
            + (self.x0 / total) as f32 * (w - thumb_w).max(1.0)
                / (1.0 - visible_beats / total).max(1e-3) as f32;
        let thumb = Rect::from_min_size(
            Pos2::new(thumb_x.min(g.bar.right() - thumb_w), g.bar.top() + 2.0),
            egui::vec2(thumb_w, BAR_H - 4.0),
        );
        if br.drag_started() {
            let at = origin.unwrap_or_default();
            let off = if thumb.contains(at) {
                at.x - thumb.left()
            } else {
                thumb_w / 2.0
            };
            self.drag = Some(Drag::Thumb(off));
        }
        if let (Some(Drag::Thumb(off)), Some(at)) = (&self.drag, pointer) {
            let f = ((at.x - off - g.bar.left()) / (w - thumb_w).max(1.0)).clamp(0.0, 1.0) as f64;
            self.x0 = f * (total - visible_beats).max(0.0);
        }
        if br.drag_stopped() {
            self.drag = None;
        }

        // Clicking the canvas mustn't keep the keyboard: the keys above
        // are its own.
        for r in [&r, &kr, &rr, &lr, &br] {
            if r.has_focus() {
                r.surrender_focus();
            }
        }
        self.paint(ui, &g, pal, head, thumb);
        // The lane's chooser, in the corner under the keys.
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(g.lane_head.shrink(3.0)));
        self.lane_menu(&mut child);
    }

    fn add_note(&mut self, g: &Geo, at: Pos2, shift: bool) {
        let n = Note {
            start: self.snapped_down(g.beat(at.x), shift).max(0.0),
            len: self.length.unwrap_or(self.step()),
            key: g.key(at.y).clamp(0, 127) as u8,
            vel: self.last_vel,
            ch: self.new_channel(),
        };
        self.edit(|d| {
            d.select_all(false);
            d.push(n, true);
        });
    }

    fn menu(&mut self, ui: &mut Ui) {
        let any = self.doc.sel.iter().any(|s| *s);
        let s = self.step();
        if ui.button("Select all (Ctrl+A)").clicked() {
            self.doc.select_all(true);
            ui.close_menu();
        }
        if ui.button("Invert the selection").clicked() {
            self.doc.sel.iter_mut().for_each(|s| *s = !*s);
            ui.close_menu();
        }
        ui.separator();
        if ui
            .add_enabled(any, egui::Button::new("Copy (Ctrl+C)"))
            .clicked()
        {
            self.clip = self.doc.copy();
            ui.close_menu();
        }
        if ui
            .add_enabled(any, egui::Button::new("Cut (Ctrl+X)"))
            .clicked()
        {
            self.clip = self.doc.copy();
            self.edit(Doc::delete_selected);
            ui.close_menu();
        }
        if ui
            .add_enabled(
                !self.clip.is_empty(),
                egui::Button::new("Paste at the edit cursor (Ctrl+V)"),
            )
            .clicked()
        {
            let (clip, at) = (self.clip.clone(), self.cursor);
            self.edit(|d| d.paste(&clip, at));
            ui.close_menu();
        }
        if ui
            .add_enabled(any, egui::Button::new("Duplicate (Ctrl+D)"))
            .clicked()
        {
            {
                let s = self.step();
                self.edit(|d| d.duplicate(s));
            }
            ui.close_menu();
        }
        if ui
            .add_enabled(any, egui::Button::new("Delete (Del)"))
            .clicked()
        {
            self.edit(Doc::delete_selected);
            ui.close_menu();
        }
        ui.separator();
        let what = if any {
            "the picked notes"
        } else {
            "every note"
        };
        if ui.button(format!("Quantize {what} (Q)")).clicked() {
            self.edit(|d| d.quantize(s));
            ui.close_menu();
        }
        if ui.button(format!("Legato: {what} to the next")).clicked() {
            self.edit(Doc::legato);
            ui.close_menu();
        }
        if ui.button("Transpose up an octave (Shift+Up)").clicked() {
            self.edit(|d| d.transpose(12));
            ui.close_menu();
        }
        if ui.button("Transpose down an octave (Shift+Down)").clicked() {
            self.edit(|d| d.transpose(-12));
            ui.close_menu();
        }
    }

    fn lane_menu(&mut self, ui: &mut Ui) {
        let used = |l: CcLane, d: &Doc| d.others.iter().any(|(_, e)| l.value(e).is_some());
        egui::ComboBox::from_id_salt("roll-lane")
            .width(KEYS_W - 8.0)
            .selected_text(RichText::new(self.lane.name()).small())
            .show_ui(ui, |ui| {
                for l in LANE_LIST {
                    let mark = if l != CcLane::Velocity && used(l, &self.doc) {
                        " •"
                    } else {
                        ""
                    };
                    ui.selectable_value(&mut self.lane, l, format!("{}{mark}", l.name()));
                }
                // Controllers the take has that aren't listed.
                let mut extra: Vec<u8> = self
                    .doc
                    .others
                    .iter()
                    .filter(|(_, e)| e.len() == 3 && e[0] & 0xF0 == 0xB0)
                    .map(|(_, e)| e[1])
                    .filter(|n| !LANE_LIST.contains(&CcLane::Cc(*n)))
                    .collect();
                extra.sort();
                extra.dedup();
                for n in extra {
                    ui.selectable_value(
                        &mut self.lane,
                        CcLane::Cc(n),
                        format!("{} •", CcLane::Cc(n).name()),
                    );
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("CC");
                    ui.add(egui::DragValue::new(&mut self.other_cc).range(0..=127));
                    if ui.button("Show").clicked() {
                        self.lane = CcLane::Cc(self.other_cc);
                    }
                });
            });
        ui.label(
            RichText::new(match self.lane {
                CcLane::Velocity => "Drag to set",
                _ => "Drag draws; right-drag rubs out",
            })
            .small()
            .color(ui.visuals().weak_text_color()),
        );
    }

    fn paint(&self, ui: &Ui, g: &Geo, pal: &Palette, head: Option<f64>, thumb: Rect) {
        let p = ui.painter();
        let notes = g.notes;
        let np = p.with_clip_rect(notes);
        np.rect_filled(notes, 0.0, pal.view);
        // Rows, black keys darker.
        let lo = g.key(notes.bottom()).max(0);
        let hi = g.key(notes.top()).min(127);
        for k in lo..=hi {
            let r = Rect::from_min_max(
                Pos2::new(notes.left(), g.y(k as f32 + 1.0)),
                Pos2::new(notes.right(), g.y(k as f32)),
            );
            if matches!(k % 12, 1 | 3 | 6 | 8 | 10) {
                np.rect_filled(r, 0.0, pal.alternate);
            }
            if k % 12 == 0 {
                np.line_segment(
                    [r.left_bottom(), r.right_bottom()],
                    Stroke::new(1.0_f32, pal.line),
                );
            }
        }
        // Grid: bars, beats and grid steps.
        let step = self.step();
        let first = (g.x0 / step).floor() as i64;
        let last = (g.beat(notes.right()) / step).ceil() as i64;
        let fine = step as f32 * g.zoom >= 6.0;
        for i in first..=last {
            let b = i as f64 * step;
            let x = g.x(b);
            let on_bar = (b / self.bar).fract().abs() < 1e-6;
            let on_beat = b.fract().abs() < 1e-6;
            let (w, c) = if on_bar {
                (1.2_f32, pal.line)
            } else if on_beat {
                (0.8_f32, Palette::mix(pal.grid, pal.line, 0.5))
            } else if fine {
                (0.6_f32, pal.grid)
            } else {
                continue;
            };
            np.line_segment(
                [Pos2::new(x, notes.top()), Pos2::new(x, notes.bottom())],
                Stroke::new(w, c),
            );
        }
        // Past the take's end, darker, as REAPER does.
        let end = g.x(self.take.beats);
        if end < notes.right() {
            np.rect_filled(
                Rect::from_min_max(
                    Pos2::new(end.max(notes.left()), notes.top()),
                    notes.right_bottom(),
                ),
                0.0,
                Color32::from_black_alpha(40),
            );
        }
        // Notes.
        for (i, n) in self.doc.notes.iter().enumerate() {
            let r = g.note(n);
            if !r.intersects(notes) {
                continue;
            }
            let picked = self.doc.sel[i];
            if !self.shows(n) {
                np.rect_filled(r, 2.0, pal.dim.gamma_multiply(0.25));
                continue;
            }
            let c = self.note_color(n, pal);
            np.rect_filled(
                r,
                2.0,
                if picked {
                    Palette::mix(c, Color32::WHITE, 0.25)
                } else {
                    c
                },
            );
            np.rect_stroke(
                r,
                2.0,
                if picked {
                    Stroke::new(1.5_f32, pal.text)
                } else {
                    Stroke::new(1.0_f32, Palette::mix(c, Color32::BLACK, 0.35))
                },
                egui::StrokeKind::Inside,
            );
            if r.width() > 30.0 && g.row >= 10.0 {
                np.text(
                    r.left_center() + egui::vec2(3.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    note_name(n.key),
                    egui::FontId::proportional((g.row - 3.0).min(11.0)),
                    Color32::from_black_alpha(200),
                );
            }
        }
        if let Some(Drag::Marquee { from, .. }) = &self.drag {
            if let Some(at) = ui.input(|i| i.pointer.interact_pos()) {
                let r = Rect::from_two_pos(*from, at);
                np.rect_filled(r, 0.0, pal.accent.gamma_multiply(0.15));
                np.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0_f32, pal.accent),
                    egui::StrokeKind::Inside,
                );
            }
        }

        // Keys: a piano.
        let kp = p.with_clip_rect(g.keys);
        kp.rect_filled(g.keys, 0.0, Color32::from_gray(235));
        for k in lo..=hi {
            let r = Rect::from_min_max(
                Pos2::new(g.keys.left(), g.y(k as f32 + 1.0)),
                Pos2::new(g.keys.right(), g.y(k as f32)),
            );
            if matches!(k % 12, 1 | 3 | 6 | 8 | 10) {
                kp.rect_filled(
                    Rect::from_min_max(r.min, Pos2::new(r.left() + r.width() * 0.6, r.bottom())),
                    1.0,
                    Color32::from_gray(40),
                );
            } else if matches!(k % 12, 0 | 5) {
                kp.line_segment(
                    [r.left_bottom(), r.right_bottom()],
                    Stroke::new(1.0_f32, Color32::from_gray(150)),
                );
            }
            if k % 12 == 0 {
                kp.text(
                    Pos2::new(r.right() - 3.0, r.center().y),
                    egui::Align2::RIGHT_CENTER,
                    note_name(k as u8),
                    egui::FontId::proportional(10.0),
                    Color32::from_gray(60),
                );
            }
        }
        p.line_segment(
            [g.keys.right_top(), g.keys.right_bottom()],
            Stroke::new(1.0_f32, pal.line),
        );

        // Ruler.
        let rp = p.with_clip_rect(g.ruler);
        rp.rect_filled(g.ruler, 0.0, pal.window);
        let bar_px = self.bar as f32 * g.zoom;
        let every = (70.0 / bar_px).ceil().max(1.0) as i64;
        let b0 = (g.x0 / self.bar).floor() as i64;
        let b1 = (g.beat(notes.right()) / self.bar).ceil() as i64;
        for n in b0.max(0)..=b1 {
            let x = g.x(n as f64 * self.bar);
            rp.line_segment(
                [
                    Pos2::new(x, g.ruler.top() + 8.0),
                    Pos2::new(x, g.ruler.bottom()),
                ],
                Stroke::new(1.0_f32, pal.dim),
            );
            if n % every == 0 {
                rp.text(
                    Pos2::new(x + 3.0, g.ruler.top() + 2.0),
                    egui::Align2::LEFT_TOP,
                    format!("{}", n + 1),
                    egui::FontId::proportional(11.0),
                    pal.text,
                );
            }
            if every == 1 && bar_px > 140.0 {
                for q in 1..self.bar.round() as i64 {
                    let x = g.x(n as f64 * self.bar + q as f64);
                    rp.line_segment(
                        [
                            Pos2::new(x, g.ruler.bottom() - 5.0),
                            Pos2::new(x, g.ruler.bottom()),
                        ],
                        Stroke::new(1.0_f32, pal.dim),
                    );
                    rp.text(
                        Pos2::new(x + 2.0, g.ruler.top() + 4.0),
                        egui::Align2::LEFT_TOP,
                        format!("{}.{}", n + 1, q + 1),
                        egui::FontId::proportional(9.0),
                        pal.dim,
                    );
                }
            }
        }

        // The lane.
        let lp = p.with_clip_rect(g.lane);
        lp.rect_filled(g.lane, 0.0, pal.view);
        p.rect_filled(g.lane_head, 0.0, pal.window);
        for f in [0.25, 0.5, 0.75] {
            let y = g.lane_y((self.lane.max() as f32 * f) as u32, self.lane.max());
            lp.line_segment(
                [Pos2::new(g.lane.left(), y), Pos2::new(g.lane.right(), y)],
                Stroke::new(0.5_f32, pal.grid),
            );
        }
        for i in first..=last {
            let b = i as f64 * step;
            if (b / self.bar).fract().abs() < 1e-6 {
                let x = g.x(b);
                lp.line_segment(
                    [Pos2::new(x, g.lane.top()), Pos2::new(x, g.lane.bottom())],
                    Stroke::new(1.0_f32, pal.grid),
                );
            }
        }
        match self.lane {
            CcLane::Velocity => {
                for (i, n) in self.doc.notes.iter().enumerate() {
                    if !self.shows(n) {
                        continue;
                    }
                    let x = g.x(n.start);
                    if x < g.lane.left() - 4.0 || x > g.lane.right() + 4.0 {
                        continue;
                    }
                    let y = g.lane_y(n.vel as u32, 127);
                    let c = if self.doc.sel[i] {
                        pal.text
                    } else {
                        self.note_color(n, pal)
                    };
                    lp.line_segment(
                        [Pos2::new(x, g.lane.bottom()), Pos2::new(x, y)],
                        Stroke::new(3.0_f32, c),
                    );
                    lp.circle_filled(Pos2::new(x, y), 3.0, c);
                }
            }
            lane => {
                let mut pts: Vec<(f64, u32)> = self
                    .doc
                    .others
                    .iter()
                    .filter_map(|(t, e)| {
                        lane.value(e)
                            .filter(|(_, c)| self.channel.is_none_or(|x| x == *c))
                            .map(|(v, _)| (*t, v))
                    })
                    .collect();
                pts.sort_by(|a, b| a.0.total_cmp(&b.0));
                let max = lane.max();
                let c = pal.accent;
                for (n, &(t, v)) in pts.iter().enumerate() {
                    let x = g.x(t);
                    let y = g.lane_y(v, max);
                    let next = pts.get(n + 1).map_or(g.lane.right(), |q| g.x(q.0));
                    lp.rect_filled(
                        Rect::from_min_max(Pos2::new(x, y), Pos2::new(next, g.lane.bottom())),
                        0.0,
                        c.gamma_multiply(0.18),
                    );
                    lp.line_segment(
                        [Pos2::new(x, y), Pos2::new(next, y)],
                        Stroke::new(1.5_f32, c),
                    );
                    if let Some(q) = pts.get(n + 1) {
                        lp.line_segment(
                            [Pos2::new(next, y), Pos2::new(next, g.lane_y(q.1, max))],
                            Stroke::new(1.0_f32, c),
                        );
                    }
                    lp.circle_filled(Pos2::new(x, y), 2.5, c);
                }
                if pts.is_empty() {
                    lp.text(
                        g.lane.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("No {} in this take: drag to draw", lane.name()),
                        egui::FontId::proportional(11.0),
                        pal.dim,
                    );
                }
            }
        }
        p.line_segment(
            [g.lane.left_top(), g.lane.right_top()],
            Stroke::new(1.0_f32, pal.line),
        );

        // Edit cursor and play position over everything.
        for (b, c, w) in [
            (Some(self.cursor), pal.cursor, 1.0_f32),
            (head, pal.playhead, 1.5),
        ] {
            if let Some(b) = b {
                let x = g.x(b);
                if x >= notes.left() && x <= notes.right() {
                    p.line_segment(
                        [Pos2::new(x, g.ruler.top()), Pos2::new(x, g.lane.bottom())],
                        Stroke::new(w, c),
                    );
                }
            }
        }

        // Scroll bar.
        p.rect_filled(g.bar, 3.0, pal.window);
        p.rect_filled(thumb, 3.0, pal.button);
        p.rect_stroke(
            thumb,
            3.0,
            Stroke::new(1.0_f32, pal.line),
            egui::StrokeKind::Inside,
        );
    }

    /// Writes the notes as a new take beside the old one, puts it in the
    /// arrangement and has the block play it.
    fn save(&mut self, arr: &mut Arrangement, folders: &Folders) -> Result<String, String> {
        let events = join_notes(&self.doc.notes, &self.doc.others);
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
            audio: false,
            lead: 0.0,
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
        self.saved = self.doc.clone();
        Ok(format!("Saved {} as {}.", name, library::short(&path)))
    }
}

/// A length in beats as a note value: 1/4 for a beat.
fn fraction(beats: f64) -> String {
    let n = 4.0 / beats;
    if n >= 1.0 && (n - n.round()).abs() < 1e-6 {
        format!("1/{}", n.round())
    } else if beats >= 4.0 && (beats / 4.0 - (beats / 4.0).round()).abs() < 1e-6 {
        format!("{}/1", (beats / 4.0).round())
    } else {
        format!("{beats:.3}")
    }
}

/// A place in beats as REAPER shows it: bar.beat.hundredths.
fn position(b: f64, bar: f64) -> String {
    let n = (b / bar).floor();
    let rest = b - n * bar;
    format!(
        "{}.{}.{:02}",
        n as i64 + 1,
        rest.floor() as i64 + 1,
        ((rest.fract()) * 100.0).round() as i64 % 100
    )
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

    fn n(start: f64, len: f64, key: u8) -> Note {
        Note {
            start,
            len,
            key,
            vel: 100,
            ch: 0,
        }
    }

    #[test]
    fn edits_act_on_the_picked_notes_or_all() {
        let mut d = Doc::new(
            vec![n(0.1, 1.0, 60), n(1.9, 1.0, 64), n(4.0, 0.5, 67)],
            vec![],
        );
        d.quantize(0.5);
        assert_eq!((d.notes[0].start, d.notes[1].start), (0.0, 2.0));
        d.sel[2] = true;
        d.transpose(12);
        assert_eq!((d.notes[0].key, d.notes[2].key), (60, 79));
        d.nudge(-10.0);
        assert_eq!(d.notes[2].start, 0.0, "not before the take's start");
        d.select_all(false);
        d.legato();
        assert_eq!(d.notes[0].len, 2.0, "to the next note, whatever its key");
        assert_eq!(d.notes[1].len, 1.0, "the last one stays");
    }

    #[test]
    fn copies_paste_at_the_cursor_and_duplicate_after() {
        let mut d = Doc::new(vec![n(1.0, 1.0, 60), n(2.0, 1.0, 62)], vec![]);
        d.select_all(true);
        let clip = d.copy();
        assert_eq!(clip[0].start, 0.0);
        d.paste(&clip, 8.0);
        assert_eq!(d.notes.len(), 4);
        assert_eq!((d.notes[2].start, d.notes[3].start), (8.0, 9.0));
        assert_eq!(d.selected(), vec![2, 3]);
        d.duplicate(0.25);
        assert_eq!((d.notes[4].start, d.notes[5].start), (10.0, 11.0));
        d.delete_selected();
        assert_eq!(d.notes.len(), 4);
    }

    #[test]
    fn the_lane_draws_and_rubs_out_controllers() {
        let mut d = Doc::new(
            vec![n(0.0, 1.0, 60), n(1.0, 1.0, 60)],
            vec![(0.5, vec![0xB0, 1, 9])],
        );
        let wheel = CcLane::Cc(1);
        d.draw_cc(wheel, 0, (0.0, 0), (1.0, 127), 0.25);
        let v: Vec<(f64, u32)> = d
            .others
            .iter()
            .filter_map(|(t, e)| wheel.value(e).map(|v| (*t, v.0)))
            .collect();
        assert_eq!(v.len(), 5, "{v:?}");
        assert_eq!((v[0], v[4]), ((0.0, 0), (1.0, 127)));
        d.erase_cc(wheel, None, 0.0, 0.6);
        assert_eq!(d.others.len(), 2);
        d.draw_velocity((0.0, 20), (1.0, 120), 0.01, None);
        assert_eq!((d.notes[0].vel, d.notes[1].vel), (20, 120));
        let bend = CcLane::PitchBend;
        assert_eq!(bend.value(&bend.event(3, 8192)), Some((8192, 3)));
    }

    #[test]
    fn names_notes_as_the_modx_does() {
        assert_eq!(note_name(60), "C3");
        assert_eq!(note_name(0), "C-2");
    }
}
